//! Burning annotations into the exported image, on the CPU with tiny-skia,
//! so the copy matches what the overlay showed.

use crate::annotation::{Annotation, Shape, arrow_head, arrow_shaft_end};
use egui::Pos2;
use image::RgbaImage;
use tiny_skia::{FillRule, LineCap, LineJoin, Paint, PathBuilder, PixmapMut, Stroke, Transform};

/// Draws `annotations` (global desktop pixels) onto `img`, whose top-left
/// pixel is at `origin` on the desktop. Anything outside the image is
/// clipped.
pub fn render_annotations<'a>(
    img: &mut RgbaImage,
    origin: (i32, i32),
    annotations: impl IntoIterator<Item = &'a Annotation>,
) {
    let (w, h) = img.dimensions();
    // Straight alpha in, premultiplied for tiny-skia, straight alpha out.
    for p in img.pixels_mut() {
        let a = u16::from(p.0[3]);
        for c in &mut p.0[..3] {
            *c = ((u16::from(*c) * a + 127) / 255) as u8;
        }
    }
    if let Some(mut pixmap) = PixmapMut::from_bytes(img.as_mut(), w, h) {
        let offset = (origin.0 as f32, origin.1 as f32);
        for annotation in annotations {
            draw(&mut pixmap, annotation, offset);
        }
    }
    for p in img.pixels_mut() {
        let a = u16::from(p.0[3]);
        if a > 0 && a < 255 {
            for c in &mut p.0[..3] {
                *c = ((u16::from(*c) * 255 + a / 2) / a).min(255) as u8;
            }
        }
    }
}

fn draw(pixmap: &mut PixmapMut, annotation: &Annotation, (ox, oy): (f32, f32)) {
    let local = |p: Pos2| (p.x - ox, p.y - oy);
    let color = annotation.style.color;
    let mut paint = Paint::default();
    paint.set_color_rgba8(color.r(), color.g(), color.b(), color.a());
    paint.anti_alias = true;
    let stroke = Stroke {
        width: annotation.style.width,
        line_cap: LineCap::Round,
        line_join: LineJoin::Round,
        ..Stroke::default()
    };

    let mut path = PathBuilder::new();
    match &annotation.shape {
        Shape::Rect(a, b) => {
            let (x0, y0) = local(a.min(*b));
            let (x1, y1) = local(a.max(*b));
            path.move_to(x0, y0);
            path.line_to(x1, y0);
            path.line_to(x1, y1);
            path.line_to(x0, y1);
            path.close();
        }
        Shape::Line(a, b) => {
            path.move_to(local(*a).0, local(*a).1);
            path.line_to(local(*b).0, local(*b).1);
        }
        Shape::Arrow(a, b) => {
            let end = arrow_shaft_end(*a, *b, annotation.style.width);
            path.move_to(local(*a).0, local(*a).1);
            path.line_to(local(end).0, local(end).1);
            if let Some([tip, left, right]) = arrow_head(*a, *b, annotation.style.width) {
                let mut head = PathBuilder::new();
                head.move_to(local(tip).0, local(tip).1);
                head.line_to(local(left).0, local(left).1);
                head.line_to(local(right).0, local(right).1);
                head.close();
                if let Some(head) = head.finish() {
                    pixmap.fill_path(
                        &head,
                        &paint,
                        FillRule::Winding,
                        Transform::identity(),
                        None,
                    );
                }
            }
        }
        Shape::Pen(points) => {
            let mut points = points.iter().map(|p| local(*p));
            if let Some((x, y)) = points.next() {
                path.move_to(x, y);
                for (x, y) in points {
                    path.line_to(x, y);
                }
            }
        }
    }
    if let Some(path) = path.finish() {
        pixmap.stroke_path(&path, &paint, &stroke, Transform::identity(), None);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::annotation::{Annotation, PALETTE, Shape, Style};
    use egui::pos2;
    use image::{Rgba, RgbaImage};

    const RED: [u8; 4] = [239, 68, 68, 255];
    const WHITE: [u8; 4] = [255, 255, 255, 255];

    fn white(w: u32, h: u32) -> RgbaImage {
        RgbaImage::from_pixel(w, h, Rgba(WHITE))
    }

    fn red(shape: Shape) -> Annotation {
        Annotation {
            shape,
            style: Style {
                color: PALETTE[1],
                width: 4.0,
            },
        }
    }

    #[test]
    fn a_rectangle_is_stroked_not_filled() {
        let mut img = white(100, 100);
        let rect = red(Shape::Rect(pos2(20., 20.), pos2(80., 80.)));
        render_annotations(&mut img, (0, 0), [&rect]);
        assert_eq!(img.get_pixel(20, 50).0, RED);
        assert_eq!(img.get_pixel(50, 50).0, WHITE);
    }

    #[test]
    fn shapes_are_placed_relative_to_the_image_origin() {
        let mut img = white(100, 100);
        let rect = red(Shape::Rect(pos2(120., 120.), pos2(180., 180.)));
        render_annotations(&mut img, (100, 100), [&rect]);
        assert_eq!(img.get_pixel(20, 50).0, RED);
    }

    #[test]
    fn lines_and_pen_strokes_are_drawn() {
        let mut img = white(100, 100);
        let line = red(Shape::Line(pos2(10., 10.), pos2(90., 10.)));
        let pen = red(Shape::Pen(vec![
            pos2(10., 50.),
            pos2(50., 50.),
            pos2(90., 50.),
        ]));
        render_annotations(&mut img, (0, 0), [&line, &pen]);
        assert_eq!(img.get_pixel(50, 10).0, RED);
        assert_eq!(img.get_pixel(70, 50).0, RED);
        assert_eq!(img.get_pixel(50, 30).0, WHITE);
    }

    #[test]
    fn arrows_get_a_filled_head() {
        let mut img = white(100, 100);
        let arrow = red(Shape::Arrow(pos2(10., 50.), pos2(90., 50.)));
        render_annotations(&mut img, (0, 0), [&arrow]);
        // The head is 16 px long and 8 px wide each side at its base (x 74);
        // at x 80 it spans y 45..55, while the 4 px shaft spans y 48..52, so
        // only the filled head covers (80, 53).
        assert_eq!(img.get_pixel(80, 53).0, RED);
        assert_eq!(img.get_pixel(40, 50).0, RED);
    }

    #[test]
    fn strokes_over_transparent_gaps_keep_their_color() {
        let mut img = RgbaImage::new(40, 40);
        let line = red(Shape::Line(pos2(0., 20.), pos2(40., 20.)));
        render_annotations(&mut img, (0, 0), [&line]);
        assert_eq!(img.get_pixel(20, 20).0, RED);
        assert_eq!(img.get_pixel(20, 5).0, [0, 0, 0, 0]);
    }
}
