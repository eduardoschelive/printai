//! The capture's keyboard shortcuts: which key combination runs which
//! command, as the user set them. Enter (finish) and Esc (cancel) are
//! fixed and can't be given to anything else.

use crate::annotation::Tool;
use crate::overlay_ui::CaptureMode;
use egui::{Event, Key};

/// Something a shortcut can do while capturing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Command {
    Tool(Tool),
    Undo,
    Redo,
    Copy,
    Save,
    SaveAs,
    Mode(CaptureMode),
    /// Take the picked drawing away.
    Delete,
    /// Start, pause or resume a recording.
    Record,
}

impl Command {
    /// Every command, in the order the settings list them.
    pub const ALL: [Command; 18] = [
        Self::Tool(Tool::Move),
        Self::Tool(Tool::Rect),
        Self::Tool(Tool::Ellipse),
        Self::Tool(Tool::Line),
        Self::Tool(Tool::Arrow),
        Self::Tool(Tool::Pen),
        Self::Tool(Tool::Text),
        Self::Tool(Tool::Step),
        Self::Undo,
        Self::Redo,
        Self::Delete,
        Self::Copy,
        Self::Save,
        Self::SaveAs,
        Self::Mode(CaptureMode::Area),
        Self::Mode(CaptureMode::Screen),
        Self::Mode(CaptureMode::AllScreens),
        Self::Record,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Self::Tool(tool) => tool.name(),
            Self::Undo => "Undo",
            Self::Redo => "Redo",
            Self::Delete => "Delete drawing",
            Self::Record => "Record",
            Self::Copy => "Copy",
            Self::Save => "Save",
            Self::SaveAs => "Save as",
            Self::Mode(CaptureMode::Area) => "Area mode",
            Self::Mode(CaptureMode::Screen) => "Screen mode",
            Self::Mode(CaptureMode::AllScreens) => "All screens mode",
        }
    }

    /// Its key in the config file.
    pub fn key(self) -> &'static str {
        match self {
            Self::Tool(tool) => tool.key(),
            Self::Undo => "undo",
            Self::Redo => "redo",
            Self::Delete => "delete",
            Self::Record => "record",
            Self::Copy => "copy",
            Self::Save => "save",
            Self::SaveAs => "save_as",
            Self::Mode(CaptureMode::Area) => "mode_area",
            Self::Mode(CaptureMode::Screen) => "mode_screen",
            Self::Mode(CaptureMode::AllScreens) => "mode_all",
        }
    }

    pub fn from_key(key: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|c| c.key() == key)
    }

    /// What it is bound to out of the box.
    pub fn default_combo(self) -> KeyCombo {
        match self {
            Self::Tool(tool) => KeyCombo::plain(tool.shortcut()),
            Self::Undo => KeyCombo::ctrl(Key::Z),
            Self::Redo => KeyCombo::ctrl(Key::Y),
            Self::Delete => KeyCombo::plain(Key::Delete),
            Self::Record => KeyCombo::ctrl(Key::R),
            Self::Copy => KeyCombo::ctrl(Key::C),
            Self::Save => KeyCombo::ctrl(Key::S),
            Self::SaveAs => KeyCombo {
                shift: true,
                ..KeyCombo::ctrl(Key::S)
            },
            Self::Mode(CaptureMode::Area) => KeyCombo::plain(Key::Num1),
            Self::Mode(CaptureMode::Screen) => KeyCombo::plain(Key::Num2),
            Self::Mode(CaptureMode::AllScreens) => KeyCombo::plain(Key::Num3),
        }
    }
}

/// A key with the modifiers held with it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct KeyCombo {
    pub key: Key,
    pub ctrl: bool,
    pub shift: bool,
    pub alt: bool,
}

impl KeyCombo {
    pub const fn plain(key: Key) -> Self {
        Self {
            key,
            ctrl: false,
            shift: false,
            alt: false,
        }
    }

    pub const fn ctrl(key: Key) -> Self {
        Self {
            ctrl: true,
            ..Self::plain(key)
        }
    }

    /// As shown and stored: "Ctrl+Shift+S", "R", "1".
    pub fn label(self) -> String {
        let mut out = String::new();
        for (on, name) in [
            (self.ctrl, "Ctrl+"),
            (self.alt, "Alt+"),
            (self.shift, "Shift+"),
        ] {
            if on {
                out += name;
            }
        }
        out + self.key.symbol_or_name()
    }

