//! Cutting a rectangle out of the desktop: the monitors' captures laid out at
//! their real physical positions. Parts of the rectangle no monitor covers
//! stay transparent.

pub use crate::desktop::DeskRect;
use image::RgbaImage;

/// Cuts `rect` (global physical pixels) out of the desktop made of `parts`:
/// each monitor's capture at its top-left `(x, y)`.
pub fn crop_desktop(parts: &[((i32, i32), &RgbaImage)], rect: DeskRect) -> RgbaImage {
    let mut out = RgbaImage::new(rect.w, rect.h);
    for ((x, y), image) in parts {
        let dx = i64::from(*x) - i64::from(rect.x);
        let dy = i64::from(*y) - i64::from(rect.y);
        image::imageops::replace(&mut out, *image, dx, dy);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::{Rgba, RgbaImage};

    fn solid(w: u32, h: u32, v: u8) -> RgbaImage {
        RgbaImage::from_pixel(w, h, Rgba([v, v, v, 255]))
    }

    /// The user's setup scaled 1:10: 344x144 at (0,0), 192x108 at (-192,36).
    fn parts<'a>(main: &'a RgbaImage, left: &'a RgbaImage) -> [((i32, i32), &'a RgbaImage); 2] {
        [((0, 0), main), ((-192, 36), left)]
    }

    #[test]
    fn a_crop_inside_one_monitor_is_exact() {
        let main = RgbaImage::from_fn(344, 144, |x, y| Rgba([x as u8, y as u8, 0, 255]));
        let left = solid(192, 108, 2);
        let out = crop_desktop(
            &parts(&main, &left),
            DeskRect {
                x: 10,
                y: 20,
                w: 5,
                h: 4,
            },
        );
        assert_eq!(out.dimensions(), (5, 4));
        assert_eq!(out.get_pixel(0, 0).0, [10, 20, 0, 255]);
        assert_eq!(out.get_pixel(4, 3).0, [14, 23, 0, 255]);
    }

    #[test]
    fn a_crop_spanning_monitors_takes_each_part() {
        let (main, left) = (solid(344, 144, 1), solid(192, 108, 2));
        let out = crop_desktop(
            &parts(&main, &left),
            DeskRect {
                x: -10,
                y: 40,
                w: 20,
                h: 10,
            },
        );
        assert_eq!(out.get_pixel(0, 0).0, [2, 2, 2, 255]); // from the left monitor
        assert_eq!(out.get_pixel(19, 9).0, [1, 1, 1, 255]); // from the main one
    }

    #[test]
    fn the_whole_desktop_leaves_gaps_transparent() {
        let (main, left) = (solid(344, 144, 1), solid(192, 108, 2));
        let out = crop_desktop(
            &parts(&main, &left),
            DeskRect {
                x: -192,
                y: 0,
                w: 536,
                h: 144,
            },
        );
        assert_eq!(out.dimensions(), (536, 144));
        assert_eq!(out.get_pixel(192, 0).0, [1, 1, 1, 255]);
        assert_eq!(out.get_pixel(0, 36).0, [2, 2, 2, 255]);
        assert_eq!(out.get_pixel(0, 0).0, [0, 0, 0, 0]);
    }
}
