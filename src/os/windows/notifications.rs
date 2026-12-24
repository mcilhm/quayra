//! Reads and dismisses the notifications Windows keeps in its notification center.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::mpsc::{channel, Sender};
use std::time::Duration;

use windows::core::{Result, HSTRING};
use windows::Foundation::TypedEventHandler;
use windows::Win32::Storage::FileSystem::{
    FindFirstChangeNotificationW, FindNextChangeNotification, FILE_NOTIFY_CHANGE_LAST_WRITE,
    FILE_NOTIFY_CHANGE_SIZE,
};
use windows::Win32::System::Com::{CoInitializeEx, COINIT_MULTITHREADED};
use windows::Win32::System::Threading::{WaitForSingleObject, INFINITE};
use windows::UI::Notifications::Management::{
    UserNotificationListener, UserNotificationListenerAccessStatus,
};
use windows::UI::Notifications::{KnownNotificationBindings, NotificationKinds, UserNotification};

use super::icons::packaged_icon;
use crate::os::traits::RgbaIcon;

const MAX_NOTIFICATIONS: usize = 50;
/// Enough for 24 logical pixels on a 250 % display without keeping 256 px originals.
const ICON_SIZE: u32 = 60;
/// Windows writes several times for one notification.
const SETTLE_TIME: Duration = Duration::from_millis(400);
/// Seconds between the Windows epoch (1601) and the Unix epoch.
const UNIX_EPOCH_OFFSET: i64 = 11_644_473_600;

#[derive(Clone, Debug)]
pub struct AppNotification {
    pub id: u32,
    pub app_id: String,
    pub app_name: String,
    pub title: String,
    pub body: String,
    /// Unix time in seconds.
    pub time: i64,
    pub icon: Option<RgbaIcon>,
}

enum Request {
    Refresh,
    Dismiss(u32),
    DismissAll,
}

pub struct NotificationCenter(Sender<Request>);

impl NotificationCenter {
    /// Calls `changed` from a worker thread with the newest first, once now and after every
    /// change. `None` means Windows does not allow reading them.
    pub fn start(changed: fn(Option<Vec<AppNotification>>)) -> Self {
        let (sender, requests) = channel();
        let own = sender.clone();
        std::thread::spawn(move || {
            unsafe {
                let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            }
            let Some(listener) = connect() else {
                changed(None);
                return;
            };
            watch(&listener, own);
            let mut icons = HashMap::new();
            changed(read(&listener, &mut icons).ok());
            while let Ok(request) = requests.recv() {
                let _ = match request {
                    Request::Dismiss(id) => listener.RemoveNotification(id),
                    Request::DismissAll => listener.ClearNotifications(),
                    Request::Refresh => {
                        std::thread::sleep(SETTLE_TIME);
                        Ok(())
                    }
                };
                // One reading answers every refresh that queued up meanwhile.
                for queued in requests.try_iter() {
                    if let Request::Dismiss(id) = queued {
                        let _ = listener.RemoveNotification(id);
                    }
                }
                changed(read(&listener, &mut icons).ok());
            }
        });
        Self(sender)
    }

    pub fn dismiss(&self, id: u32) {
        let _ = self.0.send(Request::Dismiss(id));
    }

    pub fn dismiss_all(&self) {
        let _ = self.0.send(Request::DismissAll);
    }
}

fn connect() -> Option<UserNotificationListener> {
    let listener = UserNotificationListener::Current().ok()?;
    let status = listener.RequestAccessAsync().ok()?.get().ok()?;
    (status == UserNotificationListenerAccessStatus::Allowed).then_some(listener)
}

fn watch(listener: &UserNotificationListener, sender: Sender<Request>) {
    let events = sender.clone();
    let registered = listener.NotificationChanged(&TypedEventHandler::new(move |_, _| {
        let _ = events.send(Request::Refresh);
        Ok(())
    }));
    if registered.is_ok() {
        return;
    }
    // Windows only sends that event to packaged apps. Its database changes at the same time.
    let Some(folder) = std::env::var_os("LOCALAPPDATA")
        .map(|local| PathBuf::from(local).join("Microsoft/Windows/Notifications"))
    else {
        return;
    };
    std::thread::spawn(move || {
        let changes = unsafe {
            FindFirstChangeNotificationW(
                &HSTRING::from(folder.as_path()),
                false,
                FILE_NOTIFY_CHANGE_LAST_WRITE | FILE_NOTIFY_CHANGE_SIZE,
            )
        };
        let Ok(changes) = changes else { return };
        loop {
            unsafe { WaitForSingleObject(changes, INFINITE) };
            if sender.send(Request::Refresh).is_err()
                || unsafe { FindNextChangeNotification(changes) }.is_err()
            {
                return;
            }
            std::thread::sleep(SETTLE_TIME);
        }
    });
}

fn read(
    listener: &UserNotificationListener,
    icons: &mut HashMap<String, Option<RgbaIcon>>,
) -> Result<Vec<AppNotification>> {
    let all = listener
        .GetNotificationsAsync(NotificationKinds::Toast)?
        .get()?;
    let mut list: Vec<AppNotification> = all
        .into_iter()
        .filter_map(|notification| describe(&notification).ok())
        .filter(|notification| !(notification.title.is_empty() && notification.body.is_empty()))
        .collect();
    list.sort_by_key(|notification| std::cmp::Reverse(notification.time));
    list.truncate(MAX_NOTIFICATIONS);
    for notification in &mut list {
        notification.icon = icons
            .entry(notification.app_id.clone())
            .or_insert_with(|| Some(packaged_icon(&notification.app_id)?.resized(ICON_SIZE)))
            .clone();
    }
    Ok(list)
}

fn describe(notification: &UserNotification) -> Result<AppNotification> {
    let texts = notification
        .Notification()?
        .Visual()?
        .GetBinding(&KnownNotificationBindings::ToastGeneric()?)?
        .GetTextElements()?;
    let mut lines = texts
        .into_iter()
        .filter_map(|text| Some(text.Text().ok()?.to_string().trim().to_string()))
        .filter(|line| !line.is_empty());
    // Some system notifications have no application behind them.
    let app = notification.AppInfo().ok();
    let name = |app: &windows::ApplicationModel::AppInfo| {
        Some(app.DisplayInfo().ok()?.DisplayName().ok()?.to_string())
    };
    Ok(AppNotification {
        id: notification.Id()?,
        app_name: app.as_ref().and_then(name).unwrap_or("Windows".to_string()),
        app_id: app
            .and_then(|app| Some(app.AppUserModelId().ok()?.to_string()))
            .unwrap_or_default(),
        title: lines.next().unwrap_or_default(),
        body: lines.collect::<Vec<_>>().join("\n"),
        time: notification.CreationTime()?.UniversalTime / 10_000_000 - UNIX_EPOCH_OFFSET,
        icon: None,
    })
}
