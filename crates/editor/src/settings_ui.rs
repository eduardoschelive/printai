//! The settings screen: a custom title bar, a sidebar of sections, and cards
//! of rows (title, description, control). Every control reports what the user
//! did as a `SettingsAction`; the app applies it and hands back a fresh
//! `SettingsModel`. Independent of windows and GPU so it can be tested
//! headless.

use crate::anim::{Tween, ease_in_out_cubic, progress};
use crate::annotation::{Annotation, PALETTE, Shape as Drawn, Style, WIDTHS};
use crate::fonts::TEXT_FAMILY;
use crate::overlay_ui::CaptureMode;
use egui::{
    Align2, Color32, CursorIcon, FontFamily, FontId, Id, Painter, Pos2, Rect, Response, Sense,
    Shape, Stroke, StrokeKind, Vec2, lerp, pos2, vec2,
};

/// The window's size in points.
pub const WINDOW_SIZE: [f32; 2] = [860.0, 580.0];

// Palette.
const BACKGROUND: Color32 = Color32::from_rgb(19, 17, 23);
const SIDEBAR: Color32 = Color32::from_rgb(24, 21, 30);
const CARD: Color32 = Color32::from_rgb(30, 27, 36);
const BORDER: Color32 = Color32::from_rgb(44, 40, 52);
const CONTROL: Color32 = Color32::from_rgb(42, 37, 50);
const CONTROL_HOVER: Color32 = Color32::from_rgb(54, 48, 64);
const TRACK_OFF: Color32 = Color32::from_rgb(58, 53, 66);
const ACCENT: Color32 = Color32::from_rgb(139, 92, 246);
const ACCENT_HOVER: Color32 = Color32::from_rgb(157, 116, 248);
const ACCENT_DEEP: Color32 = Color32::from_rgb(109, 40, 217);
const ICON_TOP: Color32 = Color32::from_rgb(167, 139, 250);
const TEXT: Color32 = Color32::from_rgb(236, 233, 245);
const TEXT_MUTED: Color32 = Color32::from_rgb(150, 144, 166);
const OK: Color32 = Color32::from_rgb(74, 222, 128);
const CLOSE_HOVER: Color32 = Color32::from_rgb(229, 72, 77);

// Layout, in points.
const TITLE_HEIGHT: f32 = 44.0;
const TITLE_BUTTON: f32 = 46.0;
const SIDEBAR_WIDTH: f32 = 208.0;
const SIDEBAR_ITEM: f32 = 40.0;
const SIDEBAR_GAP: f32 = 4.0;
const SIDEBAR_PADDING: f32 = 12.0;
const CONTENT_PADDING: f32 = 36.0;
const CONTENT_TOP: f32 = TITLE_HEIGHT + 108.0;
const ROW_HEIGHT: f32 = 72.0;
const ROW_PADDING: f32 = 20.0;
const TEXT_GAP: f32 = 20.0;
const CARD_RADIUS: u8 = 12;

// Animation, in seconds.
const PILL_TIME: f32 = 0.26;
const CONTENT_TIME: f32 = 0.24;
const HOVER_TIME: f32 = 0.12;
const SWITCH_TIME: f32 = 0.18;
const CHOICE_TIME: f32 = 0.22;

/// The parts of the settings screen, in sidebar order.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Section {
    #[default]
    General,
    Capture,
    Drawing,
    Saving,
    About,
}

impl Section {
    pub const ALL: [Section; 5] = [
        Self::General,
        Self::Capture,
        Self::Drawing,
        Self::Saving,
        Self::About,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::General => "General",
            Self::Capture => "Capture",
            Self::Drawing => "Drawing",
            Self::Saving => "Saving",
            Self::About => "About",
        }
    }

    fn subtitle(self) -> &'static str {
        match self {
            Self::General => "How printaí starts and which key opens it.",
            Self::Capture => "What you see when you press PrintScreen.",
            Self::Drawing => "The pen you pick up when a capture opens.",
            Self::Saving => "Where screenshots go when you save them.",
            Self::About => "",
        }
    }
}

/// Everything the screen shows, as the app last read it.
#[derive(Debug, Clone, PartialEq)]
pub struct SettingsModel {
    pub autostart: bool,
    /// Snipping Tool also opens on PrintScreen.
    pub snipping_conflict: bool,
    /// The mode a capture opens in; `None` is the last one used.
    pub start_mode: Option<CaptureMode>,
    pub show_hints: bool,
    /// The color and width drawings start with.
    pub style: Style,
    pub remember_style: bool,
    pub save_dir: String,
    pub save_dir_is_default: bool,
    pub copy_on_save: bool,
    pub version: String,
}

/// What the user asked for; the app applies it.
#[derive(Debug, Clone, PartialEq)]
pub enum SettingsAction {
    SetAutostart(bool),
    FixSnipping,
    SetStartMode(Option<CaptureMode>),
    SetShowHints(bool),
    SetColor(Color32),
    SetWidth(f32),
    SetRememberStyle(bool),
    ChooseSaveFolder,
    OpenSaveFolder,
    ResetSaveFolder,
    SetCopyOnSave(bool),
    Close,
    Minimize,
    /// The title bar was pressed: let the system move the window.
    DragWindow,
}

/// The on/off settings.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Switch {
    Autostart,
    ShowHints,
    RememberStyle,
    CopyOnSave,
}

impl Switch {
    fn action(self, on: bool) -> SettingsAction {
        match self {
            Self::Autostart => SettingsAction::SetAutostart(on),
            Self::ShowHints => SettingsAction::SetShowHints(on),
            Self::RememberStyle => SettingsAction::SetRememberStyle(on),
            Self::CopyOnSave => SettingsAction::SetCopyOnSave(on),
        }
    }
}

