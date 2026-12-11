//! What gets exported: the selected part of the desktop plus the drawings
//! made over it.

use crate::annotation::Annotation;
use crate::render::render_annotations;
use image::RgbaImage;

pub struct Session {
    /// The selected rectangle of the desktop.
    pub image: RgbaImage,
    /// Where the image's top-left pixel is on the desktop.
    pub origin: (i32, i32),
    pub annotations: Vec<Annotation>,
}

impl Session {
    pub fn new(image: RgbaImage, origin: (i32, i32), annotations: Vec<Annotation>) -> Self {
        Self {
            image,
            origin,
            annotations,
        }
    }

    /// The image with the drawings burned in.
    pub fn export(mut self) -> RgbaImage {
        if !self.annotations.is_empty() {
            render_annotations(&mut self.image, self.origin, &self.annotations);
        }
        self.image
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::annotation::{PALETTE, Shape, Style};
    use egui::pos2;
    use image::{Rgba, RgbaImage};

    fn white() -> RgbaImage {
        RgbaImage::from_pixel(40, 40, Rgba([255, 255, 255, 255]))
    }

    #[test]
    fn without_drawings_the_image_is_unchanged() {
        assert_eq!(Session::new(white(), (0, 0), Vec::new()).export(), white());
    }

    #[test]
    fn drawings_are_burned_in_at_their_desktop_position() {
        let line = Annotation {
            shape: Shape::Line(pos2(-90., -80.), pos2(-60., -80.)),
            style: Style {
                color: PALETTE[0],
                width: 4.0,
            },
        };
        let out = Session::new(white(), (-100, -100), vec![line]).export();
        assert_eq!(out.get_pixel(25, 20).0, [139, 92, 246, 255]);
        assert_eq!(out.get_pixel(25, 30).0, [255, 255, 255, 255]);
    }
}
