//! The selection across the whole desktop. Monitors are rectangles in global
//! physical pixels (the virtual desktop); a selection can span several of
//! them. Every overlay window feeds its pointer input here and paints only
//! the part that falls on its monitor.

use crate::anim::{Tween, ease_in_out_cubic};
pub use crate::overlay_ui::CaptureMode;
use egui::{Pos2, Rect, Vec2, pos2};

/// Drags narrower or shorter than this (in pixels) are accidental clicks.
pub const MIN_SELECTION_PX: f32 = 4.0;
/// How long the Screen frame takes to slide/resize to another monitor.
const SLIDE_TIME: f32 = 0.32;
/// How long a highlight takes to appear the first time.
const APPEAR_TIME: f32 = 0.2;
/// It appears at this fraction of its size, then settles to full size.
const APPEAR_SCALE: f32 = 0.94;
/// How long a monitor takes to light up or dim down.
const LIT_TIME: f32 = 0.22;

/// A rectangle on the desktop in whole physical pixels; may be negative.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DeskRect {
    pub x: i32,
    pub y: i32,
    pub w: u32,
    pub h: u32,
}

impl DeskRect {
    /// The smallest pixel rectangle covering `r` (rounded outward).
    pub fn covering(r: Rect) -> Self {
        let (x0, y0) = (r.min.x.floor(), r.min.y.floor());
        let (x1, y1) = (r.max.x.ceil(), r.max.y.ceil());
        Self {
            x: x0 as i32,
            y: y0 as i32,
            w: (x1 - x0).max(0.0) as u32,
            h: (y1 - y0).max(0.0) as u32,
        }
    }
}

/// The selection state shared by every overlay, in global physical pixels.
#[derive(Debug, Clone)]
pub struct Desktop {
    monitors: Vec<Rect>,
    bounds: Rect,
    mode: CaptureMode,
    /// Last pointer position and the monitor whose window reported it.
    pointer: Option<(usize, Pos2)>,
    /// Screen mode: the monitor last under the pointer (kept over gaps).
    hovered: Option<usize>,
    /// A rectangle being dragged: start and current corner.
    drag: Option<(Pos2, Pos2)>,
    /// Moving the selection: where it is held, from its top-left.
    moving: Option<Vec2>,
    selected: Option<Rect>,
    highlight: Option<Tween<Rect>>,
    /// Per monitor: 1 when undimmed in Screen / All screens mode, 0 dimmed.
    lit: Vec<Tween<f32>>,
    revision: u64,
}

impl Desktop {
    /// `cursor` (global) picks the monitor Screen mode highlights at first.
    pub fn new(monitors: Vec<Rect>, mode: CaptureMode, cursor: Option<Pos2>) -> Self {
        let bounds = monitors
            .iter()
            .copied()
            .reduce(|a, b| a.union(b))
            .unwrap_or(Rect::NOTHING);
        let hovered = cursor.and_then(|c| monitors.iter().position(|m| m.contains(c)));
        let lit = vec![Tween::new(0.0); monitors.len()];
        Self {
            monitors,
            bounds,
            mode,
            pointer: None,
            hovered,
            drag: None,
            moving: None,
            selected: None,
            highlight: None,
            lit,
            revision: 0,
        }
    }

    /// Same as `new`, from `(x, y, width, height)` monitor rectangles and a
    /// cursor position in physical pixels.
    pub fn from_pixels(
        monitors: &[(i32, i32, u32, u32)],
        mode: CaptureMode,
        cursor: Option<(i32, i32)>,
    ) -> Self {
        let rects = monitors
            .iter()
            .map(|&(x, y, w, h)| {
                Rect::from_min_size(pos2(x as f32, y as f32), Vec2::new(w as f32, h as f32))
            })
            .collect();
        Self::new(rects, mode, cursor.map(|(x, y)| pos2(x as f32, y as f32)))
    }

    pub fn monitors(&self) -> &[Rect] {
        &self.monitors
    }

    pub fn mode(&self) -> CaptureMode {
        self.mode
    }

