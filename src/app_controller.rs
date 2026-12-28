use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::path::PathBuf;
use std::rc::Rc;
use std::time::{Duration, Instant};

use slint::winit_030::{winit, WinitWindowAccessor};
use slint::{ComponentHandle, ModelRc, SharedString, Timer, VecModel};
use windows::Win32::Foundation::HWND;

use crate::brand_icon::brand_icon;
use crate::features::clipboard_history::Clip;
use crate::features::config::schema::{AppConfig, ThemeMode};
use crate::features::config::{load_or_init_config_at, resolve_config_path};
use crate::features::dock::{merge_pins, DockModel};
use crate::features::files::FileIndex;
use crate::features::launcher::{LauncherEffect, LauncherMode, LauncherState};
use crate::icon_look::IconLook;
use crate::os::traits::{IndexedApp, PlatformServices};
use crate::os::windows::appearance::{set_opacity, windows_animates, windows_is_dark};
use crate::os::windows::backdrop::Backdrop;
use crate::os::windows::hot_corners::CornerWatch;
use crate::os::windows::hotkey::{register_global_hotkey, HotkeyGuard};
use crate::os::windows::hwnd::extract_hwnd;
use crate::os::windows::monitor::{compute_launcher_bounds, primary_monitor_metrics, PhysicalRect};
use crate::os::windows::shell_events::ShellEventReceiver;
use crate::os::windows::status::StatusMonitor;
use crate::os::windows::taskbar_host::{self, EdgeReservation};
use crate::os::windows::tray_host::TrayHost;
use crate::os::windows::window_ops::{open_start_menu, ActiveWindow};
use crate::os::windows::window_style::{
    attach_brand_window_icon, focus_launcher_window, has_fluent_fonts, set_window_bounds_topmost,
    use_dark_title_bar,
};
use crate::os::windows::window_tasks::{WindowTask, WindowTaskId};
use crate::os::windows::windows_key::WindowsKeyHook;
use crate::os::windows::WindowsPlatform;
use crate::ui_bridge::dock_vm::apply_dock_view_state;
use crate::ui_bridge::launcher_vm::{
    sync_clip_detail, sync_launcher_mode, sync_launcher_rows, LAUNCHER_LOGICAL_HEIGHT,
    LAUNCHER_LOGICAL_WIDTH,
};
use crate::ui_bridge::{brand_image, icon_look, physical_size, rgba_icon_to_slint_image};
use crate::{
    DockWindow, FlyoutWindow, LauncherRowData, LauncherWindow, PreviewWindow, SettingsWindow,
    ThemeTokens, TopBarWindow,
};

mod day_info;
mod dock_tasks;
mod flyouts;
mod launcher_data;
mod panels;
mod previews;
mod screen_time;
mod settings;
mod start;
mod wallpapers;

use day_info::DayInfo;
use flyouts::FlyoutState;
use previews::PreviewState;
use screen_time::ScreenTimeState;
use start::StartState;

/// The Windows Start needs about 35 ms to give the focus back.
const START_LEAVES: Duration = Duration::from_millis(70);

struct RuntimeDomain {
    config: AppConfig,
    config_path: PathBuf,
    dock_model: DockModel,
    launcher_state: LauncherState,
    platform: WindowsPlatform,
    dock_item_count: usize,
}

