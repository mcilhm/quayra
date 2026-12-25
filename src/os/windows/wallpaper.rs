//! The desktop background: the pictures that come with Quayra, and a blurred copy for Start.

use std::ffi::c_void;
use std::path::{Path, PathBuf};

use windows::core::{Interface, Result, HSTRING, PCWSTR};
use windows::Win32::Foundation::GENERIC_READ;
use windows::Win32::Graphics::Imaging::{
    IWICBitmapSource, WICBitmapInterpolationModeFant, WICDecodeMetadataCacheOnDemand,
};
use windows::Win32::System::Com::{CoCreateInstance, CoTaskMemFree, CLSCTX_ALL};
use windows::Win32::UI::Shell::{
    DesktopWallpaper, IDesktopWallpaper, IShellItem, IShellItemArray, SHCreateItemFromParsingName,
    SHCreateShellItemArrayFromShellItem, DSO_SHUFFLEIMAGES, DSS_SLIDESHOW, DWPOS_FILL,
};

use super::images::{factory, pixels};
use super::shortcuts::ComGuard;
use crate::os::traits::RgbaIcon;

/// Size of the copy that gets blurred. The blur hides everything finer.
const SMALL: (usize, usize) = (96, 54);
const BLUR_RADIUS: usize = 4;
const BLUR_PASSES: usize = 3;
const DRAW_THREADS: usize = 4;
/// Adds up to a little less than one step of a color, so that wide gradients show no bands.
const DITHER: [[i32; 4]; 4] = [
    [0, 128, 32, 160],
    [192, 64, 224, 96],
    [48, 176, 16, 144],
    [240, 112, 208, 80],
];
/// How much of the picture stays visible under the color of the theme. Text on top keeps
/// 4.5:1 over a white and over a black picture.
const PICTURE_SHARE: i32 = 34;

/// The folder next to `quayra.exe`. Pictures the user puts there show up as well.
pub fn folder() -> Option<PathBuf> {
    let installed = std::env::current_exe().ok()?.with_file_name("wallpapers");
    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("assets/wallpapers");
    [installed, source]
        .into_iter()
        .take(if cfg!(debug_assertions) { 2 } else { 1 })
        .find(|folder| folder.is_dir())
}

pub fn list() -> Vec<PathBuf> {
    let files = folder().and_then(|folder| std::fs::read_dir(folder).ok());
    let mut pictures: Vec<PathBuf> = files
        .into_iter()
        .flatten()
        .filter_map(|file| Some(file.ok()?.path()))
        .filter(|path| {
            let extension = path.extension().and_then(|extension| extension.to_str());
            extension.is_some_and(|extension| {
                ["jpg", "jpeg", "png", "bmp"]
                    .iter()
                    .any(|known| extension.eq_ignore_ascii_case(known))
            })
        })
        .collect();
    pictures.sort();
    pictures
}

/// "northern-lights.jpg" is called "Northern lights".
pub fn title(path: &Path) -> String {
    let stem = path.file_stem().unwrap_or_default().to_string_lossy();
    let words = stem.replace(['-', '_'], " ");
    let mut letters = words.chars();
    letters.next().map_or(String::new(), |first| {
        first.to_uppercase().chain(letters).collect()
    })
}

fn desktop() -> Result<IDesktopWallpaper> {
    unsafe { CoCreateInstance(&DesktopWallpaper, None, CLSCTX_ALL) }
}

/// The picture on the desktop now. `None` for a plain color.
pub fn current() -> Option<PathBuf> {
    let _com = ComGuard::init();
    let desktop = desktop().ok()?;
    // Without a monitor the answer is empty as soon as two monitors differ.
    let read = |monitor: PCWSTR| unsafe {
        let raw = desktop.GetWallpaper(monitor).ok()?;
        let path = raw.to_string().ok();
        CoTaskMemFree(Some(raw.0.cast::<c_void>()));
        path.filter(|path| !path.is_empty()).map(PathBuf::from)
    };
    read(PCWSTR::null()).or_else(|| unsafe {
        let monitor = desktop.GetMonitorDevicePathAt(0).ok()?;
        let path = read(PCWSTR(monitor.0));
        CoTaskMemFree(Some(monitor.0.cast::<c_void>()));
        path
    })
}

