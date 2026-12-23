use std::cell::{Cell, RefCell};
use std::path::PathBuf;
use std::rc::Rc;
use std::time::{Duration, Instant};

use slint::winit_030::{winit, WinitWindowAccessor};
use slint::{ComponentHandle, ModelRc, SharedString, Timer, TimerMode, VecModel};

use crate::features::config::schema::AppConfig;
use crate::features::config::{load_or_init_config_at, resolve_config_path, save_config_at};
use crate::features::dock::DockModel;
use crate::features::launcher::{LauncherEffect, LauncherState};
use crate::os::windows::hotkey::{register_global_hotkey, HotkeyGuard};
use crate::os::windows::hwnd::extract_hwnd;
use crate::os::windows::monitor::{
    avoid_desktop_panels, compute_dock_bounds, compute_launcher_bounds, compute_taskbar_bounds,
    primary_monitor_metrics, PhysicalRect,
};
use crate::os::windows::shell_events::{ShellEvent, ShellEventReceiver};
use crate::os::windows::shortcuts::scan_default_start_menus;
use crate::os::windows::window_style::{
    apply_dock_window_style, apply_launcher_window_style, attach_brand_window_icon,
    focus_launcher_window, set_window_bounds_topmost, set_window_hit_region,
};
use crate::os::windows::window_tasks::{clock_until_next_minute, WindowTask, WindowTaskId};
use crate::os::windows::WindowsPlatform;
use crate::ui_bridge::brand_slint_image_for_theme;
use crate::ui_bridge::dock_vm::{
    apply_dock_view_state, dock_full_width, dock_logical_height, dock_rest_width, dock_strip_height,
};
use crate::ui_bridge::launcher_vm::{
    sync_launcher_rows, LAUNCHER_LOGICAL_HEIGHT, LAUNCHER_LOGICAL_WIDTH,
};
use crate::{
    DockWindow, LauncherRowData, LauncherWindow, SettingsWindow, TaskbarWindow, ThemeTokens,
};

mod dock_tasks;
mod settings;

/// Newly installed apps show up the next time the Launcher opens after this long.
const APP_SCAN_MAX_AGE: Duration = Duration::from_secs(300);

struct RuntimeDomain {
    config: AppConfig,
    config_path: PathBuf,
    dock_model: DockModel,
    launcher_state: LauncherState,
    platform: WindowsPlatform,
    brand_icon: slint::Image,
    dock_item_count: usize,
}

pub struct AppController {
    domain: RefCell<RuntimeDomain>,
    dock_window: DockWindow,
    taskbar_window: TaskbarWindow,
    settings_window: SettingsWindow,
    dock_task_groups: RefCell<Vec<Vec<WindowTaskId>>>,
    window_tasks: RefCell<Vec<WindowTask>>,
    window_tasks_refresh_pending: Cell<bool>,
    dock_hovered: Cell<bool>,
    taskbar_visible: Cell<bool>,
    taskbar_clock: Timer,
    launcher_window: LauncherWindow,
    launcher_rows_model: Rc<VecModel<LauncherRowData>>,
    hotkey_guard: RefCell<Option<HotkeyGuard>>,
    _shell_receiver: RefCell<Option<ShellEventReceiver>>,
    last_app_scan: Cell<Instant>,
    launcher_visible: Cell<bool>,
    launcher_styled: Cell<bool>,
    fullscreen_active: Cell<bool>,
}

