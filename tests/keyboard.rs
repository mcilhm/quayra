//! Every control has to work without a mouse. Drives the real windows with key events, without
//! showing them.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use quayra::ui_bridge::update_rows;
use quayra::{
    AppVolumeData, FlyoutPage, FlyoutWindow, LauncherWindow, ListedData, NotificationData,
    PlaceData, QuickData, SettingsHitData, SettingsItemData, SettingsToggle, SettingsToggleData,
    SettingsWindow, ShortcutData, StartAppData, ThemeTokens, TrayItemData, UpdateAction,
    UpdateData, WallpaperData,
};
use slint::platform::software_renderer::{MinimalSoftwareWindow, RepaintBufferType};
use slint::platform::{Key, Platform, PlatformError, WindowAdapter, WindowEvent};
use slint::{ComponentHandle, ModelRc, SharedString, VecModel};

struct Offscreen;

impl Platform for Offscreen {
    fn create_window_adapter(&self) -> Result<Rc<dyn WindowAdapter>, PlatformError> {
        Ok(MinimalSoftwareWindow::new(RepaintBufferType::NewBuffer))
    }
}

fn press(window: &slint::Window, key: impl Into<SharedString>) {
    let text = key.into();
    window.dispatch_event(WindowEvent::KeyPressed { text: text.clone() });
    window.dispatch_event(WindowEvent::KeyReleased { text });
}

fn list<T: Clone + 'static>(rows: Vec<T>) -> ModelRc<T> {
    ModelRc::new(VecModel::from(rows))
}

/// Presses Tab and then `key` until the controls repeat, and returns what they reported.
fn walk(window: &slint::Window, log: &RefCell<Vec<String>>, key: Key, stops: usize) -> Vec<String> {
    log.borrow_mut().clear();
    for _ in 0..stops {
        press(window, Key::Tab);
        press(window, key);
    }
    log.borrow().clone()
}

macro_rules! record {
    ($log:expr, $format:literal $(, $arg:ident)*) => {{
        let log = $log.clone();
        move |$($arg),*| log.borrow_mut().push(format!($format $(, $arg)*))
    }};
}

#[test]
fn every_control_is_reached_with_tab_and_used_with_keys() {
    slint::platform::set_platform(Box::new(Offscreen)).unwrap();
    let log = Rc::new(RefCell::new(Vec::new()));
    settings(&log);
    flyouts(&log);
    start(&log);
}

