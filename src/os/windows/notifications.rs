//! Reads and dismisses the notifications Windows keeps in its notification center.

use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::PathBuf;
use std::sync::mpsc::{channel, Sender};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use windows::core::Result;
use windows::Foundation::TypedEventHandler;
use windows::Win32::Foundation::E_ACCESSDENIED;
use windows::Win32::System::Com::{CoInitializeEx, COINIT_MULTITHREADED};
use windows::UI::Notifications::Management::{
    UserNotificationListener, UserNotificationListenerAccessStatus,
};
use windows::UI::Notifications::{KnownNotificationBindings, NotificationKinds, UserNotification};

use super::icons::packaged_icon;
use super::process::executable_key;
use super::toast;
use super::window_tasks::program_of_app;
use crate::brand_icon::brand_icon;
use crate::os::traits::RgbaIcon;

const MAX_NOTIFICATIONS: usize = 50;
/// Enough for 24 logical pixels on a 250 % display without keeping 256 px originals.
const ICON_SIZE: u32 = 60;
/// Windows writes several times for one notification.
const SETTLE_TIME: Duration = Duration::from_millis(400);
/// A look at the files takes less than a tenth of a millisecond.
const LOOK_INTERVAL: Duration = Duration::from_secs(1);
/// Seconds between the Windows epoch (1601) and the Unix epoch.
const UNIX_EPOCH_OFFSET: i64 = 11_644_473_600;

#[derive(Clone, Debug)]
pub struct AppNotification {
    pub id: u32,
    pub app_id: String,
    pub app_name: String,
    /// What the Dock knows the app by: the id of a Store app, or the name of the program.
    pub app_key: Option<String>,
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

/// Id and time. An app can replace a notification with a new one that has the same id.
type Dismissed = HashSet<(u32, i64)>;

pub struct NotificationCenter {
    requests: Sender<Request>,
    /// What the user dismissed and Windows may still list.
    dismissed: Arc<Mutex<Dismissed>>,
}

impl NotificationCenter {
    /// Calls `changed` from a worker thread with the newest first, once now and after every
    /// change. `None` means Windows does not allow reading them.
    pub fn start(changed: fn(Option<Vec<AppNotification>>)) -> Self {
        let (sender, requests) = channel();
        let own = sender.clone();
        let dismissed: Arc<Mutex<Dismissed>> = Arc::default();
        let hidden = dismissed.clone();
        std::thread::spawn(move || {
            unsafe {
                let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            }
            let Some(listener) = connect() else {
                changed(None);
                return;
            };
            watch(&listener, own);
            let mut apps = HashMap::new();
            changed(read(&listener, &mut apps).ok());
            let handle = |request| {
                let _ = match request {
                    Request::Dismiss(id) => listener.RemoveNotification(id),
                    Request::DismissAll => listener.ClearNotifications(),
                    Request::Refresh => Ok(()),
                };
            };
            while let Ok(request) = requests.recv() {
                if matches!(request, Request::Refresh) {
                    std::thread::sleep(SETTLE_TIME);
                }
                handle(request);
                // One reading answers everything that queued up meanwhile.
                requests.try_iter().for_each(handle);
                // After any other error the last list stays, instead of an empty panel.
                match read(&listener, &mut apps) {
                    Ok(mut list) => {
                        let left = hide_dismissed(&mut list, &mut hidden.lock().unwrap());
                        changed(Some(list));
                        for id in left {
                            let _ = listener.RemoveNotification(id);
                        }
                    }
                    Err(error) if error.code() == E_ACCESSDENIED => changed(None),
                    Err(_) => {}
                }
            }
        });
        Self {
            requests: sender,
            dismissed,
        }
    }

    pub fn dismiss(&self, notification: &AppNotification) {
        self.hide(std::slice::from_ref(notification));
        let _ = self.requests.send(Request::Dismiss(notification.id));
    }

    /// `shown` is what the user saw when clearing the list.
    pub fn dismiss_all(&self, shown: &[AppNotification]) {
        self.hide(shown);
        let _ = self.requests.send(Request::DismissAll);
    }