/// Takes a moment; call from a worker thread. Ends an automatic change.
pub fn set(path: &Path) -> std::result::Result<(), String> {
    let _com = ComGuard::init();
    (|| unsafe {
        let desktop = desktop()?;
        desktop.SetWallpaper(PCWSTR::null(), &HSTRING::from(path))?;
        desktop.SetPosition(DWPOS_FILL)
    })()
    .map_err(|error| format!("Windows did not accept this picture: {}", error.message()))
}

/// Minutes between two pictures while Windows changes them by itself.
pub fn rotation() -> Option<u32> {
    let _com = ComGuard::init();
    let desktop = desktop().ok()?;
    unsafe {
        let is_on = desktop.GetStatus().ok()?.0 & DSS_SLIDESHOW.0 != 0;
        let (mut options, mut milliseconds) = Default::default();
        desktop
            .GetSlideshowOptions(&mut options, &mut milliseconds)
            .ok()?;
        is_on.then_some(milliseconds / 60_000)
    }
}

/// Lets Windows go through all pictures in the folder. Quayra does not have to run for it.
pub fn rotate(minutes: u32) -> std::result::Result<(), String> {
    let folder = folder().ok_or("The folder with the wallpapers is missing.")?;
    let _com = ComGuard::init();
    (|| unsafe {
        let item: IShellItem = SHCreateItemFromParsingName(&HSTRING::from(folder.as_path()), None)?;
        let items: IShellItemArray = SHCreateShellItemArrayFromShellItem(&item)?;
        let desktop = desktop()?;
        desktop.SetSlideshowOptions(DSO_SHUFFLEIMAGES, minutes * 60_000)?;
        desktop.SetSlideshow(&items)?;
        desktop.SetPosition(DWPOS_FILL)
    })()
    .map_err(|error| {
        format!(
            "Windows did not start changing the wallpaper: {}",
            error.message()
        )
    })
}

fn scaled(path: &Path, fit: impl Fn(u32, u32) -> (u32, u32)) -> Result<IWICBitmapSource> {
    unsafe {
        let factory = factory()?;
        let frame = factory
            .CreateDecoderFromFilename(
                &HSTRING::from(path),
                None,
                GENERIC_READ,
                WICDecodeMetadataCacheOnDemand,
            )?
            .GetFrame(0)?;
        let (mut width, mut height) = (0, 0);
        frame.GetSize(&mut width, &mut height)?;
        let (width, height) = fit(width, height);
        let scaler = factory.CreateBitmapScaler()?;
        scaler.Initialize(
            &frame,
            width.max(1),
            height.max(1),
            WICBitmapInterpolationModeFant,
        )?;
        scaler.cast()
    }
}

/// The middle of the picture in exactly this size.
pub fn thumbnail(path: &Path, width: u32, height: u32) -> Option<RgbaIcon> {
    let _com = ComGuard::init();
    let source = scaled(path, |full_width, full_height| {
        let scale = (f64::from(width) / f64::from(full_width))
            .max(f64::from(height) / f64::from(full_height));
        let side = |full: u32, least: u32| ((f64::from(full) * scale).round() as u32).max(least);
        (side(full_width, width), side(full_height, height))
    })
    .ok()?;
    let (data, full_width, full_height) = pixels(&source, true).ok()?;
    let (left, top) = (
        ((full_width - width) / 2) as usize,
        ((full_height - height) / 2) as usize,
    );
    let rows = data.chunks_exact(full_width as usize * 4).skip(top);
    Some(RgbaIcon {
        width,
        height,
        data: rows
            .take(height as usize)
            .flat_map(|row| &row[left * 4..(left + width as usize) * 4])
            .copied()
            .collect(),
    })
}