impl AppController {
    pub fn initialize_and_run() -> Result<(), Box<dyn std::error::Error>> {
        let exe_dir = std::env::current_exe()
            .ok()
            .and_then(|p| p.parent().map(|d| d.to_path_buf()))
            .unwrap_or_else(|| PathBuf::from("."));
        let appdata_dir = std::env::var_os("APPDATA").map(PathBuf::from);
        let config_path = resolve_config_path(&exe_dir, appdata_dir.as_deref());
        let outcome = load_or_init_config_at(&config_path);

        let mut platform = WindowsPlatform::new();
        let dock_model = DockModel::from_config(&outcome.config.dock.pins, &platform);
        let mut launcher_state =
            LauncherState::new(Vec::new(), outcome.config.launcher.max_results);
        if let Some(warn) = &outcome.warning {
            launcher_state.set_banner(Some(warn.clone()));
        }

        let theme = outcome.config.general.theme;
        let brand_icon = brand_slint_image_for_theme(theme);

        let dock_window = DockWindow::new()?;
        let taskbar_window = TaskbarWindow::new()?;
        let settings_window = SettingsWindow::new()?;
        taskbar_window
            .global::<ThemeTokens>()
            .set_dark_mode(theme.is_dark());
        let launcher_window = LauncherWindow::new()?;
        let launcher_rows_model = Rc::new(VecModel::<LauncherRowData>::default());
        launcher_window.set_rows(ModelRc::from(launcher_rows_model.clone()));
        launcher_window.set_brand_icon(brand_icon.clone());

        dock_window
            .global::<ThemeTokens>()
            .set_dark_mode(theme.is_dark());
        launcher_window
            .global::<ThemeTokens>()
            .set_dark_mode(theme.is_dark());

        let dock_item_count = dock_model.pins().len();
        apply_dock_view_state(
            &dock_window,
            &dock_model,
            &outcome.config.dock,
            brand_icon.clone(),
            &mut platform,
        );

        let controller = Rc::new(Self {
            domain: RefCell::new(RuntimeDomain {
                config: outcome.config,
                config_path,
                dock_model,
                launcher_state,
                platform,
                brand_icon,
                dock_item_count,
            }),
            dock_window,
            taskbar_window,
            settings_window,
            dock_task_groups: RefCell::new(Vec::new()),
            window_tasks: RefCell::new(Vec::new()),
            window_tasks_refresh_pending: Cell::new(false),
            dock_hovered: Cell::new(false),
            taskbar_visible: Cell::new(false),
            taskbar_clock: Timer::default(),
            launcher_window,
            launcher_rows_model,
            hotkey_guard: RefCell::new(None),
            _shell_receiver: RefCell::new(None),
            last_app_scan: Cell::new(Instant::now()),
            launcher_visible: Cell::new(false),
            launcher_styled: Cell::new(false),
            fullscreen_active: Cell::new(false),
        });

        UI_THREAD_CONTROLLER.with(|slot| {
            *slot.borrow_mut() = Some(Rc::downgrade(&controller));
        });
        controller.rescan_apps();
        controller.wire_dock_callbacks();
        controller.wire_settings_callbacks();
        controller.sync_settings_view();
        controller.wire_launcher_callbacks();
        controller.refresh_window_tasks();
        controller.realize_and_position_dock()?;
        controller.update_taskbar_visibility();
        controller.setup_shell_events();
        let hotkey_err = controller.rebind_hotkey();

        if let Some(err_msg) = hotkey_err {
            {
                let mut dom = controller.domain.borrow_mut();
                let combined = match dom.launcher_state.banner() {
                    Some(existing) => format!("{existing} | {err_msg}"),
                    None => err_msg,
                };
                dom.launcher_state.set_banner(Some(combined));
            }
            controller.show_launcher();
        } else if outcome.warning.is_some() {
            controller.show_launcher();
        }

        slint::run_event_loop_until_quit()?;
        Ok(())
    }

    fn realize_and_position_dock(self: &Rc<Self>) -> Result<(), Box<dyn std::error::Error>> {
        self.reposition_dock();
        self.dock_window.show()?;
        let weak = Rc::downgrade(self);
        slint::spawn_local(async move {
            if let Some(ctrl) = weak.upgrade() {
                let window = ctrl.dock_window.window();
                if window.winit_window().await.is_ok() {
                    let is_dark = ctrl.domain.borrow().config.general.theme.is_dark();
                    attach_brand_window_icon(window, is_dark);
                    if let Some(hwnd) = extract_hwnd(window) {
                        apply_dock_window_style(hwnd);
                    }
                    ctrl.reposition_dock();
                }
            }
        })?;
        Ok(())
    }

