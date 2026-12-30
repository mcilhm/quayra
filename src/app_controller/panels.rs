//! Placement and visibility of the Dock, the top bar, and the Windows taskbar behind them.

use std::cell::RefCell;
use std::rc::Rc;
use std::time::Duration;

use slint::winit_030::{winit, EventResult, WinitWindowAccessor};
use slint::{ComponentHandle, Timer, TimerMode};

use crate::features::config::schema::{BarStyle, CornerAction, DockStyle, IconStyle};
use crate::features::dock::DockModel;
use crate::os::traits::{PlatformServices, PowerAction};
use crate::os::windows::backdrop::Backdrop;
use crate::os::windows::hot_corners::{Corner, CornerWatch};
use crate::os::windows::hwnd::extract_hwnd;
use crate::os::windows::monitor::{
    avoid_desktop_panels, compute_dock_bounds, primary_monitor_metrics, PhysicalRect,
};
use crate::os::windows::shell_events::{ShellEvent, ShellEventReceiver};
use crate::os::windows::status::StatusMonitor;
use crate::os::windows::taskbar_host::{self, EdgeReservation, ScreenEdge};
use crate::os::windows::tray_host::TrayHost;
use crate::os::windows::window_ops::{open_task_view, show_desktop, take_screenshot};
use crate::os::windows::window_style::{
    apply_dock_window_style, apply_full_screen_style, apply_panel_window_style,
    attach_brand_window_icon, set_window_hit_region, Material,
};
use crate::os::windows::window_tasks::{clock_until_next_minute, foreground_covers};
use crate::ui_bridge::dock_vm::{
    apply_dock_view_state, dock_full_width, dock_logical_height, dock_rest_width,
    dock_strip_height, sync_dock_extras,
};
use crate::ui_bridge::status_vm::{battery_label, status_icons};

use crate::{BarItemKind, BarShape, ThemeTokens};

use super::{on_ui_thread, position_passive_window, AppController};

/// Long enough for `slide` in `tokens.slint`.
const SLIDE_ANIMATION: Duration = Duration::from_millis(270);
/// How long the Dock and the top bar stay after the pointer has left.
const LEAVE_DELAY: Duration = Duration::from_millis(450);
/// Browser tabs and window buttons are at the top edge too, so passing it is not enough.
const TOP_EDGE_REST: Duration = Duration::from_millis(150);
/// Bars change places with the Windows taskbar while they reserve their screen space, and
/// icons that arrive meanwhile are lost.
const TRAY_REQUEST_DELAY: Duration = Duration::from_millis(1_500);

/// Creates, changes, or removes the blurred plate behind a panel. Returns whether there is one.
fn style_backdrop(
    slot: &RefCell<Option<Backdrop>>,
    dark: bool,
    look: Option<(Material, bool)>,
) -> bool {
    let mut slot = slot.borrow_mut();
    let Some((material, is_rounded)) = look else {
        *slot = None;
        return false;
    };
    if slot.is_none() {
        *slot = Backdrop::new();
    }
    let is_blurred = slot
        .as_ref()
        .is_some_and(|plate| plate.style(dark, material, is_rounded));
    if !is_blurred {
        *slot = None;
    }
    is_blurred
}

impl AppController {
    pub(super) fn realize_and_position_dock(
        self: &Rc<Self>,
    ) -> Result<(), Box<dyn std::error::Error>> {
        self.reposition_dock();
        self.dock_window.show()?;
        let weak = Rc::downgrade(self);
        slint::spawn_local(async move {
            if let Some(ctrl) = weak.upgrade() {
                let window = ctrl.dock_window.window();
                if window.winit_window().await.is_ok() {
                    let is_dark = ctrl.is_dark();
                    attach_brand_window_icon(window, is_dark);
                    if let Some(hwnd) = extract_hwnd(window) {
                        apply_dock_window_style(hwnd);
                    }
                    ctrl.accept_files_on_dock();
                    ctrl.style_panels();
                    // The Dock is on screen, so the taskbar can step aside now.
                    ctrl.sync_windows_taskbar();
                    ctrl.reposition_dock();
                }
            }
        })?;
        Ok(())
    }