/// The control on the right of a row.
#[derive(Debug, Clone, PartialEq)]
pub enum Control {
    Switch(Switch, bool),
    /// A call to action, filled with the accent color.
    Button(&'static str, SettingsAction),
    /// Side-by-side buttons; `None` is shown disabled.
    Buttons(Vec<(&'static str, Option<SettingsAction>)>),
    /// A calm "all good" line.
    Status(&'static str),
    StartMode(Option<CaptureMode>),
    Colors(Color32),
    Widths(f32),
    /// A sample arrow in the given style.
    Preview(Style),
}

const START_MODES: [&str; 4] = ["Last used", "Area", "Screen", "All screens"];
const BUTTON_WIDTH: f32 = 92.0;

impl Control {
    fn size(&self) -> Vec2 {
        match self {
            Self::Switch(..) => vec2(44.0, 24.0),
            Self::Button(..) => vec2(BUTTON_WIDTH, 32.0),
            Self::Buttons(buttons) => vec2(buttons.len() as f32 * BUTTON_WIDTH, 32.0),
            Self::Status(_) => vec2(140.0, 24.0),
            Self::StartMode(_) => vec2(START_MODES.len() as f32 * 86.0, 34.0),
            Self::Colors(_) => vec2(PALETTE.len() as f32 * 30.0, 30.0),
            Self::Widths(_) => vec2(WIDTHS.len() as f32 * 48.0, 32.0),
            Self::Preview(_) => vec2(180.0, 44.0),
        }
    }
}

/// One line of a section: what it is, a sentence about it, and its control.
#[derive(Debug, Clone, PartialEq)]
pub struct Row {
    pub title: &'static str,
    pub description: String,
    pub control: Control,
}

fn row(title: &'static str, description: impl Into<String>, control: Control) -> Row {
    Row {
        title,
        description: description.into(),
        control,
    }
}

/// The rows of `section`, top to bottom.
pub fn rows(section: Section, model: &SettingsModel) -> Vec<Row> {
    match section {
        Section::General => vec![
            row(
                "Start with Windows",
                "Wait in the tray from the moment you sign in.",
                Control::Switch(Switch::Autostart, model.autostart),
            ),
            if model.snipping_conflict {
                row(
                    "PrintScreen key",
                    "Snipping Tool opens on PrintScreen too. Turn that off so only printaí does.",
                    Control::Button("Fix it", SettingsAction::FixSnipping),
                )
            } else {
                row(
                    "PrintScreen key",
                    "PrintScreen opens printaí and nothing else.",
                    Control::Status("No conflict"),
                )
            },
        ],
        Section::Capture => vec![
            row(
                "Open in",
                "The mode a capture starts in.",
                Control::StartMode(model.start_mode),
            ),
            row(
                "Show hints",
                "Short tips at the bottom of the screen while you capture.",
                Control::Switch(Switch::ShowHints, model.show_hints),
            ),
        ],
        Section::Drawing => vec![
            row(
                "Color",
                "The color new drawings start with.",
                Control::Colors(model.style.color),
            ),
            row(
                "Width",
                "How thick lines and arrows are.",
                Control::Widths(model.style.width),
            ),
            row(
                "Remember last used",
                "Start with the color and width from your last capture.",
                Control::Switch(Switch::RememberStyle, model.remember_style),
            ),
            row("Preview", "", Control::Preview(model.style)),
        ],
        Section::Saving => vec![
            row(
                "Save folder",
                model.save_dir.clone(),
                Control::Buttons(vec![
                    ("Choose…", Some(SettingsAction::ChooseSaveFolder)),
                    ("Open", Some(SettingsAction::OpenSaveFolder)),
                    (
                        "Reset",
                        (!model.save_dir_is_default).then_some(SettingsAction::ResetSaveFolder),
                    ),
                ]),
            ),
            row(
                "Copy when saving",
                "The save button also puts the image on the clipboard.",
                Control::Switch(Switch::CopyOnSave, model.copy_on_save),
            ),
        ],
        Section::About => Vec::new(),
    }
}

/// Where a row and its control sit.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RowLayout {
    pub rect: Rect,
    pub control: Rect,
}

fn content(screen: Rect) -> Rect {
    Rect::from_min_max(
        pos2(screen.left() + SIDEBAR_WIDTH + CONTENT_PADDING, CONTENT_TOP),
        pos2(
            screen.right() - CONTENT_PADDING,
            screen.bottom() - CONTENT_PADDING,
        ),
    )
}

/// Rows stacked in one card under the section heading; controls on the right,
/// centered vertically.
pub fn layout(screen: Rect, rows: &[Row]) -> Vec<RowLayout> {
    let area = content(screen);
    rows.iter()
        .enumerate()
        .map(|(i, row)| {
            let rect = Rect::from_min_size(
                pos2(area.left(), area.top() + i as f32 * ROW_HEIGHT),
                vec2(area.width(), ROW_HEIGHT),
            );
            let size = row.control.size();
            let control = Rect::from_min_size(
                pos2(
                    rect.right() - ROW_PADDING - size.x,
                    rect.center().y - size.y / 2.0,
                ),
                size,
            );
            RowLayout { rect, control }
        })
        .collect()
}

/// `rect` cut into `n` equal side-by-side parts.
pub fn segments(rect: Rect, n: usize) -> Vec<Rect> {
    let width = rect.width() / n.max(1) as f32;
    (0..n)
        .map(|i| {
            Rect::from_min_size(
                pos2(rect.left() + i as f32 * width, rect.top()),
                vec2(width, rect.height()),
            )
        })
        .collect()
}

/// The sidebar's items, indexed by `Section as usize`.
pub fn sidebar(screen: Rect) -> [(Section, Rect); 5] {
    Section::ALL.map(|section| {
        let top = screen.top() + TITLE_HEIGHT + 16.0;
        let rect = Rect::from_min_size(
            pos2(
                screen.left() + SIDEBAR_PADDING,
                top + section as usize as f32 * (SIDEBAR_ITEM + SIDEBAR_GAP),
            ),
            vec2(SIDEBAR_WIDTH - 2.0 * SIDEBAR_PADDING, SIDEBAR_ITEM),
        );
        (section, rect)
    })
}

/// The custom title bar's parts.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TitleBar {
    pub close: Rect,
    pub minimize: Rect,
    /// Everything else: pressing it moves the window.
    pub drag: Rect,
}

pub fn title_bar(screen: Rect) -> TitleBar {
    let button = |n: f32| {
        Rect::from_min_size(
            pos2(screen.right() - n * TITLE_BUTTON, screen.top()),
            vec2(TITLE_BUTTON, TITLE_HEIGHT),
        )
    };
    let minimize = button(2.0);
    TitleBar {
        close: button(1.0),
        minimize,
        drag: Rect::from_min_max(
            screen.min,
            pos2(minimize.left(), screen.top() + TITLE_HEIGHT),
        ),
    }
}

/// What the screen remembers between frames.
#[derive(Debug, Clone)]
pub struct SettingsState {
    section: Section,
    /// The sidebar highlight, as a (fractional) section index.
    pill: Tween<f32>,
    /// When the shown section last changed, for its fade-in.
    shown_at: Option<f64>,
}

impl Default for SettingsState {
    fn default() -> Self {
        Self {
            section: Section::General,
            pill: Tween::new(0.0).with_easing(ease_in_out_cubic),
            shown_at: None,
        }
    }
}

impl SettingsState {
    pub fn section(&self) -> Section {
        self.section
    }

    fn open(&mut self, section: Section, now: f64) {
        if section != self.section {
            self.section = section;
            self.pill.set(section as usize as f32, now, PILL_TIME);
            self.shown_at = Some(now);
        }
    }
}

/// Draws the settings screen for one frame and returns what the user did.
pub fn settings_ui(
    ui: &mut egui::Ui,
    state: &mut SettingsState,
    model: &SettingsModel,
    now: f64,
) -> Vec<SettingsAction> {
    let screen = ui.max_rect();
    let painter = ui.painter().clone();
    let mut actions = Vec::new();

    painter.rect_filled(screen, 0.0, BACKGROUND);
    paint_sidebar_background(&painter, screen);
    title_bar_ui(ui, &painter, screen, &mut actions);
    sidebar_ui(ui, &painter, screen, state, now);

    let fade = state
        .shown_at
        .map_or(1.0, |at| progress(at, now, CONTENT_TIME));
    let mut content_painter = painter.clone();
    content_painter.multiply_opacity(fade);
    let shift = vec2(0.0, (1.0 - fade) * 10.0);
    section_heading(&content_painter, screen, state.section, shift);
    if state.section == Section::About {
        paint_about(&content_painter, screen, model, shift);
    } else {
        let rows = rows(state.section, model);
        let layouts = layout(screen, &rows);
        paint_card(&content_painter, &layouts, shift);
        for (i, (row, at)) in rows.iter().zip(&layouts).enumerate() {
            let id = Id::unique(("settings", state.section as usize, i));
            paint_row_text(&content_painter, row, at, shift);
            if let Some(action) = control_ui(
                ui,
                &content_painter,
                id,
                &row.control,
                at.control,
                shift,
                now,
            ) {
                actions.push(action);
            }
        }
    }

    if fade < 1.0 || state.pill.is_animating(now) {
        ui.ctx().request_repaint();
    }
    actions
}

fn paint_sidebar_background(painter: &Painter, screen: Rect) {
    let rect = Rect::from_min_max(
        screen.min,
        pos2(screen.left() + SIDEBAR_WIDTH, screen.bottom()),
    );
    painter.rect_filled(rect, 0.0, SIDEBAR);
    painter.line_segment(
        [rect.right_top(), rect.right_bottom()],
        Stroke::new(1.0, BORDER),
    );
}

fn clickable(ui: &egui::Ui, id: Id, rect: Rect) -> Response {
    ui.interact(rect, id, Sense::click())
        .on_hover_cursor(CursorIcon::PointingHand)
}

fn hover(ui: &egui::Ui, id: Id, response: &Response) -> f32 {
    ui.ctx()
        .animate_bool_with_time(id.with("hover"), response.hovered(), HOVER_TIME)
}

fn title_bar_ui(ui: &egui::Ui, painter: &Painter, screen: Rect, actions: &mut Vec<SettingsAction>) {
    let bar = title_bar(screen);
    let drag = ui.interact(bar.drag, Id::unique("settings-drag"), Sense::click());
    if drag.hovered() && ui.input(|i| i.pointer.primary_pressed()) {
        actions.push(SettingsAction::DragWindow);
    }

    let icon = Rect::from_center_size(
        pos2(screen.left() + 26.0, bar.drag.center().y),
        vec2(18.0, 18.0),
    );
    paint_app_icon(painter, icon);
    let name = painter.text(
        pos2(icon.right() + 10.0, icon.center().y),
        Align2::LEFT_CENTER,
        "printaí",
        FontId::new(14.0, FontFamily::Name(TEXT_FAMILY.into())),
        TEXT,
    );
    painter.text(
        pos2(name.right() + 8.0, icon.center().y),
        Align2::LEFT_CENTER,
        "Settings",
        FontId::proportional(13.0),
        TEXT_MUTED,
    );

    for (rect, key, action) in [
        (bar.minimize, "settings-minimize", SettingsAction::Minimize),
        (bar.close, "settings-close", SettingsAction::Close),
    ] {
        let id = Id::unique(key);
        let response = ui.interact(rect, id, Sense::click());
        let t = hover(ui, id, &response);
        let is_close = action == SettingsAction::Close;
        let fill = if is_close { CLOSE_HOVER } else { CONTROL_HOVER };
        painter.rect_filled(rect, 0.0, fill.gamma_multiply(t));
        let glyph = Stroke::new(1.2, lerp_color(TEXT_MUTED, TEXT, t));
        let c = rect.center();
        if is_close {
            let d = 5.0;
            painter.line_segment([c + vec2(-d, -d), c + vec2(d, d)], glyph);
            painter.line_segment([c + vec2(-d, d), c + vec2(d, -d)], glyph);
        } else {
            painter.line_segment([c + vec2(-5.5, 0.0), c + vec2(5.5, 0.0)], glyph);
        }
        if response.clicked() {
            actions.push(action);
        }
    }
}

fn sidebar_ui(ui: &egui::Ui, painter: &Painter, screen: Rect, state: &mut SettingsState, now: f64) {
    let items = sidebar(screen);
    let at = state.pill.value(now);
    let below = (at.floor() as usize).min(items.len() - 1);
    let above = (below + 1).min(items.len() - 1);
    let pill = Rect::from_min_max(
        items[below].1.min.lerp(items[above].1.min, at.fract()),
        items[below].1.max.lerp(items[above].1.max, at.fract()),
    );
    painter.rect_filled(pill, 10.0, ACCENT.gamma_multiply(0.18));
    let bar = Rect::from_center_size(pos2(pill.left() + 1.5, pill.center().y), vec2(3.0, 18.0));
    painter.rect_filled(bar, 1.5, ACCENT);

    for (section, rect) in items {
        let id = Id::unique(("settings-section", section as usize));
        let response = clickable(ui, id, rect);
        let t = hover(ui, id, &response);
        let active = section == state.section;
        if !active {
            painter.rect_filled(rect, 10.0, CONTROL.gamma_multiply(0.6 * t));
        }
        let color = if active {
            TEXT
        } else {
            lerp_color(TEXT_MUTED, TEXT, t)
        };
        let icon =
            Rect::from_center_size(pos2(rect.left() + 24.0, rect.center().y), vec2(16.0, 16.0));
        let icon_color = if active { ACCENT_HOVER } else { color };
        paint_section_icon(painter, section, icon, icon_color);
        painter.text(
            pos2(rect.left() + 44.0, rect.center().y),
            Align2::LEFT_CENTER,
            section.label(),
            FontId::proportional(14.0),
            color,
        );
        if response.clicked() {
            state.open(section, now);
        }
    }

    painter.text(
        pos2(screen.left() + SIDEBAR_WIDTH / 2.0, screen.bottom() - 20.0),
        Align2::CENTER_CENTER,
        "Changes apply right away",
        FontId::proportional(11.5),
        TEXT_MUTED.gamma_multiply(0.7),
    );
}

fn section_heading(painter: &Painter, screen: Rect, section: Section, shift: Vec2) {
    if section == Section::About {
        return;
    }
    let left = screen.left() + SIDEBAR_WIDTH + CONTENT_PADDING;
    painter.text(
        pos2(left, TITLE_HEIGHT + 30.0) + shift,
        Align2::LEFT_TOP,
        section.label(),
        FontId::new(26.0, FontFamily::Name(TEXT_FAMILY.into())),
        TEXT,
    );
    painter.text(
        pos2(left, TITLE_HEIGHT + 68.0) + shift,
        Align2::LEFT_TOP,
        section.subtitle(),
        FontId::proportional(13.5),
        TEXT_MUTED,
    );
}

fn paint_card(painter: &Painter, layouts: &[RowLayout], shift: Vec2) {
    let (Some(first), Some(last)) = (layouts.first(), layouts.last()) else {
        return;
    };
    let card = first.rect.union(last.rect).translate(shift);
    painter.rect(
        card,
        CARD_RADIUS,
        CARD,
        Stroke::new(1.0, BORDER),
        StrokeKind::Inside,
    );
    for at in &layouts[1..] {
        let y = at.rect.top() + shift.y;
        painter.line_segment(
            [
                pos2(at.rect.left() + ROW_PADDING, y),
                pos2(at.rect.right() - ROW_PADDING, y),
            ],
            Stroke::new(1.0, BORDER),
        );
    }
}

fn paint_row_text(painter: &Painter, row: &Row, at: &RowLayout, shift: Vec2) {
    let left = at.rect.left() + ROW_PADDING;
    let width = (at.control.left() - TEXT_GAP - left).max(40.0);
    let title = painter.layout_no_wrap(row.title.to_owned(), FontId::proportional(14.5), TEXT);
    let description = if row.description.is_empty() {
        None
    } else if matches!(row.control, Control::Buttons(_)) {
        // A path: keep its end, where the folder's own name is.
        let text = elide_start(painter, &row.description, FontId::proportional(12.5), width);
        Some(painter.layout_no_wrap(text, FontId::proportional(12.5), TEXT_MUTED))
    } else {
        Some(painter.layout(
            row.description.clone(),
            FontId::proportional(12.5),
            TEXT_MUTED,
            width,
        ))
    };
    let gap = 4.0;
    let height = title.size().y + description.as_ref().map_or(0.0, |d| gap + d.size().y);
    let top = at.rect.center().y - height / 2.0 + shift.y;
    let title_height = title.size().y;
    painter.galley(pos2(left, top), title, TEXT);
    if let Some(description) = description {
        painter.galley(
            pos2(left, top + title_height + gap),
            description,
            TEXT_MUTED,
        );
    }
}

/// `text` shortened from the start with "…" until it fits in `width`.
fn elide_start(painter: &Painter, text: &str, font: FontId, width: f32) -> String {
    let fits = |s: &str| {
        painter
            .layout_no_wrap(s.to_owned(), font.clone(), TEXT_MUTED)
            .size()
            .x
            <= width
    };
    if fits(text) {
        return text.to_owned();
    }
    let chars: Vec<char> = text.chars().collect();
    (1..chars.len())
        .map(|skip| format!("…{}", chars[skip..].iter().collect::<String>()))
        .find(|s| fits(s))
        .unwrap_or_else(|| "…".to_owned())
}

/// Draws one control and handles its clicks; `rect` is where it is hit, the
/// drawing is moved by `shift` while the section fades in.
fn control_ui(
    ui: &egui::Ui,
    painter: &Painter,
    id: Id,
    control: &Control,
    rect: Rect,
    shift: Vec2,
    now: f64,
) -> Option<SettingsAction> {
    let drawn = rect.translate(shift);
    match control {
        Control::Switch(kind, on) => {
            let response = clickable(ui, id, rect);
            let t = ease_in_out_cubic(ui.ctx().animate_bool_with_time(
                id.with("on"),
                *on,
                SWITCH_TIME,
            ));
            let h = hover(ui, id, &response);
            let off = lerp_color(TRACK_OFF, CONTROL_HOVER.gamma_multiply(1.4), h * 0.5);
            let on_color = lerp_color(ACCENT, ACCENT_HOVER, h);
            painter.rect_filled(drawn, drawn.height() / 2.0, lerp_color(off, on_color, t));
            let r = drawn.height() / 2.0 - 3.0;
            let x = lerp((drawn.left() + 3.0 + r)..=(drawn.right() - 3.0 - r), t);
            painter.circle_filled(
                pos2(x, drawn.center().y + 0.5),
                r,
                Color32::from_black_alpha(50),
            );
            painter.circle_filled(pos2(x, drawn.center().y), r, Color32::WHITE);
            response.clicked().then(|| kind.action(!on))
        }
        Control::Button(label, action) => {
            let response = clickable(ui, id, rect);
            let t = hover(ui, id, &response);
            painter.rect_filled(drawn, 8.0, lerp_color(ACCENT, ACCENT_HOVER, t));
            painter.text(
                drawn.center(),
                Align2::CENTER_CENTER,
                *label,
                FontId::proportional(13.5),
                Color32::WHITE,
            );
            response.clicked().then(|| action.clone())
        }
        Control::Buttons(buttons) => {
            let mut clicked = None;
            for (i, ((label, action), cell)) in buttons
                .iter()
                .zip(segments(rect, buttons.len()))
                .enumerate()
            {
                let button = cell.shrink2(vec2(3.0, 0.0));
                let drawn = button.translate(shift);
                let Some(action) = action else {
                    painter.rect_filled(drawn, 8.0, CONTROL.gamma_multiply(0.5));
                    painter.text(
                        drawn.center(),
                        Align2::CENTER_CENTER,
                        *label,
                        FontId::proportional(13.5),
                        TEXT_MUTED.gamma_multiply(0.5),
                    );
                    continue;
                };
                let id = id.with(i);
                let response = clickable(ui, id, button);
                let t = hover(ui, id, &response);
                painter.rect(
                    drawn,
                    8.0,
                    lerp_color(CONTROL, CONTROL_HOVER, t),
                    Stroke::new(1.0, BORDER),
                    StrokeKind::Inside,
                );
                painter.text(
                    drawn.center(),
                    Align2::CENTER_CENTER,
                    *label,
                    FontId::proportional(13.5),
                    TEXT,
                );
                if response.clicked() {
                    clicked = Some(action.clone());
                }
            }
            clicked
        }
        Control::Status(text) => {
            let label = painter.text(
                drawn.right_center(),
                Align2::RIGHT_CENTER,
                *text,
                FontId::proportional(13.5),
                TEXT_MUTED,
            );
            let dot = pos2(label.left() - 10.0, drawn.center().y);
            painter.circle_filled(dot, 6.0, OK.gamma_multiply(0.2));
            painter.circle_filled(dot, 3.5, OK);
            None
        }
        Control::StartMode(mode) => {
            let selected = match mode {
                None => 0,
                Some(mode) => 1 + CaptureMode::ALL.iter().position(|m| m == mode).unwrap_or(0),
            };
            let cells = segments(rect, START_MODES.len());
            painter.rect(
                drawn,
                10.0,
                BACKGROUND,
                Stroke::new(1.0, BORDER),
                StrokeKind::Inside,
            );
            let at = tween(ui, id.with("pill"), selected as f32, now, CHOICE_TIME);
            let pill = Rect::from_min_size(
                pos2(
                    lerp(cells[0].left()..=cells[cells.len() - 1].left(), at / 3.0),
                    rect.top(),
                ),
                cells[0].size(),
            )
            .shrink(3.0)
            .translate(shift);
            painter.rect_filled(pill, 7.0, ACCENT);
            let mut clicked = None;
            for (i, (label, cell)) in START_MODES.iter().zip(&cells).enumerate() {
                let id = id.with(i);
                let response = clickable(ui, id, *cell);
                let t = hover(ui, id, &response);
                let near = 1.0 - (at - i as f32).abs().min(1.0);
                let color = lerp_color(lerp_color(TEXT_MUTED, TEXT, t), Color32::WHITE, near);
                painter.text(
                    cell.center() + shift,
                    Align2::CENTER_CENTER,
                    *label,
                    FontId::proportional(13.0),
                    color,
                );
                if response.clicked() {
                    let mode = i.checked_sub(1).map(|m| CaptureMode::ALL[m]);
                    clicked = Some(SettingsAction::SetStartMode(mode));
                }
            }
            clicked
        }
        Control::Colors(current) => {
            let mut clicked = None;
            for (i, (color, cell)) in PALETTE
                .iter()
                .zip(segments(rect, PALETTE.len()))
                .enumerate()
            {
                let id = id.with(i);
                let response = clickable(ui, id, cell);
                let t = hover(ui, id, &response);
                let chosen = ui.ctx().animate_bool_with_time(
                    id.with("chosen"),
                    color == current,
                    CHOICE_TIME,
                );
                let c = cell.center() + shift;
                if chosen > 0.0 {
                    painter.circle_stroke(c, 12.5, Stroke::new(2.0, color.gamma_multiply(chosen)));
                }
                painter.circle_filled(c, 8.5 + 1.5 * t - 1.5 * chosen, *color);
                if response.clicked() {
                    clicked = Some(SettingsAction::SetColor(*color));
                }
            }
            clicked
        }
        Control::Widths(current) => {
            let ppp = ui.ctx().pixels_per_point();
            let mut clicked = None;
            for (i, (width, cell)) in WIDTHS.iter().zip(segments(rect, WIDTHS.len())).enumerate() {
                let id = id.with(i);
                let button = cell.shrink2(vec2(3.0, 0.0));
                let response = clickable(ui, id, button);
                let t = hover(ui, id, &response);
                let chosen = ui.ctx().animate_bool_with_time(
                    id.with("chosen"),
                    width == current,
                    CHOICE_TIME,
                );
                let drawn = button.translate(shift);
                let fill = lerp_color(
                    lerp_color(CONTROL, CONTROL_HOVER, t),
                    ACCENT.gamma_multiply(0.22),
                    chosen,
                );
                let border = lerp_color(BORDER, ACCENT, chosen);
                painter.rect(
                    drawn,
                    8.0,
                    fill,
                    Stroke::new(1.0, border),
                    StrokeKind::Inside,
                );
                let half = 10.0;
                let stroke = Stroke::new(
                    (width / ppp).max(1.0),
                    lerp_color(TEXT_MUTED, TEXT, chosen.max(t)),
                );
                painter.line_segment(
                    [
                        drawn.center() - vec2(half, 0.0),
                        drawn.center() + vec2(half, 0.0),
                    ],
                    stroke,
                );
                if response.clicked() {
                    clicked = Some(SettingsAction::SetWidth(*width));
                }
            }
            clicked
        }
        Control::Preview(style) => {
            paint_preview(painter, ui.ctx().pixels_per_point(), drawn, *style);
            None
        }
    }
}

/// A value that eases towards `target`, kept in egui's memory under `id`.
fn tween(ui: &egui::Ui, id: Id, target: f32, now: f64, duration: f32) -> f32 {
    let (value, busy) = ui.data_mut(|d| {
        let tween = d.get_temp_mut_or_insert_with(id, || Tween::new(target));
        if tween.target() != target {
            tween.set(target, now, duration);
        }
        (tween.value(now), tween.is_animating(now))
    });
    if busy {
        ui.ctx().request_repaint();
    }
    value
}

/// A gently curved sample arrow, drawn the way the overlay draws drawings.
fn paint_preview(painter: &Painter, ppp: f32, rect: Rect, style: Style) {
    // The annotation lives in physical pixels; build it there, draw in points.
    let to_px = |p: Pos2| pos2(p.x * ppp, p.y * ppp);
    let to_pt = |p: Pos2| pos2(p.x / ppp, p.y / ppp);
    let tail = rect.left_bottom() + vec2(8.0, -8.0);
    let tip = rect.right_top() + vec2(-8.0, 10.0);
    let mut arrow = Annotation::new(Drawn::Arrow(to_px(tail), to_px(tip)), style);
    arrow.bend = Some(to_px(pos2(lerp(tail.x..=tip.x, 0.55), rect.bottom() - 4.0)));
    let width = style.width / ppp;
    let shaft: Vec<Pos2> = arrow.shaft().into_iter().map(to_pt).collect();
    painter.add(Shape::line(shaft, Stroke::new(width, style.color)));
    if let Some(head) = arrow.head() {
        painter.add(Shape::convex_polygon(
            head.map(to_pt).to_vec(),
            style.color,
            Stroke::new(width * 0.5, style.color),
        ));
    }
}

fn paint_about(painter: &Painter, screen: Rect, model: &SettingsModel, shift: Vec2) {
    let area = Rect::from_min_max(
        pos2(screen.left() + SIDEBAR_WIDTH, screen.top() + TITLE_HEIGHT),
        screen.max,
    );
    let center = area.center() + shift - vec2(0.0, 40.0);
    let icon = Rect::from_center_size(center - vec2(0.0, 60.0), vec2(96.0, 96.0));
    painter.circle_filled(icon.center(), 90.0, ACCENT.gamma_multiply(0.05));
    painter.circle_filled(icon.center(), 66.0, ACCENT.gamma_multiply(0.06));
    paint_app_icon(painter, icon);
    painter.text(
        center + vec2(0.0, 22.0),
        Align2::CENTER_TOP,
        "printaí",
        FontId::new(32.0, FontFamily::Name(TEXT_FAMILY.into())),
        TEXT,
    );
    let version = painter.layout_no_wrap(
        format!("Version {}", model.version),
        FontId::proportional(12.5),
        TEXT,
    );
    let chip = Rect::from_center_size(center + vec2(0.0, 82.0), version.size() + vec2(22.0, 10.0));
    painter.rect(
        chip,
        chip.height() / 2.0,
        ACCENT.gamma_multiply(0.16),
        Stroke::new(1.0, ACCENT.gamma_multiply(0.5)),
        StrokeKind::Inside,
    );
    painter.galley(chip.center() - version.size() / 2.0, version, TEXT);
    painter.text(
        center + vec2(0.0, 112.0),
        Align2::CENTER_TOP,
        "Press PrintScreen, pick an area, draw on it, copy or save.",
        FontId::proportional(13.5),
        TEXT_MUTED,
    );
    painter.text(
        pos2(area.center().x, area.bottom() - 24.0) + shift,
        Align2::CENTER_CENTER,
        "Text drawings use Inter by Rasmus Andersson, under the SIL Open Font License.",
        FontId::proportional(11.5),
        TEXT_MUTED.gamma_multiply(0.8),
    );
}

/// The app icon, drawn: a purple tile with white capture corners and a spark.
fn paint_app_icon(painter: &Painter, rect: Rect) {
    let s = rect.width();
    let radius = s * 0.24;
    // A top-to-bottom gradient: the tile drawn once per pixel row, clipped to
    // that row, so the rounded corners keep their smooth edges.
    let ppp = painter.pixels_per_point();
    let (first, last) = (
        (rect.top() * ppp).floor() as i32,
        (rect.bottom() * ppp).ceil() as i32,
    );
    for y in first..last {
        let band = Rect::from_x_y_ranges(
            (rect.left() - 1.0)..=(rect.right() + 1.0),
            (y as f32 / ppp)..=((y + 1) as f32 / ppp),
        );
        let t = (((y as f32 + 0.5) / ppp - rect.top()) / s).clamp(0.0, 1.0);
        let color = if t < 0.5 {
            lerp_color(ICON_TOP, ACCENT, t * 2.0)
        } else {
            lerp_color(ACCENT, ACCENT_DEEP, t * 2.0 - 1.0)
        };
        painter
            .with_clip_rect(band.intersect(painter.clip_rect()))
            .rect_filled(rect, radius, color);
    }
    let stroke = Stroke::new((s * 0.075).max(1.4), Color32::WHITE);
    let inset = s * 0.24;
    let arm = s * 0.17;
    let box_ = rect.shrink(inset);
    for (corner, dx, dy) in [
        (box_.left_top(), 1.0, 1.0),
        (box_.right_top(), -1.0, 1.0),
        (box_.right_bottom(), -1.0, -1.0),
        (box_.left_bottom(), 1.0, -1.0),
    ] {
        painter.add(Shape::line(
            vec![
                corner + vec2(dx * arm, 0.0),
                corner,
                corner + vec2(0.0, dy * arm),
            ],
            stroke,
        ));
    }
    if s >= 32.0 {
        let c = rect.center();
        let (long, short) = (s * 0.11, s * 0.03);
        painter.add(Shape::convex_polygon(
            vec![
                c + vec2(0.0, -long),
                c + vec2(short, -short),
                c + vec2(long, 0.0),
                c + vec2(short, short),
                c + vec2(0.0, long),
                c + vec2(-short, short),
                c + vec2(-long, 0.0),
                c + vec2(-short, -short),
            ],
            Color32::WHITE,
            Stroke::NONE,
        ));
    } else {
        painter.circle_filled(rect.center(), s * 0.07, Color32::WHITE);
    }
}

/// 16-point line icons: sliders, capture corners, a pencil, a folder, an "i".
fn paint_section_icon(painter: &Painter, section: Section, r: Rect, color: Color32) {
    let stroke = Stroke::new(1.5, color);
    let c = r.center();
    match section {
        Section::General => {
            for (y, knob) in [(-4.5, 3.0), (0.0, -3.0), (4.5, 1.0)] {
                painter.line_segment([c + vec2(-7.0, y), c + vec2(7.0, y)], stroke);
                painter.circle_filled(c + vec2(knob, y), 2.6, SIDEBAR);
                painter.circle_stroke(c + vec2(knob, y), 2.2, stroke);
            }
        }
        Section::Capture => {
            let b = r.shrink(1.0);
            let arm = 4.5;
            for (corner, dx, dy) in [
                (b.left_top(), 1.0, 1.0),
                (b.right_top(), -1.0, 1.0),
                (b.right_bottom(), -1.0, -1.0),
                (b.left_bottom(), 1.0, -1.0),
            ] {
                painter.add(Shape::line(
                    vec![
                        corner + vec2(dx * arm, 0.0),
                        corner,
                        corner + vec2(0.0, dy * arm),
                    ],
                    stroke,
                ));
            }
            painter.circle_filled(c, 1.8, color);
        }
        Section::Drawing => {
            let along = vec2(1.0, -1.0).normalized();
            let across = vec2(1.0, 1.0).normalized() * 2.6;
            let tip = c + vec2(-6.5, 6.5);
            let neck = tip + along * 4.0;
            let end = c + vec2(5.5, -5.5);
            painter.add(Shape::closed_line(
                vec![
                    tip,
                    neck + across,
                    end + across,
                    end - across,
                    neck - across,
                ],
                stroke,
            ));
            painter.line_segment([neck + across, neck - across], stroke);
        }
        Section::Saving => {
            painter.add(Shape::closed_line(
                vec![
                    c + vec2(-7.0, -5.5),
                    c + vec2(-2.0, -5.5),
                    c + vec2(0.0, -3.5),
                    c + vec2(7.0, -3.5),
                    c + vec2(7.0, 6.0),
                    c + vec2(-7.0, 6.0),
                ],
                stroke,
            ));
            painter.line_segment([c + vec2(-7.0, -1.0), c + vec2(7.0, -1.0)], stroke);
        }
        Section::About => {
            painter.circle_stroke(c, 7.0, stroke);
            painter.circle_filled(c + vec2(0.0, -3.2), 1.1, color);
            painter.line_segment([c + vec2(0.0, -0.5), c + vec2(0.0, 4.0)], stroke);
        }
    }
}

fn lerp_color(a: Color32, b: Color32, t: f32) -> Color32 {
    let t = t.clamp(0.0, 1.0);
    let mix = |x: u8, y: u8| lerp(f32::from(x)..=f32::from(y), t).round() as u8;
    Color32::from_rgba_premultiplied(
        mix(a.r(), b.r()),
        mix(a.g(), b.g()),
        mix(a.b(), b.b()),
        mix(a.a(), b.a()),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::annotation::{PALETTE, Style, WIDTHS};
    use egui::{Event, Modifiers, PointerButton, Pos2, RawInput, Rect, pos2, vec2};

    fn model() -> SettingsModel {
        SettingsModel {
            autostart: false,
            snipping_conflict: true,
            start_mode: None,
            show_hints: true,
            style: Style::default(),
            remember_style: true,
            save_dir: r"C:\Users\me\Pictures\Screenshots".into(),
            save_dir_is_default: true,
            copy_on_save: false,
            version: "1.2.3".into(),
        }
    }

    struct Harness {
        ctx: egui::Context,
        state: SettingsState,
        model: SettingsModel,
        time: f64,
    }

    impl Harness {
        fn new() -> Self {
            let ctx = egui::Context::default();
            ctx.set_fonts(crate::fonts::font_definitions(None));
            Self {
                ctx,
                state: SettingsState::default(),
                model: model(),
                time: 1.0,
            }
        }

        fn frame(&mut self, events: Vec<Event>) -> Vec<SettingsAction> {
            self.time += 0.5;
            let input = RawInput {
                screen_rect: Some(screen()),
                time: Some(self.time),
                events,
                ..Default::default()
            };
            let mut actions = Vec::new();
            let (state, model, now) = (&mut self.state, &self.model, self.time);
            self.ctx
                .run_ui(input, |ui| actions = settings_ui(ui, state, model, now))
                .drop_without_applying_deltas();
            actions
        }

        fn click(&mut self, at: Pos2) -> Vec<SettingsAction> {
            self.frame(vec![Event::PointerMoved(at)]);
            let button = |pressed| Event::PointerButton {
                pos: at,
                button: PointerButton::Primary,
                pressed,
                modifiers: Modifiers::NONE,
            };
            let mut actions = self.frame(vec![button(true)]);
            actions.extend(self.frame(vec![button(false)]));
            actions
        }

        fn open(&mut self, section: Section) {
            self.click(sidebar(screen())[section as usize].1.center());
            assert_eq!(self.state.section(), section);
        }

        /// Where control `n` of the open section is.
        fn control(&self, n: usize) -> Rect {
            layout(screen(), &rows(self.state.section(), &self.model))[n].control
        }
    }

    fn screen() -> Rect {
        Rect::from_min_size(pos2(0., 0.), vec2(WINDOW_SIZE[0], WINDOW_SIZE[1]))
    }

    #[test]
    fn it_opens_on_general() {
        assert_eq!(SettingsState::default().section(), Section::General);
    }

    #[test]
    fn the_sidebar_switches_sections() {
        let mut h = Harness::new();
        h.open(Section::Saving);
        h.open(Section::About);
    }

    #[test]
    fn the_autostart_switch_flips() {
        let mut h = Harness::new();
        let at = h.control(0).center();
        assert_eq!(h.click(at), vec![SettingsAction::SetAutostart(true)]);
    }

    #[test]
    fn the_snipping_conflict_can_be_fixed_and_is_hidden_once_fixed() {
        let mut h = Harness::new();
        let at = h.control(1).center();
        assert_eq!(h.click(at), vec![SettingsAction::FixSnipping]);
        h.model.snipping_conflict = false;
        let row = &rows(Section::General, &h.model)[1];
        assert!(matches!(row.control, Control::Status(_)));
    }

    #[test]
    fn the_start_mode_is_a_segmented_choice() {
        let mut h = Harness::new();
        h.open(Section::Capture);
        let seg = segments(h.control(0), 4);
        assert_eq!(
            h.click(seg[2].center()),
            vec![SettingsAction::SetStartMode(Some(CaptureMode::Screen))]
        );
        assert_eq!(
            h.click(seg[0].center()),
            vec![SettingsAction::SetStartMode(None)]
        );
    }

    #[test]
    fn drawing_defaults_pick_a_color_and_a_width() {
        let mut h = Harness::new();
        h.open(Section::Drawing);
        let colors = segments(h.control(0), PALETTE.len());
        assert_eq!(
            h.click(colors[4].center()),
            vec![SettingsAction::SetColor(PALETTE[4])]
        );
        let widths = segments(h.control(1), WIDTHS.len());
        assert_eq!(
            h.click(widths[2].center()),
            vec![SettingsAction::SetWidth(WIDTHS[2])]
        );
    }

    #[test]
    fn saving_has_folder_buttons_and_the_copy_switch() {
        let mut h = Harness::new();
        h.open(Section::Saving);
        let buttons = segments(h.control(0), 3);
        assert_eq!(
            h.click(buttons[0].center()),
            vec![SettingsAction::ChooseSaveFolder]
        );
        assert_eq!(
            h.click(buttons[1].center()),
            vec![SettingsAction::OpenSaveFolder]
        );
        let at = h.control(1).center();
        assert_eq!(h.click(at), vec![SettingsAction::SetCopyOnSave(true)]);
    }

    #[test]
    fn the_title_bar_closes_minimizes_and_drags() {
        let mut h = Harness::new();
        let bar = title_bar(screen());
        assert_eq!(h.click(bar.close.center()), vec![SettingsAction::Close]);
        assert_eq!(
            h.click(bar.minimize.center()),
            vec![SettingsAction::Minimize]
        );
        let at = bar.drag.center();
        h.frame(vec![Event::PointerMoved(at)]);
        let press = Event::PointerButton {
            pos: at,
            button: PointerButton::Primary,
            pressed: true,
            modifiers: Modifiers::NONE,
        };
        assert_eq!(h.frame(vec![press]), vec![SettingsAction::DragWindow]);
    }

    #[test]
    fn every_control_fits_in_the_window() {
        let model = model();
        for section in Section::ALL {
            for row in layout(screen(), &rows(section, &model)) {
                assert!(
                    screen().contains_rect(row.rect),
                    "{section:?} row off screen"
                );
                assert!(
                    row.rect.contains_rect(row.control),
                    "{section:?} control outside its row"
                );
            }
        }
    }
}