    /// Reapplies pins and sizes from the config to the Dock window.
    fn rebuild_dock(&self) {
        {
            let mut dom = self.domain.borrow_mut();
            let dom = &mut *dom;
            dom.dock_model = DockModel::from_config(&dom.config.dock.pins, &dom.platform);
            dom.dock_item_count = dom.dock_model.pins().len();
            apply_dock_view_state(
                &self.dock_window,
                &dom.dock_model,
                &dom.config.dock,
                dom.brand_icon.clone(),
                &mut dom.platform,
            );
        }
        self.dock_task_groups.borrow_mut().clear();
        self.refresh_dock_tasks();
        self.reposition_dock();
    }

    fn reposition_dock(&self) {
        let dom = self.domain.borrow();
        let dock = &dom.config.dock;
        let metrics = primary_monitor_metrics();
        let available = if dock.respect_taskbar_work_area {
            metrics.work_rect
        } else {
            metrics.monitor_rect
        };
        let max_width = (f64::from(available.width) / metrics.scale_factor).floor() as u32;
        let full_width = dock_full_width(dom.dock_item_count, dock);
        let visible_width = full_width.min(max_width.saturating_sub(16));
        self.dock_window
            .set_rest_width(dock_rest_width(dom.dock_item_count, dock) as f32);
        self.dock_window.set_content_size(full_width as f32);
        self.dock_window.set_window_width(visible_width as f32);
        let bounds = compute_dock_bounds(
            &metrics,
            visible_width,
            dock_logical_height(dock),
            dock.margin_bottom_px,
            dock.respect_taskbar_work_area,
        );
        let bounds = avoid_desktop_panels(bounds, available, metrics.scale_factor, false);
        position_passive_window(self.dock_window.window(), bounds);
        drop(dom);
        self.update_dock_hit_region();
    }

    /// The headroom above the strip only takes the mouse while the Dock is hovered.
    fn update_dock_hit_region(&self) {
        let Some(hwnd) = extract_hwnd(self.dock_window.window()) else {
            return;
        };
        if self.dock_hovered.get() {
            set_window_hit_region(hwnd, None);
            return;
        }
        let dom = self.domain.borrow();
        let scale = primary_monitor_metrics().scale_factor;
        let px = |logical: f32| (f64::from(logical) * scale).round() as i32;
        let window_width = self.dock_window.get_window_width();
        let width = self.dock_window.get_rest_width().min(window_width);
        let height = dock_logical_height(&dom.config.dock) as f32;
        let strip = dock_strip_height(&dom.config.dock) as f32;
        set_window_hit_region(
            hwnd,
            Some(PhysicalRect {
                x: px((window_width - width) / 2.0),
                y: px(height - strip),
                width: px(width),
                height: px(strip),
            }),
        );
    }

    fn reposition_taskbar(&self) {
        let margin_top = self.domain.borrow().config.taskbar.margin_top_px;
        let metrics = primary_monitor_metrics();
        let bounds = compute_taskbar_bounds(&metrics, margin_top);
        let bounds = avoid_desktop_panels(bounds, metrics.work_rect, metrics.scale_factor, true);
        self.taskbar_window
            .set_panel_width((f64::from(bounds.width) / metrics.scale_factor) as f32);
        position_passive_window(self.taskbar_window.window(), bounds);
    }

    fn update_taskbar_visibility(self: &Rc<Self>) {
        let should_show = {
            let domain = self.domain.borrow();
            domain.config.taskbar.enabled
                && !(domain.config.dock.hide_on_fullscreen && self.fullscreen_active.get())
        };

        if !should_show {
            if self.taskbar_visible.replace(false) {
                self.taskbar_clock.stop();
                let _ = self.taskbar_window.hide();
            }
            return;
        }

        self.reposition_taskbar();
        if !self.taskbar_visible.get() && self.taskbar_window.show().is_ok() {
            self.taskbar_visible.set(true);
            let weak = Rc::downgrade(self);
            let _ = slint::spawn_local(async move {
                if let Some(ctrl) = weak.upgrade() {
                    let window = ctrl.taskbar_window.window();
                    if window.winit_window().await.is_ok() && ctrl.taskbar_visible.get() {
                        if let Some(hwnd) = extract_hwnd(window) {
                            apply_dock_window_style(hwnd);
                        }
                        ctrl.reposition_taskbar();
                    }
                }
            });
            self.refresh_taskbar_clock();
        }
    }

