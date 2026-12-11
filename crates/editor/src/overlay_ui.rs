//! The overlay's UI for one frame: frozen capture, dimming, the selection,
//! hints, and the confirm/cancel toolbar. Independent of windows and GPU so it
//! can be tested headless.

use crate::geometry::{PxRect, points_to_image_px, selection_rect};
use egui::{
    Align2, Color32, CornerRadius, CursorIcon, FontId, Key, PointerButton, Pos2, Rect, Stroke,
    StrokeKind, TextureHandle, pos2, vec2,
};

const DIM: Color32 = Color32::from_black_alpha(120);
const BORDER: Stroke = Stroke {
    width: 1.0,
    color: Color32::WHITE,
};
const PANEL: Color32 = Color32::from_rgba_premultiplied(24, 24, 24, 230);
const PANEL_HOVER: Color32 = Color32::from_rgba_premultiplied(60, 60, 60, 240);
const CONFIRM: Color32 = Color32::from_rgb(80, 200, 120);
const CANCEL: Color32 = Color32::from_rgb(235, 90, 90);
const BUTTON: f32 = 32.0;
const GAP: f32 = 6.0;
const MARGIN: f32 = 8.0;

const HINT_SELECT: &str = "Drag to select an area  ·  Esc to cancel";
const HINT_CONFIRM: &str = "Enter to copy  ·  Esc to cancel  ·  Drag to select again";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OverlayOutcome {
    Selected(PxRect),
    Cancelled,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ToolbarButton {
    Cancel,
    Confirm,
}

/// Where the confirm and cancel buttons go for a selection, in window points.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Toolbar {
    pub cancel: Rect,
    pub confirm: Rect,
}

impl Toolbar {
    fn hit(&self, p: Pos2) -> Option<ToolbarButton> {
        if self.confirm.contains(p) {
            Some(ToolbarButton::Confirm)
        } else if self.cancel.contains(p) {
            Some(ToolbarButton::Cancel)
        } else {
            None
        }
    }
}

/// Places the toolbar right-aligned below the selection; above it when there
/// is no room below; inside its bottom-right corner when neither fits. Always
/// kept on screen.
pub fn toolbar(sel: Rect, screen: Rect) -> Toolbar {
    let width = BUTTON * 2.0 + GAP;
    let top = if sel.max.y + MARGIN + BUTTON <= screen.max.y {
        sel.max.y + MARGIN
    } else if sel.min.y - MARGIN - BUTTON >= screen.min.y {
        sel.min.y - MARGIN - BUTTON
    } else {
        sel.max.y - MARGIN - BUTTON
    };
    let top = top.clamp(screen.min.y, screen.max.y - BUTTON);
    let right = sel.max.x.clamp(screen.min.x + width, screen.max.x);
    let size = vec2(BUTTON, BUTTON);
    Toolbar {
        cancel: Rect::from_min_size(pos2(right - width, top), size),
        confirm: Rect::from_min_size(pos2(right - BUTTON, top), size),
    }
}

/// The selection in progress, in window points.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct SelectionState {
    drag_start: Option<Pos2>,
    drag_now: Option<Pos2>,
    /// The finished selection waiting for confirm: points and capture pixels.
    selected: Option<(Rect, PxRect)>,
    /// The toolbar button the current press started on.
    pressed_button: Option<ToolbarButton>,
}

impl SelectionState {
    /// The finished selection waiting for confirm, in capture pixels.
    pub fn selected(&self) -> Option<PxRect> {
        self.selected.map(|(_, px)| px)
    }
}

