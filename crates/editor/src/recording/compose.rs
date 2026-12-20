//! One recorded frame as it is kept: the screen, the drawings as they were
//! at that moment, and the cursor on top. And which file a recording
//! becomes.

use crate::annotation::Annotation;
use crate::options::RecordFormat;
use crate::render::render_annotations;
use image::RgbaImage;
use std::time::Duration;

/// A cursor's picture (straight alpha) and the pixel in it that points.
#[derive(Debug, Clone, PartialEq)]
pub struct CursorImage {
    pub image: RgbaImage,
    pub hotspot: (i32, i32),
}

/// A cursor and where it points, in global desktop pixels.
#[derive(Debug, Clone, Copy)]
pub struct CursorAt<'a> {
    pub cursor: &'a CursorImage,
    pub pos: (i32, i32),
}

/// Draws `annotations` and then `cursor` on `frame`, whose top-left pixel
/// is at `origin` on the desktop. Whatever falls outside is clipped.
pub fn compose(
    frame: &mut RgbaImage,
    origin: (i32, i32),
    annotations: &[Annotation],
    cursor: Option<CursorAt>,
) {
    if !annotations.is_empty() {
        render_annotations(frame, origin, annotations);
    }
    let Some(CursorAt { cursor, pos }) = cursor else {
        return;
    };
    let left = pos.0 - cursor.hotspot.0 - origin.0;
    let top = pos.1 - cursor.hotspot.1 - origin.1;
    let (w, h) = (frame.width() as i32, frame.height() as i32);
    for (cx, cy, src) in cursor.image.enumerate_pixels() {
        let (x, y) = (left + cx as i32, top + cy as i32);
        if x < 0 || y < 0 || x >= w || y >= h {
            continue;
        }
        let a = u32::from(src.0[3]);
        if a == 0 {
            continue;
        }
        let dst = frame.get_pixel_mut(x as u32, y as u32);
        for c in 0..3 {
            let blended = (u32::from(src.0[c]) * a + u32::from(dst.0[c]) * (255 - a) + 127) / 255;
            dst.0[c] = blended as u8;
        }
        dst.0[3] = dst.0[3].max(src.0[3]);
    }
}

/// What a finished recording becomes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OutputFormat {
    Gif,
    Mp4,
}

/// The file for a recording `recorded` long: as set, or with Auto a GIF up
/// to `gif_limit_secs` and an MP4 beyond.
pub fn choose_format(
    setting: RecordFormat,
    recorded: Duration,
    gif_limit_secs: u32,
) -> OutputFormat {
    match setting {
        RecordFormat::Gif => OutputFormat::Gif,
        RecordFormat::Mp4 => OutputFormat::Mp4,
        RecordFormat::Auto if recorded <= Duration::from_secs(u64::from(gif_limit_secs)) => {
            OutputFormat::Gif
        }
        RecordFormat::Auto => OutputFormat::Mp4,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::annotation::{PALETTE, Shape, Style};
    use egui::pos2;
    use image::Rgba;

    const WHITE: Rgba<u8> = Rgba([255, 255, 255, 255]);
    const RED: Rgba<u8> = Rgba([255, 0, 0, 255]);

    fn white(w: u32, h: u32) -> RgbaImage {
        RgbaImage::from_pixel(w, h, WHITE)
    }

    fn red_cursor() -> CursorImage {
        CursorImage {
            image: RgbaImage::from_pixel(3, 3, RED),
            hotspot: (1, 1),
        }
    }

    #[test]
    fn the_cursor_is_drawn_at_its_hotspot() {
        let mut frame = white(10, 10);
        let cursor = red_cursor();
        compose(
            &mut frame,
            (10, 10),
            &[],
            Some(CursorAt {
                cursor: &cursor,
                pos: (11, 11),
            }),
        );
        for (x, y) in [(0, 0), (2, 0), (0, 2), (2, 2)] {
            assert_eq!(*frame.get_pixel(x, y), RED, "({x}, {y})");
        }
        assert_eq!(*frame.get_pixel(3, 3), WHITE);
    }

    #[test]
    fn a_cursor_off_the_frame_is_clipped() {
        let mut frame = white(10, 10);
        let cursor = red_cursor();
        compose(
            &mut frame,
            (0, 0),
            &[],
            Some(CursorAt {
                cursor: &cursor,
                pos: (-50, -50),
            }),
        );
        assert_eq!(frame, white(10, 10));
    }

    #[test]
    fn undone_drawings_are_not_in_later_frames() {
        let rect = Annotation::new(
            Shape::Rect(pos2(2.0, 2.0), pos2(30.0, 30.0)),
            Style {
                color: PALETTE[1],
                width: 4.0,
            },
        );
        let reds = |img: &RgbaImage| {
            img.pixels()
                .filter(|p| p.0[0] > 200 && p.0[1] < 100)
                .count()
        };
        let mut before = white(40, 40);
        compose(&mut before, (0, 0), std::slice::from_ref(&rect), None);
        assert!(reds(&before) > 0);
        let mut after = white(40, 40);
        compose(&mut after, (0, 0), &[], None);
        assert_eq!(reds(&after), 0);
    }

    #[test]
    fn auto_picks_gif_up_to_the_limit() {
        let secs = Duration::from_secs;
        assert_eq!(
            choose_format(RecordFormat::Auto, secs(10), 10),
            OutputFormat::Gif
        );
        assert_eq!(
            choose_format(RecordFormat::Auto, Duration::from_millis(10_001), 10),
            OutputFormat::Mp4
        );
        assert_eq!(
            choose_format(RecordFormat::Gif, secs(300), 10),
            OutputFormat::Gif
        );
        assert_eq!(
            choose_format(RecordFormat::Mp4, secs(1), 10),
            OutputFormat::Mp4
        );
    }
}