    /// Reads a label written by `label`.
    pub fn parse(text: &str) -> Option<Self> {
        let mut combo = Self::plain(Key::A);
        let mut parts: Vec<&str> = text.trim().split('+').map(str::trim).collect();
        // "Ctrl++" ends in an empty part: the key is the plus itself.
        if parts.len() >= 2 && parts.ends_with(&["", ""]) {
            parts.truncate(parts.len() - 2);
            parts.push("+");
        }
        let (key, modifiers) = parts.split_last()?;
        for modifier in modifiers {
            match modifier.to_ascii_lowercase().as_str() {
                "ctrl" => combo.ctrl = true,
                "shift" => combo.shift = true,
                "alt" => combo.alt = true,
                _ => return None,
            }
        }
        combo.key = Key::from_name(key)?;
        Some(combo)
    }

    /// The combination an input event is, if it is a key press. Ctrl+C,
    /// Ctrl+X and Ctrl+V reach egui as copy, cut and paste events instead.
    pub fn from_event(event: &Event) -> Option<Self> {
        match event {
            Event::Key {
                key,
                pressed: true,
                modifiers,
                ..
            } => Some(Self {
                key: *key,
                ctrl: modifiers.ctrl || modifiers.command,
                shift: modifiers.shift,
                alt: modifiers.alt,
            }),
            Event::Copy => Some(Self::ctrl(Key::C)),
            Event::Cut => Some(Self::ctrl(Key::X)),
            Event::Paste(_) => Some(Self::ctrl(Key::V)),
            _ => None,
        }
    }

    /// Enter finishes and Esc cancels a capture, whatever the modifiers.
    pub fn is_reserved(self) -> bool {
        matches!(self.key, Key::Enter | Key::Escape)
    }
}

/// Every command with its key combination, or none.
#[derive(Debug, Clone, PartialEq)]
pub struct Keymap(Vec<(Command, Option<KeyCombo>)>);

impl Default for Keymap {
    fn default() -> Self {
        Self(Command::ALL.map(|c| (c, Some(c.default_combo()))).to_vec())
    }
}

impl Keymap {
    pub fn combo(&self, command: Command) -> Option<KeyCombo> {
        self.0
            .iter()
            .find(|(c, _)| *c == command)
            .and_then(|(_, combo)| *combo)
    }

    /// The command `combo` runs, if any.
    pub fn command(&self, combo: KeyCombo) -> Option<Command> {
        self.0
            .iter()
            .find(|(_, k)| *k == Some(combo))
            .map(|(c, _)| *c)
    }

    /// The commands the key presses among `events` run, in order.
    pub fn pressed(&self, events: &[Event]) -> Vec<Command> {
        events
            .iter()
            .filter_map(KeyCombo::from_event)
            .filter_map(|combo| self.command(combo))
            .collect()
    }

    /// Gives `combo` to `command` (or takes its combination away with
    /// `None`). A command that had `combo` loses it; that one is returned.
    /// Reserved keys are refused.
    pub fn bind(&mut self, command: Command, combo: Option<KeyCombo>) -> Option<Command> {
        if combo.is_some_and(KeyCombo::is_reserved) {
            return None;
        }
        let previous = combo
            .and_then(|combo| self.command(combo))
            .filter(|c| *c != command);
        for (c, k) in &mut self.0 {
            if Some(*c) == previous {
                *k = None;
            }
            if *c == command {
                *k = combo;
            }
        }
        previous
    }

    /// As written in the config file: `command:combo` pairs; an empty combo
    /// means none.
    pub fn to_config(&self) -> String {
        self.0
            .iter()
            .map(|(c, k)| format!("{}:{}", c.key(), k.map(KeyCombo::label).unwrap_or_default()))
            .collect::<Vec<_>>()
            .join(",")
    }

    /// From the config file. Unknown or broken pairs are skipped; commands
    /// it doesn't mention keep their default unless that is taken.
    pub fn from_config(text: &str) -> Self {
        let mut set: Vec<(Command, Option<KeyCombo>)> = Vec::new();
        for pair in text.split(',') {
            let Some((name, combo)) = pair.split_once(':') else {
                continue;
            };
            let Some(command) = Command::from_key(name.trim()) else {
                continue;
            };
            let combo = match combo.trim() {
                "" => None,
                text => match KeyCombo::parse(text) {
                    Some(combo) if !combo.is_reserved() => Some(combo),
                    _ => continue,
                },
            };
            let taken = combo.is_some() && set.iter().any(|(_, k)| *k == combo);
            if !taken && !set.iter().any(|(c, _)| *c == command) {
                set.push((command, combo));
            }
        }
        let map = Command::ALL.map(|command| {
            let combo = match set.iter().find(|(c, _)| *c == command) {
                Some((_, combo)) => *combo,
                None => Some(command.default_combo())
                    .filter(|d| !set.iter().any(|(_, k)| *k == Some(*d))),
            };
            (command, combo)
        });
        Self(map.to_vec())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::Modifiers;

    fn press(key: Key, modifiers: Modifiers) -> Event {
        Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers,
        }
    }

