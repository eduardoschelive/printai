//! Plain-text settings: `key = value` lines in `config.txt`.

use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Config {
    pub save_to_file: bool,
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
        if key.trim() == "save_to_file"
            && let Ok(on) = value.trim().parse()
        {
            config.save_to_file = on;
        }
    }
    config
}

pub fn render(config: &Config) -> String {
    format!("save_to_file = {}\n", config.save_to_file)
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
    fn parse_true() {
        assert!(parse("save_to_file = true").save_to_file);
    }

    #[test]
    fn parse_ignores_junk() {
        assert_eq!(
            parse("# x\n\nfoo = 1\nsave_to_file = banana"),
            Config::default()
        );
    }

    #[test]
    fn roundtrip_through_disk() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("sub/config.txt");
        let config = Config { save_to_file: true };
        store(&path, &config).unwrap();
        assert_eq!(load(&path), config);
    }

    #[test]
    fn missing_file_is_default() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(load(&dir.path().join("nope.txt")), Config::default());
    }
}