    /// Reapplies pins and sizes from the config to the Dock window.
    pub(super) fn rebuild_dock(&self) {
        {
            let mut dom = self.domain.borrow_mut();
            let dom = &mut *dom;
            dom.dock_model = DockModel::from_config(&dom.config.dock.pins, &dom.platform);
            dom.dock_item_count = dom.dock_model.pins().len();
            apply_dock_view_state(
                &self.dock_window,
                &dom.dock_model,
                &dom.config.dock,
                self.scale.get(),
                &mut dom.platform,
            );
        }
        self.dock_task_groups.borrow_mut().clear();
        self.refresh_dock_tasks();
        self.reposition_dock();
        self.show_dock_samples();
    }

    pub(super) fn replaces_taskbar(&self) -> bool {
        self.domain.borrow().config.top_bar.hide_windows_taskbar
    }

    pub(super) fn sync_windows_taskbar(&self) {
        let replace = self.replaces_taskbar();
        self.taskbar_peeking.set(false);
        if let Some(receiver) = self.shell_receiver.borrow_mut().as_mut() {
            receiver.watch_taskbar(replace);
        }
        if !replace {
            *self.tray_host.borrow_mut() = None;
            taskbar_host::restore();
            return;
        }
        if let Err(error) = taskbar_host::hide() {
            self.domain
                .borrow_mut()
                .launcher_state
                .set_banner(Some(error));
        }
        let mut tray_host = self.tray_host.borrow_mut();
        match tray_host.as_ref() {
            Some(host) => host.raise(),
            None => {
                *tray_host = TrayHost::start(self.top_bar_bounds.get());
                Timer::single_shot(TRAY_REQUEST_DELAY, || {
                    on_ui_thread(|ctrl| {
                        if let Some(host) = ctrl.tray_host.borrow().as_ref() {
                            host.request_icons();
                        }
                    });
                });
            }
        }
    }

    /// Blurs and rounds the panels that exist by now. Repeated after a change of theme.
    pub(super) fn style_panels(&self) {
        let dark = self.is_dark();
        if let Some(hwnd) = extract_hwnd(self.top_bar_window.window()) {
            apply_dock_window_style(hwnd);
        }
        let (bar, bar_icons, dock) = {
            let config = &self.domain.borrow().config;
            let bar = &config.top_bar;
            (bar.style, bar.icon_style, config.dock.style)
        };
        let bar_look = match bar {
            BarStyle::Full => Some((Material::Frosted, false)),
            // The light tint keeps 3:1 for the main text color only.
            BarStyle::Glass if bar_icons == IconStyle::Accent => Some((Material::Frosted, false)),
            BarStyle::Glass => Some((Material::Glass, false)),
            BarStyle::Floating => Some((Material::Frosted, true)),
            BarStyle::Solid | BarStyle::Islands => None,
        };
        let is_blurred = style_backdrop(&self.top_bar_backdrop, dark, bar_look);
        self.top_bar_window
            .global::<ThemeTokens>()
            .set_acrylic(is_blurred);
        self.place_top_bar_backdrop();
        self.style_flyout_window();
        self.style_preview_window();
        self.style_launcher_window();
        let dock_look = match dock {
            DockStyle::Floating => Some((Material::Frosted, true)),
            DockStyle::Glass => Some((Material::Glass, true)),
            DockStyle::Panel => Some((Material::Frosted, false)),
            DockStyle::Solid | DockStyle::Capsule | DockStyle::Clear => None,
        };
        let is_blurred = style_backdrop(&self.dock_backdrop, dark, dock_look);
        self.dock_window
            .global::<ThemeTokens>()
            .set_acrylic(is_blurred);
        self.place_dock_backdrop();
    }

    pub(super) fn style_launcher_window(&self) {
        let dark = self.is_dark();
        if let Some(hwnd) = extract_hwnd(self.launcher_window.window()) {
            let is_blurred = if self.launcher_window.get_is_start() {
                apply_full_screen_style(hwnd);
                false
            } else {
                apply_panel_window_style(hwnd, dark, true)
            };
            self.launcher_window
                .global::<ThemeTokens>()
                .set_acrylic(is_blurred);
        }
    }

