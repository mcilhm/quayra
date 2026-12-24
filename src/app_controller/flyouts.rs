//! The panels that drop down from the top bar: system menu, tray, controls, notifications.

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use slint::winit_030::{winit, WinitWindowAccessor};
use slint::{ComponentHandle, ModelRc, SharedString};

use crate::features::calendar::{month_grid, month_label, shifted_month, WEEKDAYS};
use crate::features::launcher::LauncherEffect;
use crate::os::traits::{PlatformServices, PowerAction};
use crate::os::windows::hwnd::extract_hwnd;
use crate::os::windows::keyboard::active_language;
use crate::os::windows::monitor::{primary_monitor_metrics, PhysicalRect};
use crate::os::windows::notifications::{AppNotification, NotificationCenter};
use crate::os::windows::privacy;
use crate::os::windows::process::packaged_target;
use crate::os::windows::quick_controls::{QuickControls, QuickRequest, QuickState};
use crate::os::windows::tray_host::{self, TrayClick};
use crate::os::windows::window_ops::take_screenshot;
use crate::os::windows::window_style::focus_launcher_window;
use crate::os::windows::window_tasks::today;
use crate::ui_bridge::flyout_vm::{notification_items, quick_data, sensor_icons, tray_items};
use crate::{FlyoutPage, QuickAction, SystemAction, TaskbarItemKind};

use super::{on_ui_thread, AppController};

const SCREEN_MARGIN: f64 = 8.0;
const CLICK_TIME: Duration = Duration::from_millis(500);

#[derive(Default)]
pub(super) struct FlyoutState {
    /// The bar item whose panel is open, and its center in logical pixels.
    open: Cell<Option<(TaskbarItemKind, f32)>>,
    /// Pressing the bar takes the focus from an open panel, which closes it before the click
    /// arrives. That click must not open it again.
    lost_focus: Cell<Option<(TaskbarItemKind, Instant)>>,
    listening: Cell<bool>,
    month_offset: Cell<i32>,
    notification_center: RefCell<Option<NotificationCenter>>,
    /// `None` when Windows does not allow reading them.
    notifications: RefCell<Option<Vec<AppNotification>>>,
    /// Time of the newest notification the user has had a chance to see.
    seen_until: Cell<Option<i64>>,
    controls: RefCell<Option<QuickControls>>,
    quick: RefCell<QuickState>,
}

fn page_of(kind: TaskbarItemKind) -> FlyoutPage {
    match kind {
        TaskbarItemKind::System => FlyoutPage::System,
        TaskbarItemKind::Tray => FlyoutPage::Tray,
        TaskbarItemKind::Status => FlyoutPage::Controls,
        TaskbarItemKind::Notifications | TaskbarItemKind::Clock => FlyoutPage::Notifications,
        _ => FlyoutPage::None,
    }
}

fn unix_now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_secs() as i64)
}

impl AppController {
    pub(super) fn wire_flyout_callbacks(self: &Rc<Self>) {
        let window = &self.flyout_window;
        let weekdays: Vec<SharedString> = WEEKDAYS.iter().map(|name| (*name).into()).collect();
        window.set_weekdays(ModelRc::from(weekdays.as_slice()));

        let weak = Rc::downgrade(self);
        window.on_closed(move || {
            if let Some(ctrl) = weak.upgrade() {
                ctrl.close_flyout();
            }
        });
        let weak = Rc::downgrade(self);
        window.on_system_chosen(move |action| {
            if let Some(ctrl) = weak.upgrade() {
                ctrl.run_system_action(action);
            }
        });
        let weak = Rc::downgrade(self);
        window.on_tray_clicked(move |index, right, double| {
            if let Some(ctrl) = weak.upgrade() {
                let click = match (right, double) {
                    (true, _) => TrayClick::Right,
                    (false, true) => TrayClick::Double,
                    (false, false) => TrayClick::Left,
                };
                tray_host::click(index as usize, click);
                // A menu takes the focus, which closes the panel once it is really open.
                if !right {
                    ctrl.close_flyout();
                }
            }
        });
        let weak = Rc::downgrade(self);
        window.on_quick_chosen(move |action| {
            if let Some(ctrl) = weak.upgrade() {
                ctrl.run_quick_action(action);
            }
        });
        let weak = Rc::downgrade(self);
        window.on_volume_changed(move |percent| {
            if let Some(ctrl) = weak.upgrade() {
                if let Some(monitor) = ctrl.status_monitor.borrow().as_ref() {
                    monitor.set_volume(percent.max(0) as u32);
                }
            }
        });
        let weak = Rc::downgrade(self);
        window.on_brightness_changed(move |percent| {
            if let Some(ctrl) = weak.upgrade() {
                let percent = percent.clamp(1, 100) as u8;
                ctrl.flyouts.quick.borrow_mut().brightness = Some(percent);
                ctrl.send_quick_request(QuickRequest::Brightness(percent));
                ctrl.show_quick_state();
            }
        });
        let weak = Rc::downgrade(self);
        window.on_month_moved(move |offset| {
            if let Some(ctrl) = weak.upgrade() {
                let state = &ctrl.flyouts;
                state.month_offset.set(state.month_offset.get() + offset);
                ctrl.show_calendar();
            }
        });
        let weak = Rc::downgrade(self);
        window.on_notification_opened(move |index| {
            if let Some(ctrl) = weak.upgrade() {
                ctrl.open_notification(index as usize);
            }
        });
        let weak = Rc::downgrade(self);
        window.on_notification_dismissed(move |index| {
            if let Some(ctrl) = weak.upgrade() {
                ctrl.dismiss_notification(index as usize);
            }
        });
        let weak = Rc::downgrade(self);
        window.on_notifications_cleared(move || {
            if let Some(ctrl) = weak.upgrade() {
                if let Some(center) = ctrl.flyouts.notification_center.borrow().as_ref() {
                    center.dismiss_all();
                }
                if let Some(list) = ctrl.flyouts.notifications.borrow_mut().as_mut() {
                    list.clear();
                }
                ctrl.show_notifications();
            }
        });
    }

