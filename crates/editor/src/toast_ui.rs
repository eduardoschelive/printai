//! The small note that pops up once a copy or save is really done (or
//! failed): a dark pill at the bottom of the screen the capture was taken
//! on, gone after a moment. Text, layout, timing and painting only, so it
//! can be tested headless.

use egui::{Align2, Color32, CursorIcon, FontId, Id, Pos2, Rect, Sense, Stroke, Vec2, pos2, vec2};

const PANEL: Color32 = Color32::from_rgb(22, 20, 28);
const BORDER: Color32 = Color32::from_rgba_premultiplied(20, 20, 20, 20);
const ACCENT: Color32 = Color32::from_rgb(139, 92, 246);
const FAILED: Color32 = Color32::from_rgb(239, 68, 68);
const TEXT: Color32 = Color32::from_rgb(236, 233, 245);
const TEXT_MUTED: Color32 = Color32::from_rgb(170, 164, 188);

/// Sizes, in points.
pub const FONT_SIZE: f32 = 13.5;
const HEIGHT: f32 = 40.0;
const PADDING: f32 = 14.0;
const ICON: f32 = 18.0;
const ICON_GAP: f32 = 10.0;
/// Room around the pill for its shadow.
const MARGIN: f32 = 10.0;
/// How far above the bottom of the screen it sits, in points.
const BOTTOM_GAP: f32 = 72.0;

/// Timing, in seconds.
const POP: f64 = 0.18;
const FADE: f64 = 0.35;
const SHOWN: f64 = 2.2;
/// A saved file's note stays longer: it can be clicked.
const SHOWN_SAVED: f64 = 3.5;

/// What the note says.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Notice {
    Copied,
    /// Saved as `file` (its name), and put on the clipboard too when
    /// `copied`.
    Saved {
        file: String,
        copied: bool,
    },
    /// What could not be done.
    Failed(&'static str),
}

impl Notice {
    /// The first words, in full color.
    pub fn title(&self) -> &str {
        match self {
            Self::Copied => "Copied to clipboard",
            Self::Saved { copied: false, .. } => "Saved",
            Self::Saved { copied: true, .. } => "Saved and copied",
            Self::Failed(what) => what,
        }
    }

    /// What follows, muted: the file's name.
    pub fn detail(&self) -> Option<&str> {
        match self {
            Self::Saved { file, .. } => Some(file),
            _ => None,
        }
    }

    /// A saved file's note opens its folder when clicked.
    pub fn clickable(&self) -> bool {
        matches!(self, Self::Saved { .. })
    }

    fn shown_for(&self) -> f64 {
        if self.clickable() { SHOWN_SAVED } else { SHOWN }
    }
}

/// The window's size in points for a note whose text is `text_width`
/// points wide.
pub fn toast_size(text_width: f32) -> Vec2 {
    vec2(
        PADDING + ICON + ICON_GAP + text_width + PADDING + 2.0 * MARGIN,
        HEIGHT + 2.0 * MARGIN,
    )
}

/// The window's top left in physical pixels: centered at the bottom of
/// `monitor` (physical pixels), clear of the taskbar; `size` in pixels and
/// `scale` in pixels per point.
pub fn toast_position(monitor: Rect, size: Vec2, scale: f32) -> Pos2 {
    let x = monitor.center().x - size.x / 2.0;
    let y = monitor.max.y - size.y - BOTTOM_GAP * scale;
    pos2(
        x.clamp(monitor.min.x, (monitor.max.x - size.x).max(monitor.min.x)),
        y.clamp(monitor.min.y, (monitor.max.y - size.y).max(monitor.min.y)),
    )
}

/// What a click on the note asks for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ToastOutcome {
    /// Show the saved file in its folder.
    ShowFile,
}

/// The note on show and since when.
#[derive(Debug, Default)]
pub struct ToastState {
    notice: Option<(Notice, f64)>,
    /// While the pointer is over it, it stays; the time it spent there is
    /// added to its life.
    hovered_since: Option<f64>,
    held: f64,
}

impl ToastState {
    pub fn show(&mut self, notice: Notice, now: f64) {
        *self = Self {
            notice: Some((notice, now)),
            ..Self::default()
        };
    }

    pub fn notice(&self) -> Option<&Notice> {
        self.notice.as_ref().map(|(n, _)| n)
    }

    /// How visible the note is at `now`: 0 before and after, 1 in between.
    fn alpha(&self, now: f64) -> f32 {
        let Some((notice, since)) = &self.notice else {
            return 0.0;
        };
        let held = self.held + self.hovered_since.map_or(0.0, |h| now - h);
        let age = now - since - held.max(0.0);
        let appear = (age / POP).clamp(0.0, 1.0);
        let fade = ((age - notice.shown_for()) / FADE).clamp(0.0, 1.0);
        (appear * (1.0 - fade)) as f32
    }