    pub(super) fn style_flyout_window(&self) {
        let dark = self.is_dark();
        if let Some(hwnd) = extract_hwnd(self.flyout_window.window()) {
            self.flyout_window
                .global::<ThemeTokens>()
                .set_acrylic(apply_panel_window_style(hwnd, dark, true));
        }
    }

    pub(super) fn style_preview_window(&self) {
        let dark = self.is_dark();
        if let Some(hwnd) = extract_hwnd(self.preview_window.window()) {
            self.preview_window
                .global::<ThemeTokens>()
                .set_acrylic(apply_panel_window_style(hwnd, dark, false));
        }
    }

    /// Keeps the blurred plate exactly behind the glass strip.
    pub(super) fn place_dock_backdrop(&self) {
        let backdrop = self.dock_backdrop.borrow();
        let (Some(plate), Some(dock)) =
            (backdrop.as_ref(), extract_hwnd(self.dock_window.window()))
        else {
            return;
        };
        let [x, y, width, height] = self.dock_strip.get();
        let (is_hidden, is_panel) = {
            let dock = &self.domain.borrow().config.dock;
            (
                self.fullscreen_active.get() && dock.hide_on_fullscreen,
                dock.style == DockStyle::Panel,
            )
        };
        if is_hidden || width <= 0.0 {
            plate.hide();
            return;
        }
        let bounds = self.dock_bounds.get();
        let px = |logical: f32| (f64::from(logical) * self.scale.get()).round() as i32;
        let mut area = PhysicalRect {
            x: bounds.x + px(x),
            y: bounds.y + px(y),
            width: px(width),
            height: px(height),
        };
        if is_panel {
            let screen = primary_monitor_metrics().monitor_rect;
            (area.x, area.width) = (screen.x, screen.width);
        }
        plate.place(dock, area);
    }

    /// Shows the hidden taskbar for as long as it is used, e.g. to reach a tray icon.
    pub(super) fn toggle_taskbar_peek(&self) {
        if self.taskbar_peeking.get() {
            self.sync_windows_taskbar();
        } else {
            self.taskbar_peeking.set(true);
            taskbar_host::peek();
        }
    }

    pub(super) fn reposition_dock(&self) {
        let metrics = primary_monitor_metrics();
        let scale = metrics.scale_factor;
        let monitor = metrics.monitor_rect;
        let (area, width, height) = {
            let dom = self.domain.borrow();
            let dock = &dom.config.dock;
            let replace = dom.config.top_bar.hide_windows_taskbar;
            let hwnd = extract_hwnd(self.dock_window.window());
            let mut reservation = self.dock_reservation.borrow_mut();
            let area = match hwnd {
                Some(hwnd) if replace && !dock.auto_hide => {
                    let gap = if dock.style == DockStyle::Panel { 0 } else { 4 };
                    let strip = dock_strip_height(dock) + gap;
                    let granted = reservation
                        .get_or_insert_with(|| EdgeReservation::new(hwnd, ScreenEdge::Bottom))
                        .reserve(monitor, (f64::from(strip) * scale).round() as i32);
                    PhysicalRect {
                        height: granted.y + granted.height - monitor.y,
                        ..monitor
                    }
                }
                _ => {
                    *reservation = None;
                    if replace || !dock.respect_taskbar_work_area {
                        monitor
                    } else {
                        metrics.work_rect
                    }
                }
            };
            let max_width = (f64::from(area.width) / scale).floor() as u32;
            let pin_count = dom.dock_model.pins().len();
            let full_width = dock_full_width(dom.dock_item_count, pin_count, dock);
            let width = full_width.min(max_width.saturating_sub(16));
            self.dock_window
                .set_rest_width(dock_rest_width(dom.dock_item_count, pin_count, dock) as f32);
            self.dock_window.set_content_size(full_width as f32);
            self.dock_window.set_window_width(width as f32);
            self.dock_window.set_bottom_gap(dock.margin_bottom() as f32);
            (area, width, dock_logical_height(dock))
        };
        let mut bounds = compute_dock_bounds(area, scale, width, height);
        if !self.replaces_taskbar() {
            bounds = avoid_desktop_panels(bounds, area, scale);
        }
        self.dock_bounds.set(bounds);
        position_passive_window(self.dock_window.window(), bounds);
        self.update_dock_hit_region();
        self.place_dock_backdrop();
    }