    #[test]
    fn the_defaults_are_the_familiar_keys() {
        let keys = Keymap::default();
        let label = |c| keys.combo(c).map(KeyCombo::label);
        assert_eq!(label(Command::Tool(Tool::Rect)).as_deref(), Some("R"));
        assert_eq!(label(Command::SaveAs).as_deref(), Some("Ctrl+Shift+S"));
        assert_eq!(
            label(Command::Mode(CaptureMode::Screen)).as_deref(),
            Some("2")
        );
        // No two commands share a key.
        let combos: Vec<_> = Command::ALL.iter().filter_map(|c| keys.combo(*c)).collect();
        assert_eq!(combos.len(), Command::ALL.len());
        for (i, a) in combos.iter().enumerate() {
            assert!(!combos[i + 1..].contains(a), "{a:?} twice");
        }
    }

    #[test]
    fn record_defaults_to_ctrl_r() {
        let keys = Keymap::default();
        let ctrl_r = KeyCombo::ctrl(Key::R);
        assert_eq!(keys.combo(Command::Record), Some(ctrl_r));
        assert_eq!(keys.command(ctrl_r), Some(Command::Record));
    }

    #[test]
    fn labels_read_back() {
        for command in Command::ALL {
            let combo = command.default_combo();
            assert_eq!(KeyCombo::parse(&combo.label()), Some(combo), "{command:?}");
        }
        let plus = KeyCombo::ctrl(Key::Plus);
        assert_eq!(KeyCombo::parse(&plus.label()), Some(plus));
        assert_eq!(KeyCombo::parse("Hyper+Q"), None);
        assert_eq!(KeyCombo::parse(""), None);
    }

    #[test]
    fn presses_run_their_commands_with_exact_modifiers() {
        let keys = Keymap::default();
        let ctrl = Modifiers::COMMAND;
        assert_eq!(
            keys.pressed(&[press(Key::R, Modifiers::NONE)]),
            [Command::Tool(Tool::Rect)]
        );
        assert_eq!(keys.pressed(&[press(Key::E, ctrl)]), []);
        assert_eq!(keys.pressed(&[press(Key::Z, ctrl)]), [Command::Undo]);
        // Ctrl+C arrives as a copy event.
        assert_eq!(keys.pressed(&[Event::Copy]), [Command::Copy]);
    }

    #[test]
    fn binding_a_taken_combo_moves_it() {
        let mut keys = Keymap::default();
        let ctrl_z = KeyCombo::ctrl(Key::Z);
        let rect = Command::Tool(Tool::Rect);
        assert_eq!(keys.bind(rect, Some(ctrl_z)), Some(Command::Undo));
        assert_eq!(keys.combo(rect), Some(ctrl_z));
        assert_eq!(keys.combo(Command::Undo), None);
        assert_eq!(keys.bind(Command::Undo, None), None);
        // Enter and Esc can't be taken.
        assert_eq!(
            keys.bind(Command::Save, Some(KeyCombo::plain(Key::Enter))),
            None
        );
        assert_eq!(keys.combo(Command::Save), Some(KeyCombo::ctrl(Key::S)));
    }

    #[test]
    fn the_keymap_round_trips_through_the_config_and_heals() {
        let mut keys = Keymap::default();
        keys.bind(Command::Tool(Tool::Rect), Some(KeyCombo::ctrl(Key::Z)));
        keys.bind(Command::Tool(Tool::Step), None);
        assert_eq!(Keymap::from_config(&keys.to_config()), keys);
        // A command set to another's default key takes it; the other is left
        // without. Junk and Enter are skipped.
        let healed = Keymap::from_config("pen:R, banana:Q, save:Enter, text:");
        assert_eq!(
            healed.combo(Command::Tool(Tool::Pen)),
            Some(KeyCombo::plain(Key::R))
        );
        assert_eq!(healed.combo(Command::Tool(Tool::Rect)), None);
        assert_eq!(healed.combo(Command::Tool(Tool::Text)), None);
        assert_eq!(healed.combo(Command::Save), Some(KeyCombo::ctrl(Key::S)));
    }
}
