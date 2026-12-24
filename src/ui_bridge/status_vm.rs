use crate::os::traits::{Battery, Network, SystemStatus, Volume};

/// Network, volume, and battery glyphs from "Segoe MDL2 Assets", left to right.
pub fn status_icons(status: &SystemStatus) -> String {
    let network = match status.network {
        Network::Wifi => '\u{e701}',
        Network::Wired => '\u{e839}',
        Network::Offline => '\u{f384}',
    };
    [
        Some(network),
        status.volume.map(volume_icon),
        status.battery.map(battery_icon),
    ]
    .into_iter()
    .flatten()
    .map(String::from)
    .collect()
}

pub fn battery_label(status: &SystemStatus) -> String {
    status
        .battery
        .map(|battery| format!("{}%", battery.percent))
        .unwrap_or_default()
}

fn volume_icon(volume: Volume) -> char {
    match volume.level {
        _ if volume.muted => '\u{e74f}',
        level if level <= 0.0 => '\u{e992}',
        level if level < 0.34 => '\u{e993}',
        level if level < 0.67 => '\u{e994}',
        _ => '\u{e995}',
    }
}

pub fn battery_icon(battery: Battery) -> char {
    // The ten partial levels are consecutive; "full" was added to the font separately.
    let level = u32::from(battery.percent.min(100)) / 10;
    let glyph = match (battery.charging, level) {
        (false, 10) => 0xe83f,
        (false, level) => 0xe850 + level,
        (true, 10) => 0xea93,
        (true, 9) => 0xe83e,
        (true, level) => 0xe85a + level,
    };
    char::from_u32(glyph).unwrap_or(' ')
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn status_glyphs_follow_level_charging_and_missing_devices() {
        let battery = |percent, charging| battery_icon(Battery { percent, charging });
        assert_eq!(battery(0, false), '\u{e850}');
        assert_eq!(battery(99, false), '\u{e859}');
        assert_eq!(battery(100, false), '\u{e83f}');
        assert_eq!(battery(85, true), '\u{e862}');
        assert_eq!(battery(95, true), '\u{e83e}');

        let desktop = SystemStatus {
            network: Network::Wired,
            volume: None,
            battery: None,
        };
        assert_eq!(status_icons(&desktop), "\u{e839}");
        assert_eq!(battery_label(&desktop), "");
        assert_eq!(
            volume_icon(Volume {
                level: 0.9,
                muted: true
            }),
            '\u{e74f}'
        );
    }
}