/// Red, green, and blue in 256ths of a step. Eight bits would leave a grid when enlarged.
type Fine = [i32; 3];

/// Tiny blurred copy of a picture, from which any size can be made quickly.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Blurred(Vec<Fine>);

/// Where the centers of `target` pixels fall between `source` pixels: the first of the two,
/// and the way to the second in 256ths.
fn steps(source: usize, target: usize) -> impl Iterator<Item = (usize, i32)> {
    (0..target).map(move |at| {
        let position = ((2 * at + 1) * source * 128 / target).saturating_sub(128);
        let first = (position / 256).min(source - 2);
        (first, (position - first * 256).min(256) as i32)
    })
}

fn between(a: &Fine, b: &Fine, way: i32) -> Fine {
    [0, 1, 2].map(|channel| a[channel] + (b[channel] - a[channel]) * way / 256)
}

fn blur_lines(pixels: &[Fine], length: usize) -> Vec<Fine> {
    let line_count = pixels.len() / length;
    let mut turned = vec![[0; 3]; pixels.len()];
    for (index, line) in pixels.chunks_exact(length).enumerate() {
        for at in 0..length {
            let around = at.saturating_sub(BLUR_RADIUS)..(at + BLUR_RADIUS + 1).min(length);
            let count = around.len() as i32;
            let mut sum = [0; 3];
            for pixel in &line[around] {
                for (total, channel) in sum.iter_mut().zip(pixel) {
                    *total += channel;
                }
            }
            // Written column by column, so that the next pass blurs the other direction.
            turned[at * line_count + index] = sum.map(|total| (total + count / 2) / count);
        }
    }
    turned
}

fn blur(mut pixels: Vec<Fine>, width: usize) -> Vec<Fine> {
    let height = pixels.len() / width;
    for _ in 0..BLUR_PASSES {
        pixels = blur_lines(&blur_lines(&pixels, width), height);
    }
    pixels
}

impl Blurred {
    pub fn read(path: &Path) -> Option<Self> {
        let _com = ComGuard::init();
        let source = scaled(path, |_, _| (SMALL.0 as u32, SMALL.1 as u32)).ok()?;
        let (data, ..) = pixels(&source, true).ok()?;
        let small = data
            .chunks_exact(4)
            .map(|px| [px[0], px[1], px[2]].map(|channel| i32::from(channel) * 256));
        Some(Self(blur(small.collect(), SMALL.0)))
    }

    /// A picture of this size as rows of RGB, mixed with the color of the theme.
    pub fn draw(&self, base: [u8; 3], width: usize, height: usize, target: &mut [u8]) {
        let base = base.map(|channel| i32::from(channel) * 256);
        let mixed: Vec<Fine> = self
            .0
            .iter()
            .map(|pixel| between(&base, pixel, PICTURE_SHARE * 256 / 100))
            .collect();
        let columns: Vec<(usize, i32)> = steps(SMALL.0, width).collect();
        let rows: Vec<(usize, i32)> = steps(SMALL.1, height).collect();
        // The user waits for this, so it uses several processors for a few milliseconds.
        let lines = height.div_ceil(DRAW_THREADS);
        std::thread::scope(|scope| {
            for (part, rows) in target.chunks_mut(lines * width * 3).zip(rows.chunks(lines)) {
                let (mixed, columns) = (&mixed, &columns);
                scope.spawn(move || {
                    for (y, (line, row)) in part.chunks_exact_mut(width * 3).zip(rows).enumerate() {
                        draw_line(mixed, *row, columns, &DITHER[y % 4], line);
                    }
                });
            }
        });
    }
}