    /// Where the glass strip sits on screen.
    pub(super) fn dock_strip_rect(&self) -> PhysicalRect {
        let bounds = self.dock_bounds.get();
        let strip = dock_strip_height(&self.domain.borrow().config.dock);
        let height = (f64::from(strip) * primary_monitor_metrics().scale_factor).round() as i32;
        PhysicalRect {
            y: bounds.y + bounds.height - height,
            height,
            ..bounds
        }
    }

    /// The headroom above the strip only takes the mouse while the Dock is hovered, and a
    /// hidden Dock only listens on the last pixels of the screen.
    fn update_dock_hit_region(&self) {
        let Some(hwnd) = extract_hwnd(self.dock_window.window()) else {
            return;
        };
        if self.dock_hovered.get() {
            set_window_hit_region(hwnd, None);
            return;
        }
        let bounds = self.dock_bounds.get();
        let scale = primary_monitor_metrics().scale_factor;
        let width = (f64::from(self.dock_window.get_rest_width()) * scale).round() as i32;
        let width = width.min(bounds.width);
        let height = if self.dock_tucked.get() {
            2
        } else {
            self.dock_strip_rect().height
        };
        set_window_hit_region(
            hwnd,
            Some(PhysicalRect {
                x: (bounds.width - width) / 2,
                y: bounds.height - height,
                width,
                height,
            }),
        );
    }

    fn update_dock_hit_region_after_animation(self: &Rc<Self>) {
        let weak = Rc::downgrade(self);
        Timer::single_shot(SLIDE_ANIMATION, move || {
            if let Some(ctrl) = weak.upgrade() {
                ctrl.update_dock_hit_region();
            }
        });
    }

    pub(super) fn dock_hover_changed(self: &Rc<Self>, hovered: bool) {
        self.dock_hovered.set(hovered);
        if hovered {
            self.update_dock_tuck();
            self.update_dock_hit_region();
        } else {
            self.update_dock_hit_region_after_animation();
            let weak = Rc::downgrade(self);
            Timer::single_shot(LEAVE_DELAY, move || {
                if let Some(ctrl) = weak.upgrade() {
                    ctrl.update_dock_tuck();
                }
            });
        }
    }

    /// Slides the Dock away while the active window covers it, if auto-hide is on.
    pub(super) fn update_dock_tuck(self: &Rc<Self>) {
        let auto_hide = self.domain.borrow().config.dock.auto_hide;
        if auto_hide {
            if let Some(covered) = foreground_covers(self.dock_strip_rect()) {
                self.dock_covered.set(covered);
            }
        }
        let tucked = auto_hide
            && self.dock_covered.get()
            && !self.dock_hovered.get()
            && !self.previews.is_open();
        if self.dock_tucked.replace(tucked) != tucked {
            self.dock_window.set_tucked(tucked);
            if tucked {
                self.update_dock_hit_region_after_animation();
            } else {
                self.update_dock_hit_region();
            }
        }
    }

    /// Starts or stops following the active window, after `auto_hide` or the window changed.
    pub(super) fn watch_foreground(self: &Rc<Self>) {
        let auto_hide = {
            let config = &self.domain.borrow().config;
            config.dock.auto_hide || config.top_bar.auto_hide
        };
        if let Some(receiver) = self.shell_receiver.borrow_mut().as_mut() {
            receiver.watch_foreground_moves(auto_hide);
        }
        self.update_dock_tuck();
        self.update_top_bar_tuck();
    }