    /// Starts what the bar shows continuously. Each of them waits for events in a thread.
    pub(super) fn start_bar_services(self: &Rc<Self>) {
        *self.flyouts.notification_center.borrow_mut() = Some(NotificationCenter::start(|list| {
            on_ui_thread(|ctrl| ctrl.notifications_changed(list));
        }));
        privacy::watch(|| on_ui_thread(|ctrl| ctrl.refresh_sensors()));
        self.refresh_sensors();
        self.refresh_language();
    }

    fn refresh_sensors(&self) {
        self.taskbar_window
            .set_sensors(sensor_icons(privacy::read()).into());
    }

    pub(super) fn refresh_language(&self) {
        self.taskbar_window
            .set_language(active_language().unwrap_or_default().into());
    }

    pub(super) fn toggle_flyout(self: &Rc<Self>, kind: TaskbarItemKind, center: f32) {
        let open = self.flyouts.open.get().map(|(kind, _)| kind);
        let just_closed = self
            .flyouts
            .lost_focus
            .take()
            .is_some_and(|(closed, at)| closed == kind && at.elapsed() < CLICK_TIME);
        if open == Some(kind) || just_closed {
            self.close_flyout();
        } else {
            self.open_flyout(kind, center);
        }
    }

    pub(super) fn close_flyout(&self) {
        if self.flyouts.open.take().is_some() {
            self.taskbar_window.set_has_open_item(false);
            let _ = self.flyout_window.hide();
            self.flyout_window.set_page(FlyoutPage::None);
            // Icon and notification images are only needed while they are on screen.
            self.flyout_window.set_tray_items(ModelRc::default());
            self.flyout_window.set_notifications(ModelRc::default());
        }
    }

    fn open_flyout(self: &Rc<Self>, kind: TaskbarItemKind, center: f32) {
        self.hide_launcher();
        self.flyouts.open.set(Some((kind, center)));
        self.taskbar_window.set_open_item(kind);
        self.taskbar_window.set_has_open_item(true);
        self.flyout_window.set_pending_action(SystemAction::None);
        match page_of(kind) {
            FlyoutPage::Tray => self.show_tray_icons(),
            FlyoutPage::Controls => {
                self.send_quick_request(QuickRequest::Refresh);
                self.show_quick_state();
            }
            FlyoutPage::Notifications => {
                self.flyouts.month_offset.set(0);
                self.show_calendar();
                self.show_notifications();
            }
            _ => {}
        }
        self.flyout_window.set_page(page_of(kind));
        if self.flyout_window.show().is_err() {
            self.close_flyout();
            return;
        }
        self.style_flyout();
        self.layout_flyout();
        self.flyout_window
            .window()
            .with_winit_window(|window| window.focus_window());
        self.flyout_window.invoke_take_focus();
    }

