//! The panels that drop down from the top bar: system menu, tray, controls, notifications,
//! calendar.

use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::ffi::OsStr;
use std::path::Path;
use std::rc::Rc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use slint::winit_030::{winit, WinitWindowAccessor};
use slint::{ComponentHandle, Model, ModelRc, SharedString, Timer, TimerMode};
use windows::Win32::Foundation::E_ACCESSDENIED;

use crate::features::calendar::{month_grid, month_label, shifted_month, WEEKDAYS};
use crate::features::config::schema::BarItem;
use crate::features::dock::take_from_folder;
use crate::features::holidays::{self, Holiday};
use crate::features::launcher::LauncherEffect;
use crate::os::traits::{PlatformServices, PowerAction, Volume};
use crate::os::windows::app_volume::{self, AppVolume};
use crate::os::windows::appearance::set_opacity;
use crate::os::windows::bluetooth;
use crate::os::windows::device_lists::{self, ListKind, ListedDevice, Target};
use crate::os::windows::drag_drop::drag_file;
use crate::os::windows::hwnd::extract_hwnd;
use crate::os::windows::keyboard::active_language;
use crate::os::windows::monitor::{primary_monitor_metrics, PhysicalRect};
use crate::os::windows::notifications::{AppNotification, NotificationCenter};
use crate::os::windows::privacy;
use crate::os::windows::process::packaged_target;
use crate::os::windows::quick_controls::{NowPlaying, QuickControls, QuickRequest, QuickState};
use crate::os::windows::system_load::LoadMeter;
use crate::os::windows::toast;
use crate::os::windows::tray_host::{self, TrayClick};
use crate::os::windows::window_ops::take_screenshot;
use crate::os::windows::window_style::{
    focus_launcher_window, move_window, set_window_bounds_topmost,
};
use crate::os::windows::window_tasks::today;
use crate::ui_bridge::flyout_vm::{
    app_volume_rows, empty_list_note, list_settings, listed_items, notification_items, quick_data,
    sensor_icons, speed_label, tray_items,
};
use crate::ui_bridge::{physical_size, rgba_icon_to_slint_image, update_rows};
use crate::{
    BarItemKind, DayData, DeviceData, FlyoutPage, HolidayData, LoadData, QuickAction, ShortcutData,
    SystemAction,
};

use super::updates::is_announcement;
use super::{on_ui_thread, AppController};

const SCREEN_MARGIN: f64 = 8.0;
/// How far a panel moves while it fades in, in logical pixels.
const REVEAL_DISTANCE: f64 = 10.0;
const CLICK_TIME: Duration = Duration::from_millis(500);
const LOAD_INTERVAL: Duration = Duration::from_millis(1_500);
const LIST_INTERVAL: Duration = Duration::from_secs(2);

#[derive(Default)]
pub(super) struct FlyoutState {
    open: Cell<Option<Open>>,
    /// Pressing the bar takes the focus from an open panel, which closes it before the click
    /// arrives. That click must not open it again.
    lost_focus: Cell<Option<(Source, Instant)>>,
    listening: Cell<bool>,
    /// The window is there, perhaps still fading in or out.
    on_screen: Cell<bool>,
    /// From 0, invisible, to 1.
    reveal: Cell<f32>,
    /// Where the window belongs once it is completely visible.
    place: Cell<PhysicalRect>,
    month_offset: Cell<i32>,
    notification_center: RefCell<Option<NotificationCenter>>,
    /// `None` when Windows does not allow reading them.
    notifications: RefCell<Option<Vec<AppNotification>>>,
    /// Apps whose older notifications are shown too.
    expanded_apps: RefCell<HashSet<String>>,
    /// Time of the newest notification the user has had a chance to see.
    seen_until: Cell<Option<i64>>,
    /// The same for each app in the Dock, by app id. `None` until the first list arrives.
    seen_by_app: RefCell<Option<HashMap<String, i64>>>,
    controls: RefCell<Option<QuickControls>>,
    quick: RefCell<QuickState>,
    load_meter: RefCell<LoadMeter>,
    /// Reads again what the open page shows: the load, or a list of devices.
    load_timer: Timer,
    listed: RefCell<Vec<ListedDevice>>,
    app_volumes: RefCell<Vec<AppVolume>>,
    /// Windows only shows networks to apps that may know the location.
    may_list: Cell<bool>,
    /// Paths of the files on the shelf.
    shelf: RefCell<Vec<String>>,
    dragging: Cell<bool>,
}

/// What a panel was opened from.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Source {
    Bar(BarItemKind),
    /// Index of the pin.
    DockFolder(usize),
}

#[derive(Clone, Copy)]
struct Open {
    source: Source,
    page: FlyoutPage,
    /// Center of the source in logical pixels of its window.
    center: f32,
}

fn page_of(kind: BarItemKind) -> FlyoutPage {
    match kind {
        BarItemKind::System => FlyoutPage::System,
        BarItemKind::Tray => FlyoutPage::Tray,
        BarItemKind::Status => FlyoutPage::Controls,
        BarItemKind::Notifications => FlyoutPage::Notifications,
        BarItemKind::Clock | BarItemKind::Weather => FlyoutPage::Calendar,
        BarItemKind::Shelf => FlyoutPage::Shelf,
        _ => FlyoutPage::None,
    }
}