    pub(super) fn top_bar_hover_changed(self: &Rc<Self>, hovered: bool) {
        self.top_bar_hovered.set(hovered);
        let weak = Rc::downgrade(self);
        let delay = if hovered { TOP_EDGE_REST } else { LEAVE_DELAY };
        Timer::single_shot(delay, move || {
            if let Some(ctrl) = weak.upgrade() {
                ctrl.update_top_bar_tuck();
            }
        });
    }

    /// Slides the top bar out while the active window covers it, if auto-hide is on. An open
    /// panel and a dragged file keep it in place.
    pub(super) fn update_top_bar_tuck(self: &Rc<Self>) {
        let auto_hide = self.domain.borrow().config.top_bar.auto_hide;
        if auto_hide {
            if let Some(covered) = foreground_covers(self.top_bar_bounds.get()) {
                self.top_bar_covered.set(covered);
            }
        }
        let tucked = auto_hide
            && self.top_bar_covered.get()
            && !self.top_bar_hovered.get()
            && !self.is_bar_panel_open()
            && !self.top_bar_window.get_drop_target();
        if self.top_bar_tucked.replace(tucked) == tucked {
            return;
        }
        self.top_bar_window.set_tucked(tucked);
        if tucked {
            let weak = Rc::downgrade(self);
            Timer::single_shot(SLIDE_ANIMATION, move || {
                if let Some(ctrl) = weak.upgrade() {
                    ctrl.update_top_bar_hit_region();
                }
            });
        } else {
            self.update_top_bar_hit_region();
        }
    }

    /// A hidden bar only listens on the first pixels of the screen.
    fn update_top_bar_hit_region(&self) {
        let Some(hwnd) = extract_hwnd(self.top_bar_window.window()) else {
            return;
        };
        let region = self.top_bar_tucked.get().then(|| PhysicalRect {
            x: 0,
            y: 0,
            width: self.top_bar_bounds.get().width,
            height: 2,
        });
        set_window_hit_region(hwnd, region);
    }

    /// Keeps the blurred plate behind the part of the bar that is on screen.
    pub(super) fn place_top_bar_backdrop(&self) {
        let backdrop = self.top_bar_backdrop.borrow();
        let (Some(plate), Some(bar)) = (
            backdrop.as_ref(),
            extract_hwnd(self.top_bar_window.window()),
        ) else {
            return;
        };
        let bounds = self.top_bar_bounds.get();
        let gap = self.domain.borrow().config.top_bar.style.gap();
        let gap = (f64::from(gap) * self.scale.get()).round() as i32;
        let slide = (f64::from(self.top_bar_slide.get()) * self.scale.get()).round() as i32;
        // It leaves through the edge of the screen, not onto a monitor above.
        let y = (bounds.y + gap - slide).max(bounds.y);
        let height = bounds.y + bounds.height - slide - y;
        if height > 0 && self.top_bar_visible.get() {
            let area = PhysicalRect {
                x: bounds.x + gap,
                y,
                width: bounds.width - 2 * gap,
                height,
            };
            plate.place(bar, area);
        } else {
            plate.hide();
        }
    }

    fn reposition_top_bar(&self) {
        let (auto_hide, margin, height, style) = {
            let bar = &self.domain.borrow().config.top_bar;
            (bar.auto_hide, bar.margin_top_px, bar.height(), bar.style)
        };
        let margin = if auto_hide { 0 } else { margin };
        let gap = style.gap();
        self.top_bar_window.set_bar_height(height as f32);
        self.top_bar_window.set_gap(gap as f32);
        self.top_bar_window
            .set_icon_style(self.domain.borrow().config.top_bar.icon_style as i32);
        self.top_bar_window.set_shape(match style {
            BarStyle::Full | BarStyle::Glass | BarStyle::Solid => BarShape::Band,
            BarStyle::Floating => BarShape::Floating,
            BarStyle::Islands => BarShape::Islands,
        });
        let metrics = primary_monitor_metrics();
        let scale = metrics.scale_factor;
        let px = |logical: u32| (f64::from(logical) * scale).round() as i32;
        // Windows below a floating bar keep a little distance too.
        let thickness = px(margin + gap + height + gap / 2);
        let strip = match extract_hwnd(self.top_bar_window.window()) {
            Some(hwnd) if !auto_hide => self
                .top_bar_reservation
                .borrow_mut()
                .get_or_insert_with(|| EdgeReservation::new(hwnd, ScreenEdge::Top))
                .reserve(metrics.monitor_rect, thickness),
            _ => {
                *self.top_bar_reservation.borrow_mut() = None;
                PhysicalRect {
                    height: thickness,
                    ..metrics.monitor_rect
                }
            }
        };
        self.top_bar_window
            .set_panel_width((f64::from(strip.width) / scale) as f32);
        let bounds = PhysicalRect {
            y: strip.y + px(margin),
            height: px(gap + height),
            ..strip
        };
        self.top_bar_bounds.set(bounds);
        position_passive_window(self.top_bar_window.window(), bounds);
        self.update_top_bar_hit_region();
        self.place_top_bar_backdrop();
        if let Some(host) = self.tray_host.borrow().as_ref() {
            host.place(bounds);
        }
    }

