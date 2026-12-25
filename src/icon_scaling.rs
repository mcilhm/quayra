//! Resizes icons once, in high quality, so the renderer never has to stretch them.

use crate::os::traits::RgbaIcon;

const LANCZOS_LOBES: f32 = 3.0;

fn lanczos(x: f32) -> f32 {
    if x == 0.0 {
        return 1.0;
    }
    if x.abs() >= LANCZOS_LOBES {
        return 0.0;
    }
    let x = x * std::f32::consts::PI;
    LANCZOS_LOBES * x.sin() * (x / LANCZOS_LOBES).sin() / (x * x)
}

/// For each target pixel: the first source pixel and the weights from there on.
fn weights(source: usize, target: usize) -> Vec<(usize, Vec<f32>)> {
    let ratio = source as f32 / target as f32;
    // When shrinking, the filter widens so every source pixel contributes.
    let stretch = ratio.max(1.0);
    (0..target)
        .map(|index| {
            let center = (index as f32 + 0.5) * ratio;
            let reach = LANCZOS_LOBES * stretch;
            let first = (center - reach).floor().max(0.0) as usize;
            let last = ((center + reach).ceil() as usize).min(source);
            let mut row: Vec<f32> = (first..last)
                .map(|pixel| lanczos((pixel as f32 + 0.5 - center) / stretch))
                .collect();
            let sum: f32 = row.iter().sum();
            row.iter_mut().for_each(|weight| *weight /= sum);
            (first, row)
        })
        .collect()
}

#[inline]
fn add(sum: &mut [f32; 4], pixel: &[f32; 4], weight: f32) {
    sum[0] += pixel[0] * weight;
    sum[1] += pixel[1] * weight;
    sum[2] += pixel[2] * weight;
    sum[3] += pixel[3] * weight;
}

impl RgbaIcon {
    /// A square copy with `size` pixels per side.
    pub fn resized(&self, size: u32) -> RgbaIcon {
        if (self.width, self.height) == (size, size) || self.width == 0 || self.height == 0 {
            return self.clone();
        }
        let (width, height, target) = (self.width as usize, self.height as usize, size as usize);
        // Transparent pixels must not bleed their hidden color into the edges.
        let premultiplied: Vec<[f32; 4]> = self
            .data
            .chunks_exact(4)
            .map(|px| {
                let alpha = f32::from(px[3]) / 255.0;
                [
                    f32::from(px[0]) * alpha,
                    f32::from(px[1]) * alpha,
                    f32::from(px[2]) * alpha,
                    f32::from(px[3]),
                ]
            })
            .collect();

        let columns = weights(width, target);
        let mut narrowed = Vec::with_capacity(target * height);
        for line in premultiplied.chunks_exact(width) {
            for (first, row) in &columns {
                let mut sum = [0.0; 4];
                for (pixel, weight) in line[*first..].iter().zip(row) {
                    add(&mut sum, pixel, *weight);
                }
                narrowed.push(sum);
            }
        }
        let mut data = Vec::with_capacity(target * target * 4);
        for (first, row) in &weights(height, target) {
            // Whole lines at a time, in the order they lie in memory.
            let mut line = vec![[0.0; 4]; target];
            for (source, weight) in narrowed[first * target..].chunks_exact(target).zip(row) {
                for (sum, pixel) in line.iter_mut().zip(source) {
                    add(sum, pixel, *weight);
                }
            }
            for [r, g, b, a] in line {
                let alpha = a.clamp(0.0, 255.0);
                let restore = if alpha > 0.0 { 255.0 / alpha } else { 0.0 };
                for channel in [r * restore, g * restore, b * restore, alpha] {
                    data.push(channel.round().clamp(0.0, 255.0) as u8);
                }
            }
        }
        RgbaIcon {
            width: size,
            height: size,
            data,
        }
    }
}

