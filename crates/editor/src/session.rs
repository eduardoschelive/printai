//! An editing session: one monitor's capture plus annotations drawn over it.

use crate::geometry::PxRect;
use image::RgbaImage;

/// Something drawn on top of the capture. Empty in v1; arrows, rectangles and
/// text land here, and are rendered onto the crop only at export time.
#[derive(Debug, Clone)]
pub enum Annotation {}

pub struct Session {
    pub capture: RgbaImage,
    pub annotations: Vec<Annotation>,
}

impl Session {
    pub fn new(capture: RgbaImage) -> Self {
        Self {
            capture,
            annotations: Vec::new(),
        }
    }

    /// Crops `rect` out of the capture and renders the annotations on top.
    /// `rect` comes from `selection_rect`, so it already lies inside the image.
    pub fn export(&self, rect: PxRect) -> RgbaImage {
        let out =
            image::imageops::crop_imm(&self.capture, rect.x, rect.y, rect.w, rect.h).to_image();
        // `Annotation` has no variants yet; render `self.annotations` onto
        // `out` here once it does.
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::geometry::PxRect;
    use image::{Rgba, RgbaImage};

    fn img() -> RgbaImage {
        RgbaImage::from_fn(4, 3, |x, y| Rgba([x as u8, y as u8, 0, 255]))
    }

    #[test]
    fn export_crops_exact_pixels() {
        let out = Session::new(img()).export(PxRect {
            x: 1,
            y: 1,
            w: 2,
            h: 2,
        });
        assert_eq!(out.dimensions(), (2, 2));
        assert_eq!(out.get_pixel(0, 0).0, [1, 1, 0, 255]);
        assert_eq!(out.get_pixel(1, 1).0, [2, 2, 0, 255]);
    }

    #[test]
    fn export_full_image() {
        assert_eq!(
            Session::new(img()).export(PxRect {
                x: 0,
                y: 0,
                w: 4,
                h: 3
            }),
            img()
        );
    }
}
