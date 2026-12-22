//! The editing bar shown with a finished selection: tools, color and width,
//! undo/redo, and the cancel / save / copy actions; plus its color and width
//! popovers. Layout is pure geometry so it can be tested.

pub use crate::annotation::Tool;
use crate::keys::{Command, Keymap};
use crate::options::EnterAction;
use crate::recording::compose::OutputFormat;
use egui::{Pos2, Rect, pos2, vec2};

/// Button size, in points.
pub const BUTTON: f32 = 32.0;
const GAP: f32 = 4.0;
const SEPARATOR: f32 = 14.0;
const PADDING: f32 = 5.0;
const MARGIN: f32 = 10.0;
/// Each half of the GIF | MP4 switch: wide enough for the word.
const FORMAT_WIDTH: f32 = 44.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BarButton {
    Tool(Tool),
    Color,
    Width,
    Undo,
    Redo,
    /// Starts, pauses and resumes a recording of the selection.
    Record,
    Cancel,
    Save,
    Copy,
    /// One half of the switch a recording shows: what Save and Copy make
    /// of it.
    Format(OutputFormat),
}

impl BarButton {
    /// The buttons the user can show, hide and reorder, in their default
    /// order. Cancel, Save and Copy always end the bar.
    pub const ARRANGEABLE: [BarButton; 12] = [
        Self::Tool(Tool::Move),
        Self::Tool(Tool::Rect),
        Self::Tool(Tool::Ellipse),
        Self::Tool(Tool::Line),
        Self::Tool(Tool::Arrow),
        Self::Tool(Tool::Pen),
        Self::Tool(Tool::Text),
        Self::Tool(Tool::Step),
        Self::Color,
        Self::Width,
        Self::Undo,
        Self::Redo,
    ];
    const ACTIONS: [BarButton; 4] = [Self::Record, Self::Cancel, Self::Save, Self::Copy];

    pub fn name(self) -> &'static str {
        match self {
            Self::Tool(tool) => tool.name(),
            Self::Color => "Color",
            Self::Width => "Width",
            Self::Undo => "Undo",
            Self::Redo => "Redo",
            Self::Record => "Record",
            Self::Cancel => "Cancel",
            Self::Save => "Save",
            Self::Copy => "Copy",
            Self::Format(OutputFormat::Gif) => "GIF",
            Self::Format(OutputFormat::Mp4) => "MP4",
        }
    }

    /// Its key in the config file.
    pub fn key(self) -> &'static str {
        match self {
            Self::Tool(tool) => tool.key(),
            Self::Color => "color",
            Self::Width => "width",
            Self::Undo => "undo",
            Self::Redo => "redo",
            Self::Record => "record",
            Self::Cancel => "cancel",
            Self::Save => "save",
            Self::Copy => "copy",
            Self::Format(OutputFormat::Gif) => "gif",
            Self::Format(OutputFormat::Mp4) => "mp4",
        }
    }

    pub fn from_key(key: &str) -> Option<Self> {
        Self::ARRANGEABLE.into_iter().find(|b| b.key() == key)
    }

    /// Buttons of one kind sit together; a thin line separates kinds.
    fn kind(self) -> u8 {
        match self {
            Self::Tool(Tool::Move) => 0,
            Self::Tool(_) => 1,
            Self::Color | Self::Width => 2,
            Self::Undo | Self::Redo => 3,
            Self::Record | Self::Cancel | Self::Save | Self::Copy => 4,
            Self::Format(_) => 5,
        }
    }

    fn width(self) -> f32 {
        match self {
            Self::Format(_) => FORMAT_WIDTH,
            _ => BUTTON,
        }
    }
}

/// Which arrangeable buttons the bar shows, and in what order: every one of
/// them, each shown or hidden.
#[derive(Debug, Clone, PartialEq)]
pub struct Toolbar(Vec<(BarButton, bool)>);