fn settings(log: &Rc<RefCell<Vec<String>>>) {
    let settings = SettingsWindow::new().unwrap();
    let window = settings.window();
    settings.show().unwrap();
    window.set_size(slint::PhysicalSize::new(980, 720));
    settings.on_page_opened(record!(log, "page {}", page));
    settings.on_toggled(record!(log, "{:?} {}", id, checked));
    settings.on_item_moved(record!(log, "item {} to {}", item, position));
    settings.on_size_edited(record!(log, "{:?} {}", which, value));
    settings.on_chosen(record!(log, "{:?} {}", choice, index));
    settings.on_wallpaper_chosen(record!(log, "wallpaper {}", index));
    settings.on_shortcut_recorded(record!(
        log,
        "{} {} {} {} {} {}",
        which,
        key,
        control,
        alt,
        shift,
        windows
    ));
    settings.on_edit_config(record!(log, "config"));

    // The search comes first. Enter opens what it found.
    settings.on_query_edited(record!(log, "search {}", text));
    press(window, Key::Tab);
    log.borrow_mut().clear();
    press(window, "d");
    settings.set_hits(list(vec![SettingsHitData {
        page: 3,
        ..Default::default()
    }]));
    press(window, Key::Return);
    assert_eq!(*log.borrow(), ["search d", "page 3"]);
    assert_eq!((settings.get_page(), settings.get_query()), (3, "".into()));

    let pages: Vec<String> = (0..9).map(|page| format!("page {page}")).collect();
    assert_eq!(walk(window, log, Key::Return, 9), pages);

    let toggle = |id, checked| SettingsToggleData {
        id,
        checked,
        ..Default::default()
    };
    // The navigation keeps the focus, so Tab goes on from its last entry.
    settings.set_page(1);
    let themes = walk(window, log, Key::Return, 4);
    assert_eq!(themes, ["Theme 0", "Theme 1", "Theme 2", "Accent 0"]);
    let start_over = |stops| {
        // Back to the last entry of the navigation.
        for _ in 0..stops {
            press(window, Key::Backtab);
        }
    };
    start_over(4);

    settings.set_page(2);
    settings.set_wallpapers(list(vec![WallpaperData::default(); 2]));
    let pictures = walk(window, log, Key::Return, 2);
    assert_eq!(pictures, ["wallpaper 0", "wallpaper 1"]);
    start_over(2);

    settings.set_page(0);
    settings.set_general_toggles(list(vec![
        toggle(SettingsToggle::WindowsKey, false),
        toggle(SettingsToggle::Autostart, true),
    ]));
    let changes = walk(window, log, Key::Space, 2);
    assert_eq!(changes, ["WindowsKey true", "Autostart false"]);

    // The view is refreshed after every change, and the focus has to survive that.
    let refreshed = vec![
        toggle(SettingsToggle::WindowsKey, false),
        toggle(SettingsToggle::Autostart, false),
    ];
    settings.set_general_toggles(update_rows(settings.get_general_toggles(), refreshed));
    log.borrow_mut().clear();
    press(window, Key::Space);
    assert_eq!(*log.borrow(), ["Autostart true"]);

    settings.set_page(3);
    settings.set_icon_size(44);
    settings.set_magnified_size(60);
    settings.set_edge_margin(10);
    // The control that had the focus is gone, so Tab starts again with the navigation.
    for _ in 0..10 {
        press(window, Key::Tab);
    }
    let styles: Vec<String> = (0..6).map(|style| format!("DockStyle {style}")).collect();
    assert_eq!(walk(window, log, Key::Return, 6), styles);
    let icons: Vec<String> = (0..6).map(|style| format!("DockIcons {style}")).collect();
    assert_eq!(walk(window, log, Key::Return, 6), icons);
    let sizes = walk(window, log, Key::RightArrow, 3);
    assert_eq!(sizes, ["Icon 45", "MagnifiedIcon 61", "DockMargin 12"]);

    settings.set_page(4);
    settings.set_items(list(vec![SettingsItemData {
        position: 1,
        ..Default::default()
    }]));
    for _ in 0..10 {
        press(window, Key::Tab);
    }
    let styles: Vec<String> = (0..5).map(|style| format!("BarStyle {style}")).collect();
    assert_eq!(walk(window, log, Key::Return, 5), styles);
    let icons: Vec<String> = (0..6).map(|style| format!("BarIcons {style}")).collect();
    assert_eq!(walk(window, log, Key::Return, 6), icons);
    settings.set_bar_height(32);
    assert_eq!(walk(window, log, Key::RightArrow, 1), ["BarHeight 33"]);
    press(window, Key::Tab);
    log.borrow_mut().clear();
    press(window, Key::RightArrow);
    press(window, Key::LeftArrow);
    assert_eq!(*log.borrow(), ["item 0 to 2", "item 0 to 0"]);

    settings.set_page(8);
    settings.set_update(UpdateData {
        action: UpdateAction::Install,
        percent: -1,
        ..Default::default()
    });
    settings.set_update_toggles(list(vec![toggle(SettingsToggle::DailyCheck, false)]));
    settings.on_update_pressed(record!(log, "update {:?}", action));
    settings.on_about_link_opened(record!(log, "{:?}", link));
    for _ in 0..10 {
        press(window, Key::Tab);
    }
    let expected = [
        "update Install",
        "DailyCheck true",
        "WhatsNew",
        "Documentation",
        "Problem",
        "Donate",
        "Licenses",
    ];
    assert_eq!(walk(window, log, Key::Return, 7), expected);

    // Enter starts recording, the next key ends it, and Esc keeps the old shortcut.
    settings.set_page(5);
    for _ in 0..11 {
        press(window, Key::Tab);
    }
    log.borrow_mut().clear();
    press(window, Key::Return);
    window.dispatch_event(WindowEvent::KeyPressed {
        text: Key::Control.into(),
    });
    press(window, "k");
    window.dispatch_event(WindowEvent::KeyReleased {
        text: Key::Control.into(),
    });
    assert_eq!(*log.borrow(), ["0 k true false false false"]);
}

