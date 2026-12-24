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
        let blend = |pixels: &mut dyn Iterator<Item = [f32; 4]>, row: &[f32]| {
            let mut sum = [0.0; 4];
            for (pixel, weight) in pixels.zip(row) {
                for (total, channel) in sum.iter_mut().zip(pixel) {
                    *total += channel * weight;
                }
            }
            sum
        };

        let columns = weights(width, target);
        let mut narrowed = Vec::with_capacity(target * height);
        for line in premultiplied.chunks_exact(width) {
            for (first, row) in &columns {
                narrowed.push(blend(&mut line[*first..].iter().copied(), row));
            }
        }
        let mut data = Vec::with_capacity(target * target * 4);
        for (first, row) in &weights(height, target) {
            for x in 0..target {
                let column = &mut narrowed[first * target + x..].iter().step_by(target).copied();
                let [r, g, b, a] = blend(column, row);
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
            assert!(scaled.data.chunks_exact(4).all(|px| px == [200, 74, 34, 255]));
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
}
