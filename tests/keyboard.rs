//! Every control has to work without a mouse. Drives the real windows with key events, without
//! showing them.

use std::cell::RefCell;
use std::rc::Rc;

use quayra::ui_bridge::update_rows;
use quayra::{
    FlyoutPage, FlyoutWindow, NotificationData, QuickData, SettingsItemData, SettingsToggle,
    SettingsToggleData, SettingsWindow, ShortcutData, TrayItemData,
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
}

fn settings(log: &Rc<RefCell<Vec<String>>>) {
    let settings = SettingsWindow::new().unwrap();
    let window = settings.window();
    settings.show().unwrap();
    window.set_size(slint::PhysicalSize::new(980, 720));
    settings.on_page_opened(record!(log, "page {}", page));
    settings.on_toggled(record!(log, "{:?} {}", id, checked));
    settings.on_item_moved(record!(log, "item {} to {}", item, position));
    settings.on_size_edited(record!(log, "size {} {}", which, value));
    settings.on_edit_config(record!(log, "config"));

    let pages: Vec<String> = (0..6).map(|page| format!("page {page}")).collect();
    assert_eq!(walk(window, log, Key::Return, 6), pages);

    let toggle = |id, checked| SettingsToggleData {
        id,
        checked,
        ..Default::default()
    };
    // The navigation keeps the focus, so Tab goes on from its last entry.
    settings.set_page(0);
    let themes = walk(window, log, Key::Return, 2);
    assert_eq!(themes, ["DarkMode false", "DarkMode true"]);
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

    settings.set_page(1);
    settings.set_icon_size(44);
    settings.set_magnified_size(60);
    settings.set_edge_margin(10);
    let start_over = |stops| {
        // Back to the last entry of the navigation.
        for _ in 0..stops {
            press(window, Key::Backtab);
        }
    };
    start_over(1);
    for _ in 0..6 {
        press(window, Key::Tab);
    }
    let sizes = walk(window, log, Key::RightArrow, 3);
    assert_eq!(sizes, ["size 0 45", "size 1 61", "size 2 12"]);

    settings.set_page(2);
    settings.set_items(list(vec![SettingsItemData {
        position: 1,
        ..Default::default()
    }]));
    for _ in 0..6 {
        press(window, Key::Tab);
    }
    press(window, Key::Tab);
    log.borrow_mut().clear();
    press(window, Key::RightArrow);
    press(window, Key::LeftArrow);
    assert_eq!(*log.borrow(), ["item 0 to 2", "item 0 to 0"]);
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
    flyout.on_notification_opened(record!(log, "open {}", index));
    flyout.on_notification_dismissed(record!(log, "dismiss {}", index));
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
        has_media: true,
        ..Default::default()
    });
    open(FlyoutPage::Controls);
    let expected = [
        "Wifi",
        "Bluetooth",
        "DarkMode",
        "Screenshot",
        "Previous",
        "PlayPause",
        "Next",
        "Settings",
        "Power",
    ];
    assert_eq!(walk(window, log, Key::Space, 9), expected);

    flyout.set_notifications(list(vec![NotificationData::default()]));
    open(FlyoutPage::Notifications);
    let expected = ["month -1", "month 1", "clear", "open 0", "dismiss 0"];
    assert_eq!(walk(window, log, Key::Return, 5), expected);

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
