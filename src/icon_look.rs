//! Redraws icons once in the style the user picked, so that a style costs nothing while the Dock
//! moves.

use crate::features::config::schema::IconStyle;
use crate::icon_scaling::paste;
use crate::os::traits::RgbaIcon;

type Rgb = [u8; 3];

const WHITE: Rgb = [255; 3];
/// Pictures are examined and cut in this size and drawn smaller afterwards.
const MASTER: u32 = 128;
/// Colors are counted in this many groups around the color wheel.
const HUES: usize = 12;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct IconLook {
    pub style: IconStyle,
    pub dark: bool,
    pub accent: Rgb,
}

/// What an icon shows, without the empty margin around it.
struct Picture {
    icon: RgbaIcon,
    /// It fills its square, so it can become the tile itself.
    is_tile: bool,
    /// From 0 to 1.
    light: f32,
    /// The most common strong color, if there is one.
    color: Option<Rgb>,
}

/// The surface under a picture, from top to bottom. Alpha counts as well.
#[derive(Clone, Copy)]
struct Plate {
    top: [u8; 4],
    bottom: [u8; 4],
    /// How bright the edge of the top is; it fades toward the bottom.
    rim: f32,
}

fn mix(from: Rgb, to: Rgb, share: f32) -> Rgb {
    [0, 1, 2].map(|at| {
        let (from, to) = (f32::from(from[at]), f32::from(to[at]));
        (from + (to - from) * share).round() as u8
    })
}

fn opaque([red, green, blue]: Rgb) -> [u8; 4] {
    [red, green, blue, 255]
}

/// From 0 to 1.
fn lightness(color: &[u8]) -> f32 {
    (299 * u32::from(color[0]) + 587 * u32::from(color[1]) + 114 * u32::from(color[2])) as f32
        / 255_000.0
}

/// The position on the color wheel from 0 to 1, and the strength of the color.
fn hue(color: &[u8]) -> (f32, f32) {
    let [red, green, blue] = [0, 1, 2].map(|at| f32::from(color[at]) / 255.0);
    let (most, least) = (red.max(green).max(blue), red.min(green).min(blue));
    let range = most - least;
    if range <= 0.0 {
        return (0.0, 0.0);
    }
    let sixth = if most == red {
        (green - blue) / range
    } else if most == green {
        (blue - red) / range + 2.0
    } else {
        (red - green) / range + 4.0
    };
    ((sixth / 6.0).rem_euclid(1.0), range)
}

/// The same color at full strength.
fn vivid(color: Rgb) -> Rgb {
    let most = color.into_iter().max().unwrap_or(0);
    let least = color.into_iter().min().unwrap_or(0);
    let range = f32::from(most - least).max(1.0);
    color.map(|channel| (f32::from(channel - least) / range * 225.0 + 20.0).round() as u8)
}

impl Picture {
    fn new(icon: &RgbaIcon) -> Self {
        let side = icon.width.min(icon.height);
        let alpha = |x: u32, y: u32| icon.data[((y * icon.width + x) * 4 + 3) as usize];
        let is_drawn = |x: u32, y: u32| alpha(x, y) > 100;
        let used = |line: &dyn Fn(u32) -> bool| {
            let first = (0..side).find(|at| line(*at)).unwrap_or(0);
            let last = (0..side).rev().find(|at| line(*at)).unwrap_or(side - 1);
            (first, last + 1 - first)
        };
        let (left, width) = used(&|x| (0..side).any(|y| is_drawn(x, y)));
        let (top, height) = used(&|y| (0..side).any(|x| is_drawn(x, y)));

        let mut hues = [[0.0_f32; 4]; HUES];
        let (mut light, mut drawn) = (0.0, 0.0_f32);
        for px in icon.data.chunks_exact(4).filter(|px| px[3] > 100) {
            light += lightness(px);
            drawn += 1.0;
            let (hue, strength) = hue(px);
            let group = &mut hues[(hue * HUES as f32) as usize % HUES];
            let weight = strength * strength;
            for (sum, channel) in group.iter_mut().zip(&px[..3]) {
                *sum += f32::from(*channel) * weight;
            }
            group[3] += weight;
        }
        let drawn = drawn.max(1.0);
        let strongest = hues.into_iter().max_by(|a, b| a[3].total_cmp(&b[3]));
        let color = strongest
            .filter(|group| group[3] > 0.03 * drawn)
            .map(|group| [0, 1, 2].map(|at| (group[at] / group[3]).round() as u8));

        // The middle of what is drawn, as a square.
        let size = width.max(height);
        let mut square = RgbaIcon {
            width: size,
            height: size,
            data: vec![0; (size * size * 4) as usize],
        };
        for y in 0..height {
            let from = (((top + y) * icon.width + left) * 4) as usize;
            let to = (((size - height) / 2 + y) * size + (size - width) / 2) as usize * 4;
            let length = width as usize * 4;
            square.data[to..to + length].copy_from_slice(&icon.data[from..from + length]);
        }
        Self {
            icon: square,
            is_tile: width.min(height) * 10 >= side * 8
                && drawn >= 0.93 * (width * height) as f32
                && width.abs_diff(height) * 12 <= side,
            light: light / drawn,
            color,
        }
    }

