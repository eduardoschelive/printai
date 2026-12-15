//! File logging: the app has no console, so the log is the only trace of errors.

use std::fs::OpenOptions;
use std::path::Path;

/// Start over when the log grows past this.
const MAX_LOG_BYTES: u64 = 1024 * 1024;

/// Opens the log in `dir`. Only the instance that keeps running may start
/// an oversized log over (`may_truncate`); a second instance that is about
/// to exit only appends, so it never wipes the running one's log.
pub fn init(dir: &Path, may_truncate: bool) {
    let path = dir.join("screenxoter.log");
    if std::fs::create_dir_all(dir).is_err() {
        return;
    }
    let length = std::fs::metadata(&path).ok().map(|m| m.len());
    let start_over = should_start_over(length, may_truncate);
    let file = OpenOptions::new()
        .create(true)
        .append(!start_over)
        .write(true)
        .truncate(start_over)
        .open(&path);
    if let Ok(file) = file {
        let mut config = simplelog::ConfigBuilder::new();
        // Local time instead of UTC; keeps UTC if the offset is unknown.
        let _ = config.set_time_offset_to_local();
        let _ = simplelog::WriteLogger::init(log::LevelFilter::Info, config.build(), file);
    }
}

/// Logs panics (the app has no console) — call once, even without a log
/// directory.
pub fn install_panic_hook() {
    std::panic::set_hook(Box::new(|info| log::error!("panic: {info}")));
}

fn should_start_over(length: Option<u64>, may_truncate: bool) -> bool {
    may_truncate && length.is_some_and(|len| len > MAX_LOG_BYTES)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_running_instance_starts_a_big_log_over() {
        let big = Some(MAX_LOG_BYTES + 1);
        assert!(should_start_over(big, true));
        assert!(!should_start_over(big, false));
        assert!(!should_start_over(Some(10), true));
        assert!(!should_start_over(None, true));
    }
}