    /// Bumped on every change, so every overlay knows to redraw.
    pub fn revision(&self) -> u64 {
        self.revision
    }

    fn changed(&mut self) {
        self.revision += 1;
    }

    pub fn set_mode(&mut self, mode: CaptureMode) {
        self.mode = mode;
        self.clear();
    }

    /// Drops the selection and any drag or move.
    pub fn clear(&mut self) {
        self.drag = None;
        self.moving = None;
        self.selected = None;
        self.changed();
    }

    pub fn selection(&self) -> Option<Rect> {
        self.selected
    }

    pub fn has_selection(&self) -> bool {
        self.selected.is_some()
    }

    /// Dragging a new rectangle or moving the selection.
    pub fn is_dragging(&self) -> bool {
        self.drag.is_some() || self.moving.is_some()
    }

    pub fn is_moving(&self) -> bool {
        self.moving.is_some()
    }

    /// The pointer moved over (or, with `None`, left) `monitor`'s window.
    pub fn pointer_moved(&mut self, monitor: usize, p: Option<Pos2>) {
        let Some(p) = p else {
            if self.pointer.is_some_and(|(m, _)| m == monitor) {
                self.pointer = None;
                self.changed();
            }
            return;
        };
        if self.pointer == Some((monitor, p)) {
            return;
        }
        self.pointer = Some((monitor, p));
        if let Some(m) = self.monitor_at(p) {
            self.hovered = Some(m);
        }
        if let Some((start, _)) = self.drag {
            self.drag = Some((start, self.clamp_point(p)));
        }
        if let (Some(grab), Some(sel)) = (self.moving, self.selected) {
            self.selected = Some(self.clamp_rect(Rect::from_min_size(p - grab, sel.size())));
        }
        self.changed();
    }

    /// Primary button down at `p` (not on a toolbar or mode button).
    pub fn press(&mut self, p: Pos2) {
        match self.mode {
            CaptureMode::Area => match self.selected {
                Some(sel) if sel.contains(p) => self.moving = Some(p - sel.min),
                _ => self.drag = Some((self.clamp_point(p), self.clamp_point(p))),
            },
            CaptureMode::Screen => {
                if let Some(m) = self.monitor_at(p) {
                    self.hovered = Some(m);
                    self.selected = Some(self.monitors[m]);
                }
            }
            CaptureMode::AllScreens => self.selected = Some(self.bounds),
        }
        self.changed();
    }

    /// Primary button up at `p`.
    pub fn release(&mut self, p: Pos2) {
        self.moving = None;
        if let Some((start, _)) = self.drag.take() {
            let rect = Rect::from_two_pos(start, self.clamp_point(p));
            if rect.width() >= MIN_SELECTION_PX && rect.height() >= MIN_SELECTION_PX {
                self.selected = Some(rect);
            }
        }
        self.changed();
    }

    /// The selection to copy, in whole pixels.
    pub fn confirm(&self) -> Option<DeskRect> {
        self.selected.map(DeskRect::covering)
    }

    /// The monitor whose overlay shows the ✓/✕ toolbar: the one holding the
    /// selection's bottom-right corner, else the one it covers most.
    pub fn toolbar_monitor(&self) -> Option<usize> {
        let sel = self.selected?;
        self.monitor_at(sel.max - Vec2::splat(0.5))
            .or_else(|| self.most_covered(sel))
    }

    /// The monitor whose overlay shows the size label: the one holding the
    /// top-left corner, else the one it covers most.
    pub fn label_monitor(&self) -> Option<usize> {
        let sel = self.current_rect()?;
        self.monitor_at(sel.min).or_else(|| self.most_covered(sel))
    }

    /// The rectangle being dragged, or else the selection.
    pub fn current_rect(&self) -> Option<Rect> {
        match self.drag {
            Some((a, b)) => Some(Rect::from_two_pos(a, b)),
            None => self.selected,
        }
    }

