//! The overlay's UI for one frame: frozen capture, dimming, and the selection.
//! Independent of windows and GPU so it can be tested headless.

use crate::geometry::{PxRect, points_to_image_px, selection_rect};
use egui::{
    Align2, Color32, FontId, Key, PointerButton, Pos2, Rect, Stroke, StrokeKind, TextureHandle,
    pos2,
};

const DIM: Color32 = Color32::from_black_alpha(120);
const BORDER: Stroke = Stroke {
    width: 1.0,
    color: Color32::WHITE,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OverlayOutcome {
    Selected(PxRect),
    Cancelled,
}

/// The drag in progress, in window points.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct SelectionState {
    drag_start: Option<Pos2>,
    drag_now: Option<Pos2>,
}

/// Draws one overlay frame and reports when the user finished or cancelled.
///
/// Left drag selects; releasing returns `Selected` with the rectangle in
/// capture pixels. A click or tiny drag resets and keeps the overlay open.
/// Esc or right click returns `Cancelled`.
pub fn overlay_ui(
    ui: &mut egui::Ui,
    state: &mut SelectionState,
    background: &TextureHandle,
    image_size: [u32; 2],
) -> Option<OverlayOutcome> {
    let screen = ui.ctx().content_rect();
    let (escape, right_click, pressed, released, pos) = ui.ctx().input(|i| {
        (
            i.key_pressed(Key::Escape),
            i.pointer.button_pressed(PointerButton::Secondary),
            i.pointer.button_pressed(PointerButton::Primary),
            i.pointer.button_released(PointerButton::Primary),
            i.pointer.latest_pos(),
        )
    });

    if escape || right_click {
        *state = SelectionState::default();
        return Some(OverlayOutcome::Cancelled);
    }
    if pressed {
        state.drag_start = pos;
        state.drag_now = pos;
    } else if state.drag_start.is_some() && pos.is_some() {
        state.drag_now = pos;
    }

    let to_px = |p: Pos2| points_to_image_px((p - screen.min).to_pos2(), screen.size(), image_size);
    let selection = match (state.drag_start, state.drag_now) {
        (Some(a), Some(b)) => Some((
            Rect::from_two_pos(a, b),
            selection_rect(to_px(a), to_px(b), image_size),
        )),
        _ => None,
    };

    paint(ui.painter(), screen, background, selection);

    if released {
        let result = selection
            .and_then(|(_, px)| px)
            .map(OverlayOutcome::Selected);
        *state = SelectionState::default();
        return result;
    }
    None
}

fn paint(
    painter: &egui::Painter,
    screen: Rect,
    background: &TextureHandle,
    selection: Option<(Rect, Option<PxRect>)>,
) {
    let uv = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
    painter.image(background.id(), screen, uv, Color32::WHITE);

    let Some((sel, px)) = selection else {
        painter.rect_filled(screen, 0.0, DIM);
        return;
    };
    // Dim everything around the selection with four bands.
    let bands = [
        Rect::from_min_max(screen.min, pos2(screen.max.x, sel.min.y)),
        Rect::from_min_max(pos2(screen.min.x, sel.max.y), screen.max),
        Rect::from_min_max(pos2(screen.min.x, sel.min.y), pos2(sel.min.x, sel.max.y)),
        Rect::from_min_max(pos2(sel.max.x, sel.min.y), pos2(screen.max.x, sel.max.y)),
    ];
    for band in bands {
        painter.rect_filled(band, 0.0, DIM);
    }
    painter.rect_stroke(sel, 0.0, BORDER, StrokeKind::Outside);

    if let Some(px) = px {
        let label = format!("{} × {}", px.w, px.h);
        let font = FontId::proportional(13.0);
        // Above the selection, or inside it when there is no room on top.
        let (anchor, at) = if sel.min.y - screen.min.y > 20.0 {
            (Align2::LEFT_BOTTOM, sel.left_top() + egui::vec2(0.0, -4.0))
        } else {
            (Align2::LEFT_TOP, sel.left_top() + egui::vec2(4.0, 4.0))
        };
        painter.text(at, anchor, label, font, Color32::WHITE);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{Event, Key, Modifiers, PointerButton, RawInput, Rect, pos2, vec2};

    const IMAGE: [u32; 2] = [200, 200];

    struct Harness {
        ctx: egui::Context,
        texture: egui::TextureHandle,
        state: SelectionState,
    }

    impl Harness {
        fn new() -> Self {
            let ctx = egui::Context::default();
            let texture = ctx.load_texture(
                "capture",
                egui::ColorImage::filled([2, 2], egui::Color32::GRAY),
                egui::TextureOptions::NEAREST,
            );
            Self {
                ctx,
                texture,
                state: SelectionState::default(),
            }
        }

        fn frame(&mut self, events: Vec<Event>) -> Option<OverlayOutcome> {
            let input = RawInput {
                screen_rect: Some(Rect::from_min_size(pos2(0., 0.), vec2(100., 100.))),
                events,
                ..Default::default()
            };
            let mut outcome = None;
            self.ctx
                .run_ui(input, |ui| {
                    outcome = overlay_ui(ui, &mut self.state, &self.texture, IMAGE);
                })
                .drop_without_applying_deltas();
            outcome
        }
    }

    fn button(x: f32, y: f32, button: PointerButton, pressed: bool) -> Event {
        Event::PointerButton {
            pos: pos2(x, y),
            button,
            pressed,
            modifiers: Modifiers::NONE,
        }
    }

    fn moved(x: f32, y: f32) -> Event {
        Event::PointerMoved(pos2(x, y))
    }

    #[test]
    fn drag_selects_in_image_pixels() {
        let mut h = Harness::new();
        assert_eq!(
            h.frame(vec![
                moved(10., 10.),
                button(10., 10., PointerButton::Primary, true)
            ]),
            None
        );
        assert_eq!(h.frame(vec![moved(50., 40.)]), None);
        assert_eq!(
            h.frame(vec![button(50., 40., PointerButton::Primary, false)]),
            Some(OverlayOutcome::Selected(PxRect {
                x: 20,
                y: 20,
                w: 80,
                h: 60
            }))
        );
    }

    #[test]
    fn click_keeps_overlay_open() {
        let mut h = Harness::new();
        assert_eq!(
            h.frame(vec![
                moved(10., 10.),
                button(10., 10., PointerButton::Primary, true)
            ]),
            None
        );
        assert_eq!(
            h.frame(vec![button(10., 10., PointerButton::Primary, false)]),
            None
        );
        assert_eq!(h.state, SelectionState::default());
    }

    #[test]
    fn escape_cancels() {
        let mut h = Harness::new();
        let esc = Event::Key {
            key: Key::Escape,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Modifiers::NONE,
        };
        assert_eq!(h.frame(vec![esc]), Some(OverlayOutcome::Cancelled));
    }

    #[test]
    fn right_click_cancels() {
        let mut h = Harness::new();
        assert_eq!(
            h.frame(vec![
                moved(10., 10.),
                button(10., 10., PointerButton::Secondary, true)
            ]),
            Some(OverlayOutcome::Cancelled)
        );
    }
}
