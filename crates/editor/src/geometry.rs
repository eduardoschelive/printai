//! Selection geometry and the single logical-point → image-pixel conversion.

/// A rectangle in capture-image pixels (physical pixels).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PxRect {
    pub x: u32,
    pub y: u32,
    pub w: u32,
    pub h: u32,
}

/// Selections narrower or shorter than this are treated as accidental clicks.
pub const MIN_SELECTION_PX: u32 = 4;

/// Converts a point in window logical points to capture-image pixels.
///
/// Uses the ratio between the image size and the window size in points, so it
/// stays correct whatever the monitor's scale factor is. This is the only
/// place coordinates are converted.
pub fn points_to_image_px(
    p: egui::Pos2,
    window_points: egui::Vec2,
    image_size: [u32; 2],
) -> [f32; 2] {
    let sx = image_size[0] as f32 / window_points.x;
    let sy = image_size[1] as f32 / window_points.y;
    [p.x * sx, p.y * sy]
}

/// Builds the selected rectangle from two drag corners in image pixels.
///
/// Works for any drag direction, clamps to the image, rounds outward, and
/// returns `None` when the selection is too small to be intentional.
pub fn selection_rect(a: [f32; 2], b: [f32; 2], image_size: [u32; 2]) -> Option<PxRect> {
    let clamp = |v: f32, max: u32| v.clamp(0.0, max as f32);
    let x0 = clamp(a[0].min(b[0]), image_size[0]).floor() as u32;
    let y0 = clamp(a[1].min(b[1]), image_size[1]).floor() as u32;
    let x1 = clamp(a[0].max(b[0]), image_size[0]).ceil() as u32;
    let y1 = clamp(a[1].max(b[1]), image_size[1]).ceil() as u32;
    let (w, h) = (x1 - x0, y1 - y0);
    if w < MIN_SELECTION_PX || h < MIN_SELECTION_PX {
        return None;
    }
    Some(PxRect { x: x0, y: y0, w, h })
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{pos2, vec2};

    #[test]
    fn converts_at_scale_1() {
        assert_eq!(
            points_to_image_px(pos2(100., 50.), vec2(1920., 1080.), [1920, 1080]),
            [100., 50.]
        );
    }

    #[test]
    fn converts_at_scale_1_5() {
        assert_eq!(
            points_to_image_px(pos2(100., 50.), vec2(1280., 720.), [1920, 1080]),
            [150., 75.]
        );
    }

    #[test]
    fn normalizes_reverse_drag() {
        assert_eq!(
            selection_rect([50., 40.], [10., 10.], [100, 100]),
            Some(PxRect {
                x: 10,
                y: 10,
                w: 40,
                h: 30
            })
        );
    }

    #[test]
    fn rounds_outward() {
        assert_eq!(
            selection_rect([10.4, 10.6], [20.2, 20.1], [100, 100]),
            Some(PxRect {
                x: 10,
                y: 10,
                w: 11,
                h: 11
            })
        );
    }

    #[test]
    fn clamps_to_image() {
        assert_eq!(
            selection_rect([-20., -5.], [150., 50.], [100, 100]),
            Some(PxRect {
                x: 0,
                y: 0,
                w: 100,
                h: 50
            })
        );
    }

    #[test]
    fn tiny_selection_is_none() {
        assert_eq!(selection_rect([10., 10.], [12., 30.], [100, 100]), None);
    }

    #[test]
    fn click_without_drag_is_none() {
        assert_eq!(selection_rect([10., 10.], [10., 10.], [100, 100]), None);
    }
}
