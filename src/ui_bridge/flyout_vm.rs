use slint::ModelRc;

use crate::features::calendar::relative_time;
use crate::os::traits::{RgbaIcon, SystemStatus};
use crate::os::windows::notifications::AppNotification;
use crate::os::windows::privacy::SensorUse;
use crate::os::windows::quick_controls::QuickState;
use crate::os::windows::tray_host::TrayIconView;
use crate::ui_bridge::status_vm::battery_icon;
use crate::ui_bridge::{physical_size, rgba_icon_to_slint_image};
use crate::{NotificationData, QuickData, TrayItemData};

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

pub fn tray_items(icons: &[TrayIconView], dark: bool, scale: f64) -> ModelRc<TrayItemData> {
    let size = physical_size(20.0, scale);
    let rows: Vec<TrayItemData> = icons
        .iter()
        .map(|icon| TrayItemData {
            // Some applications put several lines into their tooltip.
            tip: icon.tip.lines().collect::<Vec<_>>().join(" ").into(),
            icon: rgba_icon_to_slint_image(&readable_on(icon.image.resized(size), dark)),
        })
        .collect();
    ModelRc::from(rows.as_slice())
}

pub fn notification_items(
    notifications: &[AppNotification],
    now: i64,
    scale: f64,
) -> ModelRc<NotificationData> {
    let size = physical_size(24.0, scale);
    let rows: Vec<NotificationData> = notifications
        .iter()
        .map(|notification| NotificationData {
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
        .collect();
    ModelRc::from(rows.as_slice())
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
                let state = if battery.charging {
                    ", mengisi daya"
                } else {
                    ""
                };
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