    fn hide(&self, notifications: &[AppNotification]) {
        let gone = notifications.iter().map(|item| (item.id, item.time));
        self.dismissed.lock().unwrap().extend(gone);
    }
}

/// Takes out what the user dismissed, and returns the ids that Windows still has to remove.
/// Reading takes up to a second, so a list can be older than the click that cleared it.
fn hide_dismissed(list: &mut Vec<AppNotification>, dismissed: &mut Dismissed) -> Vec<u32> {
    let listed: Dismissed = list.iter().map(|item| (item.id, item.time)).collect();
    dismissed.retain(|gone| listed.contains(gone));
    list.retain(|item| !dismissed.contains(&(item.id, item.time)));
    dismissed.iter().map(|(id, _)| *id).collect()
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
    // Windows only sends that event to packaged apps, but it writes to its database at the same
    // time. It keeps the files open, so a watch on the folder would hear of that much too late.
    let Some(folder) = std::env::var_os("LOCALAPPDATA")
        .map(|local| PathBuf::from(local).join("Microsoft/Windows/Notifications"))
    else {
        return;
    };
    let files = ["wpndatabase.db", "wpndatabase.db-wal"].map(|name| folder.join(name));
    let look = move || {
        files.each_ref().map(|file| {
            let file = fs::metadata(file).ok()?;
            Some((file.len(), file.modified().ok()?))
        })
    };
    let mut last = look();
    std::thread::spawn(move || loop {
        std::thread::sleep(LOOK_INTERVAL);
        let now = look();
        if now != last {
            last = now;
            if sender.send(Request::Refresh).is_err() {
                return;
            }
        }
    });
}

/// The icon and the key of an app, which take a while to find out.
type AppLook = (Option<RgbaIcon>, Option<String>);

fn app_look(app_id: &str) -> AppLook {
    let icon = if toast::is_own(app_id) {
        Some(brand_icon(true, ICON_SIZE))
    } else {
        packaged_icon(app_id).map(|icon| icon.resized(ICON_SIZE))
    };
    let key = if app_id.contains('!') {
        Some(app_id.to_lowercase())
    } else {
        program_of_app(app_id).and_then(|program| executable_key(&program))
    };
    (icon, key)
}

fn read(
    listener: &UserNotificationListener,
    apps: &mut HashMap<String, AppLook>,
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
        (notification.icon, notification.app_key) = apps
            .entry(notification.app_id.clone())
            .or_insert_with(|| app_look(&notification.app_id))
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
        app_key: None,
        icon: None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_late_list_does_not_bring_back_what_was_dismissed() {
        let list = |items: &[(u32, i64)]| -> Vec<AppNotification> {
            let item = |(id, time): &(u32, i64)| AppNotification {
                id: *id,
                app_id: String::new(),
                app_name: String::new(),
                app_key: None,
                title: String::new(),
                body: String::new(),
                time: *time,
                icon: None,
            };
            items.iter().map(item).collect()
        };
        let ids = |list: &[AppNotification]| list.iter().map(|item| item.id).collect::<Vec<_>>();
        let mut dismissed = Dismissed::from([(1, 10), (2, 20)]);

        // Read before the click, with one that arrived in between.
        let mut late = list(&[(1, 10), (2, 20), (3, 30)]);
        let mut left = hide_dismissed(&mut late, &mut dismissed);
        left.sort_unstable();
        assert_eq!((ids(&late), left), (vec![3], vec![1, 2]));

        // Windows kept one of them.
        let mut next = list(&[(2, 20), (3, 30)]);
        let left = hide_dismissed(&mut next, &mut dismissed);
        assert_eq!((ids(&next), left), (vec![3], vec![2]));

        // A new notification in the place of an old one is news.
        let mut replaced = list(&[(2, 99)]);
        assert!(hide_dismissed(&mut replaced, &mut dismissed).is_empty());
        assert_eq!(ids(&replaced), [2]);
        assert!(dismissed.is_empty());
    }
}
