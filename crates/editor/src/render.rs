//! Burning annotations into the exported image, on the CPU with tiny-skia,
//! so the copy matches what the overlay showed.

use crate::annotation::{
    Annotation, Shape, label_size, smooth_points, step_ink, step_number_size, step_radius,
};
use crate::fonts::TEXT_FONT;
use ab_glyph::{Font, FontRef, ScaleFont, point};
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
    let offset = (origin.0 as f32, origin.1 as f32);
    let font = FontRef::try_from_slice(TEXT_FONT).ok();
    for annotation in annotations {
        if let Shape::Text { pos, text, size } = &annotation.shape {
            if let Some(font) = &font {
                let at = (pos.x - offset.0, pos.y - offset.1);
                draw_text(img, font, at, text, *size, annotation.style.color);
            }
        } else if let Shape::Step { center, number } = &annotation.shape {
            if let Some(mut pixmap) = PixmapMut::from_bytes(img.as_mut(), w, h) {
                draw_badge(&mut pixmap, annotation, *center, offset);
            }
            if let Some(font) = &font {
                draw_step_number(img, font, annotation, *center, *number, offset);
                if let Some(label) = annotation.label_box() {
                    draw_label(img, font, annotation, label, offset);
                }
            }
        } else if let Some(mut pixmap) = PixmapMut::from_bytes(img.as_mut(), w, h) {
            draw(&mut pixmap, annotation, offset);
            if let (Some(pill), Some(font)) = (annotation.label_box(), &font) {
                draw_label(img, font, annotation, pill, offset);
            }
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
        Shape::Ellipse(a, b) => {
            let (x0, y0) = local(a.min(*b));
            let (x1, y1) = local(a.max(*b));
            if let Some(oval) = tiny_skia::Rect::from_ltrb(x0, y0, x1, y1) {
                path.push_oval(oval);
            }
        }
        Shape::Line(..) | Shape::Arrow(..) => {
            // Broken around the label, if any: one sub-path per piece.
            for piece in annotation.stroke_pieces() {
                let mut points = piece.into_iter().map(local);
                if let Some((x, y)) = points.next() {
                    path.move_to(x, y);
                    for (x, y) in points {
                        path.line_to(x, y);
                    }
                }
            }
            if let Some(head) = annotation.head() {
                fill_polygon(pixmap, &head.map(local), &paint);
            }
        }
        Shape::Pen(points) => {
            let smooth = smooth_points(points);
            let mut points = smooth.iter().map(|p| local(*p));
            if let Some((x, y)) = points.next() {
                path.move_to(x, y);
                for (x, y) in points {
                    path.line_to(x, y);
                }
            }
        }
        Shape::Text { .. } | Shape::Step { .. } => {}
    }
    if let Some(path) = path.finish() {
        pixmap.stroke_path(&path, &paint, &stroke, Transform::identity(), None);
    }
}

/// A step's badge: a filled circle with a soft shadow under it, as on screen.
fn draw_badge(pixmap: &mut PixmapMut, annotation: &Annotation, center: Pos2, (ox, oy): (f32, f32)) {
    let r = step_radius(annotation.style.width);
    let (x, y) = (center.x - ox, center.y - oy);
    let c = annotation.style.color;
    let mut paint = Paint {
        anti_alias: true,
        ..Paint::default()
    };
    for (dy, [cr, cg, cb, ca]) in [(1.0, [0, 0, 0, 60]), (0.0, [c.r(), c.g(), c.b(), c.a()])] {
        paint.set_color_rgba8(cr, cg, cb, ca);
        if let Some(circle) = PathBuilder::from_circle(x, y + dy, r) {
            pixmap.fill_path(
                &circle,
                &paint,
                FillRule::Winding,
                Transform::identity(),
                None,
            );
        }
    }
}

/// A step's number, centered on its badge.
fn draw_step_number(
    img: &mut RgbaImage,
    font: &FontRef,
    annotation: &Annotation,
    center: Pos2,
    number: u32,
    (ox, oy): (f32, f32),
) {
    let size = step_number_size(annotation.style.width);
    let text = number.to_string();
    let bounds = text_bounds(Pos2::ZERO, &text, size);
    let top_left = center - egui::vec2(ox, oy) - bounds.size() / 2.0;
    let ink = step_ink(annotation.style.color);
    draw_text(img, font, (top_left.x, top_left.y), &text, size, ink);
}

/// Fills a polygon given in pixel coordinates.
fn fill_polygon(pixmap: &mut PixmapMut, points: &[(f32, f32)], paint: &Paint) {
    let mut path = PathBuilder::new();
    let Some(((x, y), rest)) = points.split_first() else {
        return;
    };
    path.move_to(*x, *y);
    for (x, y) in rest {
        path.line_to(*x, *y);
    }
    path.close();
    if let Some(path) = path.finish() {
        pixmap.fill_path(&path, paint, FillRule::Winding, Transform::identity(), None);
    }
}

