use std::collections::HashSet;

use crate::features::calendar::relative_time;
use crate::os::traits::{RgbaIcon, SystemStatus};
use crate::os::windows::app_volume::AppVolume;
use crate::os::windows::device_lists::{ListKind, ListedDevice, Target};
use crate::os::windows::notifications::AppNotification;
use crate::os::windows::privacy::SensorUse;
use crate::os::windows::quick_controls::QuickState;
use crate::os::windows::tray_host::TrayIconView;
use crate::ui_bridge::status_vm::battery_icon;
use crate::ui_bridge::{physical_size, rgba_icon_to_slint_image};
use crate::{AppVolumeData, ListedData, NotificationData, QuickData, TrayItemData};

/// Many tray icons are plain white, made for a dark taskbar. Turns those dark on a light panel
/// and the other way around; icons with any color stay as they are.
fn readable_on(mut icon: RgbaIcon, dark: bool) -> RgbaIcon {
    let visible = || icon.data.chunks_exact(4).filter(|px| px[3] > 64);
    let is_gray = visible().all(|px| px[0].abs_diff(px[1]) < 16 && px[1].abs_diff(px[2]) < 16);
    let count = visible().count().max(1);
    let average = visible().map(|px| usize::from(px[1])).sum::<usize>() / count;
    if is_gray && (if dark { average < 70 } else { average > 185 }) {
        for px in icon.data.chunks_exact_mut(4) {
            px[..3]
                .iter_mut()
                .for_each(|channel| *channel = 255 - *channel);
        }
    }
    icon
}

pub fn tray_items(icons: &[TrayIconView], dark: bool, scale: f64) -> Vec<TrayItemData> {
    let size = physical_size(20.0, scale);
    icons
        .iter()
        .map(|icon| TrayItemData {
            // Some applications put several lines into their tooltip.
            tip: icon.tip.lines().collect::<Vec<_>>().join(" ").into(),
            icon: rgba_icon_to_slint_image(&readable_on(icon.image.resized(size), dark)),
        })
        .collect()
}

/// Position in the list, whether it is the first of its app, and how many follow folded away.
type Place = (usize, bool, usize);

/// Puts the notifications of one app together, the app with the newest one first. Of an app
/// that is not in `expanded`, only the newest one is shown.
fn group_by_app(apps: &[&str], expanded: &HashSet<String>) -> Vec<Place> {
    let mut groups: Vec<(&str, Vec<usize>)> = Vec::new();
    for (index, app) in apps.iter().enumerate() {
        match groups.iter_mut().find(|(known, _)| known == app) {
            Some((_, members)) => members.push(index),
            None => groups.push((app, vec![index])),
        }
    }
    groups
        .into_iter()
        .flat_map(|(app, members)| {
            let (shown, folded) = if expanded.contains(app) {
                (members.len(), 0)
            } else {
                (1, members.len() - 1)
            };
            members
                .into_iter()
                .take(shown)
                .enumerate()
                .map(move |(position, index)| (index, position == 0, folded))
        })
        .collect()
}

pub fn notification_items(
    notifications: &[AppNotification],
    expanded: &HashSet<String>,
    now: i64,
    scale: f64,
) -> Vec<NotificationData> {
    let size = physical_size(18.0, scale);
    let apps: Vec<&str> = notifications
        .iter()
        .map(|notification| notification.app_name.as_str())
        .collect();
    group_by_app(&apps, expanded)
        .into_iter()
        .map(|(index, starts_group, folded)| (&notifications[index], starts_group, folded))
        .map(|(notification, starts_group, folded)| NotificationData {
            // Only handed back to find the notification again.
            id: notification.id as i32,
            starts_group,
            folded: folded as i32,
            // An app with a single notification has nothing to fold.
            expanded: expanded.contains(&notification.app_name)
                && apps
                    .iter()
                    .filter(|app| **app == notification.app_name)
                    .count()
                    > 1,
            app: notification.app_name.as_str().into(),
            title: notification.title.as_str().into(),
            body: notification.body.as_str().into(),
            time: relative_time(now, notification.time).into(),
            has_icon: notification.icon.is_some(),
            icon: notification
                .icon
                .as_ref()
                .map(|icon| rgba_icon_to_slint_image(&icon.resized(size)))
                .unwrap_or_default(),
        })
        .collect()
}