/// A image for a Dock folder: up to four of its icons on a rounded plate.
pub fn folder_icon(icons: &[RgbaIcon]) -> RgbaIcon {
    const SIZE: usize = 256;
    const CORNER: f32 = 48.0;
    const ICON: usize = 96;
    const PLACES: [usize; 2] = [24, 136];
    let mut data = Vec::with_capacity(SIZE * SIZE * 4);
    for y in 0..SIZE {
        for x in 0..SIZE {
            // Distance into the corner circle, zero along the straight edges.
            let inset = |at: usize| {
                let at = at as f32 + 0.5;
                (CORNER - at).max(at - (SIZE as f32 - CORNER)).max(0.0)
            };
            let edge = CORNER - inset(x).hypot(inset(y));
            let alpha = 72.0 * (edge + 0.5).clamp(0.0, 1.0);
            data.extend([128, 128, 128, alpha as u8]);
        }
    }
    for (index, icon) in icons.iter().take(4).enumerate() {
        let icon = icon.resized(ICON as u32);
        let (left, top) = (PLACES[index % 2], PLACES[index / 2]);
        for (row, line) in icon.data.chunks_exact(ICON * 4).enumerate() {
            for (column, px) in line.chunks_exact(4).enumerate() {
                let at = ((top + row) * SIZE + left + column) * 4;
                blend_over(&mut data[at..at + 4], px);
            }
        }
    }
    RgbaIcon {
        width: SIZE as u32,
        height: SIZE as u32,
        data,
    }
}

fn blend_over(below: &mut [u8], above: &[u8]) {
    let over = f32::from(above[3]) / 255.0;
    let under = f32::from(below[3]) / 255.0 * (1.0 - over);
    let alpha = over + under;
    if alpha <= 0.0 {
        return;
    }
    for (below, above) in below[..3].iter_mut().zip(above) {
        let mixed = (f32::from(*above) * over + f32::from(*below) * under) / alpha;
        *below = mixed.round() as u8;
    }
    below[3] = (alpha * 255.0).round() as u8;
}

#[cfg(test)]
mod tests {
    use super::*;

    fn icon(size: u32, pixel: impl Fn(u32, u32) -> [u8; 4]) -> RgbaIcon {
        RgbaIcon {
            width: size,
            height: size,
            data: (0..size * size)
                .flat_map(|i| pixel(i % size, i / size))
                .collect(),
        }
    }

    #[test]
    fn a_flat_color_stays_exact_in_both_directions() {
        let source = icon(64, |_, _| [200, 74, 34, 255]);
        for size in [15, 48, 100] {
            let scaled = source.resized(size);
            assert_eq!(scaled.data.len(), (size * size * 4) as usize);
            assert!(scaled
                .data
                .chunks_exact(4)
                .all(|px| px == [200, 74, 34, 255]));
        }
    }

    #[test]
    fn hidden_colors_of_transparent_pixels_do_not_leak_into_the_edge() {
        let source = icon(64, |x, _| {
            if x < 32 {
                [255, 255, 255, 255]
            } else {
                [255, 0, 0, 0]
            }
        });
        let scaled = source.resized(24);
        assert!(scaled
            .data
            .chunks_exact(4)
            .filter(|px| px[3] > 8)
            .all(|px| px[1] > 250 && px[2] > 250));
    }
    #[test]
    fn a_folder_shows_its_icons_on_a_plate_with_clear_corners() {
        let red = icon(64, |_, _| [255, 0, 0, 255]);
        let folder = folder_icon(&[red.clone(), red]);
        let pixel = |x: usize, y: usize| &folder.data[(y * 256 + x) * 4..][..4];
        assert_eq!(pixel(0, 0)[3], 0);
        assert_eq!(pixel(70, 70), [255, 0, 0, 255]);
        assert_eq!(pixel(180, 70), [255, 0, 0, 255]);
        assert_eq!(pixel(70, 180), [128, 128, 128, 72]);
    }
}