impl Default for Toolbar {
    fn default() -> Self {
        Self(BarButton::ARRANGEABLE.map(|b| (b, true)).to_vec())
    }
}

impl Toolbar {
    /// Every arrangeable button in order, with whether it is shown.
    pub fn items(&self) -> &[(BarButton, bool)] {
        &self.0
    }

    /// The shown buttons, in order.
    pub fn shown(&self) -> impl Iterator<Item = BarButton> + '_ {
        self.0.iter().filter(|(_, on)| *on).map(|(b, _)| *b)
    }

    pub fn shows(&self, button: BarButton) -> bool {
        self.0.iter().any(|(b, on)| *b == button && *on)
    }

    /// The tools shown, in order.
    pub fn tools(&self) -> impl Iterator<Item = Tool> + '_ {
        self.shown().filter_map(|b| match b {
            BarButton::Tool(tool) => Some(tool),
            _ => None,
        })
    }

    pub fn set_shown(&mut self, button: BarButton, on: bool) {
        if let Some(item) = self.0.iter_mut().find(|(b, _)| *b == button) {
            item.1 = on;
        }
    }

    /// Moves the item at `from` so it ends up at `to`.
    pub fn move_item(&mut self, from: usize, to: usize) {
        if from < self.0.len() && to < self.0.len() {
            let item = self.0.remove(from);
            self.0.insert(to, item);
        }
    }

    /// As written in the config file: keys in order, hidden ones after a
    /// `-`.
    pub fn to_config(&self) -> String {
        self.0
            .iter()
            .map(|(b, on)| format!("{}{}", if *on { "" } else { "-" }, b.key()))
            .collect::<Vec<_>>()
            .join(",")
    }

    /// From the config file. Unknown keys are skipped; buttons it doesn't
    /// mention (say, added in a later version) come last, shown.
    pub fn from_config(text: &str) -> Self {
        let mut items: Vec<(BarButton, bool)> = Vec::new();
        for word in text.split(',').map(str::trim) {
            let (key, on) = match word.strip_prefix('-') {
                Some(key) => (key.trim(), false),
                None => (word, true),
            };
            if let Some(button) = BarButton::from_key(key)
                && !items.iter().any(|(b, _)| *b == button)
            {
                items.push((button, on));
            }
        }
        for button in BarButton::ARRANGEABLE {
            if !items.iter().any(|(b, _)| *b == button) {
                items.push((button, true));
            }
        }
        Self(items)
    }
}

/// The bar's panel and every button's rectangle, in window points.
#[derive(Debug, Clone, PartialEq)]
pub struct EditBar {
    pub panel: Rect,
    pub buttons: Vec<(BarButton, Rect)>,
    /// x positions of the thin lines between groups.
    pub separators: Vec<f32>,
}

impl EditBar {
    pub fn hit(&self, p: Pos2) -> Option<BarButton> {
        self.buttons
            .iter()
            .find(|(_, r)| r.contains(p))
            .map(|(b, _)| *b)
    }

    pub fn rect(&self, button: BarButton) -> Option<Rect> {
        self.buttons
            .iter()
            .find(|(b, _)| *b == button)
            .map(|(_, r)| *r)
    }
}

/// Lays the bar out right-aligned below the selection `sel`; above it when
/// there is no room below; inside its bottom edge when neither fits. Always
/// kept on `screen`. It holds the buttons `toolbar` shows, then Record,
/// Cancel, Save and Copy.
pub fn edit_bar(sel: Rect, screen: Rect, toolbar: &Toolbar) -> EditBar {
    lay_out(
        toolbar.shown().chain(BarButton::ACTIONS).collect(),
        sel,
        screen,
    )
}

/// The bar while recording: the same, with the GIF | MP4 switch first, so
/// that none of the other buttons moves when a recording starts.
pub fn recording_bar(sel: Rect, screen: Rect, toolbar: &Toolbar) -> EditBar {
    let switch = [
        BarButton::Format(OutputFormat::Gif),
        BarButton::Format(OutputFormat::Mp4),
    ];
    let order = switch
        .into_iter()
        .chain(toolbar.shown())
        .chain(BarButton::ACTIONS)
        .collect();
    lay_out(order, sel, screen)
}