    fn style_flyout(self: &Rc<Self>) {
        self.style_panels();
        if self.flyouts.listening.replace(true) {
            return;
        }
        self.flyout_window
            .window()
            .on_winit_window_event(|_, event| {
                if let winit::event::WindowEvent::Focused(false) = event {
                    on_ui_thread(|ctrl| {
                        let has_focus = ctrl
                            .flyout_window
                            .window()
                            .with_winit_window(|window| window.has_focus())
                            .unwrap_or(false);
                        if !has_focus {
                            if let Some((kind, _)) = ctrl.flyouts.open.get() {
                                ctrl.flyouts.lost_focus.set(Some((kind, Instant::now())));
                            }
                            ctrl.close_flyout();
                        }
                    });
                }
                slint::winit_030::EventResult::Propagate
            });
    }

    /// Places the panel below its bar item. Runs again when the content changes its size.
    fn layout_flyout(&self) {
        let Some((_, center)) = self.flyouts.open.get() else {
            return;
        };
        let Some(hwnd) = extract_hwnd(self.flyout_window.window()) else {
            return;
        };
        let metrics = primary_monitor_metrics();
        let screen = metrics.monitor_rect;
        let px = |logical: f64| (logical * metrics.scale_factor).round() as i32;
        let width = px(f64::from(self.flyout_window.get_panel_width()));
        let height = px(f64::from(self.flyout_window.get_panel_height()));
        let margin = px(SCREEN_MARGIN);
        let bar = self.taskbar_bounds.get();
        let left = screen.x + margin;
        let right = (screen.x + screen.width - margin - width).max(left);
        focus_launcher_window(
            hwnd,
            PhysicalRect {
                x: (bar.x + px(f64::from(center)) - width / 2).clamp(left, right),
                y: bar.y + bar.height + margin,
                width,
                height,
            },
        );
    }

    fn is_page_open(&self, page: FlyoutPage) -> bool {
        self.flyouts
            .open
            .get()
            .is_some_and(|(kind, _)| page_of(kind) == page)
    }

    // --- Tray

    pub(super) fn tray_changed(&self) {
        if self.is_page_open(FlyoutPage::Tray) {
            self.show_tray_icons();
            self.layout_flyout();
        }
    }

    fn show_tray_icons(&self) {
        let dark = self.domain.borrow().config.general.theme.is_dark();
        self.flyout_window.set_tray_items(tray_items(
            &tray_host::icons(),
            dark,
            self.scale.get(),
        ));
    }

    // --- Controls

    fn send_quick_request(&self, request: QuickRequest) {
        self.flyouts
            .controls
            .borrow_mut()
            .get_or_insert_with(|| {
                QuickControls::start(|state| {
                    on_ui_thread(|ctrl| {
                        *ctrl.flyouts.quick.borrow_mut() = state;
                        ctrl.show_quick_state();
                        if ctrl.is_page_open(FlyoutPage::Controls) {
                            ctrl.layout_flyout();
                        }
                    });
                })
            })
            .send(request);
    }

    pub(super) fn show_quick_state(&self) {
        let status = self
            .status_monitor
            .borrow_mut()
            .as_mut()
            .map(|monitor| monitor.read());
        self.flyout_window
            .set_quick(quick_data(&self.flyouts.quick.borrow(), status.as_ref()));
    }

    fn run_quick_action(self: &Rc<Self>, action: QuickAction) {
        let quick = self.flyouts.quick.borrow().clone();
        match action {
            QuickAction::Wifi => {
                self.send_quick_request(QuickRequest::Wifi(quick.wifi != Some(true)));
            }
            QuickAction::Bluetooth => {
                self.send_quick_request(QuickRequest::Bluetooth(quick.bluetooth != Some(true)));
            }
            QuickAction::DarkMode => self.handle_launcher_effect(LauncherEffect::ToggleTheme),
            QuickAction::Screenshot => {
                self.close_flyout();
                take_screenshot();
            }
            QuickAction::Mute => {
                if let Some(monitor) = self.status_monitor.borrow().as_ref() {
                    monitor.toggle_mute();
                }
            }
            QuickAction::Previous => self.send_quick_request(QuickRequest::Previous),
            QuickAction::PlayPause => self.send_quick_request(QuickRequest::PlayPause),
            QuickAction::Next => self.send_quick_request(QuickRequest::Next),
            QuickAction::Settings => self.open_from_flyout("ms-settings:", ""),
            QuickAction::Power => {
                let center = self.flyouts.open.get().map_or(0.0, |(_, center)| center);
                self.open_flyout(TaskbarItemKind::System, center);
            }
        }
    }

    // --- System menu

