//! Redraws icons once in the style the user picked, so that a style costs nothing while the Dock
//! moves.

use crate::features::config::schema::IconStyle;
use crate::icon_scaling::{paste, plate};
use crate::os::traits::RgbaIcon;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct IconLook {
    pub style: IconStyle,
    pub dark: bool,
    pub accent: [u8; 3],
}

impl IconLook {
    /// `load` gets the sizes of the pictures alone, which are smaller on a plate.
    pub fn draw(self, sizes: &[u32], load: impl FnOnce(&[u32]) -> Vec<RgbaIcon>) -> Vec<RgbaIcon> {
        let pictures: Vec<u32> = sizes
            .iter()
            .map(|size| size - 2 * self.margin(*size))
            .collect();
        load(&pictures)
            .into_iter()
            .zip(sizes)
            .map(|(icon, size)| self.on_plate(self.toned(icon), *size))
            .collect()
    }

    /// Only the colors of the style, for places that draw the plate themselves.
    pub fn toned(self, mut icon: RgbaIcon) -> RgbaIcon {
        for px in icon.data.chunks_exact_mut(4) {
            let light = (299 * u32::from(px[0]) + 587 * u32::from(px[1]) + 114 * u32::from(px[2]))
                as f32
                / 255_000.0;
            match self.style {
                IconStyle::Monochrome => px[..3].fill((light * 255.0).round() as u8),
                // From a dark shade over the accent itself to white, so shapes stay readable.
                IconStyle::Accent => {
                    for (channel, accent) in px.iter_mut().zip(self.accent) {
                        let accent = f32::from(accent);
                        let value = if light < 0.5 {
                            accent * (0.3 + 1.4 * light)
                        } else {
                            accent + (255.0 - accent) * (2.0 * light - 1.0)
                        };
                        *channel = value.round() as u8;
                    }
                }
                IconStyle::Original | IconStyle::Rounded | IconStyle::Circle => return icon,
            }
        }
        icon
    }

    fn margin(self, size: u32) -> u32 {
        let share = match self.style {
            IconStyle::Rounded => 0.16,
            // The corners of a square picture have to fit into the circle.
            IconStyle::Circle => 0.2,
            IconStyle::Original | IconStyle::Monochrome | IconStyle::Accent => 0.0,
        };
        (size as f32 * share).round() as u32
    }

    fn on_plate(self, icon: RgbaIcon, size: u32) -> RgbaIcon {
        let corner = match self.style {
            IconStyle::Rounded => size as f32 * 0.24,
            IconStyle::Circle => size as f32 / 2.0,
            IconStyle::Original | IconStyle::Monochrome | IconStyle::Accent => return icon,
        };
        let (fill, border) = if self.dark {
            ([0x34, 0x35, 0x3a, 255], [0x4b, 0x4c, 0x53, 255])
        } else {
            ([255, 255, 255, 255], [0xd3, 0xd0, 0xca, 255])
        };
        let mut tile = plate(size, corner, border);
        let inside = size.saturating_sub(2);
        paste(&mut tile, &plate(inside, corner - 1.0, fill), 1, 1);
        let margin = size.saturating_sub(icon.width) / 2;
        paste(&mut tile, &icon, margin, margin);
        tile
    }
}

/// The Windows logo in whole pixels, with the margin that app icons have.
pub fn start_logo(size: u32) -> RgbaIcon {
    let gap = (size / 20).max(1);
    // Even with an even size, so both sides get the same margin.
    let gap = gap + (size + gap) % 2;
    let square = ((size as f32 * 0.72) as u32).saturating_sub(gap) / 2;
    let first = (size - 2 * square - gap) / 2;
    let second = first + square + gap;
    let inside =
        |at: u32| (first..first + square).contains(&at) || (second..second + square).contains(&at);
    RgbaIcon {
        width: size,
        height: size,
        data: (0..size * size)
            .flat_map(|at| {
                let covered = inside(at % size) && inside(at / size);
                [0x0a, 0x7c, 0xd8, if covered { 255 } else { 0 }]
            })
            .collect(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn drawn(style: IconStyle, color: [u8; 4]) -> RgbaIcon {
        let look = IconLook {
            style,
            dark: true,
            accent: [232, 105, 63],
        };
        let flat = |sizes: &[u32]| {
            let icon = |size: &u32| RgbaIcon {
                width: *size,
                height: *size,
                data: color.repeat((size * size) as usize),
            };
            sizes.iter().map(icon).collect()
        };
        look.draw(&[50], flat).remove(0)
    }

    fn pixel(icon: &RgbaIcon, x: usize, y: usize) -> &[u8] {
        &icon.data[(y * icon.width as usize + x) * 4..][..4]
    }

    #[test]
    fn every_style_keeps_the_size_and_only_plates_have_clear_corners() {
        let red = [200, 0, 0, 255];
        for style in IconStyle::ALL {
            let icon = drawn(style, red);
            assert_eq!((icon.width, icon.height), (50, 50), "{style:?}");
            assert_eq!(icon.data.len(), 50 * 50 * 4);
            let has_plate = matches!(style, IconStyle::Rounded | IconStyle::Circle);
            assert_eq!(pixel(&icon, 0, 0)[3] == 0, has_plate, "{style:?}");
        }
        assert_eq!(pixel(&drawn(IconStyle::Original, red), 25, 25), red);
        assert_eq!(pixel(&drawn(IconStyle::Circle, red), 25, 25), red);
        let plate = drawn(IconStyle::Rounded, red);
        assert_eq!(pixel(&plate, 25, 4), [0x34, 0x35, 0x3a, 255]);
    }

    #[test]
    fn tones_keep_light_and_dark_apart() {
        let gray = drawn(IconStyle::Monochrome, [200, 0, 0, 90]);
        assert_eq!(pixel(&gray, 9, 9), [60, 60, 60, 90]);
        let white = drawn(IconStyle::Accent, [255, 255, 255, 255]);
        assert_eq!(pixel(&white, 9, 9), [255, 255, 255, 255]);
        let black = drawn(IconStyle::Accent, [0, 0, 0, 255]);
        assert_eq!(pixel(&black, 9, 9), [70, 32, 19, 255]);
    }

    #[test]
    fn the_start_logo_is_symmetric_at_every_size() {
        for size in 1..=130 {
            let logo = start_logo(size);
            let last = size as usize - 1;
            for x in 0..=last {
                let middle = size as usize / 3;
                let (left, right) = (pixel(&logo, x, middle), pixel(&logo, last - x, middle));
                assert_eq!(left, right, "{size}");
            }
        }
    }
}