fn list_of(page: FlyoutPage) -> Option<ListKind> {
    match page {
        FlyoutPage::Wifi => Some(ListKind::Wifi),
        FlyoutPage::Bluetooth => Some(ListKind::Bluetooth),
        FlyoutPage::Sound => Some(ListKind::Sound),
        _ => None,
    }
}

fn unix_now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_secs() as i64)
}

/// Whether the icon in the Dock with these keys and this name stands for the app behind a
/// notification. Some apps start through an updater, so only their name leads back to them.
fn is_from(notification: &AppNotification, keys: &[String], name: &str) -> bool {
    let key = notification.app_key.as_ref();
    key.is_some_and(|key| keys.contains(key)) || notification.app_name.eq_ignore_ascii_case(name)
}

/// How many notifications of one icon the user has not seen. Using the app counts as seeing them.
fn count_unseen(
    list: &[AppNotification],
    seen: &mut HashMap<String, i64>,
    keys: &[String],
    name: &str,
    is_active: bool,
) -> usize {
    let own = list.iter().filter(|item| is_from(item, keys, name));
    if is_active {
        for notification in own {
            let seen = seen.entry(notification.app_id.clone()).or_default();
            *seen = notification.time.max(*seen);
        }
        return 0;
    }
    own.filter(|item| item.time > seen.get(&item.app_id).copied().unwrap_or(0))
        .count()
}

/// What the PC does, or `None` for an entry that opens something.
pub(super) fn power_of(action: SystemAction) -> Option<PowerAction> {
    match action {
        SystemAction::Lock => Some(PowerAction::Lock),
        SystemAction::Sleep => Some(PowerAction::Sleep),
        SystemAction::Restart => Some(PowerAction::Restart),
        SystemAction::ShutDown => Some(PowerAction::ShutDown),
        SystemAction::SignOut => Some(PowerAction::SignOut),
        _ => None,
    }
}

