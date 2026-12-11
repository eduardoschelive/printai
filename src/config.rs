//! Plain-text settings: `key = value` lines in `config.txt`.

use screenxoter_editor::overlay_ui::CaptureMode;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Config {
    /// The user said no to turning off Snipping Tool's PrintScreen option.
    pub snipping_prompt_dismissed: bool,
    /// The last capture mode used; the overlay opens in it.
    pub capture_mode: CaptureMode,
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
            "capture_mode" => {
                if let Some(mode) = CaptureMode::from_key(value) {
                    config.capture_mode = mode;
                }
            }
            _ => {}
        }
    }
    config
}

pub fn render(config: &Config) -> String {
    format!(
        "snipping_prompt_dismissed = {}\ncapture_mode = {}\n",
        config.snipping_prompt_dismissed,
        config.capture_mode.key()
    )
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

/// `%APPDATA%\screenxoter` on Windows; also holds the log file.
pub fn default_dir() -> Option<PathBuf> {
    dirs::config_dir().map(|d| d.join("screenxoter"))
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
    fn render_roundtrips_every_field() {
        let config = Config {
            snipping_prompt_dismissed: true,
            capture_mode: CaptureMode::Screen,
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
    fn missing_file_is_default() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(load(&dir.path().join("nope.txt")), Config::default());
    }
}
