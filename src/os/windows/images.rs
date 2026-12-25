//! PNG encoding and decoding with the codecs built into Windows.

use windows::core::{Interface, Result};
use windows::Win32::Foundation::HGLOBAL;
use windows::Win32::Graphics::Gdi::{HBITMAP, HPALETTE};
use windows::Win32::Graphics::Imaging::{
    CLSID_WICImagingFactory, GUID_ContainerFormatPng, GUID_WICPixelFormat32bppBGRA,
    GUID_WICPixelFormat32bppRGBA, IWICBitmapSource, IWICImagingFactory, WICBitmapEncoderNoCache,
    WICBitmapIgnoreAlpha, WICBitmapInterpolationModeFant, WICConvertBitmapSource,
    WICDecodeMetadataCacheOnDemand,
};
use windows::Win32::System::Com::StructuredStorage::{CreateStreamOnHGlobal, GetHGlobalFromStream};
use windows::Win32::System::Com::{
    CoCreateInstance, IStream, CLSCTX_INPROC_SERVER, STATFLAG_NONAME, STATSTG,
};
use windows::Win32::System::Memory::{GlobalLock, GlobalUnlock};

use super::shortcuts::ComGuard;
use crate::os::traits::RgbaIcon;

pub(super) fn factory() -> Result<IWICImagingFactory> {
    unsafe { CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER) }
}

/// The bitmap as a PNG file, with its size in pixels.
pub fn encode_png(bitmap: HBITMAP) -> Option<(Vec<u8>, u32, u32)> {
    let _com = ComGuard::init();
    (|| unsafe {
        let factory = factory()?;
        // Screenshots often carry an alpha channel full of zeros.
        let source =
            factory.CreateBitmapFromHBITMAP(bitmap, HPALETTE::default(), WICBitmapIgnoreAlpha)?;
        let (mut width, mut height) = (0, 0);
        source.GetSize(&mut width, &mut height)?;
        let stream = CreateStreamOnHGlobal(HGLOBAL::default(), true)?;
        let encoder = factory.CreateEncoder(&GUID_ContainerFormatPng, std::ptr::null())?;
        encoder.Initialize(&stream, WICBitmapEncoderNoCache)?;
        let mut frame = None;
        encoder.CreateNewFrame(&mut frame, std::ptr::null_mut())?;
        let frame = frame.ok_or_else(windows::core::Error::empty)?;
        frame.Initialize(None)?;
        frame.WriteSource(&source, std::ptr::null())?;
        frame.Commit()?;
        encoder.Commit()?;
        Ok::<_, windows::core::Error>((stream_bytes(&stream)?, width, height))
    })()
    .ok()
}

fn stream_bytes(stream: &IStream) -> Result<Vec<u8>> {
    let mut state = STATSTG::default();
    unsafe {
        stream.Stat(&mut state, STATFLAG_NONAME)?;
        let memory = GetHGlobalFromStream(stream)?;
        let data = GlobalLock(memory).cast::<u8>();
        let bytes = std::slice::from_raw_parts(data, state.cbSize as usize).to_vec();
        let _ = GlobalUnlock(memory);
        Ok(bytes)
    }
}

fn decode(png: &[u8], factory: &IWICImagingFactory) -> Result<IWICBitmapSource> {
    unsafe {
        let stream = factory.CreateStream()?;
        stream.InitializeFromMemory(png)?;
        let decoder = factory.CreateDecoderFromStream(
            &stream,
            std::ptr::null(),
            WICDecodeMetadataCacheOnDemand,
        )?;
        let frame = decoder.GetFrame(0)?;
        // The stream only borrows `png`, so load the pixels before returning.
        let bitmap = factory.CreateBitmapFromSource(
            &frame,
            windows::Win32::Graphics::Imaging::WICBitmapCacheOnLoad,
        )?;
        bitmap.cast()
    }
}

pub(super) fn pixels(source: &IWICBitmapSource, rgba: bool) -> Result<(Vec<u8>, u32, u32)> {
    let format = if rgba {
        &GUID_WICPixelFormat32bppRGBA
    } else {
        &GUID_WICPixelFormat32bppBGRA
    };
    unsafe {
        let source = WICConvertBitmapSource(format, source)?;
        let (mut width, mut height) = (0, 0);
        source.GetSize(&mut width, &mut height)?;
        let mut data = vec![0; width as usize * height as usize * 4];
        source.CopyPixels(std::ptr::null(), width * 4, &mut data)?;
        Ok((data, width, height))
    }
}

/// Size of a PNG in pixels.
pub fn png_size(png: &[u8]) -> Option<(u32, u32)> {
    // The header chunk always comes first and has a fixed layout.
    let number = |at: usize| Some(u32::from_be_bytes(png.get(at..at + 4)?.try_into().ok()?));
    png.starts_with(b"\x89PNG\r\n\x1a\n")
        .then(|| Some((number(16)?, number(20)?)))?
}

/// The image scaled down to fit `max_width` and `max_height`.
pub fn preview(png: &[u8], max_width: u32, max_height: u32) -> Option<RgbaIcon> {
    let _com = ComGuard::init();
    (|| unsafe {
        let factory = factory()?;
        let source = decode(png, &factory)?;
        let (mut width, mut height) = (0, 0);
        source.GetSize(&mut width, &mut height)?;
        let scale = (f64::from(max_width) / f64::from(width))
            .min(f64::from(max_height) / f64::from(height))
            .min(1.0);
        let fit = |side: u32| ((f64::from(side) * scale).round() as u32).max(1);
        let scaler = factory.CreateBitmapScaler()?;
        scaler.Initialize(
            &source,
            fit(width),
            fit(height),
            WICBitmapInterpolationModeFant,
        )?;
        let (data, width, height) = pixels(&scaler.cast()?, true)?;
        Ok::<_, windows::core::Error>(RgbaIcon {
            width,
            height,
            data,
        })
    })()
    .ok()
}

/// Rows from the bottom up in BGRA, the layout of a device-independent bitmap.
pub fn bitmap_rows(png: &[u8]) -> Option<(Vec<u8>, u32, u32)> {
    let _com = ComGuard::init();
    let (data, width, height) = factory()
        .and_then(|factory| decode(png, &factory))
        .and_then(|source| pixels(&source, false))
        .ok()?;
    let rows = data
        .chunks_exact(width as usize * 4)
        .rev()
        .flatten()
        .copied()
        .collect();
    Some((rows, width, height))
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::Graphics::Gdi::{CreateBitmap, DeleteObject};

    #[test]
    fn a_bitmap_survives_the_way_through_png() {
        // Two by one: red, then blue, in BGRA without alpha.
        let source = [0u8, 0, 255, 0, 255, 0, 0, 0];
        let bitmap = unsafe { CreateBitmap(2, 1, 1, 32, Some(source.as_ptr().cast())) };
        let (png, width, height) = encode_png(bitmap).unwrap();
        unsafe {
            let _ = DeleteObject(bitmap);
        }
        assert_eq!((width, height), (2, 1));
        assert_eq!(png_size(&png), Some((2, 1)));
        let shown = preview(&png, 100, 100).unwrap();
        assert_eq!(shown.data, [255, 0, 0, 255, 0, 0, 255, 255]);
        let (rows, ..) = bitmap_rows(&png).unwrap();
        assert_eq!(rows, [0, 0, 255, 255, 255, 0, 0, 255]);
        assert!(preview(b"not an image", 10, 10).is_none());
        assert_eq!(png_size(b"\x89PNG\r\n\x1a\n"), None);
    }
}