pub fn quick_data(state: &QuickState, status: Option<&SystemStatus>) -> QuickData {
    let volume = status.and_then(|status| status.volume);
    let battery = status.and_then(|status| status.battery);
    let media = state.media.as_ref();
    QuickData {
        has_wifi: state.wifi.is_some(),
        wifi: state.wifi == Some(true),
        has_bluetooth: state.bluetooth.is_some(),
        bluetooth: state.bluetooth == Some(true),
        has_volume: volume.is_some(),
        volume: volume.map_or(0, |volume| (volume.level * 100.0).round() as i32),
        muted: volume.is_some_and(|volume| volume.muted),
        has_brightness: state.brightness.is_some(),
        brightness: state.brightness.map_or(0, i32::from),
        has_media: media.is_some(),
        media_title: media
            .map(|media| media.title.as_str())
            .unwrap_or_default()
            .into(),
        media_artist: media
            .map(|media| media.artist.as_str())
            .unwrap_or_default()
            .into(),
        media_playing: media.is_some_and(|media| media.playing),
        has_battery: battery.is_some(),
        battery: battery
            .map(|battery| {
                let state = if battery.charging { ", charging" } else { "" };
                format!("{}%{state}", battery.percent)
            })
            .unwrap_or_default()
            .into(),
        battery_glyph: battery
            .map(battery_icon)
            .map(String::from)
            .unwrap_or_default()
            .into(),
    }
}

pub fn app_volume_rows(apps: &[AppVolume]) -> Vec<AppVolumeData> {
    apps.iter()
        .map(|app| AppVolumeData {
            name: app.name.as_str().into(),
            volume: (app.volume.level * 100.0).round() as i32,
            muted: app.volume.muted,
        })
        .collect()
}

pub fn listed_items(devices: &[ListedDevice]) -> Vec<ListedData> {
    devices
        .iter()
        .map(|device| ListedData {
            name: device.name.as_str().into(),
            detail: device.detail.as_str().into(),
            glyph: String::from(device.glyph).into(),
            active: device.active,
            can_choose: !device.active && device.target != Target::Nothing,
        })
        .collect()
}

/// Title and hint for a list without entries.
pub fn empty_list_note(kind: ListKind, may_read: bool) -> (&'static str, &'static str) {
    match kind {
        ListKind::Wifi if !may_read => (
            "Windows hides the networks",
            "Turn on location access in Windows to see them.",
        ),
        ListKind::Wifi => ("Looking for networks", ""),
        ListKind::Bluetooth => ("No paired devices", "Pair one in Bluetooth settings."),
        ListKind::Sound => ("No speakers connected", ""),
    }
}

/// Name and target of the Windows settings below a list.
pub fn list_settings(kind: ListKind, may_read: bool) -> (&'static str, &'static str) {
    match kind {
        ListKind::Wifi if !may_read => ("Location settings", "ms-settings:privacy-location"),
        ListKind::Wifi => ("Wi-Fi settings", "ms-settings:network-wifi"),
        ListKind::Bluetooth => ("Bluetooth settings", "ms-settings:bluetooth"),
        ListKind::Sound => ("Sound settings", "ms-settings:sound"),
    }
}

pub fn speed_label(bytes_per_second: u64) -> String {
    match bytes_per_second {
        0..=999_999 => format!("{} KB/s", bytes_per_second / 1_000),
        _ => format!("{:.1} MB/s", bytes_per_second as f64 / 1_000_000.0),
    }
}

pub fn sensor_icons(sensors: SensorUse) -> String {
    [
        (sensors.microphone, '\u{e720}'),
        (sensors.camera, '\u{e722}'),
    ]
    .into_iter()
    .filter_map(|(used, glyph)| used.then_some(glyph))
    .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn notifications_are_grouped_by_app_and_older_ones_folded() {
        let apps = ["Mail", "Chat", "Mail", "Chat", "Chat", "Store"];
        let mut expanded = HashSet::new();
        assert_eq!(
            group_by_app(&apps, &expanded),
            [(0, true, 1), (1, true, 2), (5, true, 0)]
        );
        expanded.insert("Chat".to_string());
        assert_eq!(
            group_by_app(&apps, &expanded),
            [
                (0, true, 1),
                (1, true, 0),
                (3, false, 0),
                (4, false, 0),
                (5, true, 0)
            ]
        );
        assert!(group_by_app(&[], &expanded).is_empty());
    }

    #[test]
    fn speeds_switch_units_where_the_number_gets_long() {
        assert_eq!(speed_label(999), "0 KB/s");
        assert_eq!(speed_label(250_000), "250 KB/s");
        assert_eq!(speed_label(12_340_000), "12.3 MB/s");
    }

    #[test]
    fn only_colorless_icons_that_would_vanish_are_inverted() {
        let icon = |color: [u8; 4]| RgbaIcon {
            width: 1,
            height: 1,
            data: color.to_vec(),
        };
        let white = icon([250, 250, 250, 255]);
        assert_eq!(readable_on(white.clone(), false).data, [5, 5, 5, 255]);
        assert_eq!(readable_on(white.clone(), true), white);
        let black = icon([10, 10, 10, 255]);
        assert_eq!(readable_on(black.clone(), true).data, [245, 245, 245, 255]);
        let yellow = icon([255, 230, 90, 255]);
        assert_eq!(readable_on(yellow.clone(), false), yellow);
    }
}