    /// What to keep undimmed now, animating between targets. In Screen mode
    /// this is a frame that first appears slightly smaller and settles, then
    /// slides and resizes from monitor to monitor; while it travels, the
    /// monitors cross-fade between lit and dimmed (see `lit`).
    pub fn highlight(&mut self, now: f64) -> Option<Rect> {
        let screen_target = self
            .selected
            .and_then(|r| self.monitors.iter().position(|m| *m == r))
            .or(self.hovered);
        for (i, lit) in self.lit.iter_mut().enumerate() {
            let on = match self.mode {
                CaptureMode::Area => false,
                CaptureMode::Screen => screen_target == Some(i),
                CaptureMode::AllScreens => true,
            };
            lit.set(if on { 1.0 } else { 0.0 }, now, LIT_TIME);
        }

        let target = match self.mode {
            CaptureMode::Area => self.current_rect(),
            CaptureMode::Screen => self.selected.or(screen_target.map(|m| self.monitors[m])),
            CaptureMode::AllScreens => Some(self.bounds),
        };
        let Some(target) = target else {
            self.highlight = None;
            return None;
        };
        match self.highlight.as_mut() {
            None if self.mode == CaptureMode::Area => self.highlight = Some(Tween::new(target)),
            None => {
                let start = Rect::from_center_size(target.center(), target.size() * APPEAR_SCALE);
                let mut tween = Tween::new(start);
                tween.set(target, now, APPEAR_TIME);
                self.highlight = Some(tween.with_easing(ease_in_out_cubic));
            }
            Some(tween) if self.mode == CaptureMode::Area => tween.snap(target),
            Some(tween) => tween.set(target, now, SLIDE_TIME),
        }
        self.highlight.map(|t| t.value(now))
    }

    /// How lit monitor `i` is now: 1 undimmed, 0 dimmed (Screen / All screens).
    pub fn lit(&self, i: usize, now: f64) -> f32 {
        self.lit.get(i).map_or(0.0, |t| t.value(now))
    }

    pub fn is_animating(&self, now: f64) -> bool {
        self.highlight.is_some_and(|t| t.is_animating(now))
            || self.lit.iter().any(|t| t.is_animating(now))
    }

    fn monitor_at(&self, p: Pos2) -> Option<usize> {
        self.monitors.iter().position(|m| m.contains(p))
    }

    fn most_covered(&self, r: Rect) -> Option<usize> {
        self.monitors
            .iter()
            .enumerate()
            .map(|(i, m)| (i, m.intersect(r)))
            .filter(|(_, i)| i.is_positive())
            .max_by(|a, b| a.1.area().total_cmp(&b.1.area()))
            .map(|(i, _)| i)
    }

    fn clamp_point(&self, p: Pos2) -> Pos2 {
        pos2(
            p.x.clamp(self.bounds.min.x, self.bounds.max.x),
            p.y.clamp(self.bounds.min.y, self.bounds.max.y),
        )
    }

