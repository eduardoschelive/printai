//! Plain-text settings: `key = value` lines in `config.txt`.

use printai_editor::overlay_ui::CaptureMode;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, PartialEq)]
pub struct Config {
    /// The user said no to turning off Snipping Tool's PrintScreen option.
    pub snipping_prompt_dismissed: bool,
    /// The last capture mode used; the overlay opens in it.
    pub capture_mode: CaptureMode,
    /// The last drawing color (RGB) and stroke width, reused next time.
    pub draw_color: Option<[u8; 3]>,
    pub draw_width: Option<f32>,
    /// The mode the overlay opens in; `None` means the last one used.
    pub start_mode: Option<CaptureMode>,
    /// Show the hint under the mode bar.
    pub show_hints: bool,
    /// Make the style last used the next default.
    pub remember_style: bool,
    /// Where Save writes; `None` means Pictures\Screenshots.
    pub save_dir: Option<PathBuf>,
    /// Save also copies to the clipboard.
    pub copy_on_save: bool,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            snipping_prompt_dismissed: false,
            capture_mode: CaptureMode::default(),
            draw_color: None,
            draw_width: None,
            start_mode: None,
            show_hints: true,
            remember_style: true,
            save_dir: None,
            copy_on_save: false,
        }
    }
}

/// Parses `key = value` lines. Blank lines, `#` comments, unknown keys and
/// invalid values are ignored, so a damaged file falls back to defaults.
pub fn parse(text: &str) -> Config {
    let mut config = Config::default();
    for line in text.lines().map(str::trim) {
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let Some((key, value)) = line.split_once('=') else {
            continue;
        };
        let value = value.trim();
        match key.trim() {
            "snipping_prompt_dismissed" => {
                if let Ok(on) = value.parse() {
                    config.snipping_prompt_dismissed = on;
                }
            }
            "draw_color" => {
                if let Some(rgb) = parse_hex_rgb(value) {
                    config.draw_color = Some(rgb);
                }
            }
            "draw_width" => {
                if let Ok(width) = value.parse::<f32>()
                    && width.is_finite()
                    && width > 0.0
                {
                    config.draw_width = Some(width);
                }
            }
            "capture_mode" => {
                if let Some(mode) = CaptureMode::from_key(value) {
                    config.capture_mode = mode;
                }
            }
            "start_mode" => {
                if value == "last" {
                    config.start_mode = None;
                } else if let Some(mode) = CaptureMode::from_key(value) {
                    config.start_mode = Some(mode);
                }
            }
            "show_hints" => {
                if let Ok(on) = value.parse() {
                    config.show_hints = on;
                }
            }
            "remember_style" => {
                if let Ok(on) = value.parse() {
                    config.remember_style = on;
                }
            }
            "save_dir" => {
                if !value.is_empty() {
                    config.save_dir = Some(PathBuf::from(value));
                }
            }
            "copy_on_save" => {
                if let Ok(on) = value.parse() {
                    config.copy_on_save = on;
                }
            }
            _ => {}
        }
    }
    config
}

pub fn render(config: &Config) -> String {
    let mut out = format!(
        "snipping_prompt_dismissed = {}\ncapture_mode = {}\n",
        config.snipping_prompt_dismissed,
        config.capture_mode.key()
    );
    if let Some([r, g, b]) = config.draw_color {
        out += &format!("draw_color = {r:02x}{g:02x}{b:02x}\n");
    }
    if let Some(width) = config.draw_width {
        out += &format!("draw_width = {width}\n");
    }
    let start = config.start_mode.map_or("last", CaptureMode::key);
    out += &format!(
        "start_mode = {start}\nshow_hints = {}\nremember_style = {}\ncopy_on_save = {}\n",
        config.show_hints, config.remember_style, config.copy_on_save
    );
    if let Some(dir) = &config.save_dir {
        out += &format!("save_dir = {}\n", dir.display());
    }
    out
}

/// `rrggbb` (optionally with a leading `#`) as RGB.
fn parse_hex_rgb(text: &str) -> Option<[u8; 3]> {
    let hex = text.strip_prefix('#').unwrap_or(text);
    if hex.len() != 6 || !hex.is_ascii() {
        return None;
    }
    let channel = |i: usize| u8::from_str_radix(&hex[i..i + 2], 16).ok();
    Some([channel(0)?, channel(2)?, channel(4)?])
}

/// Reads the config; a missing file means defaults, an unreadable one is logged.
pub fn load(path: &Path) -> Config {
    match std::fs::read_to_string(path) {
        Ok(text) => parse(&text),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Config::default(),
        Err(e) => {
            log::warn!("could not read config {}: {e}", path.display());
            Config::default()
        }
    }
}

