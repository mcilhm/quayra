use crate::os::traits::RgbaIcon;

pub const BRAND_ICON_WIDTH: u32 = 64;
pub const BRAND_ICON_HEIGHT: u32 = 64;

const LIGHT_ICON_BYTES: &[u8; (BRAND_ICON_WIDTH * BRAND_ICON_HEIGHT * 4) as usize] =
    include_bytes!(concat!(env!("OUT_DIR"), "/quayra_light_64.rgba"));

const DARK_ICON_BYTES: &[u8; (BRAND_ICON_WIDTH * BRAND_ICON_HEIGHT * 4) as usize] =
    include_bytes!(concat!(env!("OUT_DIR"), "/quayra_dark_64.rgba"));

pub fn brand_rgba_icon_light() -> RgbaIcon {
    RgbaIcon {
        width: BRAND_ICON_WIDTH,
        height: BRAND_ICON_HEIGHT,
        data: LIGHT_ICON_BYTES.to_vec(),
    }
}

pub fn brand_rgba_icon_dark() -> RgbaIcon {
    RgbaIcon {
        width: BRAND_ICON_WIDTH,
        height: BRAND_ICON_HEIGHT,
        data: DARK_ICON_BYTES.to_vec(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn embedded_light_and_dark_brand_icons_have_exact_64x64_rgba_dimensions() {
        for icon in [brand_rgba_icon_light(), brand_rgba_icon_dark()] {
            assert_eq!(icon.width, 64);
            assert_eq!(icon.height, 64);
            assert_eq!(icon.data.len(), 64 * 64 * 4);
            assert!(icon.data.chunks_exact(4).any(|px| px[3] > 0));
        }
    }
}