    /// How long until the note looks different, in seconds from `now`: 0
    /// while it pops in or fades, the time left before the fade while it
    /// stays, `None` while hovered (moving the pointer wakes it) or gone.
    pub fn next_change(&self, now: f64) -> Option<f64> {
        let (notice, since) = self.notice.as_ref()?;
        if self.hovered_since.is_some() || self.finished(now) {
            return None;
        }
        let age = now - since - self.held;
        let fade = notice.shown_for();
        Some(if age < POP || age >= fade {
            0.0
        } else {
            fade - age
        })
    }

    /// Whether the note has come and gone by `now`.
    pub fn finished(&self, now: f64) -> bool {
        match &self.notice {
            None => true,
            Some((notice, since)) => {
                self.hovered_since.is_none() && now - since - self.held >= notice.shown_for() + FADE
            }
        }
    }
}

/// Draws the note filling the window and handles a click on it. Returns
/// the click's outcome, and whether it still needs frames (it is moving).
pub fn toast_ui(
    ui: &mut egui::Ui,
    state: &mut ToastState,
    now: f64,
) -> (Option<ToastOutcome>, bool) {
    let Some(notice) = state.notice().cloned() else {
        return (None, false);
    };
    let window = ui.ctx().content_rect();
    let pill = window.shrink(MARGIN);
    let response = ui.interact(pill, Id::unique("toast"), Sense::click());
    let hovered = notice.clickable() && response.hovered();
    match (hovered, state.hovered_since) {
        (true, None) => state.hovered_since = Some(now),
        (false, Some(since)) => {
            state.held += now - since;
            state.hovered_since = None;
        }
        _ => {}
    }
    let alpha = state.alpha(now);
    match state.next_change(now) {
        Some(0.0) => ui.ctx().request_repaint(),
        Some(later) => ui
            .ctx()
            .request_repaint_after(std::time::Duration::from_secs_f64(later)),
        None => {}
    }
    let painter = ui.painter();
    for (grow, strength) in [(6.0, 0.10), (3.0, 0.16)] {
        painter.rect_filled(
            pill.expand(grow).translate(vec2(0.0, 2.0)),
            HEIGHT / 2.0 + grow,
            Color32::from_black_alpha((255.0 * strength * alpha) as u8),
        );
    }
    painter.rect_filled(pill, HEIGHT / 2.0, PANEL.gamma_multiply(alpha));
    let border = if hovered { ACCENT } else { BORDER };
    painter.rect_stroke(
        pill,
        HEIGHT / 2.0,
        Stroke::new(1.0, border.gamma_multiply(alpha)),
        egui::StrokeKind::Inside,
    );

    // A check in an accent disc, or a cross in a red one.
    let center = pos2(pill.left() + PADDING + ICON / 2.0, pill.center().y);
    let failed = matches!(notice, Notice::Failed(_));
    let disc = if failed { FAILED } else { ACCENT };
    painter.circle_filled(center, ICON / 2.0, disc.gamma_multiply(alpha));
    let mark = Stroke::new(2.0, Color32::WHITE.gamma_multiply(alpha));
    if failed {
        let d = ICON * 0.18;
        painter.line_segment([center + vec2(-d, -d), center + vec2(d, d)], mark);
        painter.line_segment([center + vec2(-d, d), center + vec2(d, -d)], mark);
    } else {
        painter.add(egui::Shape::line(
            vec![
                center + vec2(-ICON * 0.22, 0.0),
                center + vec2(-ICON * 0.06, ICON * 0.16),
                center + vec2(ICON * 0.24, -ICON * 0.16),
            ],
            mark,
        ));
    }

    let font = FontId::proportional(FONT_SIZE);
    let left = pos2(center.x + ICON / 2.0 + ICON_GAP, pill.center().y);
    let title = painter.text(
        left,
        Align2::LEFT_CENTER,
        notice.title(),
        font.clone(),
        TEXT.gamma_multiply(alpha),
    );
    if let Some(detail) = notice.detail() {
        painter.text(
            pos2(title.right() + 6.0, left.y),
            Align2::LEFT_CENTER,
            detail,
            font,
            TEXT_MUTED.gamma_multiply(alpha),
        );
    }

    let outcome = (notice.clickable() && response.clicked()).then_some(ToastOutcome::ShowFile);
    if notice.clickable() {
        response.on_hover_cursor(CursorIcon::PointingHand);
    }
    (outcome, !state.finished(now))
}