pub fn store(path: &Path, config: &Config) -> std::io::Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    std::fs::write(path, render(config))
}

/// `%APPDATA%\printai` on Windows; also holds the log file.
pub fn default_dir() -> Option<PathBuf> {
    dirs::config_dir().map(|d| d.join("printai"))
}

/// Where settings lived when the app was called screenxoter.
pub fn old_dir() -> Option<PathBuf> {
    dirs::config_dir().map(|d| d.join("screenxoter"))
}

/// Brings `config.txt` over from the old folder, once: only if the new
/// folder has none yet.
pub fn migrate_settings(old: &Path, new: &Path) {
    let (from, to) = (old.join("config.txt"), new.join("config.txt"));
    if to.exists() || !from.exists() {
        return;
    }
    if let Err(e) = std::fs::create_dir_all(new).and_then(|()| std::fs::copy(&from, &to).map(drop))
    {
        log::warn!("bringing settings over from {}: {e}", old.display());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_snipping_prompt_dismissed() {
        assert!(parse("snipping_prompt_dismissed = true").snipping_prompt_dismissed);
    }

    #[test]
    fn parse_capture_mode() {
        assert_eq!(
            parse("capture_mode = all_screens").capture_mode,
            CaptureMode::AllScreens
        );
        assert_eq!(
            parse("capture_mode = bogus").capture_mode,
            CaptureMode::Area
        );
    }

    #[test]
    fn parse_drawing_style() {
        let config = parse("draw_color = 22c55e\ndraw_width = 10");
        assert_eq!(config.draw_color, Some([34, 197, 94]));
        assert_eq!(config.draw_width, Some(10.0));
        assert_eq!(
            parse("draw_color = purple\ndraw_width = wide"),
            Config::default()
        );
    }

    #[test]
    fn defaults_show_hints_and_remember_the_style() {
        let config = Config::default();
        assert!(config.show_hints && config.remember_style);
        assert!(!config.copy_on_save);
        assert_eq!((config.start_mode, config.save_dir.clone()), (None, None));
        assert_eq!(parse(""), config);
    }

    #[test]
    fn parse_settings_screen_options() {
        let config = parse(
            "start_mode = screen\nshow_hints = false\nremember_style = false\n\
             save_dir = D:\\Prints\\Jogo\ncopy_on_save = true",
        );
        assert_eq!(config.start_mode, Some(CaptureMode::Screen));
        assert!(!config.show_hints && !config.remember_style && config.copy_on_save);
        assert_eq!(config.save_dir, Some(PathBuf::from("D:\\Prints\\Jogo")));
        assert_eq!(parse("start_mode = last").start_mode, None);
    }

    #[test]
    fn render_roundtrips_every_field() {
        let config = Config {
            snipping_prompt_dismissed: true,
            capture_mode: CaptureMode::Screen,
            draw_color: Some([139, 92, 246]),
            draw_width: Some(3.0),
            start_mode: Some(CaptureMode::AllScreens),
            show_hints: false,
            remember_style: false,
            save_dir: Some(PathBuf::from("D:\\Prints")),
            copy_on_save: true,
        };
        assert_eq!(parse(&render(&config)), config);
    }

    #[test]
    fn the_retired_save_to_file_key_is_ignored() {
        assert_eq!(parse("save_to_file = true"), Config::default());
    }

    #[test]
    fn parse_ignores_junk() {
        assert_eq!(
            parse("# x\n\nfoo = 1\nsnipping_prompt_dismissed = banana"),
            Config::default()
        );
    }

    #[test]
    fn roundtrip_through_disk() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("sub/config.txt");
        let config = Config {
            snipping_prompt_dismissed: true,
            ..Config::default()
        };
        store(&path, &config).unwrap();
        assert_eq!(load(&path), config);
    }

    #[test]
    fn settings_from_the_old_name_are_brought_over_once() {
        let tmp = tempfile::tempdir().unwrap();
        let (old, new) = (tmp.path().join("screenxoter"), tmp.path().join("printai"));
        std::fs::create_dir_all(&old).unwrap();
        std::fs::write(old.join("config.txt"), "capture_mode = screen\n").unwrap();
        migrate_settings(&old, &new);
        assert_eq!(
            load(&new.join("config.txt")).capture_mode,
            CaptureMode::Screen
        );
        // Later changes in the new folder are never overwritten.
        std::fs::write(new.join("config.txt"), "capture_mode = area\n").unwrap();
        migrate_settings(&old, &new);
        assert_eq!(
            load(&new.join("config.txt")).capture_mode,
            CaptureMode::Area
        );
    }

    #[test]
    fn missing_file_is_default() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(load(&dir.path().join("nope.txt")), Config::default());
    }
}