    pub(super) fn update_top_bar_visibility(self: &Rc<Self>) {
        let (enabled, hide_on_fullscreen) = {
            let domain = self.domain.borrow();
            (
                domain.config.top_bar.enabled,
                domain.config.dock.hide_on_fullscreen,
            )
        };
        if !enabled {
            *self.top_bar_reservation.borrow_mut() = None;
        }
        if !enabled || (hide_on_fullscreen && self.fullscreen_active.get()) {
            if self.top_bar_visible.replace(false) {
                self.top_bar_clock.stop();
                *self.status_monitor.borrow_mut() = None;
                let _ = self.top_bar_window.hide();
                self.place_top_bar_backdrop();
            }
            return;
        }

        self.reposition_top_bar();
        if !self.top_bar_visible.get() && self.top_bar_window.show().is_ok() {
            self.top_bar_visible.set(true);
            *self.status_monitor.borrow_mut() = Some(StatusMonitor::start(|| {
                on_ui_thread(|ctrl| ctrl.refresh_status());
            }));
            let weak = Rc::downgrade(self);
            let _ = slint::spawn_local(async move {
                if let Some(ctrl) = weak.upgrade() {
                    let window = ctrl.top_bar_window.window();
                    if window.winit_window().await.is_ok() && ctrl.top_bar_visible.get() {
                        ctrl.style_panels();
                        ctrl.reposition_top_bar();
                        ctrl.accept_files_on_bar();
                    }
                }
            });
            self.refresh_top_bar_clock();
        }
    }

    pub(super) fn refresh_top_bar_clock(self: &Rc<Self>) {
        let (is_24h, with_date) = {
            let bar = &self.domain.borrow().config.top_bar;
            (bar.clock_24h, bar.clock_date)
        };
        let (time, until_next_minute) = clock_until_next_minute(is_24h, with_date);
        self.top_bar_window.set_clock(time.into());
        if self.start_is_open() {
            self.show_start_day();
        }
        if let Some(monitor) = self.status_monitor.borrow_mut().as_mut() {
            monitor.refresh_audio_device();
        }
        self.refresh_status();
        self.refresh_day_info();
        // Events that ended leave the open calendar panel.
        self.layout_flyout();
        let weak = Rc::downgrade(self);
        self.top_bar_clock
            .start(TimerMode::SingleShot, until_next_minute, move || {
                if let Some(ctrl) = weak.upgrade().filter(|ctrl| ctrl.top_bar_visible.get()) {
                    ctrl.refresh_top_bar_clock();
                }
            });
    }

    fn refresh_status(&self) {
        if let Some(monitor) = self.status_monitor.borrow_mut().as_mut() {
            let status = monitor.read();
            self.top_bar_window
                .set_status_icons(status_icons(&status).into());
            self.top_bar_window
                .set_battery(battery_label(&status).into());
        }
        self.show_quick_state();
    }