pub struct AppController {
    domain: RefCell<RuntimeDomain>,
    dock_window: DockWindow,
    top_bar_window: TopBarWindow,
    settings_window: SettingsWindow,
    dock_task_groups: RefCell<Vec<Vec<WindowTaskId>>>,
    window_tasks: RefCell<Vec<WindowTask>>,
    window_tasks_refresh_pending: Cell<bool>,
    dock_hovered: Cell<bool>,
    dock_covered: Cell<bool>,
    dock_tucked: Cell<bool>,
    dock_bounds: Cell<PhysicalRect>,
    dock_reservation: RefCell<Option<EdgeReservation>>,
    top_bar_reservation: RefCell<Option<EdgeReservation>>,
    taskbar_peeking: Cell<bool>,
    top_bar_bounds: Cell<PhysicalRect>,
    top_bar_hovered: Cell<bool>,
    top_bar_covered: Cell<bool>,
    top_bar_tucked: Cell<bool>,
    /// How far the bar has slid out, in logical pixels.
    top_bar_slide: Cell<f32>,
    top_bar_backdrop: RefCell<Option<Backdrop>>,
    /// Tells a restart of Explorer from messages Quayra sends itself.
    explorer_taskbar: Cell<Option<HWND>>,
    tray_host: RefCell<Option<TrayHost>>,
    windows_key: RefCell<Option<WindowsKeyHook>>,
    /// The button in the Dock opens the Windows Start, so it may stay.
    windows_start_wanted: Cell<bool>,
    dock_backdrop: RefCell<Option<Backdrop>>,
    /// The glass strip in logical window coordinates: x, y, width, height.
    dock_strip: Cell<[f32; 4]>,
    /// Physical pixels per logical pixel on the primary monitor.
    scale: Cell<f64>,
    flyout_window: FlyoutWindow,
    flyouts: FlyoutState,
    day: DayInfo,
    /// Whether the activity in the bar is music rather than something coming up.
    activity_is_media: Cell<bool>,
    screen_time: ScreenTimeState,
    corner_watches: RefCell<Vec<CornerWatch>>,
    bar_accepts_files: Cell<bool>,
    /// Icons of applications in the size of the top bar.
    bar_icons: RefCell<HashMap<String, slint::Image>>,
    /// Names of running programs, which take a file access to find out.
    program_names: RefCell<HashMap<PathBuf, String>>,
    /// The clipboard entry in the detail view.
    shown_clip: RefCell<Option<Clip>>,
    preview_window: PreviewWindow,
    previews: PreviewState,
    recycle_bin_timer: Timer,
    status_monitor: RefCell<Option<StatusMonitor>>,
    top_bar_visible: Cell<bool>,
    top_bar_clock: Timer,
    launcher_window: LauncherWindow,
    launcher_rows_model: Rc<VecModel<LauncherRowData>>,
    hotkey_guards: RefCell<Vec<HotkeyGuard>>,
    shell_receiver: RefCell<Option<ShellEventReceiver>>,
    last_index_scan: Cell<Instant>,
    pending_index: RefCell<Option<(Vec<IndexedApp>, FileIndex)>>,
    history_timer: Timer,
    previous_window: Cell<Option<ActiveWindow>>,
    /// `LauncherState::revision` of the rows on screen.
    drawn_revision: Cell<Option<u64>>,
    launcher_visible: Cell<bool>,
    /// Start fades out before its window goes away.
    launcher_is_leaving: Cell<bool>,
    launcher_styled: Cell<bool>,
    start: StartState,
    /// Pictures on the Wallpaper page.
    wallpapers: RefCell<Vec<PathBuf>>,
    /// What the samples of the icon styles in the settings were drawn for: programs, colors of
    /// the styles, and scale.
    icon_styles_shown: RefCell<(Vec<String>, Vec<IconLook>, f64)>,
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

        let mut platform = WindowsPlatform::new(config_path.parent().unwrap_or(&exe_dir));
        let dock_model = DockModel::from_config(&outcome.config.dock.pins, &platform);
        let mut launcher_state =
            LauncherState::new(Vec::new(), outcome.config.launcher.max_results);
        if let Some(warn) = &outcome.warning {
            launcher_state.set_banner(Some(warn.clone()));
        }

        let dark = outcome.config.general.theme.is_dark(windows_is_dark());
        let scale = primary_monitor_metrics().scale_factor;

        let dock_window = DockWindow::new()?;
        // Some icon styles use the colors of the theme.
        let theme = dock_window.global::<ThemeTokens>();
        theme.set_dark_mode(dark);
        theme.set_accent_index(outcome.config.general.accent as i32);
        let top_bar_window = TopBarWindow::new()?;
        let settings_window = SettingsWindow::new()?;
        let preview_window = PreviewWindow::new()?;
        let flyout_window = FlyoutWindow::new()?;
        let launcher_window = LauncherWindow::new()?;
        let launcher_rows_model = Rc::new(VecModel::<LauncherRowData>::default());
        launcher_window.set_rows(ModelRc::from(launcher_rows_model.clone()));