    fn run_system_action(self: &Rc<Self>, action: SystemAction) {
        let power = match action {
            SystemAction::Lock => Some(PowerAction::Lock),
            SystemAction::Sleep => Some(PowerAction::Sleep),
            SystemAction::Restart => Some(PowerAction::Restart),
            SystemAction::ShutDown => Some(PowerAction::ShutDown),
            SystemAction::SignOut => Some(PowerAction::SignOut),
            _ => None,
        };
        if let Some(power) = power {
            // Everything that interrupts work needs a second click.
            if power != PowerAction::Lock && self.flyout_window.get_pending_action() != action {
                self.flyout_window.set_pending_action(action);
                return;
            }
            self.close_flyout();
            let result = self.domain.borrow().platform.execute_power(power);
            self.report_launch(result);
            return;
        }
        match action {
            SystemAction::About => self.open_from_flyout("ms-settings:about", ""),
            SystemAction::WindowsSettings => self.open_from_flyout("ms-settings:", ""),
            SystemAction::TaskManager => self.open_from_flyout("taskmgr.exe", ""),
            SystemAction::QuayraSettings => {
                self.close_flyout();
                self.show_settings();
            }
            SystemAction::ShowTaskbar => {
                self.close_flyout();
                self.toggle_taskbar_peek();
            }
            SystemAction::Quit => {
                let _ = slint::quit_event_loop();
            }
            _ => {}
        }
    }

    fn open_from_flyout(self: &Rc<Self>, target: &str, args: &str) {
        self.close_flyout();
        let result = self
            .domain
            .borrow()
            .platform
            .launch_target(target, args, "");
        self.report_launch(result);
    }

    // --- Calendar and notifications

    fn show_calendar(&self) {
        let today = today();
        let offset = self.flyouts.month_offset.get();
        let (year, month) = shifted_month(today, offset);
        let days: Vec<i32> = month_grid(year, month)
            .into_iter()
            .map(|day| day as i32)
            .collect();
        self.flyout_window.set_today(today.long_label().into());
        self.flyout_window
            .set_month(month_label(year, month).into());
        self.flyout_window.set_days(ModelRc::from(days.as_slice()));
        self.flyout_window
            .set_current_day(if offset == 0 { today.day as i32 } else { 0 });
    }

    fn notifications_changed(&self, list: Option<Vec<AppNotification>>) {
        *self.flyouts.notifications.borrow_mut() = list;
        if self.is_page_open(FlyoutPage::Notifications) {
            self.show_notifications();
            return;
        }
        let newest = self.newest_notification();
        // What was there before Quayra started is not news.
        let seen = self.flyouts.seen_until.get().unwrap_or(newest);
        self.flyouts.seen_until.set(Some(seen));
        self.taskbar_window.set_has_news(newest > seen);
    }

    fn newest_notification(&self) -> i64 {
        let list = self.flyouts.notifications.borrow();
        let newest = list.as_ref().and_then(|list| list.first());
        newest.map_or(0, |notification| notification.time)
    }

    fn show_notifications(&self) {
        let scale = primary_monitor_metrics().scale_factor;
        {
            let list = self.flyouts.notifications.borrow();
            self.flyout_window.set_notifications_readable(list.is_some());
            self.flyout_window.set_notifications(notification_items(
                list.as_deref().unwrap_or_default(),
                unix_now(),
                scale,
            ));
        }
        let newest = self.newest_notification();
        let seen = self.flyouts.seen_until.get().unwrap_or(0);
        self.flyouts.seen_until.set(Some(newest.max(seen)));
        self.taskbar_window.set_has_news(false);
        self.layout_flyout();
    }

    fn take_notification(&self, index: usize) -> Option<AppNotification> {
        let mut list = self.flyouts.notifications.borrow_mut();
        let list = list.as_mut().filter(|list| index < list.len())?;
        let notification = list.remove(index);
        if let Some(center) = self.flyouts.notification_center.borrow().as_ref() {
            center.dismiss(notification.id);
        }
        Some(notification)
    }

    fn dismiss_notification(&self, index: usize) {
        if self.take_notification(index).is_some() {
            self.show_notifications();
        }
    }

    /// Windows only lets the application itself follow a notification, so open the application.
    fn open_notification(self: &Rc<Self>, index: usize) {
        if let Some(notification) = self.take_notification(index) {
            if notification.app_id.is_empty() {
                self.close_flyout();
            } else {
                self.open_from_flyout(&packaged_target(&notification.app_id), "");
            }
        }
    }
}