/// A shape's label: its text centered in the label box, in the shape's
/// color (lines and arrows are already broken around the box).
fn draw_label(
    img: &mut RgbaImage,
    font: &FontRef,
    annotation: &Annotation,
    label_box: egui::Rect,
    (ox, oy): (f32, f32),
) {
    let size = label_size(annotation.style.width);
    let text = text_bounds(Pos2::ZERO, &annotation.label, size);
    let top_left = label_box.center() - egui::vec2(ox, oy) - text.size() / 2.0;
    draw_text(
        img,
        font,
        (top_left.x, top_left.y),
        &annotation.label,
        size,
        annotation.style.color,
    );
}

/// The box text occupies when drawn from `pos` (its first line's top-left)
/// at `size` px, in the same pixels as `pos`.
pub fn text_bounds(pos: Pos2, text: &str, size: f32) -> egui::Rect {
    let Ok(font) = FontRef::try_from_slice(TEXT_FONT) else {
        return egui::Rect::from_min_size(pos, egui::vec2(size, size));
    };
    let scaled = font.as_scaled(
        font.pt_to_px_scale(size)
            .unwrap_or(ab_glyph::PxScale::from(size)),
    );
    let row_height = scaled.ascent() - scaled.descent() + scaled.line_gap();
    let lines: Vec<&str> = text.split('\n').collect();
    let width = lines
        .iter()
        .map(|line| {
            let mut previous = None;
            line.chars().fold(0.0, |x, ch| {
                let id = scaled.glyph_id(ch);
                let kern = previous.map_or(0.0, |prev| scaled.kern(prev, id));
                previous = Some(id);
                x + kern + scaled.h_advance(id)
            })
        })
        .fold(0.0_f32, f32::max);
    egui::Rect::from_min_size(pos, egui::vec2(width, row_height * lines.len() as f32))
}