impl AppController {
    pub(super) fn wire_flyout_callbacks(self: &Rc<Self>) {
        self.wire_shortcuts();
        self.wire_lists();
        let window = &self.flyout_window;
        let weekdays: Vec<SharedString> = WEEKDAYS.iter().map(|name| (*name).into()).collect();
        window.set_weekdays(ModelRc::from(weekdays.as_slice()));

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
        window.on_notification_opened(move |id| {
            if let Some(ctrl) = weak.upgrade() {
                ctrl.open_notification(id as u32);
            }
        });
        let weak = Rc::downgrade(self);
        window.on_notification_dismissed(move |id| {
            if let Some(ctrl) = weak.upgrade() {
                ctrl.dismiss_notifications(|notification| notification.id == id as u32);
            }
        });
        let weak = Rc::downgrade(self);
        window.on_notification_group_dismissed(move |app| {
            if let Some(ctrl) = weak.upgrade() {
                ctrl.dismiss_notifications(|notification| notification.app_name == app.as_str());
            }
        });
        let weak = Rc::downgrade(self);
        window.on_notification_group_toggled(move |app| {
            if let Some(ctrl) = weak.upgrade() {
                {
                    let mut expanded = ctrl.flyouts.expanded_apps.borrow_mut();
                    if !expanded.remove(app.as_str()) {
                        expanded.insert(app.to_string());
                    }
                }
                ctrl.show_notifications();
            }
        });
        let weak = Rc::downgrade(self);
        window.on_panel_resized(move || {
            if let Some(ctrl) = weak.upgrade() {
                ctrl.layout_flyout();
            }
        });
        let weak = Rc::downgrade(self);
        window.on_reveal_changed(move |progress| {
            if let Some(ctrl) = weak.upgrade() {
                ctrl.reveal_flyout(progress);
            }
        });
        let weak = Rc::downgrade(self);
        window.on_notifications_cleared(move || {
            if let Some(ctrl) = weak.upgrade() {
                let shown = match ctrl.flyouts.notifications.borrow_mut().as_mut() {
                    Some(list) => std::mem::take(list),
                    None => return,
                };
                if let Some(center) = ctrl.flyouts.notification_center.borrow().as_ref() {
                    center.dismiss_all(&shown);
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
        // Players report their songs from now on.
        if self.bar_has(BarItem::Activity) {
            self.send_quick_request(QuickRequest::Refresh);
        }
    }

    fn refresh_sensors(&self) {
        self.top_bar_window
            .set_sensors(sensor_icons(privacy::read()).into());
    }

    pub(super) fn refresh_language(&self) {
        self.top_bar_window
            .set_language(active_language().unwrap_or_default().into());
    }

    pub(super) fn toggle_flyout(self: &Rc<Self>, kind: BarItemKind, center: f32) {
        let page = match kind {
            BarItemKind::Activity if self.activity_is_media.get() => FlyoutPage::Controls,
            BarItemKind::Activity => FlyoutPage::Calendar,
            _ => page_of(kind),
        };
        self.toggle_source(Open {
            source: Source::Bar(kind),
            page,
            center,
        });
    }

    pub(super) fn toggle_dock_folder(self: &Rc<Self>, index: usize, center: f32) {
        self.close_previews();
        self.toggle_source(Open {
            source: Source::DockFolder(index),
            page: FlyoutPage::Folder,
            center,
        });
    }

    fn toggle_source(self: &Rc<Self>, open: Open) {
        let current = self.flyouts.open.get().map(|open| open.source);
        let just_closed = self
            .flyouts
            .lost_focus
            .take()
            .is_some_and(|(closed, at)| closed == open.source && at.elapsed() < CLICK_TIME);
        if current == Some(open.source) || just_closed {
            self.close_flyout();
        } else {
            self.open_flyout(open);
        }
    }

    /// Opens a panel without a click, from the corner of the screen it belongs to.
    pub(super) fn open_page_of(self: &Rc<Self>, kind: BarItemKind) {
        let bar = self.top_bar_bounds.get();
        self.open_flyout(Open {
            source: Source::Bar(kind),
            page: page_of(kind),
            center: match kind {
                BarItemKind::System => 0.0,
                _ => (f64::from(bar.width) / self.scale.get()) as f32,
            },
        });
    }

    pub(super) fn is_bar_panel_open(&self) -> bool {
        let open = self.flyouts.open.get();
        open.is_some_and(|open| matches!(open.source, Source::Bar(_)))
    }

    pub(super) fn close_flyout(&self) {
        // Closing the window in the middle of a drag would end the drag.
        if self.flyouts.dragging.get() {
            return;
        }
        if self.flyouts.open.take().is_some() {
            self.flyouts.load_timer.stop();
            self.top_bar_window.set_has_open_item(false);
            // It goes away once it has faded out.
            self.flyout_window.set_shown(false);
            if self.flyout_window.get_reveal() <= 0.0 {
                self.finish_closing_flyout();
            }
        }
    }

    fn reveal_flyout(&self, progress: f32) {
        self.flyouts.reveal.set(progress);
        if progress <= 0.0 && self.flyouts.open.get().is_none() {
            self.finish_closing_flyout();
        } else {
            self.place_flyout();
        }
    }

    /// Fades and shifts the panel to where `reveal` says.
    fn place_flyout(&self) {
        let Some(hwnd) = extract_hwnd(self.flyout_window.window()) else {
            return;
        };
        let place = self.flyouts.place.get();
        let left = 1.0 - f64::from(self.flyouts.reveal.get());
        let distance = (REVEAL_DISTANCE * self.scale.get() * left).round() as i32;
        // Away from the edge it belongs to: down from the bar, up from the Dock.
        let is_below_bar = place.y < primary_monitor_metrics().monitor_rect.height / 2;
        let y = if is_below_bar {
            place.y - distance
        } else {
            place.y + distance
        };
        move_window(hwnd, place.x, y);
        set_opacity(hwnd, self.flyouts.reveal.get());
    }

    fn finish_closing_flyout(&self) {
        if self.flyouts.on_screen.take() {
            let _ = self.flyout_window.hide();
            self.flyout_window.set_page(FlyoutPage::None);
            self.flyouts.expanded_apps.borrow_mut().clear();
            // Images are only needed while they are on screen.
            self.flyout_window.set_tray_items(ModelRc::default());
            self.flyout_window.set_notifications(ModelRc::default());
            self.flyout_window.set_shelf(ModelRc::default());
            self.flyout_window.set_folder(ModelRc::default());
            self.flyout_window.set_listed(ModelRc::default());
            // Once the window behind the panel is active again.
            on_ui_thread(|ctrl| ctrl.update_top_bar_tuck());
        }
    }

    fn open_flyout(self: &Rc<Self>, open: Open) {
        self.hide_launcher();
        self.flyouts.open.set(Some(open));
        if let Source::Bar(kind) = open.source {
            self.top_bar_window.set_open_item(kind);
        }
        self.top_bar_window
            .set_has_open_item(matches!(open.source, Source::Bar(_)));
        self.flyout_window.set_pending_action(SystemAction::None);
        self.flyouts.load_timer.stop();
        match open.page {
            FlyoutPage::Tray => self.show_tray_icons(),
            FlyoutPage::Shelf => self.show_shelf(),
            FlyoutPage::Folder => self.show_folder(),
            FlyoutPage::Controls => {
                self.send_quick_request(QuickRequest::Refresh);
                self.show_quick_state();
                self.start_load_meter();
                self.read_connections();
            }
            FlyoutPage::Wifi | FlyoutPage::Bluetooth | FlyoutPage::Sound => {
                self.flyout_window.set_listed(ModelRc::default());
                self.flyout_window.set_app_volumes(ModelRc::default());
                if let Some(kind) = list_of(open.page) {
                    // Until the first answer.
                    self.describe_empty_list(kind, true);
                }
                self.read_list(true);
            }
            FlyoutPage::Notifications => self.show_notifications(),
            FlyoutPage::Calendar => {
                self.flyouts.month_offset.set(0);
                self.refresh_day_info();
                self.show_calendar();
            }
            _ => {}
        }
        self.flyout_window.set_page(open.page);
        if self.flyout_window.show().is_err() {
            self.flyouts.open.set(None);
            self.top_bar_window.set_has_open_item(false);
            return;
        }
        if !self.flyouts.on_screen.replace(true) {
            self.flyouts.reveal.set(0.0);
        }
        self.flyouts.place.set(PhysicalRect::default());
        self.style_flyout();
        self.layout_flyout();
        if let Some(hwnd) = extract_hwnd(self.flyout_window.window()) {
            focus_launcher_window(hwnd, self.flyouts.place.get());
        }
        self.flyout_window.set_shown(true);
        // Without animations there is no step to wait for.
        self.reveal_flyout(self.flyout_window.get_reveal());
        self.flyout_window
            .window()
            .with_winit_window(|window| window.focus_window());
        self.flyout_window.invoke_take_focus();
        self.update_top_bar_tuck();
    }

    fn style_flyout(self: &Rc<Self>) {
        self.style_flyout_window();
        if self.flyouts.listening.replace(true) {
            return;
        }
        self.flyout_window
            .window()
            .on_winit_window_event(|_, event| {
                // Here rather than in the panel, where a control that just went away may have had
                // the focus.
                if let winit::event::WindowEvent::KeyboardInput { event, .. } = event {
                    let escape = winit::keyboard::Key::Named(winit::keyboard::NamedKey::Escape);
                    if event.state.is_pressed() && event.logical_key == escape {
                        on_ui_thread(|ctrl| ctrl.close_flyout());
                    }
                }
                if let winit::event::WindowEvent::Focused(false) = event {
                    on_ui_thread(|ctrl| {
                        let has_focus = ctrl
                            .flyout_window
                            .window()
                            .with_winit_window(|window| window.has_focus())
                            .unwrap_or(false);
                        if !has_focus {
                            if let Some(open) = ctrl.flyouts.open.get() {
                                let closed = (open.source, Instant::now());
                                ctrl.flyouts.lost_focus.set(Some(closed));
                            }
                            ctrl.close_flyout();
                        }
                    });
                }
                slint::winit_030::EventResult::Propagate
            });
    }

    /// Places the panel at its bar item or Dock folder. Runs again when the content changes
    /// its size.
    pub(super) fn layout_flyout(&self) {
        let Some(open) = self.flyouts.open.get() else {
            return;
        };
        let Some(hwnd) = extract_hwnd(self.flyout_window.window()) else {
            return;
        };
        let metrics = primary_monitor_metrics();
        let screen = metrics.monitor_rect;
        let px = |logical: f64| (logical * metrics.scale_factor).round() as i32;
        let margin = px(SCREEN_MARGIN);
        let bar = self.top_bar_bounds.get();
        let top = bar.y + bar.height + margin;
        let available = screen.y + screen.height - margin - top;
        self.flyout_window
            .set_available_height((f64::from(available) / metrics.scale_factor) as f32);
        let width = px(f64::from(self.flyout_window.get_panel_width()));
        let height = px(f64::from(self.flyout_window.get_panel_height()));
        let left = screen.x + margin;
        let right = (screen.x + screen.width - margin - width).max(left);
        let (window_left, y) = match open.source {
            Source::Bar(_) => (bar.x, top),
            Source::DockFolder(_) => (
                self.dock_bounds.get().x,
                self.dock_strip_rect().y - margin - height,
            ),
        };
        let place = PhysicalRect {
            x: (window_left + px(f64::from(open.center)) - width / 2).clamp(left, right),
            y,
            width,
            height,
        };
        // Most changes of the content leave the size alone.
        if self.flyouts.place.replace(place) != place {
            set_window_bounds_topmost(hwnd, place, true);
            self.place_flyout();
        }
    }

    fn is_page_open(&self, page: FlyoutPage) -> bool {
        self.flyouts
            .open
            .get()
            .is_some_and(|open| open.page == page)
    }

    // --- Shelf

    pub(super) fn put_on_shelf(&self, path: String) {
        {
            let mut shelf = self.flyouts.shelf.borrow_mut();
            if !shelf.contains(&path) {
                shelf.push(path);
            }
        }
        self.show_shelf();
    }

    fn show_shelf(&self) {
        let shelf = self.flyouts.shelf.borrow();
        self.top_bar_window.set_shelf_count(shelf.len() as i32);
        if !self.is_page_open(FlyoutPage::Shelf) {
            return;
        }
        let rows: Vec<ShortcutData> = shelf
            .iter()
            .map(|path| {
                let name = Path::new(path).file_name().unwrap_or(OsStr::new(path));
                self.shortcut(&name.to_string_lossy(), path, false)
            })
            .collect();
        drop(shelf);
        let window = &self.flyout_window;
        window.set_shelf(update_rows(window.get_shelf(), rows));
        self.layout_flyout();
    }

    fn shortcut(&self, name: &str, target: &str, running: bool) -> ShortcutData {
        let size = [physical_size(24.0, self.scale.get())];
        let icon = self
            .domain
            .borrow_mut()
            .platform
            .load_icon(target, &size)
            .pop();
        ShortcutData {
            name: name.into(),
            has_icon: icon.is_some(),
            icon: icon
                .as_ref()
                .map(rgba_icon_to_slint_image)
                .unwrap_or_default(),
            running,
        }
    }

    fn drag_from_shelf(self: &Rc<Self>, index: usize) {
        let path = self.flyouts.shelf.borrow().get(index).cloned();
        let window = self.flyout_window.window();
        let (Some(path), Some(hwnd)) = (path, extract_hwnd(window)) else {
            return;
        };
        // The drag has its own message loop, in which the pointer keeps moving.
        if self.flyouts.dragging.replace(true) {
            return;
        }
        let was_taken = drag_file(hwnd, &path);
        self.flyouts.dragging.set(false);
        if was_taken && !Path::new(&path).exists() {
            self.flyouts.shelf.borrow_mut().retain(|kept| *kept != path);
            self.show_shelf();
        }
        // Windows kept the release of the button to itself.
        let position = slint::LogicalPosition::new(-1.0, -1.0);
        window.dispatch_event(slint::platform::WindowEvent::PointerReleased {
            position,
            button: slint::platform::PointerEventButton::Left,
        });
        let has_focus = window
            .with_winit_window(|window| window.has_focus())
            .unwrap_or(false);
        if !has_focus {
            self.close_flyout();
        }
    }

    // --- Dock folder

    fn show_folder(&self) {
        let Some(Source::DockFolder(index)) = self.flyouts.open.get().map(|open| open.source)
        else {
            return;
        };
        let folder = self.domain.borrow().dock_model.pins().get(index).cloned();
        let Some(folder) = folder else { return };
        let rows: Vec<ShortcutData> = folder
            .items
            .iter()
            .map(|pin| self.shortcut(&pin.name, &pin.target, self.is_pin_running(pin)))
            .collect();
        self.flyout_window.set_folder_title(folder.name.into());
        self.flyout_window
            .set_folder(ModelRc::from(rows.as_slice()));
    }

    fn wire_shortcuts(self: &Rc<Self>) {
        let window = &self.flyout_window;
        let weak = Rc::downgrade(self);
        window.on_shelf_opened(move |index| {
            if let Some(ctrl) = weak.upgrade() {
                let path = ctrl.flyouts.shelf.borrow().get(index as usize).cloned();
                if let Some(path) = path {
                    ctrl.open_from_flyout(&path, "");
                }
            }
        });
        let weak = Rc::downgrade(self);
        window.on_shelf_removed(move |index| {
            if let Some(ctrl) = weak.upgrade() {
                if (index as usize) < ctrl.flyouts.shelf.borrow().len() {
                    ctrl.flyouts.shelf.borrow_mut().remove(index as usize);
                }
                ctrl.show_shelf();
            }
        });
        let weak = Rc::downgrade(self);
        window.on_shelf_dragged(move |index| {
            // Starting the drag inside the callback would block Slint in the middle of it.
            let weak = weak.clone();
            Timer::single_shot(Duration::ZERO, move || {
                if let Some(ctrl) = weak.upgrade() {
                    ctrl.drag_from_shelf(index as usize);
                }
            });
        });
        let weak = Rc::downgrade(self);
        window.on_shelf_cleared(move || {
            if let Some(ctrl) = weak.upgrade() {
                ctrl.flyouts.shelf.borrow_mut().clear();
                ctrl.show_shelf();
            }
        });
        let weak = Rc::downgrade(self);
        window.on_folder_opened(move |item| {
            if let Some(ctrl) = weak.upgrade() {
                if let Some(folder) = ctrl.open_folder_index() {
                    ctrl.close_flyout();
                    ctrl.activate_folder_item(folder, item as usize);
                }
            }
        });
        let weak = Rc::downgrade(self);
        window.on_folder_removed(move |item| {
            if let Some(ctrl) = weak.upgrade() {
                if let Some(folder) = ctrl.open_folder_index() {
                    ctrl.close_flyout();
                    ctrl.edit_pins(|pins| take_from_folder(pins, folder, item as usize));
                }
            }
        });
    }

    fn open_folder_index(&self) -> Option<usize> {
        match self.flyouts.open.get()?.source {
            Source::DockFolder(index) => Some(index),
            Source::Bar(_) => None,
        }
    }

    // --- Tray

    pub(super) fn tray_changed(&self) {
        if self.is_page_open(FlyoutPage::Tray) {
            self.show_tray_icons();
            self.layout_flyout();
        }
    }

    fn show_tray_icons(&self) {
        let dark = self.is_dark();
        let rows = tray_items(&tray_host::icons(), dark, self.scale.get());
        let window = &self.flyout_window;
        window.set_tray_items(update_rows(window.get_tray_items(), rows));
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
                        ctrl.refresh_activity();
                        if ctrl.is_page_open(FlyoutPage::Controls) {
                            ctrl.layout_flyout();
                        }
                    });
                })
            })
            .send(request);
    }

    pub(super) fn now_playing(&self) -> Option<NowPlaying> {
        let media = self.flyouts.quick.borrow().media.clone();
        media.filter(|media| media.playing)
    }

    /// Reads the load every second and a half for as long as the panel is open.
    fn start_load_meter(self: &Rc<Self>) {
        *self.flyouts.load_meter.borrow_mut() = LoadMeter::default();
        self.show_system_load();
        let weak = Rc::downgrade(self);
        self.flyouts
            .load_timer
            .start(TimerMode::Repeated, LOAD_INTERVAL, move || {
                if let Some(ctrl) = weak.upgrade() {
                    ctrl.show_system_load();
                }
            });
    }

    fn show_system_load(&self) {
        let load = self.flyouts.load_meter.borrow_mut().read();
        self.flyout_window.set_system_load(LoadData {
            cpu: load.cpu as i32,
            memory: load.memory as i32,
            received: speed_label(load.received).into(),
            sent: speed_label(load.sent).into(),
        });
    }

    fn read_connections(&self) {
        std::thread::spawn(|| {
            let network = device_lists::connected_network().unwrap_or_default();
            on_ui_thread(move |ctrl| ctrl.flyout_window.set_network(network.into()));
            let list = bluetooth::batteries();
            on_ui_thread(move |ctrl| {
                let rows: Vec<DeviceData> = list
                    .iter()
                    .map(|device| DeviceData {
                        name: device.name.as_str().into(),
                        battery: format!("{}%", device.percent).into(),
                    })
                    .collect();
                ctrl.flyout_window
                    .set_devices(ModelRc::from(rows.as_slice()));
                ctrl.layout_flyout();
            });
        });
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
                self.flyout_window.set_network(SharedString::default());
                self.send_quick_request(QuickRequest::Wifi(quick.wifi != Some(true)));
            }
            QuickAction::Bluetooth => {
                self.send_quick_request(QuickRequest::Bluetooth(quick.bluetooth != Some(true)));
            }
            QuickAction::WifiList => self.turn_to(FlyoutPage::Wifi),
            QuickAction::BluetoothList => self.turn_to(FlyoutPage::Bluetooth),
            QuickAction::SoundList => self.turn_to(FlyoutPage::Sound),
            QuickAction::DarkMode => self.handle_launcher_effect(LauncherEffect::ToggleTheme),
            QuickAction::Screenshot => {
                self.close_flyout();
                // Windows takes the picture at once, and the panel must not be in it.
                self.finish_closing_flyout();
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
                self.open_flyout(Open {
                    source: Source::Bar(BarItemKind::System),
                    page: FlyoutPage::System,
                    center: self.flyouts.open.get().map_or(0.0, |open| open.center),
                });
            }
        }
    }

    // --- Lists behind the quick controls

    /// Shows another page at the place of the open one.
    fn turn_to(self: &Rc<Self>, page: FlyoutPage) {
        if let Some(open) = self.flyouts.open.get() {
            self.open_flyout(Open { page, ..open });
        }
    }

    fn open_list(&self) -> Option<ListKind> {
        list_of(self.flyouts.open.get()?.page)
    }

    fn read_list(self: &Rc<Self>, search: bool) {
        let Some(kind) = self.open_list() else { return };
        std::thread::spawn(move || {
            let list = device_lists::read(kind, search);
            let apps = match kind {
                ListKind::Sound => app_volume::read().unwrap_or_default(),
                _ => Vec::new(),
            };
            on_ui_thread(move |ctrl| {
                if ctrl.open_list() == Some(kind) {
                    *ctrl.flyouts.app_volumes.borrow_mut() = apps;
                    ctrl.show_app_volumes();
                    ctrl.show_list(kind, list);
                }
            });
        });
    }

    fn describe_empty_list(&self, kind: ListKind, may_read: bool) {
        let window = &self.flyout_window;
        let (title, hint) = empty_list_note(kind, may_read);
        window.set_listed_title(title.into());
        window.set_listed_hint(hint.into());
        window.set_listed_settings(list_settings(kind, may_read).0.into());
        self.flyouts.may_list.set(may_read);
    }

    /// Reads the list again every two seconds for as long as it is open, because networks and
    /// devices come and go.
    fn show_list(self: &Rc<Self>, kind: ListKind, list: windows::core::Result<Vec<ListedDevice>>) {
        let denied = matches!(&list, Err(error) if error.code() == E_ACCESSDENIED);
        self.describe_empty_list(kind, !denied);
        let list = list.unwrap_or_default();
        let window = &self.flyout_window;
        window.set_listed(update_rows(window.get_listed(), listed_items(&list)));
        *self.flyouts.listed.borrow_mut() = list;
        self.layout_flyout();
        self.read_list_later();
    }

    fn read_list_later(self: &Rc<Self>) {
        let weak = Rc::downgrade(self);
        self.flyouts
            .load_timer
            .start(TimerMode::SingleShot, LIST_INTERVAL, move || {
                if let Some(ctrl) = weak.upgrade() {
                    ctrl.read_list(false);
                }
            });
    }

    fn show_app_volumes(&self) {
        let window = &self.flyout_window;
        let rows = app_volume_rows(&self.flyouts.app_volumes.borrow());
        window.set_app_volumes(update_rows(window.get_app_volumes(), rows));
    }

    fn change_app_volume(&self, index: usize, change: impl FnOnce(&mut Volume)) {
        if let Some(app) = self.flyouts.app_volumes.borrow_mut().get_mut(index) {
            change(&mut app.volume);
            // The app may be gone. Then the next list does not have it either.
            let _ = app_volume::write(&app.program, app.volume);
        }
        self.show_app_volumes();
    }

    fn choose_listed(self: &Rc<Self>, index: usize) {
        let device = self.flyouts.listed.borrow().get(index).cloned();
        let Some(device) = device else { return };
        if device.target == Target::NewNetwork {
            // The list of Windows, which asks for the password and keeps it.
            self.open_from_flyout("ms-availablenetworks:", "");
            return;
        }
        if matches!(device.target, Target::SavedNetwork(_)) {
            self.show_progress(index, "Connecting");
        }
        self.change_connection(move || device_lists::choose(&device.target));
    }

    /// Stays until the next list, which knows whether it worked.
    fn show_progress(&self, index: usize, text: &str) {
        let rows = self.flyout_window.get_listed();
        if let Some(mut row) = rows.row_data(index) {
            row.detail = text.into();
            rows.set_row_data(index, row);
        }
    }

    fn change_connection(
        self: &Rc<Self>,
        change: impl FnOnce() -> windows::core::Result<()> + Send + 'static,
    ) {
        self.flyouts.load_timer.stop();
        std::thread::spawn(move || {
            let _ = change();
            on_ui_thread(|ctrl| {
                // The slider belongs to the new speakers from now on.
                if let Some(monitor) = ctrl.status_monitor.borrow_mut().as_mut() {
                    monitor.refresh_audio_device();
                }
                match ctrl.open_list() {
                    // Connecting takes a moment, and until then the list looks as before.
                    Some(ListKind::Wifi) => ctrl.read_list_later(),
                    _ => ctrl.read_list(false),
                }
            });
        });
    }

    fn wire_lists(self: &Rc<Self>) {
        let weak = Rc::downgrade(self);
        self.flyout_window
            .on_app_volume_changed(move |index, percent| {
                if let Some(ctrl) = weak.upgrade() {
                    ctrl.change_app_volume(index as usize, |volume| {
                        *volume = Volume {
                            level: percent as f32 / 100.0,
                            muted: false,
                        };
                    });
                }
            });
        let weak = Rc::downgrade(self);
        self.flyout_window.on_app_muted(move |index| {
            if let Some(ctrl) = weak.upgrade() {
                ctrl.change_app_volume(index as usize, |volume| volume.muted = !volume.muted);
            }
        });
        let window = &self.flyout_window;
        let weak = Rc::downgrade(self);
        window.on_listed_back(move || {
            if let Some(ctrl) = weak.upgrade() {
                ctrl.turn_to(FlyoutPage::Controls);
            }
        });
        let weak = Rc::downgrade(self);
        window.on_listed_chosen(move |index| {
            if let Some(ctrl) = weak.upgrade() {
                ctrl.choose_listed(index as usize);
            }
        });
        let weak = Rc::downgrade(self);
        window.on_listed_left(move || {
            if let Some(ctrl) = weak.upgrade() {
                let place = ctrl.flyouts.listed.borrow().iter().position(|it| it.active);
                if let Some(index) = place {
                    ctrl.show_progress(index, "Disconnecting");
                }
                ctrl.change_connection(device_lists::disconnect_wifi);
            }
        });
        let weak = Rc::downgrade(self);
        window.on_listed_settings_opened(move || {
            if let Some(ctrl) = weak.upgrade() {
                if let Some(kind) = ctrl.open_list() {
                    let (_, target) = list_settings(kind, ctrl.flyouts.may_list.get());
                    ctrl.open_from_flyout(target, "");
                }
            }
        });
    }

    // --- System menu

    fn run_system_action(self: &Rc<Self>, action: SystemAction) {
        if let Some(power) = power_of(action) {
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

    pub(super) fn open_from_flyout(self: &Rc<Self>, target: &str, args: &str) {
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
        let calendar = self.domain.borrow().config.calendar.clone();
        let holidays = holidays::in_month(year, month).filter(|_| calendar.holidays);
        let is_known = holidays.is_some();
        let holidays: Vec<&Holiday> = holidays.into_iter().flatten().collect();
        let is_red = |index: usize, day: u32| {
            let is_sunday = index % 7 == 6;
            let is_holiday = holidays.iter().any(|holiday| holiday.date.day == day);
            calendar.holidays && (is_sunday || is_holiday)
        };
        let days: Vec<DayData> = month_grid(year, month)
            .into_iter()
            .enumerate()
            .map(|(index, day)| DayData {
                day: day as i32,
                red: is_red(index, day),
            })
            .collect();
        let lines: Vec<HolidayData> = holidays::lines(&holidays)
            .into_iter()
            .map(|(days, name)| HolidayData {
                days: days.into(),
                name: name.into(),
            })
            .collect();
        let note = if calendar.holidays && !is_known {
            format!("This version of Quayra does not know the holidays of {year}.")
        } else {
            String::new()
        };
        let hijri = self.hijri(today).filter(|_| calendar.prayer_times);
        let window = &self.flyout_window;
        window.set_today(today.long_label().into());
        window.set_hijri(hijri.map(|date| date.label()).unwrap_or_default().into());
        window.set_month(month_label(year, month).into());
        window.set_days(ModelRc::from(days.as_slice()));
        window.set_current_day(if offset == 0 { today.day as i32 } else { 0 });
        window.set_holidays(ModelRc::from(lines.as_slice()));
        window.set_holiday_note(note.into());
    }

    /// For the badge of an icon in the Dock.
    pub(super) fn count_news(&self, keys: &[String], name: &str, is_active: bool) -> usize {
        let list = self.flyouts.notifications.borrow();
        let mut seen = self.flyouts.seen_by_app.borrow_mut();
        match (list.as_ref(), seen.as_mut()) {
            (Some(list), Some(seen)) => count_unseen(list, seen, keys, name, is_active),
            _ => 0,
        }
    }

    fn notifications_changed(&self, list: Option<Vec<AppNotification>>) {
        // What was there before Quayra started is not news.
        if let (Some(list), seen @ None) = (&list, &mut *self.flyouts.seen_by_app.borrow_mut()) {
            // The newest comes first, and the last one put into a map stays.
            let times = list.iter().rev();
            *seen = Some(times.map(|item| (item.app_id.clone(), item.time)).collect());
        }
        *self.flyouts.notifications.borrow_mut() = list;
        self.refresh_dock_tasks();
        if self.is_page_open(FlyoutPage::Notifications) {
            self.show_notifications();
            return;
        }
        let newest = self.newest_notification();
        // What was there before Quayra started is not news.
        let seen = self.flyouts.seen_until.get().unwrap_or(newest);
        self.flyouts.seen_until.set(Some(seen));
        self.top_bar_window.set_has_news(newest > seen);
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
            self.flyout_window
                .set_notifications_readable(list.is_some());
            let rows = notification_items(
                list.as_deref().unwrap_or_default(),
                &self.flyouts.expanded_apps.borrow(),
                unix_now(),
                scale,
            );
            let window = &self.flyout_window;
            window.set_notifications(update_rows(window.get_notifications(), rows));
        }
        let newest = self.newest_notification();
        let seen = self.flyouts.seen_until.get().unwrap_or(0);
        self.flyouts.seen_until.set(Some(newest.max(seen)));
        self.top_bar_window.set_has_news(false);
        self.layout_flyout();
    }

    fn dismiss_notifications(&self, is_gone: impl Fn(&AppNotification) -> bool) {
        if let Some(list) = self.flyouts.notifications.borrow_mut().as_mut() {
            let center = self.flyouts.notification_center.borrow();
            for notification in list.iter().filter(|notification| is_gone(notification)) {
                if let Some(center) = center.as_ref() {
                    center.dismiss(notification);
                }
            }
            list.retain(|notification| !is_gone(notification));
        }
        self.show_notifications();
    }

    /// Windows only lets the application itself follow a notification, so open the application.
    fn open_notification(self: &Rc<Self>, id: u32) {
        let found = {
            let list = self.flyouts.notifications.borrow();
            let mut list = list.iter().flatten();
            list.find(|notification| notification.id == id).cloned()
        };
        let Some(AppNotification { app_id, title, .. }) = found else {
            return;
        };
        self.dismiss_notifications(|notification| notification.id == id);
        if toast::is_own(&app_id) && is_announcement(&title) {
            self.close_flyout();
            self.show_about();
        } else if toast::is_own(&app_id) {
            // It reminded of a prayer, and the times are in the calendar.
            self.open_page_of(BarItemKind::Clock);
        } else if app_id.is_empty() {
            self.close_flyout();
        } else {
            self.open_from_flyout(&packaged_target(&app_id), "");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn notification(app_id: &str, key: Option<&str>, name: &str, time: i64) -> AppNotification {
        AppNotification {
            id: 0,
            app_id: app_id.into(),
            app_name: name.into(),
            app_key: key.map(str::to_string),
            title: String::new(),
            body: String::new(),
            time,
            icon: None,
        }
    }

    #[test]
    fn badges_count_what_came_since_the_app_was_in_use() {
        let list = [
            notification("Store!App", Some("store!app"), "Mail", 30),
            notification("com.chat", Some("update"), "Chat", 20),
            notification("com.chat", Some("update"), "Chat", 10),
            notification("com.code", Some("code"), "Visual Studio Code", 5),
        ];
        let mut seen = HashMap::from([("com.chat".to_string(), 10)]);
        let mut count = |key: &str, name: &str, is_active| {
            count_unseen(&list, &mut seen, &[key.to_string()], name, is_active)
        };
        assert_eq!(count("store!app", "Mail", false), 1);
        // The user may have named the pin differently.
        assert_eq!(count("code", "Editor", false), 1);
        // Started by an updater, so only the name matches. One was there before.
        assert_eq!(count("chat", "chat", false), 1);
        assert_eq!(count("other", "Other", false), 0);

        assert_eq!(count("chat", "Chat", true), 0);
        assert_eq!(count("chat", "Chat", false), 0);
        assert_eq!(count("store!app", "Mail", false), 1);
    }
}
