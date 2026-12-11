//! "All screens": every monitor's capture in one image, laid out at the
//! monitors' real physical positions.

use image::RgbaImage;

/// Places each capture at its monitor's top-left `(x, y)` (physical pixels,
/// may be negative) inside the bounding box of all monitors. Areas no monitor
/// covers stay transparent. `None` when there are no captures.
pub fn compose_all(parts: &[((i32, i32), &RgbaImage)]) -> Option<RgbaImage> {
    let left = parts.iter().map(|((x, _), _)| *x).min()?;
    let top = parts.iter().map(|((_, y), _)| *y).min()?;
    let right = parts
        .iter()
        .map(|((x, _), i)| i64::from(*x) + i64::from(i.width()))
        .max()?;
    let bottom = parts
        .iter()
        .map(|((_, y), i)| i64::from(*y) + i64::from(i.height()))
        .max()?;
    let width = u32::try_from(right - i64::from(left)).ok()?;
    let height = u32::try_from(bottom - i64::from(top)).ok()?;

    let mut out = RgbaImage::new(width, height);
    for ((x, y), image) in parts {
        let dx = i64::from(*x) - i64::from(left);
        let dy = i64::from(*y) - i64::from(top);
        image::imageops::replace(&mut out, *image, dx, dy);
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::{Rgba, RgbaImage};

    fn solid(w: u32, h: u32, v: u8) -> RgbaImage {
        RgbaImage::from_pixel(w, h, Rgba([v, v, v, 255]))
    }

    #[test]
    fn lays_out_monitors_at_their_positions() {
        // The user's setup, scaled down 1:10: a 344x144 monitor at (0,0) and a
        // 192x108 one to its left, 36 px lower.
        let main = solid(344, 144, 1);
        let left = solid(192, 108, 2);
        let out = compose_all(&[((0, 0), &main), ((-192, 36), &left)]).unwrap();
        assert_eq!(out.dimensions(), (536, 144));
        assert_eq!(out.get_pixel(192, 0).0, [1, 1, 1, 255]); // main's top-left
        assert_eq!(out.get_pixel(0, 36).0, [2, 2, 2, 255]); // left's top-left
        assert_eq!(out.get_pixel(191, 143).0, [2, 2, 2, 255]); // left's bottom-right
        assert_eq!(out.get_pixel(0, 0).0, [0, 0, 0, 0]); // gap above left: transparent
    }

    #[test]
    fn single_monitor_is_unchanged() {
        let main = solid(4, 3, 9);
        assert_eq!(compose_all(&[((100, 50), &main)]).unwrap(), main);
    }

    #[test]
    fn no_monitors_is_none() {
        assert_eq!(compose_all(&[]), None);
    }
}
