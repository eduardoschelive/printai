//! A small, blurred copy of a capture, drawn behind the glass panels. Kept
//! tiny so building it barely adds to the time it takes the overlay to open;
//! the GPU's linear filtering smooths it when it is stretched back up.

use image::{Rgba, RgbaImage};

/// Box-blur passes over the thumbnail; three approximate a Gaussian.
const BLUR_PASSES: usize = 3;

/// Shrinks `img` by `factor` (block averages, size rounded up), then blurs
/// it with a few 3x3 box passes.
pub fn blurred_thumbnail(img: &RgbaImage, factor: u32) -> RgbaImage {
    let factor = factor.max(1);
    let (w, h) = img.dimensions();
    let (tw, th) = (w.div_ceil(factor).max(1), h.div_ceil(factor).max(1));
    let mut out = RgbaImage::from_fn(tw, th, |tx, ty| {
        let (x0, y0) = (tx * factor, ty * factor);
        let (x1, y1) = ((x0 + factor).min(w), (y0 + factor).min(h));
        let mut sum = [0u64; 4];
        for y in y0..y1 {
            for x in x0..x1 {
                for (s, c) in sum.iter_mut().zip(img.get_pixel(x, y).0) {
                    *s += u64::from(c);
                }
            }
        }
        let n = u64::from((x1 - x0) * (y1 - y0)).max(1);
        Rgba(sum.map(|s| ((s + n / 2) / n) as u8))
    });
    for _ in 0..BLUR_PASSES {
        out = box_blur_3x3(&out);
    }
    out
}

fn box_blur_3x3(img: &RgbaImage) -> RgbaImage {
    let (w, h) = img.dimensions();
    RgbaImage::from_fn(w, h, |x, y| {
        let mut sum = [0u32; 4];
        let mut n = 0;
        for ny in y.saturating_sub(1)..=(y + 1).min(h - 1) {
            for nx in x.saturating_sub(1)..=(x + 1).min(w - 1) {
                for (s, c) in sum.iter_mut().zip(img.get_pixel(nx, ny).0) {
                    *s += u32::from(c);
                }
                n += 1;
            }
        }
        Rgba(sum.map(|s| ((s + n / 2) / n) as u8))
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::{Rgba, RgbaImage};

    #[test]
    fn shrinks_by_the_factor_rounding_up() {
        let img = RgbaImage::new(3440, 1441);
        assert_eq!(blurred_thumbnail(&img, 16).dimensions(), (215, 91));
    }

    #[test]
    fn averages_each_block() {
        // One 2x2 block: black, white, black, white -> mid grey.
        let img = RgbaImage::from_fn(2, 2, |x, _| {
            if x == 0 {
                Rgba([0, 0, 0, 255])
            } else {
                Rgba([255, 255, 255, 255])
            }
        });
        let out = blurred_thumbnail(&img, 2);
        assert_eq!(out.dimensions(), (1, 1));
        let p = out.get_pixel(0, 0).0;
        assert!((127..=128).contains(&p[0]) && p[3] == 255);
    }

    #[test]
    fn a_flat_image_stays_flat() {
        let img = RgbaImage::from_pixel(64, 48, Rgba([10, 20, 30, 255]));
        let out = blurred_thumbnail(&img, 8);
        assert!(out.pixels().all(|p| p.0 == [10, 20, 30, 255]));
    }

    #[test]
    fn a_sharp_edge_gets_softened() {
        // Left half black, right half white.
        let img = RgbaImage::from_fn(64, 8, |x, _| {
            if x < 32 {
                Rgba([0, 0, 0, 255])
            } else {
                Rgba([255, 255, 255, 255])
            }
        });
        let out = blurred_thumbnail(&img, 4);
        let left_of_edge = out.get_pixel(7, 1).0[0];
        assert!(left_of_edge > 0 && left_of_edge < 255);
    }
}