fn draw_line(
    mixed: &[Fine],
    (row, way): (usize, i32),
    columns: &[(usize, i32)],
    dither: &[i32; 4],
    line: &mut [u8],
) {
    let above = &mixed[row * SMALL.0..][..SMALL.0];
    let below = &mixed[(row + 1) * SMALL.0..][..SMALL.0];
    let colors: Vec<Fine> = above
        .iter()
        .zip(below)
        .map(|(a, b)| between(a, b, way))
        .collect();
    let mut pixels = line.chunks_exact_mut(3).zip(dither.iter().cycle());
    // Everything between the same two colors in one go.
    for group in columns.chunk_by(|a, b| a.0 == b.0) {
        let [red, green, blue] = colors[group[0].0];
        let [next_red, next_green, next_blue] = colors[group[0].0 + 1];
        let (to_red, to_green, to_blue) = (next_red - red, next_green - green, next_blue - blue);
        for ((_, way), (pixel, extra)) in group.iter().zip(pixels.by_ref()) {
            pixel[0] = ((red + ((to_red * way) >> 8) + extra) >> 8) as u8;
            pixel[1] = ((green + ((to_green * way) >> 8) + extra) >> 8) as u8;
            pixel[2] = ((blue + ((to_blue * way) >> 8) + extra) >> 8) as u8;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_picture_that_comes_with_quayra_can_be_read_and_has_a_credit() {
        let pictures = list();
        assert!(pictures.len() >= 16, "{pictures:?}");
        let credits =
            std::fs::read_to_string(folder().unwrap().join("CREDITS.md")).expect("credits");
        for path in pictures {
            let small = thumbnail(&path, 64, 36).expect("a readable picture");
            assert_eq!(small.data.len(), 64 * 36 * 4);
            let file = path.file_name().unwrap().to_str().unwrap();
            assert!(credits.contains(&format!("`{file}`")), "{file}");
        }
        assert_eq!(
            title(Path::new("C:\\a\\northern-lights.jpg")),
            "Northern lights"
        );
    }

    #[test]
    fn the_blur_keeps_plain_areas_and_softens_edges() {
        let plain = vec![[2560, 51200, 7680]; SMALL.0 * SMALL.1];
        assert_eq!(blur(plain.clone(), SMALL.0), plain);

        let mut edge = plain;
        for (index, pixel) in edge.iter_mut().enumerate() {
            if index % SMALL.0 >= SMALL.0 / 2 {
                *pixel = [64000, 51200, 7680];
            }
        }
        let soft = blur(edge, SMALL.0);
        let middle = &soft[SMALL.0 * 20..SMALL.0 * 21];
        assert_eq!(middle[0], [2560, 51200, 7680]);
        assert_eq!(middle[SMALL.0 - 1][0], 64000);
        assert!(middle
            .windows(2)
            .all(|pair| (0..40 * 256).contains(&(pair[1][0] - pair[0][0]))));

        // Enlarged, neighbors differ by one step at most, which nobody can see.
        let mut drawn = vec![0; 2560 * 10 * 3];
        Blurred(soft).draw([28, 29, 32], 2560, 10, &mut drawn);
        let red: Vec<u8> = drawn[..2560 * 3].iter().step_by(3).copied().collect();
        assert!(red.windows(2).all(|pair| pair[0].abs_diff(pair[1]) <= 1));
        assert!(red[0] < red[2559]);
    }

    #[test]
    fn text_stays_readable_over_a_white_or_black_picture() {
        let light = |channel: u8| {
            let value = f64::from(channel) / 255.0;
            if value <= 0.039_28 {
                value / 12.92
            } else {
                ((value + 0.055) / 1.055).powf(2.4)
            }
        };
        let contrast = |a: u8, b: u8| {
            let (a, b) = (light(a), light(b));
            (a.max(b) + 0.05) / (a.min(b) + 0.05)
        };
        // Surface and primary text of both themes, and the worst picture behind each.
        for (surface, text, picture) in [(0x1c, 0xf4, 255), (0xf6, 0x1a, 0)] {
            let small = Blurred(vec![[picture * 256; 3]; SMALL.0 * SMALL.1]);
            let mut drawn = vec![0; 16 * 9 * 3];
            small.draw([surface; 3], 16, 9, &mut drawn);
            assert!(drawn.iter().all(|shown| contrast(*shown, text) >= 4.5));
        }
    }
}