    /// Files dropped anywhere on the bar go to the shelf.
    fn accept_files_on_bar(&self) {
        if self.bar_accepts_files.replace(true) {
            return;
        }
        self.top_bar_window
            .window()
            .on_winit_window_event(|_, event| {
                use winit::event::WindowEvent::{DroppedFile, HoveredFile, HoveredFileCancelled};
                let dropped = match event {
                    HoveredFile(_) => None,
                    HoveredFileCancelled => Some(None),
                    DroppedFile(path) => Some(Some(path.to_string_lossy().into_owned())),
                    _ => return EventResult::Propagate,
                };
                on_ui_thread(move |ctrl| {
                    ctrl.top_bar_window.set_drop_target(dropped.is_none());
                    if let Some(path) = dropped.flatten() {
                        ctrl.put_on_shelf(path);
                    }
                    ctrl.update_top_bar_tuck();
                });
                EventResult::Propagate
            });
    }

    /// Watches the corners that have an action. They rest while an application fills the
    /// screen, so games and films are not interrupted.
    pub(super) fn sync_corners(&self) {
        let screen = primary_monitor_metrics().monitor_rect;
        let mut watches = self.corner_watches.borrow_mut();
        watches.clear();
        if self.fullscreen_active.get() {
            return;
        }
        let wanted = Corner::ALL
            .into_iter()
            .filter(|corner| self.corner_action(*corner) != CornerAction::None);
        watches.extend(wanted.filter_map(|corner| CornerWatch::start(corner, screen)));
    }

    fn corner_action(&self, corner: Corner) -> CornerAction {
        let corners = &self.domain.borrow().config.hot_corners;
        match corner {
            Corner::TopLeft => corners.top_left,
            Corner::TopRight => corners.top_right,
            Corner::BottomLeft => corners.bottom_left,
            Corner::BottomRight => corners.bottom_right,
        }
    }

    fn corner_reached(self: &Rc<Self>, corner: Corner) {
        match self.corner_action(corner) {
            CornerAction::None => {}
            CornerAction::Launcher => self.toggle_start(),
            CornerAction::TaskView => open_task_view(),
            CornerAction::ShowDesktop => show_desktop(),
            CornerAction::Notifications => self.open_page_of(BarItemKind::Notifications),
            CornerAction::Controls => self.open_page_of(BarItemKind::Status),
            CornerAction::Lock => {
                let result = self
                    .domain
                    .borrow()
                    .platform
                    .execute_power(PowerAction::Lock);
                self.report_launch(result);
            }
            CornerAction::Screenshot => take_screenshot(),
        }
    }

    pub(super) fn setup_shell_events(&self) {
        // Windows can deliver these in the middle of another call, so handle them afterwards.
        if let Ok(receiver) = ShellEventReceiver::start(|event| {
            on_ui_thread(move |ctrl| ctrl.handle_shell_event(event));
        }) {
            *self.shell_receiver.borrow_mut() = Some(receiver);
        }
    }