/// The text's width in points, measured inside a frame with the fonts the
/// note is painted with.
pub fn text_width(painter: &egui::Painter, notice: &Notice) -> f32 {
    let font = FontId::proportional(FONT_SIZE);
    let measure = |text: &str| {
        painter
            .layout_no_wrap(text.to_owned(), font.clone(), TEXT)
            .size()
            .x
    };
    let title = measure(notice.title());
    match notice.detail() {
        Some(detail) => title + 6.0 + measure(detail),
        None => title,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{Event, PointerButton, RawInput};

    fn saved() -> Notice {
        Notice::Saved {
            file: "printai-2026-12-23_08-40-00.png".into(),
            copied: false,
        }
    }

    #[test]
    fn each_notice_says_what_happened() {
        assert_eq!(Notice::Copied.title(), "Copied to clipboard");
        assert_eq!(saved().title(), "Saved");
        assert_eq!(saved().detail(), Some("printai-2026-12-23_08-40-00.png"));
        let both = Notice::Saved {
            file: "a.png".into(),
            copied: true,
        };
        assert_eq!(both.title(), "Saved and copied");
        assert_eq!(Notice::Failed("Couldn't copy").title(), "Couldn't copy");
        assert!(saved().clickable() && !Notice::Copied.clickable());
    }

    #[test]
    fn it_sits_centered_above_the_bottom_of_its_screen() {
        let monitor = Rect::from_min_size(pos2(-1920.0, 357.0), vec2(1920.0, 1080.0));
        let size = vec2(300.0, 60.0);
        let at = toast_position(monitor, size, 1.5);
        assert_eq!(at.x, -1920.0 + 960.0 - 150.0);
        assert_eq!(at.y, 357.0 + 1080.0 - 60.0 - 72.0 * 1.5);
        assert!(toast_size(100.0).x > 100.0 + 2.0 * PADDING);
    }

    #[test]
    fn it_wants_frames_only_while_it_moves() {
        let mut state = ToastState::default();
        assert_eq!(state.next_change(0.0), None);
        state.show(Notice::Copied, 10.0);
        assert_eq!(state.next_change(10.0), Some(0.0), "popping in");
        let staying = state.next_change(10.0 + POP + 0.01).unwrap();
        assert!((staying - (SHOWN - POP - 0.01)).abs() < 1e-9, "{staying}");
        assert_eq!(state.next_change(10.0 + SHOWN + 0.01), Some(0.0), "fading");
        assert_eq!(state.next_change(10.0 + SHOWN + FADE + 0.01), None, "gone");
    }

    #[test]
    fn it_pops_in_stays_and_fades_away() {
        let mut state = ToastState::default();
        assert!(state.finished(0.0));
        state.show(Notice::Copied, 10.0);
        assert_eq!(state.alpha(10.0), 0.0);
        assert_eq!(state.alpha(10.0 + POP), 1.0);
        assert_eq!(state.alpha(10.0 + SHOWN), 1.0);
        assert!(state.alpha(10.0 + SHOWN + FADE / 2.0) < 1.0);
        assert!(!state.finished(10.0 + SHOWN));
        assert!(state.finished(10.0 + SHOWN + FADE + 0.01));
        // A saved file's note stays longer.
        state.show(saved(), 0.0);
        assert_eq!(state.alpha(SHOWN + FADE), 1.0);
    }

    struct Harness {
        ctx: egui::Context,
        state: ToastState,
    }

    impl Harness {
        fn frame(&mut self, now: f64, events: Vec<Event>) -> (Option<ToastOutcome>, bool) {
            let input = RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, toast_size(200.0))),
                time: Some(now),
                events,
                ..Default::default()
            };
            let mut result = (None, false);
            self.ctx
                .run_ui(input, |ui| {
                    result = toast_ui(ui, &mut self.state, now);
                })
                .drop_without_applying_deltas();
            result
        }
    }

    fn click_at(p: Pos2) -> Vec<Event> {
        let button = |pressed| Event::PointerButton {
            pos: p,
            button: PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        vec![Event::PointerMoved(p), button(true), button(false)]
    }

    #[test]
    fn a_saved_note_shows_its_file_when_clicked_and_waits_while_hovered() {
        let mut h = Harness {
            ctx: egui::Context::default(),
            state: ToastState::default(),
        };
        let middle = pos2(100.0, 30.0);
        h.state.show(Notice::Copied, 0.0);
        assert_eq!(h.frame(0.5, click_at(middle)).0, None, "nothing to open");
        h.state.show(saved(), 0.0);
        h.frame(0.5, vec![Event::PointerMoved(middle)]);
        // Hovered past its time: still there.
        let (_, moving) = h.frame(SHOWN_SAVED + FADE + 1.0, vec![]);
        assert!(moving && !h.state.finished(SHOWN_SAVED + FADE + 1.0));
        assert_eq!(
            h.frame(SHOWN_SAVED + FADE + 1.1, click_at(middle)).0,
            Some(ToastOutcome::ShowFile)
        );
    }
}