        let dock_item_count = dock_model.pins().len();
        apply_dock_view_state(
            &dock_window,
            &dock_model,
            &outcome.config.dock,
            scale,
            &mut platform,
        );

        let controller = Rc::new(Self {
            domain: RefCell::new(RuntimeDomain {
                config: outcome.config,
                config_path,
                dock_model,
                launcher_state,
                platform,
                dock_item_count,
            }),
            dock_window,
            top_bar_window,
            settings_window,
            dock_task_groups: RefCell::new(Vec::new()),
            window_tasks: RefCell::new(Vec::new()),
            window_tasks_refresh_pending: Cell::new(false),
            dock_hovered: Cell::new(false),
            dock_covered: Cell::new(false),
            dock_tucked: Cell::new(false),
            dock_bounds: Cell::default(),
            dock_reservation: RefCell::default(),
            top_bar_reservation: RefCell::default(),
            taskbar_peeking: Cell::new(false),
            top_bar_bounds: Cell::default(),
            top_bar_hovered: Cell::new(false),
            top_bar_covered: Cell::new(false),
            top_bar_tucked: Cell::new(false),
            top_bar_slide: Cell::new(0.0),
            top_bar_backdrop: RefCell::default(),
            explorer_taskbar: Cell::new(taskbar_host::main_taskbar()),
            tray_host: RefCell::default(),
            windows_key: RefCell::default(),
            windows_start_wanted: Cell::default(),
            dock_backdrop: RefCell::default(),
            dock_strip: Cell::default(),
            scale: Cell::new(scale),
            flyout_window,
            flyouts: FlyoutState::default(),
            day: DayInfo::default(),
            activity_is_media: Cell::new(false),
            screen_time: ScreenTimeState::default(),
            corner_watches: RefCell::default(),
            bar_accepts_files: Cell::new(false),
            bar_icons: RefCell::default(),
            program_names: RefCell::default(),
            shown_clip: RefCell::default(),
            preview_window,
            previews: PreviewState::default(),
            recycle_bin_timer: Timer::default(),
            status_monitor: RefCell::default(),
            top_bar_visible: Cell::new(false),
            top_bar_clock: Timer::default(),
            launcher_window,
            launcher_rows_model,
            hotkey_guards: RefCell::default(),
            shell_receiver: RefCell::new(None),
            last_index_scan: Cell::new(Instant::now()),
            pending_index: RefCell::default(),
            history_timer: Timer::default(),
            previous_window: Cell::default(),
            drawn_revision: Cell::default(),
            launcher_visible: Cell::new(false),
            launcher_is_leaving: Cell::new(false),
            launcher_styled: Cell::new(false),
            start: StartState::default(),
            wallpapers: RefCell::default(),
            icon_styles_shown: RefCell::default(),
            fullscreen_active: Cell::new(false),
        });