    fn clamp_rect(&self, r: Rect) -> Rect {
        let x = r.min.x.clamp(
            self.bounds.min.x,
            (self.bounds.max.x - r.width()).max(self.bounds.min.x),
        );
        let y = r.min.y.clamp(
            self.bounds.min.y,
            (self.bounds.max.y - r.height()).max(self.bounds.min.y),
        );
        Rect::from_min_size(pos2(x, y), r.size())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{Rect, pos2, vec2};

    /// The user's layout: 3440x1440 main at (0,0); 1920x1080 to its left,
    /// 357 px lower.
    fn monitors() -> Vec<Rect> {
        vec![
            Rect::from_min_size(pos2(0., 0.), vec2(3440., 1440.)),
            Rect::from_min_size(pos2(-1920., 357.), vec2(1920., 1080.)),
        ]
    }

    fn desk(mode: CaptureMode) -> Desktop {
        Desktop::new(monitors(), mode, None)
    }

    fn drag(d: &mut Desktop, from: (f32, f32), to: (f32, f32)) {
        d.pointer_moved(0, Some(pos2(from.0, from.1)));
        d.press(pos2(from.0, from.1));
        d.pointer_moved(0, Some(pos2(to.0, to.1)));
        d.release(pos2(to.0, to.1));
    }

    #[test]
    fn an_area_can_span_monitors() {
        let mut d = desk(CaptureMode::Area);
        drag(&mut d, (-500., 600.), (300., 900.));
        assert_eq!(
            d.confirm(),
            Some(DeskRect {
                x: -500,
                y: 600,
                w: 800,
                h: 300
            })
        );
    }

    #[test]
    fn a_reverse_drag_is_normalized_and_rounded_outward() {
        let mut d = desk(CaptureMode::Area);
        drag(&mut d, (300.6, 900.2), (-500.4, 600.7));
        assert_eq!(
            d.confirm(),
            Some(DeskRect {
                x: -501,
                y: 600,
                w: 802,
                h: 301
            })
        );
    }

    #[test]
    fn a_tiny_drag_keeps_the_previous_selection() {
        let mut d = desk(CaptureMode::Area);
        drag(&mut d, (100., 100.), (300., 200.));
        drag(&mut d, (1000., 1000.), (1002., 1001.));
        assert_eq!(
            d.confirm(),
            Some(DeskRect {
                x: 100,
                y: 100,
                w: 200,
                h: 100
            })
        );
    }

    #[test]
    fn dragging_inside_the_selection_moves_it() {
        let mut d = desk(CaptureMode::Area);
        drag(&mut d, (100., 100.), (300., 200.));
        drag(&mut d, (150., 150.), (-1000., 650.));
        assert_eq!(
            d.confirm(),
            Some(DeskRect {
                x: -1050,
                y: 600,
                w: 200,
                h: 100
            })
        );
    }

    #[test]
    fn moving_stays_inside_the_desktop() {
        let mut d = desk(CaptureMode::Area);
        drag(&mut d, (100., 100.), (300., 200.));
        drag(&mut d, (150., 150.), (99999., -99999.));
        // Desktop spans x -1920..3440, y 0..1437.
        assert_eq!(
            d.confirm(),
            Some(DeskRect {
                x: 3240,
                y: 0,
                w: 200,
                h: 100
            })
        );
    }

    #[test]
    fn screen_mode_selects_the_monitor_clicked() {
        let mut d = desk(CaptureMode::Screen);
        drag(&mut d, (-10., 500.), (-10., 500.));
        assert_eq!(
            d.confirm(),
            Some(DeskRect {
                x: -1920,
                y: 357,
                w: 1920,
                h: 1080
            })
        );
    }

    #[test]
    fn all_screens_selects_the_whole_desktop() {
        let mut d = desk(CaptureMode::AllScreens);
        drag(&mut d, (10., 10.), (10., 10.));
        assert_eq!(
            d.confirm(),
            Some(DeskRect {
                x: -1920,
                y: 0,
                w: 5360,
                h: 1440
            })
        );
    }

    #[test]
    fn changing_mode_drops_the_selection() {
        let mut d = desk(CaptureMode::Area);
        drag(&mut d, (100., 100.), (300., 200.));
        d.set_mode(CaptureMode::Screen);
        assert_eq!(d.mode(), CaptureMode::Screen);
        assert_eq!(d.confirm(), None);
    }

    #[test]
    fn nothing_to_confirm_without_a_selection() {
        assert_eq!(desk(CaptureMode::Area).confirm(), None);
    }

    #[test]
    fn toolbar_goes_where_the_bottom_right_corner_is() {
        let mut d = desk(CaptureMode::Area);
        drag(&mut d, (-500., 600.), (300., 900.));
        assert_eq!(d.toolbar_monitor(), Some(0));
        assert_eq!(d.label_monitor(), Some(1));
    }

    #[test]
    fn toolbar_follows_the_corner_onto_the_left_monitor() {
        let mut d = desk(CaptureMode::Area);
        drag(&mut d, (-1500., 600.), (-200., 900.));
        assert_eq!(d.toolbar_monitor(), Some(1));
    }

    #[test]
    fn toolbar_in_a_gap_falls_back_to_the_most_covered_monitor() {
        let mut d = desk(CaptureMode::Area);
        // Bottom-right corner (-10, 1438) is below the left monitor: a gap.
        drag(&mut d, (-1500., 1000.), (-10., 1438.));
        assert_eq!(d.toolbar_monitor(), Some(1));
    }

    #[test]
    fn screen_highlight_first_appears_slightly_smaller_then_settles() {
        let mut d = Desktop::new(monitors(), CaptureMode::Screen, Some(pos2(100., 100.)));
        let first = d.highlight(0.0).unwrap();
        assert!((first.width() - 3440.0 * 0.94).abs() < 1.0);
        assert_eq!(first.center(), monitors()[0].center());
        assert_eq!(d.highlight(10.0).unwrap(), monitors()[0]);
    }

    #[test]
    fn screen_mode_crossfades_which_monitor_is_lit() {
        let mut d = Desktop::new(monitors(), CaptureMode::Screen, Some(pos2(100., 100.)));
        d.highlight(0.0);
        assert_eq!(d.lit(0, 0.0), 0.0);
        assert_eq!(d.lit(0, 10.0), 1.0);
        assert_eq!(d.lit(1, 10.0), 0.0);
        d.pointer_moved(1, Some(pos2(-100., 500.)));
        d.highlight(10.0);
        let (old, new) = (d.lit(0, 10.1), d.lit(1, 10.1));
        assert!(old > 0.0 && old < 1.0 && new > 0.0 && new < 1.0);
        assert_eq!((d.lit(0, 20.0), d.lit(1, 20.0)), (0.0, 1.0));
        assert!(d.is_animating(10.1));
    }

    #[test]
    fn all_screens_lights_every_monitor() {
        let mut d = desk(CaptureMode::AllScreens);
        d.highlight(0.0);
        assert_eq!((d.lit(0, 10.0), d.lit(1, 10.0)), (1.0, 1.0));
    }

    #[test]
    fn screen_highlight_slides_to_the_hovered_monitor() {
        let mut d = Desktop::new(monitors(), CaptureMode::Screen, Some(pos2(100., 100.)));
        d.highlight(0.0);
        assert_eq!(d.highlight(10.0).unwrap(), monitors()[0]);
        // Hovering the other monitor slides and resizes towards it.
        d.pointer_moved(1, Some(pos2(-100., 500.)));
        d.highlight(10.0);
        let mid = d.highlight(10.16).unwrap();
        assert!(mid.min.x < 0.0 && mid.min.x > -1920.0);
        assert!(mid.width() < 3440.0 && mid.width() > 1920.0);
        assert_eq!(d.highlight(20.0).unwrap(), monitors()[1]);
    }

    #[test]
    fn screen_highlight_stays_when_the_pointer_is_between_monitors() {
        let mut d = Desktop::new(monitors(), CaptureMode::Screen, Some(pos2(100., 100.)));
        d.highlight(0.0);
        d.pointer_moved(0, None);
        assert_eq!(d.highlight(10.0).unwrap(), monitors()[0]);
    }

    #[test]
    fn dragging_highlight_follows_without_animating() {
        let mut d = desk(CaptureMode::Area);
        d.pointer_moved(0, Some(pos2(100., 100.)));
        d.press(pos2(100., 100.));
        d.pointer_moved(0, Some(pos2(400., 300.)));
        let h = d.highlight(0.0).unwrap();
        assert_eq!(h, Rect::from_min_max(pos2(100., 100.), pos2(400., 300.)));
        assert!(!d.is_animating(0.0));
    }

    #[test]
    fn changes_bump_the_revision() {
        let mut d = desk(CaptureMode::Area);
        let r0 = d.revision();
        d.pointer_moved(0, Some(pos2(10., 10.)));
        assert!(d.revision() > r0);
        let r1 = d.revision();
        d.pointer_moved(0, Some(pos2(10., 10.)));
        assert_eq!(d.revision(), r1);
    }
}