fn flyouts(log: &Rc<RefCell<Vec<String>>>) {
    let flyout = FlyoutWindow::new().unwrap();
    let window = flyout.window();
    flyout.show().unwrap();
    let open = |page| {
        flyout.set_page(page);
        flyout.invoke_take_focus();
    };
    flyout.on_system_chosen(record!(log, "{:?}", action));
    flyout.on_quick_chosen(record!(log, "{:?}", action));
    flyout.on_tray_clicked(record!(log, "tray {} {} {}", index, right, double));
    flyout.on_month_moved(record!(log, "month {}", offset));
    flyout.on_notifications_cleared(record!(log, "clear"));
    flyout.on_notification_opened(record!(log, "open {}", id));
    flyout.on_notification_dismissed(record!(log, "dismiss {}", id));
    flyout.on_notification_group_toggled(record!(log, "toggle {}", app));
    flyout.on_notification_group_dismissed(record!(log, "dismiss all of {}", app));
    flyout.on_shelf_cleared(record!(log, "clear shelf"));
    flyout.on_shelf_opened(record!(log, "file {}", index));
    flyout.on_shelf_removed(record!(log, "remove {}", index));

    open(FlyoutPage::System);
    let expected = [
        "About",
        "WindowsSettings",
        "QuayraSettings",
        "TaskManager",
        "ShowTaskbar",
        "Lock",
        "Sleep",
        "Restart",
        "ShutDown",
        "SignOut",
        "Quit",
    ];
    assert_eq!(walk(window, log, Key::Return, 11), expected);

    flyout.set_quick(QuickData {
        has_wifi: true,
        has_bluetooth: true,
        has_volume: true,
        wifi: true,
        has_media: true,
        ..Default::default()
    });
    open(FlyoutPage::Controls);
    let expected = [
        "WifiList",
        "Wifi",
        "BluetoothList",
        "Bluetooth",
        "DarkMode",
        "Screenshot",
        "Mute",
        "SoundList",
        "Previous",
        "PlayPause",
        "Next",
        "Settings",
        "Power",
    ];
    // The slider for the volume does not listen to the space bar.
    assert_eq!(walk(window, log, Key::Space, 14), expected);

    let network = |active, can_choose| ListedData {
        active,
        can_choose,
        ..Default::default()
    };
    flyout.set_listed(list(vec![
        network(true, false),
        network(false, true),
        network(false, false),
    ]));
    flyout.on_listed_back(record!(log, "back"));
    flyout.on_listed_chosen(record!(log, "choose {}", index));
    flyout.on_listed_left(record!(log, "leave"));
    flyout.on_listed_settings_opened(record!(log, "settings"));
    open(FlyoutPage::Wifi);
    let expected = ["back", "Wifi", "leave", "choose 1", "settings"];
    assert_eq!(walk(window, log, Key::Return, 5), expected);
    // Bluetooth is off, so only what is around the list stays.
    open(FlyoutPage::Bluetooth);
    let expected = ["back", "Bluetooth", "settings"];
    assert_eq!(walk(window, log, Key::Return, 3), expected);

    flyout.set_app_volumes(list(vec![AppVolumeData {
        volume: 50,
        ..Default::default()
    }]));
    flyout.on_app_muted(record!(log, "mute {}", index));
    flyout.on_app_volume_changed(record!(log, "volume {} {}", index, volume));
    open(FlyoutPage::Sound);
    let expected = ["back", "choose 1", "mute 0"];
    assert_eq!(walk(window, log, Key::Return, 3), expected);
    assert_eq!(walk(window, log, Key::RightArrow, 1), ["volume 0 52"]);

    open(FlyoutPage::Calendar);
    assert_eq!(walk(window, log, Key::Return, 2), ["month -1", "month 1"]);

    flyout.set_notifications(list(vec![
        NotificationData {
            id: 7,
            app: "Mail".into(),
            starts_group: true,
            folded: 2,
            ..Default::default()
        },
        NotificationData {
            id: 9,
            app: "Chat".into(),
            starts_group: true,
            ..Default::default()
        },
    ]));
    open(FlyoutPage::Notifications);
    let expected = [
        "clear",
        "toggle Mail",
        "dismiss all of Mail",
        "open 7",
        "dismiss 7",
        "open 9",
        "dismiss 9",
    ];
    let resized = Rc::new(Cell::new(false));
    let noticed = resized.clone();
    flyout.on_panel_resized(move || noticed.set(true));
    let short = flyout.get_panel_height();
    assert_eq!(walk(window, log, Key::Return, 7), expected);
    // The rows have their height only now, and the window has to hear about it.
    slint::platform::update_timers_and_animations();
    assert!(flyout.get_panel_height() > short && resized.get());

    flyout.set_shelf(list(vec![ShortcutData::default()]));
    open(FlyoutPage::Shelf);
    let expected = ["clear shelf", "file 0", "remove 0"];
    assert_eq!(walk(window, log, Key::Return, 3), expected);

    flyout.set_tray_items(list(vec![TrayItemData::default()]));
    open(FlyoutPage::Tray);
    assert_eq!(walk(window, log, Key::Return, 1), ["tray 0 false false"]);
    log.borrow_mut().clear();
    press(window, Key::Menu);
    assert_eq!(*log.borrow(), ["tray 0 true false"]);
}

