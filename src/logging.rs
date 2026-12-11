//! File logging: the app has no console, so the log is the only trace of errors.

use std::fs::OpenOptions;
use std::path::Path;

/// Start over when the log grows past this.
const MAX_LOG_BYTES: u64 = 1024 * 1024;

pub fn init(dir: &Path) {
    let path = dir.join("screenxoter.log");
    if std::fs::create_dir_all(dir).is_err() {
        return;
    }
    let too_big = std::fs::metadata(&path).is_ok_and(|m| m.len() > MAX_LOG_BYTES);
    let file = OpenOptions::new()
        .create(true)
        .append(!too_big)
        .write(true)
        .truncate(too_big)
        .open(&path);
    if let Ok(file) = file {
        let _ = simplelog::WriteLogger::init(
            log::LevelFilter::Info,
            simplelog::Config::default(),
            file,
        );
    }
    std::panic::set_hook(Box::new(|info| log::error!("panic: {info}")));
}
