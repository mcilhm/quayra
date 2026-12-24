use crate::os::traits::RgbaIcon;

const SIZE: u32 = 256;
const LIGHT: &[u8; (SIZE * SIZE * 4) as usize] =
    include_bytes!(concat!(env!("OUT_DIR"), "/quayra_light.rgba"));
const DARK: &[u8; (SIZE * SIZE * 4) as usize] =
    include_bytes!(concat!(env!("OUT_DIR"), "/quayra_dark.rgba"));

pub fn brand_icon(dark: bool, size: u32) -> RgbaIcon {
    let data: &[u8] = if dark { DARK } else { LIGHT };
    RgbaIcon {
        width: SIZE,
        height: SIZE,
        data: data.to_vec(),
    }
    .resized(size)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn both_brand_icons_scale_to_the_requested_size_with_visible_pixels() {
        for dark in [false, true] {
            let icon = brand_icon(dark, 47);
            assert_eq!((icon.width, icon.height), (47, 47));
            assert!(icon.data.chunks_exact(4).any(|px| px[3] == 255));
        }
    }
}