    /// The colors in the middle of the upper and the lower edge.
    fn edges(&self) -> [Rgb; 2] {
        let size = self.icon.width;
        [size / 16, size - 1 - size / 16].map(|y| {
            let at = ((y * size + size / 2) * 4) as usize;
            [0, 1, 2].map(|channel| self.icon.data[at + channel])
        })
    }
}

impl IconLook {
    /// `load` gets the sizes it has to return.
    pub fn draw(self, sizes: &[u32], load: impl FnOnce(&[u32]) -> Vec<RgbaIcon>) -> Vec<RgbaIcon> {
        if self.style == IconStyle::Original {
            return load(sizes);
        }
        let Some(icon) = load(&[MASTER]).pop().filter(|icon| icon.width > 0) else {
            return Vec::new();
        };
        let picture = Picture::new(&icon);
        let plate = self.plate(&picture);
        let icon = self.toned(picture.icon.clone());
        let fills = picture.is_tile && self.style != IconStyle::Glass;
        sizes
            .iter()
            .map(|size| self.on_plate(&icon, plate, fills, *size))
            .collect()
    }

    fn plate(self, picture: &Picture) -> Plate {
        let plate = |top, bottom, rim| Plate {
            top: opaque(top),
            bottom: opaque(bottom),
            rim,
        };
        match self.style {
            IconStyle::Glass if self.dark => Plate {
                top: [255, 255, 255, 84],
                bottom: [255, 255, 255, 30],
                rim: 0.75,
            },
            IconStyle::Glass => Plate {
                top: [255, 255, 255, 215],
                bottom: [255, 255, 255, 120],
                rim: 1.0,
            },
            IconStyle::Monochrome if self.dark => {
                plate([0x45, 0x47, 0x4e], [0x24, 0x25, 0x2a], 0.3)
            }
            IconStyle::Monochrome => plate(WHITE, [0xdc, 0xde, 0xe3], 1.0),
            IconStyle::Accent if self.dark => plate(
                mix(self.accent, [0; 3], 0.62),
                mix(self.accent, [0; 3], 0.8),
                0.3,
            ),
            IconStyle::Accent => plate(
                mix(self.accent, WHITE, 0.9),
                mix(self.accent, WHITE, 0.7),
                1.0,
            ),
            _ if picture.is_tile => {
                let [top, bottom] = picture.edges();
                plate(top, bottom, 0.35)
            }
            // A light picture needs a dark surface, everything else a light one.
            _ if picture.light > 0.85 => match picture.color {
                Some(color) => {
                    let color = vivid(color);
                    plate(mix(color, [0; 3], 0.25), mix(color, [0; 3], 0.5), 0.35)
                }
                None => plate([0x6b, 0x72, 0x80], [0x3b, 0x40, 0x4a], 0.35),
            },
            _ => match picture.color {
                Some(color) => {
                    let color = vivid(color);
                    plate(mix(WHITE, color, 0.06), mix(WHITE, color, 0.3), 1.0)
                }
                None => plate(WHITE, [0xdf, 0xe3, 0xea], 1.0),
            },
        }
    }

    /// Only the colors of the style.
    fn toned(self, mut icon: RgbaIcon) -> RgbaIcon {
        // From the darkest to the lightest tone, all of them well apart from the plate.
        let (shade, tint) = match (self.style, self.dark) {
            (IconStyle::Monochrome, true) => ([0x8c; 3], WHITE),
            (IconStyle::Monochrome, false) => ([0x16; 3], [0xb0; 3]),
            (IconStyle::Accent, true) => (self.accent, mix(self.accent, WHITE, 0.85)),
            (IconStyle::Accent, false) => (
                mix(self.accent, [0; 3], 0.45),
                mix(self.accent, WHITE, 0.35),
            ),
            _ => return icon,
        };
        for px in icon.data.chunks_exact_mut(4) {
            let color = mix(shade, tint, lightness(px));
            px[..3].copy_from_slice(&color);
        }
        icon
    }

    fn on_plate(self, icon: &RgbaIcon, plate: Plate, fills: bool, size: u32) -> RgbaIcon {
        let margin = match self.style {
            // A tile is a little larger than its new outline, which hides its old corners.
            _ if fills => 0.0,
            // The corners of a square picture have to fit into the circle.
            IconStyle::Circle => 0.21,
            _ => 0.17,
        };
        let inside = size - 2 * (size as f32 * margin).round() as u32;
        let picture = icon.resized(inside.max(1));
        let mut tile = RgbaIcon {
            width: size,
            height: size,
            data: Vec::with_capacity((size * size * 4) as usize),
        };
        for y in 0..size {
            let way = y as f32 / size as f32;
            let color = [0, 1, 2, 3].map(|at| {
                let (top, bottom) = (f32::from(plate.top[at]), f32::from(plate.bottom[at]));
                (top + (bottom - top) * way).round() as u8
            });
            for _ in 0..size {
                tile.data.extend(color);
            }
        }
        let place = (size - picture.width) / 2;
        paste(&mut tile, &picture, place, place);
        self.cut(&mut tile, plate.rim);
        tile
    }