        UI_THREAD_CONTROLLER.with(|slot| {
            *slot.borrow_mut() = Some(Rc::downgrade(&controller));
        });
        controller.apply_theme();
        controller.show_brand_images();
        controller.load_launcher_data();
        controller.load_calendar_feed();
        controller.load_screen_time();
        controller.rescan_index();
        controller.wire_dock_callbacks();
        controller.wire_settings_callbacks();
        controller.sync_settings_view();
        controller.wire_launcher_callbacks();
        controller.wire_start_callbacks();
        controller.wire_wallpaper_callbacks();
        controller.follow_desktops();
        controller.read_wallpaper();
        controller.wire_preview_callbacks();
        controller.wire_flyout_callbacks();
        controller.refresh_window_tasks();
        controller.setup_shell_events();
        controller.apply_launcher_config();
        controller.realize_and_position_dock()?;
        controller.update_top_bar_visibility();
        controller.watch_foreground();
        controller.sync_windows_key();
        controller.start_bar_services();
        controller.sync_corners();
        let hotkey_err = controller.rebind_hotkeys();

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
        controller.flush_launcher_data();
        Ok(result?)
    }

    /// Returns what went wrong, if a shortcut is invalid or taken.
    fn rebind_hotkeys(&self) -> Option<String> {
        // Windows has to release the old shortcuts before they can be registered again.
        self.hotkey_guards.borrow_mut().clear();

        let (launcher, clipboard) = {
            let dom = self.domain.borrow();
            let clipboard = &dom.config.clipboard;
            (
                dom.config.general.hotkey.clone(),
                (clipboard.enabled && !clipboard.hotkey.trim().is_empty())
                    .then(|| clipboard.hotkey.clone()),
            )
        };
        let mut results = vec![register_global_hotkey(&launcher, || {
            on_ui_thread(|ctrl| ctrl.toggle_launcher());
        })];
        results.extend(clipboard.map(|spec| {
            register_global_hotkey(&spec, || {
                on_ui_thread(|ctrl| ctrl.toggle_clipboard_history());
            })
        }));

        let mut errors = Vec::new();
        for result in results {
            match result {
                Ok(guard) => self.hotkey_guards.borrow_mut().push(guard),
                Err(error) => errors.push(error),
            }
        }
        (!errors.is_empty()).then(|| errors.join(" | "))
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
        self.dock_window.on_start_activated(move || {
            if let Some(ctrl) = weak.upgrade() {
                if ctrl.domain.borrow().config.launcher.start_button {
                    ctrl.toggle_start();
                } else {
                    ctrl.windows_start_wanted.set(true);
                    open_start_menu();
                }
            }
        });
        let weak = Rc::downgrade(self);
        self.dock_window.on_folder_opened(move |index, center| {
            if let Some(ctrl) = weak.upgrade() {
                ctrl.toggle_dock_folder(index as usize, center);
            }
        });
        let weak = Rc::downgrade(self);
        self.dock_window.on_pins_merged(move |from, onto| {
            let weak = weak.clone();
            Timer::single_shot(Duration::ZERO, move || {
                if let Some(ctrl) = weak.upgrade() {
                    ctrl.edit_pins(|pins| merge_pins(pins, from as usize, onto as usize));
                }
            });
        });
        let weak = Rc::downgrade(self);
        self.dock_window
            .on_strip_changed(move |x, y, width, height| {
                if let Some(ctrl) = weak.upgrade() {
                    // One change of the strip arrives as several, one for each side.
                    let strip = [x, y, width, height];
                    if ctrl.dock_strip.replace(strip) != strip {
                        ctrl.place_dock_backdrop();
                    }
                }
            });

        let weak = Rc::downgrade(self);
        self.top_bar_window.on_hover_changed(move |hovered| {
            if let Some(ctrl) = weak.upgrade() {
                ctrl.top_bar_hover_changed(hovered);
            }
        });
        let weak = Rc::downgrade(self);
        self.top_bar_window.on_slide_changed(move |slide| {
            if let Some(ctrl) = weak.upgrade() {
                ctrl.top_bar_slide.set(slide);
                ctrl.place_top_bar_backdrop();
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

        let weak = Rc::downgrade(self);
        self.launcher_window.on_alternative_pressed(move || {
            let Some(ctrl) = weak.upgrade() else {
                return;
            };
            let effect = {
                let mut dom = ctrl.domain.borrow_mut();
                let dom = &mut *dom;
                dom.launcher_state
                    .activate_selected_alternative(&dom.platform)
            };
            ctrl.refresh_launcher_view();
            ctrl.handle_launcher_effect(effect);
        });

        let weak = Rc::downgrade(self);
        self.launcher_window.on_delete_pressed(move || {
            if let Some(ctrl) = weak.upgrade() {
                let effect = ctrl.domain.borrow_mut().launcher_state.delete_selected();
                ctrl.handle_launcher_effect(effect);
            }
        });

        let weak = Rc::downgrade(self);
        self.launcher_window.on_reveal_changed(move |progress| {
            if let Some(ctrl) = weak.upgrade() {
                ctrl.reveal_launcher(progress);
            }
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
        if self.launcher_visible.get() && !self.start_is_open() {
            self.hide_launcher();
        } else {
            self.show_launcher();
        }
    }

    fn show_launcher(self: &Rc<Self>) {
        self.open_launcher(false);
    }

    /// Opens the small search window, or Start on the whole screen.
    fn open_launcher(self: &Rc<Self>, full_screen: bool) {
        self.close_flyout();
        self.finish_hiding_launcher();
        self.refresh_index_if_stale();
        if let Some(window) = ActiveWindow::current() {
            self.previous_window.set(Some(window));
        }
        let is_new = !self.launcher_visible.replace(true);
        let metrics = primary_monitor_metrics();
        if full_screen {
            self.prepare_start(&metrics);
        }
        self.launcher_window.set_is_start(full_screen);
        self.refresh_launcher_view();

        if is_new {
            self.reveal_launcher(0.0);
        }
        if self.launcher_window.show().is_err() {
            self.launcher_visible.set(false);
            return;
        }
        if is_new {
            // The first time, the window exists only now.
            self.reveal_launcher(0.0);
        }
        self.style_launcher_window();

        if !self.launcher_styled.get() {
            self.launcher_styled.set(true);
            attach_brand_window_icon(self.launcher_window.window(), self.is_dark());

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

        let bounds = if full_screen {
            metrics.monitor_rect
        } else {
            compute_launcher_bounds(&metrics, LAUNCHER_LOGICAL_WIDTH, LAUNCHER_LOGICAL_HEIGHT)
        };
        if let Some(hwnd) = extract_hwnd(self.launcher_window.window()) {
            focus_launcher_window(hwnd, bounds);
        }
        self.launcher_window.window().with_winit_window(|w| {
            w.focus_window();
        });
        self.launcher_window.invoke_focus_search();
        self.launcher_window.set_shown(true);
        // Hidden and shown again at once, or without animations, there is no step to wait for.
        self.reveal_launcher(self.launcher_window.get_reveal());
    }

    fn reveal_launcher(self: &Rc<Self>, progress: f32) {
        if let Some(hwnd) = extract_hwnd(self.launcher_window.window()) {
            set_opacity(hwnd, progress);
        }
        if progress <= 0.0 && !self.launcher_visible.get() {
            self.finish_hiding_launcher();
        }
    }

    fn hide_launcher(self: &Rc<Self>) {
        let is_start = self.start_is_open();
        if !self.launcher_visible.replace(false) {
            return;
        }
        self.launcher_is_leaving.set(true);
        self.launcher_window.set_shown(false);
        // What follows a search, such as pasting, needs the previous window at once.
        if !is_start || self.launcher_window.get_reveal() <= 0.0 {
            self.finish_hiding_launcher();
        }
    }

    fn finish_hiding_launcher(self: &Rc<Self>) {
        if !self.launcher_is_leaving.take() {
            return;
        }
        {
            let mut dom = self.domain.borrow_mut();
            dom.launcher_state.reset_on_hide();
        }
        self.launcher_window.set_query_text(SharedString::new());
        self.refresh_launcher_view();
        let _ = self.launcher_window.hide();
        // As large as the screen, so it only takes memory while it is visible.
        self.launcher_window.set_backdrop(slint::Image::default());
        self.install_pending_index();
    }

    fn refresh_launcher_view(&self) {
        let mut dom = self.domain.borrow_mut();
        let RuntimeDomain {
            launcher_state,
            platform,
            ..
        } = &mut *dom;
        if self.drawn_revision.replace(Some(launcher_state.revision()))
            != Some(launcher_state.revision())
        {
            sync_launcher_rows(
                &self.launcher_rows_model,
                launcher_state,
                self.scale.get(),
                platform,
            );
        }
        sync_launcher_mode(&self.launcher_window, launcher_state);
        let clip = launcher_state.selected_clip();
        if *self.shown_clip.borrow() != clip.cloned() {
            sync_clip_detail(
                &self.launcher_window,
                clip,
                self.scale.get(),
                &platform.clip_images,
            );
            *self.shown_clip.borrow_mut() = clip.cloned();
        }
    }

    fn handle_launcher_effect(self: &Rc<Self>, effect: LauncherEffect) {
        self.save_usage_if_changed();
        match effect {
            LauncherEffect::None => {}
            LauncherEffect::HideWindow => {
                self.hide_launcher();
            }
            LauncherEffect::ToggleTheme => {
                let next = if self.is_dark() {
                    ThemeMode::Light
                } else {
                    ThemeMode::Dark
                };
                let result = self.update_settings(|config| config.general.theme = next);
                self.domain
                    .borrow_mut()
                    .launcher_state
                    .set_banner(result.err());
                self.refresh_launcher_view();
            }
            LauncherEffect::ClearQuery => {
                self.launcher_window.set_query_text(SharedString::new());
            }
            LauncherEffect::Paste => self.paste_into_previous_window(),
            LauncherEffect::ArrangeWindow(placement) => self.arrange_previous_window(placement),
            LauncherEffect::SaveClipboardHistory => {
                self.save_clipboard_history();
                {
                    let mut dom = self.domain.borrow_mut();
                    let state = &mut dom.launcher_state;
                    if state.mode() == LauncherMode::Everything && state.banner().is_none() {
                        state.set_banner(Some("Clipboard history cleared.".to_string()));
                    }
                }
                self.refresh_launcher_view();
            }
            LauncherEffect::EditConfig => {
                let result = {
                    let dom = self.domain.borrow();
                    let path = format!("\"{}\"", dom.config_path.display());
                    // `.toml` often has no associated program.
                    dom.platform.launch_target("notepad.exe", &path, "")
                };
                self.domain
                    .borrow_mut()
                    .launcher_state
                    .set_banner(result.err());
                self.hide_launcher();
            }
            LauncherEffect::ReloadConfig => {
                self.reload_configuration();
            }
            LauncherEffect::OpenSettings => {
                self.hide_launcher();
                self.show_settings();
            }
            LauncherEffect::OpenPanel(item) => self.open_page_of(settings::item_kind(item)),
            LauncherEffect::QuitApp => {
                let _ = slint::quit_event_loop();
            }
        }
    }

    fn is_dark(&self) -> bool {
        let theme = self.domain.borrow().config.general.theme;
        theme.is_dark(windows_is_dark())
    }

    /// After the theme, the accent, or animations changed, here or in Windows settings.
    fn refresh_appearance(self: &Rc<Self>) {
        let dock_look = || {
            let style = self.domain.borrow().config.dock.icon_style;
            icon_look(&self.dock_window.global::<ThemeTokens>(), style)
        };
        let old = dock_look();
        self.apply_theme();
        self.show_brand_images();
        if dock_look() == old {
            self.refresh_dock_tasks();
        } else {
            self.rebuild_dock();
            self.forget_start_icons();
            self.load_start_icons();
        }
    }

    fn apply_theme(&self) {
        let dark = self.is_dark();
        let (accent, motion) = {
            let general = &self.domain.borrow().config.general;
            (
                general.accent as i32,
                general.animations && windows_animates(),
            )
        };
        let themes = [
            self.dock_window.global::<ThemeTokens>(),
            self.top_bar_window.global::<ThemeTokens>(),
            self.flyout_window.global::<ThemeTokens>(),
            self.preview_window.global::<ThemeTokens>(),
            self.settings_window.global::<ThemeTokens>(),
            self.launcher_window.global::<ThemeTokens>(),
        ];
        for theme in themes {
            theme.set_dark_mode(dark);
            theme.set_accent_index(accent);
            theme.set_motion(motion);
            // Windows 10 only has the older fonts.
            if !has_fluent_fonts() {
                theme.set_icon_font("Segoe MDL2 Assets".into());
                theme.set_text_font("Segoe UI".into());
                theme.set_display_font("Segoe UI".into());
            }
        }
        self.style_panels();
        for window in [
            self.dock_window.window(),
            self.launcher_window.window(),
            self.settings_window.window(),
        ] {
            attach_brand_window_icon(window, dark);
        }
        if let Some(hwnd) = extract_hwnd(self.settings_window.window()) {
            use_dark_title_bar(hwnd, dark);
        }
    }

    /// Draws Quayra's mark for the current theme and scale in the sizes the windows use.
    fn show_brand_images(&self) {
        let dark = self.is_dark();
        let image = |logical| brand_image(dark, logical, self.scale.get());
        // The scale may have changed, and with it the size of every icon in the bar.
        self.bar_icons.borrow_mut().clear();
        let size = physical_size(dock_tasks::BAR_ICON_SIZE, self.scale.get());
        let style = self.domain.borrow().config.top_bar.icon_style;
        let look = icon_look(&self.top_bar_window.global::<ThemeTokens>(), style);
        let mark = |sizes: &[u32]| sizes.iter().map(|size| brand_icon(dark, *size)).collect();
        let bar_mark = look.draw(&[size], mark).pop();
        let bar_mark = bar_mark.as_ref().map(rgba_icon_to_slint_image);
        let bar_mark = bar_mark.unwrap_or_default();
        self.top_bar_window.set_brand_icon(bar_mark.clone());
        self.launcher_window.set_brand_icon(image(18.0));
        self.settings_window.set_brand_icon(image(34.0));
        self.settings_window.set_bar_logo(bar_mark);
    }

    fn sync_windows_key(&self) {
        let enabled = self.domain.borrow().config.launcher.windows_key;
        let mut hook = self.windows_key.borrow_mut();
        if !enabled {
            *hook = None;
        } else if hook.is_none() {
            *hook = WindowsKeyHook::start(
                || on_ui_thread(|ctrl| ctrl.toggle_start()),
                || on_ui_thread(|ctrl| ctrl.replace_windows_start()),
            );
        }
    }

    /// The Windows Start opened although the key belongs to Quayra.
    fn replace_windows_start(self: &Rc<Self>) {
        let wanted = self.windows_start_wanted.take();
        // A visible Windows taskbar has a button for it.
        if wanted || !self.replaces_taskbar() || self.taskbar_peeking.get() {
            return;
        }
        // The same key closes it. As long as it is open, no other window can get the focus.
        open_start_menu();
        // Windows removes a hook for good when it was late too often.
        *self.windows_key.borrow_mut() = None;
        self.sync_windows_key();
        // By then the window below is active again, and Quayra can return to it later.
        let weak = Rc::downgrade(self);
        Timer::single_shot(START_LEAVES, move || {
            if let Some(ctrl) = weak.upgrade() {
                ctrl.toggle_start();
            }
        });
    }

    fn reload_configuration(self: &Rc<Self>) {
        let config_path = self.domain.borrow().config_path.clone();
        let outcome = load_or_init_config_at(&config_path);
        {
            let mut dom = self.domain.borrow_mut();
            dom.config = outcome.config;
            dom.launcher_state.set_banner(outcome.warning);
        }

        self.apply_launcher_config();
        self.rescan_index();

        self.apply_theme();
        self.read_wallpaper();
        self.forget_start_icons();
        self.load_start_icons();
        self.sync_settings_view();
        self.rebuild_dock();
        self.show_brand_images();
        self.drawn_revision.set(None);
        self.sync_windows_key();
        self.sync_corners();
        self.sync_screen_time();
        self.restart_day_info();
        self.sync_windows_taskbar();
        self.update_dock_visibility();
        self.update_top_bar_visibility();
        self.refresh_top_bar_clock();
        self.watch_foreground();

        if let Some(hk_err) = self.rebind_hotkeys() {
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
                .set_banner(Some("Configuration reloaded.".to_string()));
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
        let ctrl = UI_THREAD_CONTROLLER
            .with(|slot| slot.borrow().as_ref().and_then(|weak| weak.upgrade()));
        if let Some(ctrl) = ctrl {
            action(&ctrl);
        }
    });
}

thread_local! {
    static UI_THREAD_CONTROLLER: RefCell<Option<std::rc::Weak<AppController>>> = const { RefCell::new(None) };
}