    fn handle_shell_event(self: &Rc<Self>, event: ShellEvent) {
        match event {
            ShellEvent::FullscreenChanged(is_full) => {
                // Start fills the screen as well, but nothing has to step aside for it.
                let is_full = is_full && !self.start_is_open();
                if self.fullscreen_active.replace(is_full) == is_full {
                    return;
                }
                self.sync_corners();
                self.update_dock_visibility();
                self.update_top_bar_visibility();
            }
            ShellEvent::ActivateLauncherIpc => self.show_launcher(),
            ShellEvent::WorkAreaChanged => {
                // Without auto-hide, the hidden taskbar takes its space back. Windows reports that
                // only as a change of the work area.
                if self.replaces_taskbar() && !self.taskbar_peeking.get() {
                    let _ = taskbar_host::hide();
                }
                for reservation in [&self.dock_reservation, &self.top_bar_reservation] {
                    if let Some(reservation) = reservation.borrow().as_ref() {
                        reservation.refresh();
                    }
                }
                let scale = primary_monitor_metrics().scale_factor;
                if self.scale.replace(scale) != scale {
                    self.drawn_revision.set(None);
                    self.show_brand_images();
                    self.rebuild_dock();
                    self.forget_start_icons();
                    self.load_start_icons();
                }
                self.reposition_dock();
                if self.top_bar_visible.get() {
                    self.reposition_top_bar();
                }
                self.sync_corners();
            }
            ShellEvent::WindowTasksChanged => self.queue_window_tasks_refresh(),
            ShellEvent::AttentionWanted(window) => self.mark_attention(window),
            ShellEvent::ForegroundChanged => {
                if self.taskbar_peeking.get() && !taskbar_host::is_in_use() {
                    self.sync_windows_taskbar();
                }
                self.refresh_language();
                self.watch_foreground();
            }
            ShellEvent::ForegroundMoved => {
                self.update_dock_tuck();
                self.update_top_bar_tuck();
            }
            ShellEvent::TaskbarShown => {
                if self.replaces_taskbar() && !self.taskbar_peeking.get() {
                    self.sync_windows_taskbar();
                }
            }
            ShellEvent::TaskbarCreated => {
                // `TrayHost` sends the same message to collect icons.
                let taskbar = taskbar_host::main_taskbar();
                if self.explorer_taskbar.replace(taskbar) == taskbar {
                    return;
                }
                *self.dock_reservation.borrow_mut() = None;
                *self.top_bar_reservation.borrow_mut() = None;
                if let Some(receiver) = self.shell_receiver.borrow().as_ref() {
                    receiver.register_appbar();
                }
                self.sync_windows_taskbar();
                self.reposition_dock();
                self.update_top_bar_visibility();
                if let Some(host) = self.tray_host.borrow().as_ref() {
                    host.request_icons();
                }
            }
            ShellEvent::PowerChanged => self.refresh_status(),
            ShellEvent::RecycleBinChanged => self.queue_recycle_bin_refresh(),
            ShellEvent::ClipboardChanged => self.clipboard_changed(),
            ShellEvent::TrayChanged => self.tray_changed(),
            ShellEvent::SessionActive(false) => self.pause_screen_time(),
            // Another program can still cancel the shutdown, so counting goes on.
            ShellEvent::SessionEnding => {
                self.flush_launcher_data();
                self.sync_screen_time();
                self.refresh_dock_tasks();
            }
            ShellEvent::SessionActive(true) => {
                self.sync_screen_time();
                self.queue_window_tasks_refresh();
                self.refresh_dock_tasks();
            }
            ShellEvent::CornerReached(corner) => self.corner_reached(corner),
            ShellEvent::LanguageChanged => self.refresh_language(),
            ShellEvent::AppearanceChanged => {
                self.refresh_appearance();
                self.sync_settings_view();
            }
            ShellEvent::WallpaperChanged => self.read_wallpaper(),
        }
    }

    pub(super) fn update_dock_visibility(&self) {
        let hide_on_fullscreen = self.domain.borrow().config.dock.hide_on_fullscreen;
        if hide_on_fullscreen && self.fullscreen_active.get() {
            self.close_previews();
            let _ = self.dock_window.hide();
            self.place_dock_backdrop();
        } else {
            let _ = self.dock_window.show();
            self.reposition_dock();
        }
    }

    fn queue_window_tasks_refresh(self: &Rc<Self>) {
        if self.window_tasks_refresh_pending.replace(true) {
            return;
        }
        let weak = Rc::downgrade(self);
        Timer::single_shot(Duration::ZERO, move || {
            if let Some(ctrl) = weak.upgrade() {
                ctrl.window_tasks_refresh_pending.set(false);
                ctrl.refresh_window_tasks();
            }
        });
    }

    /// Deleting a folder sends many notifications; one icon update covers them all.
    fn queue_recycle_bin_refresh(self: &Rc<Self>) {
        let weak = Rc::downgrade(self);
        self.recycle_bin_timer.start(
            TimerMode::SingleShot,
            Duration::from_millis(400),
            move || {
                if let Some(ctrl) = weak.upgrade() {
                    let mut dom = ctrl.domain.borrow_mut();
                    let dom = &mut *dom;
                    sync_dock_extras(
                        &ctrl.dock_window,
                        &dom.config.dock,
                        ctrl.scale.get(),
                        &mut dom.platform,
                    );
                }
            },
        );
    }
}