    fn refresh_taskbar_clock(self: &Rc<Self>) {
        let (time, until_next_minute) = clock_until_next_minute();
        self.taskbar_window.set_clock(time.into());
        let weak = Rc::downgrade(self);
        self.taskbar_clock
            .start(TimerMode::SingleShot, until_next_minute, move || {
                if let Some(ctrl) = weak.upgrade().filter(|ctrl| ctrl.taskbar_visible.get()) {
                    ctrl.refresh_taskbar_clock();
                }
            });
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

    fn setup_shell_events(self: &Rc<Self>) {
        let weak = Rc::downgrade(self);
        if let Ok(receiver) = ShellEventReceiver::start(move |evt| {
            let Some(ctrl) = weak.upgrade() else {
                return;
            };
            match evt {
                ShellEvent::FullscreenChanged(is_full) => {
                    ctrl.fullscreen_active.set(is_full);
                    let hide_on_fs = ctrl.domain.borrow().config.dock.hide_on_fullscreen;
                    if hide_on_fs {
                        if is_full {
                            let _ = ctrl.dock_window.hide();
                        } else {
                            let _ = ctrl.dock_window.show();
                            ctrl.reposition_dock();
                        }
                    }
                    ctrl.update_taskbar_visibility();
                }
                ShellEvent::ActivateLauncherIpc => {
                    ctrl.show_launcher();
                }
                ShellEvent::WorkAreaChanged => {
                    let weak = Rc::downgrade(&ctrl);
                    Timer::single_shot(Duration::ZERO, move || {
                        if let Some(ctrl) = weak.upgrade() {
                            ctrl.reposition_dock();
                            if ctrl.taskbar_visible.get() {
                                ctrl.reposition_taskbar();
                            }
                        }
                    });
                }
                ShellEvent::WindowTasksChanged => ctrl.queue_window_tasks_refresh(),
            }
        }) {
            *self._shell_receiver.borrow_mut() = Some(receiver);
        }
    }

    fn rebind_hotkey(self: &Rc<Self>) -> Option<String> {
        // Drop previous guard first so Windows releases the old shortcut before re-registering
        *self.hotkey_guard.borrow_mut() = None;

        let hotkey_spec = self.domain.borrow().config.general.hotkey.clone();
        match register_global_hotkey(&hotkey_spec, || {
            on_ui_thread(|ctrl| ctrl.toggle_launcher());
        }) {
            Ok(guard) => {
                *self.hotkey_guard.borrow_mut() = Some(guard);
                None
            }
            Err(err) => Some(err),
        }
    }

    fn wire_dock_callbacks(self: &Rc<Self>) {
        let weak = Rc::downgrade(self);
        self.dock_window.on_pin_activated(move |index| {
            if let Some(ctrl) = weak.upgrade() {
                if !ctrl.activate_running_dock_item(index as usize) {
                    ctrl.launch_dock_item(index as usize);
                }
            }
        });

        let weak = Rc::downgrade(self);
        self.dock_window.on_item_action(move |index, action| {
            if let Some(ctrl) = weak.upgrade() {
                ctrl.run_dock_action(index, action);
            }
        });

        let weak = Rc::downgrade(self);
        self.dock_window.on_pin_moved(move |from, to| {
            // Rebuilding the row that is still handling the drop has to wait for the event to end.
            let weak = weak.clone();
            Timer::single_shot(Duration::ZERO, move || {
                if let Some(ctrl) = weak.upgrade() {
                    ctrl.move_pin(from as usize, to as usize);
                }
            });
        });

        let weak = Rc::downgrade(self);
        self.dock_window.on_hover_changed(move |hovered| {
            if let Some(ctrl) = weak.upgrade() {
                ctrl.dock_hovered.set(hovered);
                if hovered {
                    ctrl.update_dock_hit_region();
                } else {
                    // Let the icons shrink back before the headroom stops being drawn.
                    let weak = weak.clone();
                    Timer::single_shot(Duration::from_millis(160), move || {
                        if let Some(ctrl) = weak.upgrade() {
                            ctrl.update_dock_hit_region();
                        }
                    });
                }
            }
        });

        let weak = Rc::downgrade(self);
        self.dock_window
            .on_window_activated(move |index, window_index| {
                if let Some(ctrl) = weak.upgrade() {
                    let task = ctrl
                        .dock_task_groups
                        .borrow()
                        .get(index as usize)
                        .and_then(|group| group.get(window_index as usize))
                        .copied();
                    if let Some(task) = task {
                        task.activate();
                    }
                }
            });

        let weak_toggle = Rc::downgrade(self);
        self.dock_window.on_toggle_launcher(move || {
            if let Some(ctrl) = weak_toggle.upgrade() {
                ctrl.toggle_launcher();
            }
        });
    }

    fn wire_launcher_callbacks(self: &Rc<Self>) {
        let weak_edit = Rc::downgrade(self);
        self.launcher_window.on_query_edited(move |val| {
            let Some(ctrl) = weak_edit.upgrade() else {
                return;
            };
            ctrl.domain
                .borrow_mut()
                .launcher_state
                .on_query_changed(val.as_str());
            ctrl.refresh_launcher_view();
        });

        let weak_up = Rc::downgrade(self);
        self.launcher_window.on_move_up(move || {
            let Some(ctrl) = weak_up.upgrade() else {
                return;
            };
            ctrl.domain.borrow_mut().launcher_state.move_up();
            ctrl.refresh_launcher_view();
        });

        let weak_down = Rc::downgrade(self);
        self.launcher_window.on_move_down(move || {
            let Some(ctrl) = weak_down.upgrade() else {
                return;
            };
            ctrl.domain.borrow_mut().launcher_state.move_down();
            ctrl.refresh_launcher_view();
        });

        let weak_esc = Rc::downgrade(self);
        self.launcher_window.on_escape_pressed(move || {
            let Some(ctrl) = weak_esc.upgrade() else {
                return;
            };
            let effect = ctrl.domain.borrow_mut().launcher_state.on_escape();
            ctrl.refresh_launcher_view();
            ctrl.handle_launcher_effect(effect);
        });

        let weak_submit = Rc::downgrade(self);
        self.launcher_window.on_submit_pressed(move || {
            let Some(ctrl) = weak_submit.upgrade() else {
                return;
            };
            let effect = {
                let mut dom = ctrl.domain.borrow_mut();
                let RuntimeDomain {
                    launcher_state,
                    platform,
                    ..
                } = &mut *dom;
                launcher_state.activate_selected(platform)
            };
            ctrl.refresh_launcher_view();
            ctrl.handle_launcher_effect(effect);
        });

        let weak_row = Rc::downgrade(self);
        self.launcher_window.on_row_activated(move |idx| {
            let Some(ctrl) = weak_row.upgrade() else {
                return;
            };
            let effect = {
                let mut dom = ctrl.domain.borrow_mut();
                let RuntimeDomain {
                    launcher_state,
                    platform,
                    ..
                } = &mut *dom;
                launcher_state.activate_index(idx as usize, platform)
            };
            ctrl.refresh_launcher_view();
            ctrl.handle_launcher_effect(effect);
        });
    }

    fn toggle_launcher(self: &Rc<Self>) {
        if self.launcher_visible.get() {
            self.hide_launcher();
        } else {
            self.show_launcher();
        }
    }

    /// Refreshes the app index on a worker thread: resolving shortcuts can take seconds.
    fn rescan_apps(&self) {
        self.last_app_scan.set(Instant::now());
        std::thread::spawn(|| {
            let apps = scan_default_start_menus();
            on_ui_thread(move |ctrl| {
                {
                    let mut dom = ctrl.domain.borrow_mut();
                    let max_results = dom.config.launcher.max_results;
                    dom.launcher_state.replace_index(apps, max_results);
                }
                ctrl.refresh_launcher_view();
                ctrl.refresh_dock_tasks();
            });
        });
    }

    fn show_launcher(self: &Rc<Self>) {
        if self.last_app_scan.get().elapsed() > APP_SCAN_MAX_AGE {
            self.rescan_apps();
        }
        self.launcher_visible.set(true);
        self.refresh_launcher_view();

        if self.launcher_window.show().is_err() {
            self.launcher_visible.set(false);
            return;
        }

        let is_dark = self.domain.borrow().config.general.theme.is_dark();

        if !self.launcher_styled.get() {
            self.launcher_styled.set(true);
            attach_brand_window_icon(self.launcher_window.window(), is_dark);
            if let Some(hwnd) = extract_hwnd(self.launcher_window.window()) {
                apply_launcher_window_style(hwnd);
            }

            self.launcher_window
                .window()
                .on_winit_window_event(move |_winit_win, event| {
                    if let winit::event::WindowEvent::Focused(false) = event {
                        on_ui_thread(|ctrl| {
                            if !ctrl.launcher_visible.get() {
                                return;
                            }
                            let lost_focus = ctrl
                                .launcher_window
                                .window()
                                .with_winit_window(|w| !w.has_focus())
                                .unwrap_or(true);
                            if lost_focus {
                                ctrl.hide_launcher();
                            }
                        });
                    }
                    slint::winit_030::EventResult::Propagate
                });
        }

        let metrics = primary_monitor_metrics();
        let bounds =
            compute_launcher_bounds(&metrics, LAUNCHER_LOGICAL_WIDTH, LAUNCHER_LOGICAL_HEIGHT);
        if let Some(hwnd) = extract_hwnd(self.launcher_window.window()) {
            focus_launcher_window(hwnd, bounds);
        }
        self.launcher_window.window().with_winit_window(|w| {
            w.focus_window();
        });
        self.launcher_window.invoke_focus_search();
    }

    fn hide_launcher(&self) {
        if !self.launcher_visible.get() {
            return;
        }
        self.launcher_visible.set(false);
        {
            let mut dom = self.domain.borrow_mut();
            dom.launcher_state.reset_on_hide();
        }
        self.launcher_window.set_query_text(SharedString::new());
        self.refresh_launcher_view();
        let _ = self.launcher_window.hide();
    }

    fn refresh_launcher_view(&self) {
        let mut dom = self.domain.borrow_mut();
        let RuntimeDomain {
            launcher_state,
            brand_icon,
            platform,
            ..
        } = &mut *dom;
        sync_launcher_rows(
            &self.launcher_window,
            &self.launcher_rows_model,
            launcher_state,
            brand_icon,
            platform,
        );
    }

    fn handle_launcher_effect(self: &Rc<Self>, effect: LauncherEffect) {
        match effect {
            LauncherEffect::None => {}
            LauncherEffect::HideWindow => {
                self.hide_launcher();
            }
            LauncherEffect::ToggleTheme => {
                let (new_theme, new_brand) = {
                    let mut dom = self.domain.borrow_mut();
                    let next = dom.config.general.theme.toggled();
                    dom.config.general.theme = next;
                    let save_warn = save_config_at(&dom.config_path, &dom.config).err();
                    dom.launcher_state.set_banner(save_warn);
                    let icon = brand_slint_image_for_theme(next);
                    dom.brand_icon = icon.clone();
                    (next, icon)
                };

                let is_dark = new_theme.is_dark();
                self.dock_window
                    .global::<ThemeTokens>()
                    .set_dark_mode(is_dark);
                self.taskbar_window
                    .global::<ThemeTokens>()
                    .set_dark_mode(is_dark);
                self.settings_window
                    .global::<ThemeTokens>()
                    .set_dark_mode(is_dark);
                self.launcher_window
                    .global::<ThemeTokens>()
                    .set_dark_mode(is_dark);
                self.dock_window.set_brand_icon(new_brand.clone());
                self.launcher_window.set_brand_icon(new_brand);
                attach_brand_window_icon(self.dock_window.window(), is_dark);
                if self.launcher_styled.get() {
                    attach_brand_window_icon(self.launcher_window.window(), is_dark);
                }
                self.refresh_launcher_view();
            }
            LauncherEffect::ReloadConfig => {
                self.reload_configuration();
            }
            LauncherEffect::OpenSettings => {
                self.hide_launcher();
                self.show_settings();
            }
            LauncherEffect::QuitApp => {
                let _ = slint::quit_event_loop();
            }
        }
    }

    fn reload_configuration(self: &Rc<Self>) {
        let config_path = self.domain.borrow().config_path.clone();
        let outcome = load_or_init_config_at(&config_path);
        let new_theme = outcome.config.general.theme;
        let new_brand = brand_slint_image_for_theme(new_theme);

        {
            let mut dom = self.domain.borrow_mut();
            dom.config = outcome.config;
            dom.brand_icon = new_brand.clone();
            dom.launcher_state.set_banner(outcome.warning);
        }

        self.rescan_apps();

        let is_dark = new_theme.is_dark();
        self.dock_window
            .global::<ThemeTokens>()
            .set_dark_mode(is_dark);
        self.taskbar_window
            .global::<ThemeTokens>()
            .set_dark_mode(is_dark);
        self.sync_settings_view();
        self.rebuild_dock();
        self.launcher_window
            .global::<ThemeTokens>()
            .set_dark_mode(is_dark);
        self.launcher_window.set_brand_icon(new_brand);
        attach_brand_window_icon(self.dock_window.window(), is_dark);
        if self.launcher_styled.get() {
            attach_brand_window_icon(self.launcher_window.window(), is_dark);
        }

        if self.fullscreen_active.get() && self.domain.borrow().config.dock.hide_on_fullscreen {
            let _ = self.dock_window.hide();
        } else {
            let _ = self.dock_window.show();
            self.reposition_dock();
        }
        self.update_taskbar_visibility();

        if let Some(hk_err) = self.rebind_hotkey() {
            let mut dom = self.domain.borrow_mut();
            let msg = match dom.launcher_state.banner() {
                Some(existing) => format!("{existing} | {hk_err}"),
                None => hk_err,
            };
            dom.launcher_state.set_banner(Some(msg));
        } else if self.domain.borrow().launcher_state.banner().is_none() {
            self.domain
                .borrow_mut()
                .launcher_state
                .set_banner(Some("Konfigurasi berhasil dimuat ulang.".to_string()));
        }

        self.refresh_launcher_view();
    }
}

fn position_passive_window(window: &slint::Window, bounds: PhysicalRect) {
    if let Some(hwnd) = extract_hwnd(window) {
        set_window_bounds_topmost(hwnd, bounds, true);
    } else {
        window.set_position(slint::PhysicalPosition::new(bounds.x, bounds.y));
        window.set_size(slint::PhysicalSize::new(
            bounds.width as u32,
            bounds.height as u32,
        ));
    }
}

/// Runs `action` on the UI thread; safe to call from hotkey, shell, and worker threads.
fn on_ui_thread(action: impl FnOnce(&Rc<AppController>) + Send + 'static) {
    let _ = slint::invoke_from_event_loop(move || {
        let ctrl =
            UI_THREAD_CONTROLLER.with(|slot| slot.borrow().as_ref().and_then(|weak| weak.upgrade()));
        if let Some(ctrl) = ctrl {
            action(&ctrl);
        }
    });
}

thread_local! {
    static UI_THREAD_CONTROLLER: RefCell<Option<std::rc::Weak<AppController>>> = const { RefCell::new(None) };
}