/// Draws one overlay frame and reports when the user confirmed or cancelled.
///
/// The window shows the top-left `view_px` pixels of the `image_size` capture
/// at 1:1 (the window may be slightly smaller than the monitor).
///
/// Left drag selects; on release the selection stays, with confirm/cancel
/// buttons. Confirm or Enter returns `Selected` (capture pixels); cancel, Esc
/// or right click returns `Cancelled`. Dragging again replaces the selection;
/// a stray click keeps it.
pub fn overlay_ui(
    ui: &mut egui::Ui,
    state: &mut SelectionState,
    background: &TextureHandle,
    image_size: [u32; 2],
    view_px: [u32; 2],
) -> Option<OverlayOutcome> {
    let screen = ui.ctx().content_rect();
    let (escape, enter, right_click, pressed, released, pos) = ui.ctx().input(|i| {
        (
            i.key_pressed(Key::Escape),
            i.key_pressed(Key::Enter),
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
    if enter && let Some((_, px)) = state.selected {
        *state = SelectionState::default();
        return Some(OverlayOutcome::Selected(px));
    }

    let bar = state.selected.map(|(rect, _)| toolbar(rect, screen));
    if pressed && let Some(p) = pos {
        state.pressed_button = bar.and_then(|b| b.hit(p));
        if state.pressed_button.is_none() {
            state.drag_start = Some(p);
            state.drag_now = Some(p);
        }
    } else if state.drag_start.is_some() && pos.is_some() {
        state.drag_now = pos;
    }

    // The window shows the top-left `view_px` of the capture at 1:1, so points
    // map through the view; the selection may still extend to the full image.
    let to_px = |p: Pos2| points_to_image_px((p - screen.min).to_pos2(), screen.size(), view_px);
    let dragging = match (state.drag_start, state.drag_now) {
        (Some(a), Some(b)) => Some((
            Rect::from_two_pos(a, b),
            selection_rect(to_px(a), to_px(b), image_size),
        )),
        _ => None,
    };

    if released {
        if let Some(button) = state.pressed_button.take() {
            if bar.zip(pos).and_then(|(b, p)| b.hit(p)) == Some(button) {
                let outcome = match button {
                    ToolbarButton::Confirm => {
                        state.selected.map(|(_, px)| OverlayOutcome::Selected(px))
                    }
                    ToolbarButton::Cancel => Some(OverlayOutcome::Cancelled),
                };
                *state = SelectionState::default();
                return outcome;
            }
        } else if let Some((rect, Some(px))) = dragging {
            state.selected = Some((rect, px));
        }
        state.drag_start = None;
        state.drag_now = None;
    }

    // While dragging show the drag; otherwise the selection waiting for confirm.
    let shown = match (state.drag_start, dragging) {
        (Some(_), Some(d)) => Some(d),
        _ => state.selected.map(|(rect, px)| (rect, Some(px))),
    };
    let bar = (state.drag_start.is_none())
        .then(|| state.selected.map(|(rect, _)| toolbar(rect, screen)))
        .flatten();
    let hovered = bar.zip(pos).and_then(|(b, p)| b.hit(p));
    ui.ctx().set_cursor_icon(if hovered.is_some() {
        CursorIcon::PointingHand
    } else {
        CursorIcon::Crosshair
    });

    let painter = ui.painter();
    let uv = Rect::from_min_max(
        pos2(0.0, 0.0),
        pos2(
            view_px[0] as f32 / image_size[0] as f32,
            view_px[1] as f32 / image_size[1] as f32,
        ),
    );
    paint_selection(painter, screen, background, uv, shown);
    if let Some(bar) = bar {
        paint_toolbar(painter, bar, hovered);
    }
    if state.drag_start.is_none() {
        let hint = if state.selected.is_some() {
            HINT_CONFIRM
        } else {
            HINT_SELECT
        };
        paint_hint(painter, screen, hint);
    }
    None
}

fn paint_selection(
    painter: &egui::Painter,
    screen: Rect,
    background: &TextureHandle,
    uv: Rect,
    selection: Option<(Rect, Option<PxRect>)>,
) {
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
        // Above the selection, or inside it when there is no room on top.
        let (anchor, at) = if sel.min.y - screen.min.y > 20.0 {
            (Align2::LEFT_BOTTOM, sel.left_top() + vec2(0.0, -4.0))
        } else {
            (Align2::LEFT_TOP, sel.left_top() + vec2(4.0, 4.0))
        };
        painter.text(
            at,
            anchor,
            label,
            FontId::proportional(13.0),
            Color32::WHITE,
        );
    }
}

fn paint_toolbar(painter: &egui::Painter, bar: Toolbar, hovered: Option<ToolbarButton>) {
    for (rect, button) in [
        (bar.cancel, ToolbarButton::Cancel),
        (bar.confirm, ToolbarButton::Confirm),
    ] {
        let fill = if hovered == Some(button) {
            PANEL_HOVER
        } else {
            PANEL
        };
        painter.rect_filled(rect, CornerRadius::same(6), fill);
        let c = rect.center();
        let r = BUTTON * 0.22;
        match button {
            ToolbarButton::Cancel => {
                let stroke = Stroke::new(2.5, CANCEL);
                painter.line_segment([c + vec2(-r, -r), c + vec2(r, r)], stroke);
                painter.line_segment([c + vec2(-r, r), c + vec2(r, -r)], stroke);
            }
            ToolbarButton::Confirm => {
                let stroke = Stroke::new(2.5, CONFIRM);
                let corner = c + vec2(-r * 0.25, r * 0.75);
                painter.line_segment([c + vec2(-r, 0.0), corner], stroke);
                painter.line_segment([corner, c + vec2(r, -r * 0.8)], stroke);
            }
        }
    }
}

/// A small pill at the top center of the screen explaining what to do next.
fn paint_hint(painter: &egui::Painter, screen: Rect, text: &str) {
    let galley =
        painter.layout_no_wrap(text.to_owned(), FontId::proportional(14.0), Color32::WHITE);
    let pill = Rect::from_center_size(
        pos2(screen.center().x, screen.min.y + 32.0),
        galley.size() + vec2(24.0, 12.0),
    );
    painter.rect_filled(pill, CornerRadius::same(255), PANEL);
    painter.galley(pill.center() - galley.size() / 2.0, galley, Color32::WHITE);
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
        screen: egui::Vec2,
        view: [u32; 2],
    }

    impl Harness {
        fn new() -> Self {
            Self::with_view(vec2(100., 100.), IMAGE)
        }

        /// A window of `screen` points showing the top-left `view` pixels of
        /// the capture.
        fn with_view(screen: egui::Vec2, view: [u32; 2]) -> Self {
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
                screen,
                view,
            }
        }

        fn frame(&mut self, events: Vec<Event>) -> Option<OverlayOutcome> {
            let input = RawInput {
                screen_rect: Some(Rect::from_min_size(pos2(0., 0.), self.screen)),
                events,
                ..Default::default()
            };
            let mut outcome = None;
            self.ctx
                .run_ui(input, |ui| {
                    outcome = overlay_ui(ui, &mut self.state, &self.texture, IMAGE, self.view);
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

    fn key(key: Key) -> Event {
        Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Modifiers::NONE,
        }
    }

    fn click(x: f32, y: f32) -> Vec<Event> {
        vec![
            moved(x, y),
            button(x, y, PointerButton::Primary, true),
            button(x, y, PointerButton::Primary, false),
        ]
    }

    /// Drags from (10,10) to (50,40) points = image px (20,20)-(100,80).
    fn select(h: &mut Harness) {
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
            None
        );
    }

    const SELECTED: PxRect = PxRect {
        x: 20,
        y: 20,
        w: 80,
        h: 60,
    };

    fn screen() -> Rect {
        Rect::from_min_size(pos2(0., 0.), vec2(100., 100.))
    }

    fn selection_points() -> Rect {
        Rect::from_min_max(pos2(10., 10.), pos2(50., 40.))
    }

    fn drag(h: &mut Harness, from: (f32, f32), to: (f32, f32)) {
        h.frame(vec![
            moved(from.0, from.1),
            button(from.0, from.1, PointerButton::Primary, true),
        ]);
        h.frame(vec![moved(to.0, to.1)]);
        h.frame(vec![button(to.0, to.1, PointerButton::Primary, false)]);
    }

    #[test]
    fn window_one_row_short_still_maps_one_to_one() {
        // 200x200 capture, window shows the top 200x198 px in 100x99 points.
        let mut h = Harness::with_view(vec2(100., 99.), [200, 198]);
        drag(&mut h, (10., 10.), (50., 40.));
        assert_eq!(h.state.selected(), Some(SELECTED));
    }

    #[test]
    fn dragging_past_the_bottom_edge_reaches_the_last_row() {
        let mut h = Harness::with_view(vec2(100., 99.), [200, 198]);
        drag(&mut h, (10., 90.), (50., 150.));
        assert_eq!(
            h.state.selected(),
            Some(PxRect {
                x: 20,
                y: 180,
                w: 80,
                h: 20
            })
        );
    }

    #[test]
    fn release_keeps_selection_open() {
        let mut h = Harness::new();
        select(&mut h);
        assert_eq!(h.state.selected(), Some(SELECTED));
    }

    #[test]
    fn confirm_button_copies_selection() {
        let mut h = Harness::new();
        select(&mut h);
        let c = toolbar(selection_points(), screen()).confirm.center();
        assert_eq!(
            h.frame(click(c.x, c.y)),
            Some(OverlayOutcome::Selected(SELECTED))
        );
    }

    #[test]
    fn enter_copies_selection() {
        let mut h = Harness::new();
        select(&mut h);
        assert_eq!(
            h.frame(vec![key(Key::Enter)]),
            Some(OverlayOutcome::Selected(SELECTED))
        );
    }

    #[test]
    fn enter_without_selection_does_nothing() {
        let mut h = Harness::new();
        assert_eq!(h.frame(vec![key(Key::Enter)]), None);
    }

    #[test]
    fn cancel_button_cancels() {
        let mut h = Harness::new();
        select(&mut h);
        let c = toolbar(selection_points(), screen()).cancel.center();
        assert_eq!(h.frame(click(c.x, c.y)), Some(OverlayOutcome::Cancelled));
    }

    #[test]
    fn new_drag_replaces_selection() {
        let mut h = Harness::new();
        select(&mut h);
        // Starts below the toolbar, which sits at y 48..80 here.
        assert_eq!(
            h.frame(vec![
                moved(60., 82.),
                button(60., 82., PointerButton::Primary, true)
            ]),
            None
        );
        assert_eq!(h.frame(vec![moved(80., 98.)]), None);
        assert_eq!(
            h.frame(vec![button(80., 98., PointerButton::Primary, false)]),
            None
        );
        assert_eq!(
            h.state.selected(),
            Some(PxRect {
                x: 120,
                y: 164,
                w: 40,
                h: 32
            })
        );
    }

    #[test]
    fn stray_click_keeps_previous_selection() {
        let mut h = Harness::new();
        select(&mut h);
        assert_eq!(h.frame(click(80., 80.)), None);
        assert_eq!(h.state.selected(), Some(SELECTED));
    }

    #[test]
    fn toolbar_goes_below_selection_when_there_is_room() {
        let sel = Rect::from_min_max(pos2(200., 10.), pos2(500., 40.));
        let t = toolbar(sel, Rect::from_min_size(pos2(0., 0.), vec2(1000., 1000.)));
        assert!(t.cancel.min.y > 40. && t.confirm.min.y > 40.);
        assert!(t.cancel.max.x < t.confirm.min.x);
        assert!((t.confirm.max.x - 500.).abs() < 0.01);
    }

    #[test]
    fn toolbar_stays_on_screen_near_left_edge() {
        let screen = Rect::from_min_size(pos2(0., 0.), vec2(1000., 1000.));
        let t = toolbar(Rect::from_min_max(pos2(0., 10.), pos2(20., 40.)), screen);
        assert!(screen.contains_rect(t.cancel) && screen.contains_rect(t.confirm));
    }

    #[test]
    fn toolbar_stays_on_screen_at_bottom_edge() {
        let screen = Rect::from_min_size(pos2(0., 0.), vec2(1000., 1000.));
        let t = toolbar(
            Rect::from_min_max(pos2(100., 900.), pos2(400., 999.)),
            screen,
        );
        assert!(screen.contains_rect(t.cancel) && screen.contains_rect(t.confirm));
    }

    #[test]
    fn click_without_selection_keeps_overlay_open() {
        let mut h = Harness::new();
        assert_eq!(h.frame(click(10., 10.)), None);
        assert_eq!(h.state.selected(), None);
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
