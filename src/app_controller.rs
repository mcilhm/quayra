use std::cell::{Cell, RefCell};
use std::path::PathBuf;
use std::rc::Rc;
use std::time::{Duration, Instant};

use slint::winit_030::{winit, WinitWindowAccessor};
use slint::{ComponentHandle, ModelRc, SharedString, Timer, VecModel};

use crate::features::config::schema::AppConfig;
use crate::features::config::{load_or_init_config_at, resolve_config_path, save_config_at};
use crate::features::dock::DockModel;
use crate::features::launcher::{LauncherEffect, LauncherState};
use crate::os::windows::hotkey::{register_global_hotkey, HotkeyGuard};
use crate::os::windows::hwnd::extract_hwnd;
use crate::os::windows::monitor::{
    compute_launcher_bounds, primary_monitor_metrics, PhysicalRect,
};
use crate::os::windows::shell_events::ShellEventReceiver;
use crate::os::windows::shortcuts::scan_default_start_menus;
use crate::os::windows::status::StatusMonitor;
use crate::os::windows::taskbar_host::{self, EdgeReservation};
use crate::os::windows::window_style::{
    apply_launcher_window_style, attach_brand_window_icon, focus_launcher_window,
    set_window_bounds_topmost,
};
use crate::os::windows::window_tasks::{WindowTask, WindowTaskId};
use crate::os::windows::WindowsPlatform;
use crate::ui_bridge::brand_slint_image_for_theme;
use crate::ui_bridge::dock_vm::apply_dock_view_state;
use crate::ui_bridge::launcher_vm::{
    sync_launcher_rows, LAUNCHER_LOGICAL_HEIGHT, LAUNCHER_LOGICAL_WIDTH,
};
use crate::{
    DockWindow, LauncherRowData, LauncherWindow, PreviewWindow, SettingsWindow, TaskbarWindow,
    ThemeTokens,
};

mod dock_tasks;
mod panels;
mod previews;
mod settings;

use previews::PreviewState;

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
    dock_covered: Cell<bool>,
    dock_tucked: Cell<bool>,
    dock_bounds: Cell<PhysicalRect>,
    dock_reservation: RefCell<Option<EdgeReservation>>,
    taskbar_reservation: RefCell<Option<EdgeReservation>>,
    taskbar_peeking: Cell<bool>,
    preview_window: PreviewWindow,
    previews: PreviewState,
    recycle_bin_timer: Timer,
    status_monitor: RefCell<Option<StatusMonitor>>,
    taskbar_visible: Cell<bool>,
    taskbar_clock: Timer,
    launcher_window: LauncherWindow,
    launcher_rows_model: Rc<VecModel<LauncherRowData>>,
    hotkey_guard: RefCell<Option<HotkeyGuard>>,
    shell_receiver: RefCell<Option<ShellEventReceiver>>,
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
        let preview_window = PreviewWindow::new()?;
        preview_window
            .global::<ThemeTokens>()
            .set_dark_mode(theme.is_dark());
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
            dock_covered: Cell::new(false),
            dock_tucked: Cell::new(false),
            dock_bounds: Cell::default(),
            dock_reservation: RefCell::default(),
            taskbar_reservation: RefCell::default(),
            taskbar_peeking: Cell::new(false),
            preview_window,
            previews: PreviewState::default(),
            recycle_bin_timer: Timer::default(),
            status_monitor: RefCell::default(),
            taskbar_visible: Cell::new(false),
            taskbar_clock: Timer::default(),
            launcher_window,
            launcher_rows_model,
            hotkey_guard: RefCell::new(None),
            shell_receiver: RefCell::new(None),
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
        controller.wire_preview_callbacks();
        controller.refresh_window_tasks();
        controller.setup_shell_events();
        controller.realize_and_position_dock()?;
        controller.update_taskbar_visibility();
        controller.watch_foreground();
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

        let result = slint::run_event_loop_until_quit();
        taskbar_host::restore();
        Ok(result?)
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
        self.dock_window.on_extra_activated(move |index| {
            if let Some(ctrl) = weak.upgrade() {
                ctrl.open_dock_extra(index as usize);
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
                ctrl.dock_hover_changed(hovered);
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
                self.apply_theme(is_dark);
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

    fn apply_theme(&self, dark: bool) {
        self.dock_window.global::<ThemeTokens>().set_dark_mode(dark);
        self.taskbar_window
            .global::<ThemeTokens>()
            .set_dark_mode(dark);
        self.preview_window
            .global::<ThemeTokens>()
            .set_dark_mode(dark);
        self.settings_window
            .global::<ThemeTokens>()
            .set_dark_mode(dark);
        self.launcher_window
            .global::<ThemeTokens>()
            .set_dark_mode(dark);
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
        self.apply_theme(is_dark);
        self.sync_settings_view();
        self.rebuild_dock();
        self.launcher_window.set_brand_icon(new_brand);
        attach_brand_window_icon(self.dock_window.window(), is_dark);
        if self.launcher_styled.get() {
            attach_brand_window_icon(self.launcher_window.window(), is_dark);
        }

        self.sync_windows_taskbar();
        self.update_dock_visibility();
        self.update_taskbar_visibility();
        self.watch_foreground();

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