fn start(log: &Rc<RefCell<Vec<String>>>) {
    let start = LauncherWindow::new().unwrap();
    let window = start.window();
    start.set_is_start(true);
    start.set_browses(true);
    start.set_screen_width(1280.0);
    start.set_screen_height(720.0);
    let app = |index| StartAppData {
        index,
        name: slint::format!("App {index}"),
        ..Default::default()
    };
    start.set_apps(list((0..100).map(app).collect()));
    start.on_app_activated(record!(log, "app {}", index));
    start.on_submit_pressed(record!(log, "result"));
    start.on_query_edited(record!(log, "query {}", text));
    start.on_escape_pressed(record!(log, "escape"));
    start.show().unwrap();
    start.invoke_focus_search();
    log.borrow_mut().clear();

    // Without a choice, Enter must not open an app the user cannot see.
    press(window, Key::Return);
    assert!(log.borrow().is_empty());
    // 6 columns and 4 rows fit here, so a page has 24 apps.
    for key in [
        Key::RightArrow,
        Key::RightArrow,
        Key::DownArrow,
        Key::PageDown,
        Key::LeftArrow,
    ] {
        press(window, key);
        press(window, Key::Return);
    }
    assert_eq!(
        *log.borrow(),
        ["app 0", "app 1", "app 7", "app 24", "app 23"]
    );
    log.borrow_mut().clear();

    // Favorites are a row above the first one, and leave room for 2 rows of apps.
    start.set_favorites(list(vec![app(40), app(50), app(60)]));
    start.invoke_reset_grid();
    for key in [
        Key::DownArrow,
        Key::RightArrow,
        Key::DownArrow,
        Key::RightArrow,
        Key::UpArrow,
        Key::RightArrow,
    ] {
        press(window, key);
        press(window, Key::Return);
    }
    assert_eq!(
        *log.borrow(),
        ["app 40", "app 50", "app 1", "app 2", "app 60", "app 0"]
    );
    log.borrow_mut().clear();

    // Tab leaves the search for the places on the left, and Esc still closes Start from there.
    start.set_places(list(vec![PlaceData::default(); 2]));
    start.on_place_opened(record!(log, "place {}", index));
    start.on_settings_requested(record!(log, "settings"));
    start.on_power_chosen(record!(log, "{:?}", action));
    let expected = ["place 0", "place 1", "settings", "Lock"];
    assert_eq!(walk(window, log, Key::Return, 4), expected);
    // The power menu opens in Start itself, and each entry needs a second press.
    assert!(walk(window, log, Key::Return, 1).is_empty());
    let expected = ["Sleep", "Restart", "ShutDown", "SignOut"];
    for action in expected {
        assert!(walk(window, log, Key::Return, 1).is_empty());
        press(window, Key::Return);
        assert_eq!(*log.borrow(), [action]);
    }
    // Esc closes the menu first, and only then Start.
    log.borrow_mut().clear();
    press(window, Key::Escape);
    assert!(log.borrow().is_empty());
    press(window, Key::Escape);
    assert_eq!(*log.borrow(), ["escape"]);
    // Opened again, nothing is confirmed anymore.
    log.borrow_mut().clear();
    press(window, Key::Return);
    press(window, Key::Tab);
    press(window, Key::Return);
    assert!(log.borrow().is_empty());
    log.borrow_mut().clear();
    start.invoke_focus_search();

    press(window, "n");
    start.set_browses(false);
    press(window, Key::Return);
    press(window, Key::Escape);
    assert_eq!(*log.borrow(), ["query n", "result", "escape"]);
}

#[test]
fn a_panel_reports_every_step_of_fading_or_none_without_animations() {
    // Slint has one platform for each thread, and tests run in threads of their own.
    slint::platform::set_platform(Box::new(Offscreen)).unwrap();
    let flyout = FlyoutWindow::new().unwrap();
    flyout.show().unwrap();
    let steps = Rc::new(RefCell::new(Vec::new()));
    let log = steps.clone();
    flyout.on_reveal_changed(move |step| log.borrow_mut().push(step));
    let wait = || {
        for _ in 0..30 {
            slint::platform::update_timers_and_animations();
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        std::mem::take(&mut *steps.borrow_mut())
    };

    flyout.set_shown(true);
    assert_eq!(flyout.get_reveal(), 0.0);
    let arriving = wait();
    assert!(arriving.len() > 3 && arriving.is_sorted(), "{arriving:?}");
    assert_eq!(arriving.last(), Some(&1.0));
    flyout.set_shown(false);
    assert_eq!(wait().last(), Some(&0.0));

    flyout.global::<ThemeTokens>().set_motion(false);
    flyout.set_shown(true);
    assert_eq!(flyout.get_reveal(), 1.0);
    flyout.set_shown(false);
    assert_eq!(flyout.get_reveal(), 0.0);
}
