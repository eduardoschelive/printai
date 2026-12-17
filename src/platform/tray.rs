//! System tray icon. Its menu is drawn by printaí (see
//! `printai_editor::menu_window`), so it matches the capture overlay.

use tray_icon::{Icon, MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent};

const ICON_SIZE: u32 = 32;

pub struct Tray {
    icon: TrayIcon,
}

/// The icon's usual hover text.
pub const TOOLTIP: &str = "printaí";

impl Tray {
    /// Changes the hover text (e.g. to count down a delayed capture).
    pub fn set_tooltip(&self, text: &str) {
        if let Err(e) = self.icon.set_tooltip(Some(text)) {
            log::warn!("setting the tray tooltip: {e}");
        }
    }
}

/// Builds the tray icon. Must run after the event loop has started.
pub fn create_tray() -> Result<Tray, String> {
    // The icon embedded in the executable (resource 1, see build.rs): Windows
    // picks its exact size for the tray at the current display scale. The
    // drawn icon only covers a build without it.
    let icon = match Icon::from_resource(1, None) {
        Ok(icon) => icon,
        Err(e) => {
            log::warn!("embedded icon unavailable ({e}); using the drawn one");
            Icon::from_rgba(icon_rgba(), ICON_SIZE, ICON_SIZE)
                .map_err(|e| format!("building tray icon: {e}"))?
        }
    };
    let tray = TrayIconBuilder::new()
        .with_tooltip(TOOLTIP)
        .with_icon(icon)
        .build()
        .map_err(|e| format!("creating tray icon: {e}"))?;

    Ok(Tray { icon: tray })
}

pub fn is_left_click(event: &TrayIconEvent) -> bool {
    matches!(
        event,
        TrayIconEvent::Click {
            button: MouseButton::Left,
            button_state: MouseButtonState::Up,
            ..
        }
    )
}

/// Where a right-click on the icon happened, for opening the menu: the
/// cursor and the icon's rectangle (left, top, right, bottom), in physical
/// desktop pixels.
pub fn right_click_at(event: &TrayIconEvent) -> Option<((f64, f64), [f64; 4])> {
    match event {
        TrayIconEvent::Click {
            button: MouseButton::Right,
            button_state: MouseButtonState::Up,
            position,
            rect,
            ..
        } => Some((
            (position.x, position.y),
            [
                rect.position.x,
                rect.position.y,
                rect.position.x + f64::from(rect.size.width),
                rect.position.y + f64::from(rect.size.height),
            ],
        )),
        _ => None,
    }
}

/// A blue rounded square with a white camera-lens ring, drawn in code so the
/// binary needs no icon asset.
fn icon_rgba() -> Vec<u8> {
    let n = ICON_SIZE as f32;
    let c = n / 2.0 - 0.5;
    let mut out = Vec::with_capacity((ICON_SIZE * ICON_SIZE * 4) as usize);
    for y in 0..ICON_SIZE {
        for x in 0..ICON_SIZE {
            let (fx, fy) = (x as f32, y as f32);
            // Rounded square: distance outside a 22x22 box, radius 5.
            let qx = ((fx - c).abs() - 10.0).max(0.0);
            let qy = ((fy - c).abs() - 10.0).max(0.0);
            let inside_square = (qx * qx + qy * qy).sqrt() <= 5.0;
            let r = ((fx - c).powi(2) + (fy - c).powi(2)).sqrt();
            let pixel = if (6.0..=9.5).contains(&r) {
                [255, 255, 255, 255]
            } else if inside_square {
                [45, 127, 249, 255]
            } else {
                [0, 0, 0, 0]
            };
            out.extend_from_slice(&pixel);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn icon_is_32x32_rgba() {
        assert_eq!(icon_rgba().len(), 32 * 32 * 4);
    }
}