/// The room left of `button` after `previous`: a separator between kinds,
/// nothing inside the format switch, else a gap.
fn space_before(previous: BarButton, button: BarButton) -> f32 {
    match (previous, button) {
        (BarButton::Format(_), BarButton::Format(_)) => 0.0,
        _ if previous.kind() != button.kind() => SEPARATOR,
        _ => GAP,
    }
}

fn lay_out(order: Vec<BarButton>, sel: Rect, screen: Rect) -> EditBar {
    let width = order.iter().map(|b| b.width()).sum::<f32>()
        + order
            .windows(2)
            .map(|w| space_before(w[0], w[1]))
            .sum::<f32>()
        + 2.0 * PADDING;
    let height = BUTTON + 2.0 * PADDING;

    let top = if sel.max.y + MARGIN + height <= screen.max.y {
        sel.max.y + MARGIN
    } else if sel.min.y - MARGIN - height >= screen.min.y {
        sel.min.y - MARGIN - height
    } else {
        sel.max.y - MARGIN - height
    };
    let top = top.clamp(screen.min.y, (screen.max.y - height).max(screen.min.y));
    let right = sel
        .max
        .x
        .clamp(screen.min.x + width, screen.max.x.max(screen.min.x + width));
    let panel = Rect::from_min_size(pos2(right - width, top), vec2(width, height));

    let mut buttons = Vec::with_capacity(order.len());
    let mut separators = Vec::new();
    let mut x = panel.min.x + PADDING;
    for (i, button) in order.iter().enumerate() {
        if i > 0 {
            let space = space_before(order[i - 1], *button);
            if order[i - 1].kind() != button.kind() {
                separators.push(x + space / 2.0);
            }
            x += space;
        }
        buttons.push((
            *button,
            Rect::from_min_size(pos2(x, top + PADDING), vec2(button.width(), BUTTON)),
        ));
        x += button.width();
    }
    EditBar {
        panel,
        buttons,
        separators,
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Popover {
    Color,
    Width,
}

/// A popover's panel, its items (swatches or widths), and the button that
/// opens the detailed editor (color picker or width slider) inside it, in
/// window points.
#[derive(Debug, Clone, PartialEq)]
pub struct PopoverLayout {
    pub panel: Rect,
    pub items: Vec<Rect>,
    /// The editor button, after the items.
    pub editor_button: Rect,
    /// x of the thin line between the items and the editor button.
    pub divider: f32,
    /// Where the editor goes, when open: on the side of the items away from
    /// the bar.
    pub editor: Option<Rect>,
}

/// Places a popover centered on its button, below the bar when it fits,
/// else above; kept on screen. The color popover holds `colors` swatches.
/// With `editor_open` it is taller and holds the detailed editor too.
pub fn popover_layout(
    kind: Popover,
    colors: usize,
    bar: &EditBar,
    screen: Rect,
    editor_open: bool,
) -> PopoverLayout {
    const PAD: f32 = 8.0;
    const GAP: f32 = 6.0;
    const DIVIDER: f32 = 14.0;
    const EDITOR_GAP: f32 = 12.0;
    // The color picker needs some room, however few the colors.
    const COLOR_EDITOR_WIDTH: f32 = 220.0;
    let (count, item, button, editor_height) = match kind {
        Popover::Color => (
            colors.max(1),
            vec2(26.0, 26.0),
            vec2(26.0, 26.0),
            crate::picker::COLOR_HEIGHT,
        ),
        Popover::Width => (
            3,
            vec2(40.0, 30.0),
            vec2(30.0, 30.0),
            crate::picker::WIDTH_HEIGHT,
        ),
    };
    let row_width = count as f32 * item.x + (count - 1) as f32 * GAP + DIVIDER + button.x;
    let inner_width = match kind {
        Popover::Color => row_width.max(COLOR_EDITOR_WIDTH),
        Popover::Width => row_width,
    };
    let row_height = item.y;
    let extra = if editor_open {
        EDITOR_GAP + editor_height
    } else {
        0.0
    };
    let size = vec2(inner_width + 2.0 * PAD, row_height + extra + 2.0 * PAD);
    let anchor = match kind {
        Popover::Color => bar.rect(BarButton::Color),
        Popover::Width => bar.rect(BarButton::Width),
    }
    .unwrap_or(bar.panel);
    let left = (anchor.center().x - size.x / 2.0)
        .clamp(screen.min.x, (screen.max.x - size.x).max(screen.min.x));
    // Which side of the bar is chosen for the popover with its editor open,
    // so opening and closing the editor never moves the items.
    let full_height = row_height + EDITOR_GAP + editor_height + 2.0 * PAD;
    let below = bar.panel.max.y + 8.0 + full_height <= screen.max.y;
    let top = if below {
        bar.panel.max.y + 8.0
    } else {
        (bar.panel.min.y - 8.0 - size.y).max(screen.min.y)
    };
    let panel = Rect::from_min_size(pos2(left, top), size);
    // The items stay next to the bar; the editor opens on the far side.
    let row_top = if below {
        panel.min.y + PAD
    } else {
        panel.max.y - PAD - row_height
    };
    // The row is centered when the panel is wider than it.
    let row_left = panel.min.x + PAD + (inner_width - row_width) / 2.0;
    let items = (0..count)
        .map(|i| {
            let x = row_left + i as f32 * (item.x + GAP);
            Rect::from_min_size(pos2(x, row_top), item)
        })
        .collect();
    let divider = row_left + count as f32 * item.x + (count - 1) as f32 * GAP + DIVIDER / 2.0;
    let editor_button = Rect::from_min_size(
        pos2(
            row_left + row_width - button.x,
            row_top + (row_height - button.y) / 2.0,
        ),
        button,
    );
    let editor = editor_open.then(|| {
        let top = if below {
            row_top + row_height + EDITOR_GAP
        } else {
            panel.min.y + PAD
        };
        Rect::from_min_size(
            pos2(panel.min.x + PAD, top),
            vec2(inner_width, editor_height),
        )
    });
    PopoverLayout {
        panel,
        items,
        editor_button,
        divider,
        editor,
    }
}

/// The hover label for a button, with its shortcut as `keys` sets it;
/// `enter` is what Enter does.
pub fn tooltip(button: BarButton, enter: EnterAction, keys: &Keymap) -> String {
    let command = match button {
        BarButton::Tool(tool) => Some(Command::Tool(tool)),
        BarButton::Undo => Some(Command::Undo),
        BarButton::Redo => Some(Command::Redo),
        BarButton::Save => Some(Command::Save),
        BarButton::Copy => Some(Command::Copy),
        BarButton::Record => Some(Command::Record),
        BarButton::Color | BarButton::Width | BarButton::Cancel | BarButton::Format(_) => None,
    };
    let mut keys: Vec<String> = command
        .and_then(|c| keys.combo(c))
        .map(|k| k.label())
        .into_iter()
        .collect();
    let enter_here = match button {
        BarButton::Copy => enter == EnterAction::Copy,
        BarButton::Save => enter == EnterAction::Save,
        BarButton::Cancel => {
            keys.push("Esc".into());
            false
        }
        _ => false,
    };
    if enter_here {
        keys.insert(0, "Enter".into());
    }
    let hint = match button {
        BarButton::Tool(Tool::Move) => "  (drawings or the selection)",
        BarButton::Tool(Tool::Rect) => "  (Shift: square)",
        BarButton::Tool(Tool::Ellipse) => "  (Shift: circle)",
        BarButton::Tool(Tool::Line | Tool::Arrow) => "  (Shift: straight)",
        BarButton::Tool(Tool::Step) => "  (numbered, with an explanation)",
        _ => "",
    };
    let name = match button {
        BarButton::Format(OutputFormat::Gif) => "Save and Copy make a GIF",
        BarButton::Format(OutputFormat::Mp4) => "Save and Copy make an MP4",
        _ => button.name(),
    };
    if keys.is_empty() {
        format!("{name}{hint}")
    } else {
        format!("{name}  {}{hint}", keys.join(", "))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{Rect, pos2, vec2};

    fn screen() -> Rect {
        Rect::from_min_size(pos2(0., 0.), vec2(1920., 1080.))
    }

    #[test]
    fn the_bar_has_every_button_in_order() {
        let bar = edit_bar(
            Rect::from_min_max(pos2(400., 200.), pos2(1400., 700.)),
            screen(),
            &Toolbar::default(),
        );
        let order: Vec<_> = bar.buttons.iter().map(|(b, _)| *b).collect();
        assert_eq!(
            order,
            vec![
                BarButton::Tool(Tool::Move),
                BarButton::Tool(Tool::Rect),
                BarButton::Tool(Tool::Ellipse),
                BarButton::Tool(Tool::Line),
                BarButton::Tool(Tool::Arrow),
                BarButton::Tool(Tool::Pen),
                BarButton::Tool(Tool::Text),
                BarButton::Tool(Tool::Step),
                BarButton::Color,
                BarButton::Width,
                BarButton::Undo,
                BarButton::Redo,
                BarButton::Record,
                BarButton::Cancel,
                BarButton::Save,
                BarButton::Copy,
            ]
        );
        for pair in bar.buttons.windows(2) {
            assert!(pair[0].1.max.x <= pair[1].1.min.x);
        }
    }

    #[test]
    fn the_bar_shows_the_arranged_buttons_with_lines_between_kinds() {
        let mut toolbar = Toolbar::default();
        for b in [
            BarButton::Tool(Tool::Move),
            BarButton::Undo,
            BarButton::Redo,
        ] {
            toolbar.set_shown(b, false);
        }
        // Width first, then the arrow before the rectangle.
        toolbar.move_item(9, 0);
        toolbar.move_item(5, 2);
        let sel = Rect::from_min_max(pos2(400., 200.), pos2(1400., 700.));
        let bar = edit_bar(sel, screen(), &toolbar);
        let order: Vec<_> = bar.buttons.iter().map(|(b, _)| *b).collect();
        assert_eq!(
            &order[..4],
            [
                BarButton::Width,
                BarButton::Tool(Tool::Arrow),
                BarButton::Tool(Tool::Rect),
                BarButton::Tool(Tool::Ellipse),
            ]
        );
        assert_eq!(order.len(), 9 + 4);
        // Width | tools | color | actions.
        assert_eq!(bar.separators.len(), 3);
        let right = bar.buttons.last().unwrap().1.max.x;
        assert!((bar.panel.max.x - right - PADDING).abs() < 0.01);
    }

    #[test]
    fn the_toolbar_round_trips_through_the_config_and_heals() {
        let mut toolbar = Toolbar::default();
        toolbar.set_shown(BarButton::Tool(Tool::Step), false);
        toolbar.move_item(10, 1);
        assert_eq!(Toolbar::from_config(&toolbar.to_config()), toolbar);
        // Unknown and repeated keys are skipped; missing ones come back.
        let healed = Toolbar::from_config("redo, -move, banana, redo");
        assert_eq!(healed.items()[0], (BarButton::Redo, true));
        assert_eq!(healed.items()[1], (BarButton::Tool(Tool::Move), false));
        assert_eq!(healed.items().len(), BarButton::ARRANGEABLE.len());
        assert!(healed.shows(BarButton::Tool(Tool::Step)));
    }

    #[test]
    fn a_recording_bar_offers_gif_or_mp4_first_and_moves_nothing() {
        let sel = Rect::from_min_max(pos2(400., 200.), pos2(1400., 700.));
        let plain = edit_bar(sel, screen(), &Toolbar::default());
        let bar = recording_bar(sel, screen(), &Toolbar::default());
        assert_eq!(
            bar.buttons[..2].iter().map(|(b, _)| *b).collect::<Vec<_>>(),
            [
                BarButton::Format(OutputFormat::Gif),
                BarButton::Format(OutputFormat::Mp4)
            ]
        );
        // Every other button stays where it was when recording started.
        assert_eq!(bar.buttons[2..], plain.buttons[..]);
        let gif = bar.rect(BarButton::Format(OutputFormat::Gif)).unwrap();
        let mp4 = bar.rect(BarButton::Format(OutputFormat::Mp4)).unwrap();
        assert!(gif.width() > BUTTON, "room for the word");
        assert!((mp4.min.x - gif.max.x).abs() < 0.01, "one switch");
        assert_eq!(bar.separators.len(), plain.separators.len() + 1);
        assert!(bar.panel.width() > plain.panel.width());
        assert!((bar.panel.max.x - sel.max.x).abs() < 0.01);
        assert!(
            !plain
                .buttons
                .iter()
                .any(|(b, _)| matches!(b, BarButton::Format(_)))
        );
    }

    #[test]
    fn the_bar_sits_below_the_selection_right_aligned() {
        let sel = Rect::from_min_max(pos2(400., 200.), pos2(1400., 700.));
        let bar = edit_bar(sel, screen(), &Toolbar::default());
        assert!(bar.panel.min.y > sel.max.y);
        assert!((bar.panel.max.x - sel.max.x).abs() < 0.01);
    }

    #[test]
    fn the_bar_goes_above_when_there_is_no_room_below() {
        let sel = Rect::from_min_max(pos2(400., 600.), pos2(1400., 1070.));
        let bar = edit_bar(sel, screen(), &Toolbar::default());
        assert!(bar.panel.max.y < sel.min.y);
    }

    #[test]
    fn the_bar_always_stays_on_screen() {
        for sel in [
            screen(),
            Rect::from_min_max(pos2(0., 0.), pos2(30., 30.)),
            Rect::from_min_max(pos2(1890., 1050.), pos2(1920., 1080.)),
        ] {
            let bar = edit_bar(sel, screen(), &Toolbar::default());
            assert!(
                screen().contains_rect(bar.panel),
                "{sel:?} -> {:?}",
                bar.panel
            );
        }
    }

    #[test]
    fn hits_find_the_button_under_the_pointer() {
        let bar = edit_bar(
            Rect::from_min_max(pos2(400., 200.), pos2(1400., 700.)),
            screen(),
            &Toolbar::default(),
        );
        let copy = bar.rect(BarButton::Copy).unwrap();
        assert_eq!(bar.hit(copy.center()), Some(BarButton::Copy));
        assert_eq!(bar.hit(pos2(0., 0.)), None);
    }

    #[test]
    fn popovers_open_next_to_their_button_on_screen() {
        let bar = edit_bar(
            Rect::from_min_max(pos2(400., 200.), pos2(1400., 700.)),
            screen(),
            &Toolbar::default(),
        );
        let colors = popover_layout(Popover::Color, 8, &bar, screen(), false);
        assert_eq!(colors.items.len(), 8);
        assert!(screen().contains_rect(colors.panel));
        assert!(!colors.panel.intersects(bar.panel));
        assert_eq!(colors.editor, None);
        let widths = popover_layout(Popover::Width, 8, &bar, screen(), false);
        assert_eq!(widths.items.len(), 3);
        for item in widths.items.iter().chain([&widths.editor_button]) {
            assert!(widths.panel.contains_rect(*item));
        }
        assert!(widths.items[2].right() < widths.divider);
        assert!(widths.divider < widths.editor_button.left());
    }

    #[test]
    fn the_color_popover_fits_any_number_of_colors() {
        let bar = edit_bar(
            Rect::from_min_max(pos2(400., 200.), pos2(1400., 700.)),
            screen(),
            &Toolbar::default(),
        );
        let few = popover_layout(Popover::Color, 2, &bar, screen(), true);
        assert_eq!(few.items.len(), 2);
        // Room for the picker; the row centered in it.
        let editor = few.editor.unwrap();
        assert!(editor.width() >= 220.0);
        let row = few.items[0].union(few.editor_button);
        assert!((row.center().x - editor.center().x).abs() < 0.01);
        let many = popover_layout(Popover::Color, 24, &bar, screen(), false);
        assert_eq!(many.items.len(), 24);
        assert!(screen().contains_rect(many.panel));
        assert!(many.items[23].right() < many.editor_button.left());
    }

    #[test]
    fn the_editor_opens_away_from_the_bar_and_keeps_the_items_in_place() {
        for sel in [
            // Room below: the popover hangs below the bar.
            Rect::from_min_max(pos2(400., 200.), pos2(1400., 500.)),
            // No room below: it sits above the bar.
            Rect::from_min_max(pos2(400., 200.), pos2(1400., 1040.)),
            // Room below only while the editor is closed: above too.
            Rect::from_min_max(pos2(400., 200.), pos2(1400., 800.)),
        ] {
            let bar = edit_bar(sel, screen(), &Toolbar::default());
            for kind in [Popover::Color, Popover::Width] {
                let closed = popover_layout(kind, 8, &bar, screen(), false);
                let open = popover_layout(kind, 8, &bar, screen(), true);
                assert_eq!(open.items, closed.items, "{kind:?} {sel:?}");
                let editor = open.editor.unwrap();
                assert!(open.panel.contains_rect(editor));
                assert!(!open.panel.intersects(bar.panel));
                let away = if open.panel.top() > bar.panel.bottom() {
                    editor.top() > open.items[0].bottom()
                } else {
                    editor.bottom() < open.items[0].top()
                };
                assert!(away, "{kind:?} {sel:?}");
            }
        }
    }

    #[test]
    fn tooltips_name_the_shortcut() {
        let keys = Keymap::default();
        let tip = |b, enter| tooltip(b, enter, &keys);
        assert_eq!(
            tip(BarButton::Tool(Tool::Rect), EnterAction::Copy),
            "Rectangle  R  (Shift: square)"
        );
        assert_eq!(
            tip(BarButton::Copy, EnterAction::Copy),
            "Copy  Enter, Ctrl+C"
        );
        assert_eq!(
            tip(BarButton::Tool(Tool::Text), EnterAction::Copy),
            "Text  T"
        );
        assert_eq!(tip(BarButton::Save, EnterAction::Copy), "Save  Ctrl+S");
        assert_eq!(
            tip(BarButton::Save, EnterAction::Save),
            "Save  Enter, Ctrl+S"
        );
        assert_eq!(tip(BarButton::Copy, EnterAction::Save), "Copy  Ctrl+C");
        assert_eq!(tip(BarButton::Cancel, EnterAction::Copy), "Cancel  Esc");
        assert_eq!(tip(BarButton::Color, EnterAction::Copy), "Color");
    }

    #[test]
    fn tooltips_follow_changed_shortcuts() {
        let mut keys = Keymap::default();
        keys.bind(
            Command::Tool(Tool::Rect),
            Some(crate::keys::KeyCombo::ctrl(egui::Key::Z)),
        );
        let tip = |b| tooltip(b, EnterAction::Copy, &keys);
        assert_eq!(
            tip(BarButton::Tool(Tool::Rect)),
            "Rectangle  Ctrl+Z  (Shift: square)"
        );
        assert_eq!(tip(BarButton::Undo), "Undo");
    }
}