/// Draws `text` with the annotation font: `size` is the em size in pixels
/// and `(x, y)` the first line's top-left, like egui lays it out (lines are
/// ascent − descent + line gap apart). Blends into the premultiplied pixels.
fn draw_text(
    img: &mut RgbaImage,
    font: &FontRef,
    (x, y): (f32, f32),
    text: &str,
    size: f32,
    color: egui::Color32,
) {
    let scaled = font.as_scaled(
        font.pt_to_px_scale(size)
            .unwrap_or(ab_glyph::PxScale::from(size)),
    );
    let row_height = scaled.ascent() - scaled.descent() + scaled.line_gap();
    let (w, h) = img.dimensions();
    let src = [color.r(), color.g(), color.b(), color.a()].map(f32::from);
    for (row, line) in text.split('\n').enumerate() {
        let baseline = y + row as f32 * row_height + scaled.ascent();
        let mut caret = x;
        let mut previous = None;
        for ch in line.chars() {
            let id = scaled.glyph_id(ch);
            if let Some(prev) = previous {
                caret += scaled.kern(prev, id);
            }
            let glyph = id.with_scale_and_position(scaled.scale(), point(caret, baseline));
            caret += scaled.h_advance(id);
            previous = Some(id);
            let Some(outline) = font.outline_glyph(glyph) else {
                continue;
            };
            let bounds = outline.px_bounds();
            outline.draw(|gx, gy, coverage| {
                let px = bounds.min.x as i64 + i64::from(gx);
                let py = bounds.min.y as i64 + i64::from(gy);
                if px < 0 || py < 0 || px >= i64::from(w) || py >= i64::from(h) {
                    return;
                }
                let a = coverage.clamp(0.0, 1.0) * src[3] / 255.0;
                let dst = &mut img.get_pixel_mut(px as u32, py as u32).0;
                for c in 0..3 {
                    dst[c] = (src[c] * a + f32::from(dst[c]) * (1.0 - a)).round() as u8;
                }
                dst[3] = (255.0 * a + f32::from(dst[3]) * (1.0 - a)).round() as u8;
            });
        }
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
        Annotation::new(
            shape,
            Style {
                color: PALETTE[1],
                width: 4.0,
            },
        )
    }

    #[test]
    fn a_step_is_a_filled_badge_with_its_explanation_beside_it() {
        let mut img = white(200, 80);
        let mut step = red(Shape::Step {
            center: pos2(30., 40.),
            number: 1,
        });
        step.label = "Here".into();
        render_annotations(&mut img, (0, 0), [&step]);
        // The badge is filled around its center, minus the white "1".
        assert!(red_pixels_in(&img, 12..48, 22..58) > 500);
        assert_ne!(img.get_pixel(30, 40).0, WHITE);
        // The explanation is drawn to the right of the badge.
        let label = step.label_box().unwrap();
        assert!(label.left() > 30. + crate::annotation::step_radius(4.0));
        let (x0, x1) = (label.left() as u32, label.right() as u32);
        assert!(red_pixels_in(&img, x0..x1, 25..55) > 0);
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
        // Width 4: the head is 20 px long (tip x 90, base x 70) and 7.2 px each
        // side at its base; the shaft stops 12 px before the tip. At x 82..83
        // the head spans y ~47.1..52.9, so pixel (82, 51) is fully inside the
        // head and past the shaft's 4 px stroke (y 48..52).
        assert_eq!(img.get_pixel(82, 51).0, RED);
        assert_eq!(img.get_pixel(72, 54).0, RED);
        assert_eq!(img.get_pixel(40, 50).0, RED);
    }

    #[test]
    fn ellipses_are_stroked_inside_their_box() {
        let mut img = white(100, 100);
        let ellipse = red(Shape::Ellipse(pos2(10., 20.), pos2(90., 80.)));
        render_annotations(&mut img, (0, 0), [&ellipse]);
        assert_eq!(img.get_pixel(50, 20).0, RED); // top of the curve
        assert_eq!(img.get_pixel(50, 50).0, WHITE); // inside
        assert_eq!(img.get_pixel(12, 22).0, WHITE); // the box corner is outside it
    }

    fn red_pixels_in(img: &RgbaImage, x: std::ops::Range<u32>, y: std::ops::Range<u32>) -> usize {
        y.flat_map(|y| x.clone().map(move |x| (x, y)))
            .filter(|&(x, y)| img.get_pixel(x, y).0 == RED)
            .count()
    }

    #[test]
    fn text_is_drawn_from_its_top_left_in_its_color() {
        let mut img = white(200, 120);
        let text = red(Shape::Text {
            pos: pos2(10., 10.),
            text: "Hi".into(),
            size: 40.0,
        });
        render_annotations(&mut img, (0, 0), [&text]);
        assert!(red_pixels_in(&img, 10..80, 10..60) > 100);
        assert_eq!(red_pixels_in(&img, 0..200, 70..120), 0);
        assert_eq!(red_pixels_in(&img, 0..9, 0..120), 0);
    }

    #[test]
    fn text_lines_stack_downwards() {
        let mut img = white(200, 200);
        let text = red(Shape::Text {
            pos: pos2(10., 10.),
            text: "A\nB".into(),
            size: 40.0,
        });
        render_annotations(&mut img, (0, 0), [&text]);
        // Line height is about 1.2 em: the second line is drawn around y 60..100.
        assert!(red_pixels_in(&img, 10..60, 62..100) > 100);
    }

    #[test]
    fn bent_lines_follow_their_curve() {
        let mut img = white(100, 100);
        let mut line = red(Shape::Line(pos2(10., 60.), pos2(90., 60.)));
        line.bend = Some(crate::annotation::bend_through(
            pos2(10., 60.),
            pos2(90., 60.),
            pos2(50., 20.),
        ));
        render_annotations(&mut img, (0, 0), [&line]);
        assert_eq!(img.get_pixel(50, 20).0, RED);
        assert_eq!(img.get_pixel(50, 60).0, WHITE);
    }

    #[test]
    fn arrow_labels_cut_the_arrow_and_take_its_color() {
        let mut img = RgbaImage::from_pixel(300, 200, Rgba([0, 0, 0, 255]));
        let mut arrow = red(Shape::Arrow(pos2(10., 100.), pos2(290., 100.)));
        arrow.label = "Hi".into();
        let gap = arrow.label_box().unwrap();
        render_annotations(&mut img, (0, 0), [&arrow]);
        // The shaft stops at the label's box...
        assert_eq!(img.get_pixel((gap.min.x - 6.0) as u32, 100).0, RED);
        assert_eq!(
            img.get_pixel((gap.min.x + 1.0) as u32, 100).0,
            [0, 0, 0, 255]
        );
        // ...and the text, in the arrow's color, sits in the gap.
        let text = (gap.min.x as u32..gap.max.x as u32)
            .flat_map(|x| (gap.min.y as u32..gap.max.y as u32).map(move |y| (x, y)))
            .filter(|&(x, y)| img.get_pixel(x, y).0 == RED)
            .count();
        assert!(text > 20, "label text in the arrow color, got {text} px");
    }

    #[test]
    fn rectangle_labels_are_centered_inside() {
        let mut img = RgbaImage::from_pixel(300, 200, Rgba([0, 0, 0, 255]));
        let mut rect = red(Shape::Rect(pos2(20., 20.), pos2(280., 180.)));
        rect.label = "Hi".into();
        render_annotations(&mut img, (0, 0), [&rect]);
        let middle = (120..180)
            .flat_map(|x| (80..120).map(move |y| (x, y)))
            .filter(|&(x, y)| img.get_pixel(x, y).0 == RED)
            .count();
        assert!(middle > 20, "label text in the middle, got {middle} px");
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