    /// Gives a square its outline and the light on its edge.
    fn cut(self, tile: &mut RgbaIcon, rim: f32) {
        // A circle, or the shape between a circle and a square that phones use.
        let power = if self.style == IconStyle::Circle {
            2
        } else {
            5
        };
        let half = tile.width as f32 / 2.0;
        let rim_width = (tile.width as f32 / 44.0).max(1.0);
        for (index, px) in tile.data.chunks_exact_mut(4).enumerate() {
            let at = |position: u32| ((position as f32 + 0.5) / half - 1.0).abs();
            let (row, column) = (index as u32 / tile.width, index as u32 % tile.width);
            let (x, y) = (at(column), at(row));
            let slope = power as f32 * x.powi(power - 1).hypot(y.powi(power - 1));
            // In pixels, from the outline inward.
            let depth = (1.0 - x.powi(power) - y.powi(power)) * half / slope.max(0.001);
            let covered = (depth + 0.5).clamp(0.0, 1.0);
            let way = row as f32 / tile.width as f32;
            let light = (rim_width + 0.5 - depth).clamp(0.0, 1.0) * rim * (1.0 - way).powi(2);
            for channel in &mut px[..3] {
                let value = f32::from(*channel);
                *channel = (value + (255.0 - value) * light).round() as u8;
            }
            let alpha = f32::from(px[3]);
            px[3] = ((alpha + (255.0 - alpha) * light * 0.6) * covered).round() as u8;
        }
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

    /// A square of one color in the middle, as wide as `share` of the icon.
    fn drawn(style: IconStyle, dark: bool, color: Rgb, share: f32) -> RgbaIcon {
        let look = IconLook {
            style,
            dark,
            accent: [232, 105, 63],
        };
        let flat = |sizes: &[u32]| {
            let icon = |size: &u32| {
                let edge = (*size as f32 * (1.0 - share) / 2.0) as u32;
                let inside = |at: u32| (edge..size - edge).contains(&at);
                RgbaIcon {
                    width: *size,
                    height: *size,
                    data: (0..size * size)
                        .flat_map(|at| {
                            let covered = inside(at % size) && inside(at / size);
                            let [red, green, blue] = color;
                            [red, green, blue, if covered { 255 } else { 0 }]
                        })
                        .collect(),
                }
            };
            sizes.iter().map(icon).collect()
        };
        look.draw(&[50], flat).remove(0)
    }

    fn pixel(icon: &RgbaIcon, x: usize, y: usize) -> &[u8] {
        &icon.data[(y * icon.width as usize + x) * 4..][..4]
    }

    const RED: Rgb = [200, 0, 0];

    #[test]
    fn every_style_keeps_the_size_and_all_but_the_original_get_a_plate() {
        for style in IconStyle::ALL {
            for dark in [false, true] {
                let icon = drawn(style, dark, RED, 0.5);
                assert_eq!((icon.width, icon.height), (50, 50), "{style:?}");
                assert_eq!(icon.data.len(), 50 * 50 * 4);
                assert_eq!(pixel(&icon, 0, 0)[3], 0, "{style:?}");
                let has_plate = pixel(&icon, 25, 4)[3] > 0;
                assert_eq!(has_plate, style != IconStyle::Original, "{style:?}");
            }
        }
    }

    #[test]
    fn plates_take_the_color_of_the_picture_and_stay_apart_from_it() {
        // A light red under a red picture, which keeps its own color.
        let red = drawn(IconStyle::Rounded, true, RED, 0.5);
        let plate = pixel(&red, 25, 46);
        assert!(
            plate[0] > plate[1] + 40 && lightness(plate) > 0.7,
            "{plate:?}"
        );
        assert_eq!(pixel(&red, 25, 25), [200, 0, 0, 255]);
        // A dark one under a white picture.
        let white = drawn(IconStyle::Rounded, true, WHITE, 0.5);
        assert!(lightness(pixel(&white, 25, 46)) < 0.35);
        // A picture that is a tile already only gets the new outline.
        let tile = drawn(IconStyle::Rounded, true, RED, 1.0);
        assert_eq!(pixel(&tile, 25, 40), [200, 0, 0, 255]);
        assert_eq!(pixel(&tile, 0, 0)[3], 0);
    }

    #[test]
    fn tones_keep_the_picture_apart_from_its_plate() {
        for style in [IconStyle::Monochrome, IconStyle::Accent] {
            for dark in [false, true] {
                // The usual kind of picture for each theme.
                let color = if dark { [235; 3] } else { [40; 3] };
                let icon = drawn(style, dark, color, 0.5);
                let picture = lightness(pixel(&icon, 25, 25));
                let plate = lightness(pixel(&icon, 25, 5));
                assert!((picture - plate).abs() > 0.4, "{style:?} {dark}");
            }
        }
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
