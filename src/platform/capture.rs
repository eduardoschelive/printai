//! Screen capture of every monitor, in physical pixels.

use image::RgbaImage;

/// One monitor's capture. `x`/`y` is its top-left corner in physical pixels,
/// used to match it with the overlay window on the same monitor.
pub struct MonitorCapture {
    pub x: i32,
    pub y: i32,
    pub image: RgbaImage,
}

pub fn capture_all() -> Result<Vec<MonitorCapture>, String> {
    let monitors = xcap::Monitor::all().map_err(|e| format!("listing monitors: {e}"))?;
    monitors
        .iter()
        .map(|m| {
            Ok(MonitorCapture {
                x: m.x().map_err(|e| format!("monitor x: {e}"))?,
                y: m.y().map_err(|e| format!("monitor y: {e}"))?,
                image: m
                    .capture_image()
                    .map_err(|e| format!("capturing monitor: {e}"))?,
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Runs on the real Windows desktop: `cargo test -- --include-ignored`.
    #[test]
    #[ignore]
    fn captures_every_monitor() {
        let caps = capture_all().unwrap();
        assert!(!caps.is_empty());
        for c in &caps {
            println!(
                "monitor at ({}, {}): {}x{}",
                c.x,
                c.y,
                c.image.width(),
                c.image.height()
            );
            assert!(c.image.width() > 0 && c.image.height() > 0);
        }
    }
}
