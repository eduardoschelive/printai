//! System tray icon and its menu.

use tray_icon::menu::{Menu, MenuId, MenuItem, PredefinedMenuItem};
use tray_icon::{Icon, MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent};

const ICON_SIZE: u32 = 32;

pub struct Tray {
    pub take_id: MenuId,
    pub settings_id: MenuId,
    pub fix_id: MenuId,
    pub quit_id: MenuId,
    fix_item: MenuItem,
    menu: Menu,
    _icon: TrayIcon,
}

impl Tray {
    /// Removes "Fix PrintScreen conflict…" once the conflict is gone.
    pub fn remove_fix_item(&self) {
        let _ = self.menu.remove(&self.fix_item);
    }
}

/// Builds the tray icon. Must run after the event loop has started.
pub fn create_tray(show_fix: bool) -> Result<Tray, String> {
    let take = MenuItem::new("Take screenshot", true, None);
    let settings = MenuItem::new("Settings…", true, None);
    let fix = MenuItem::new("Fix PrintScreen conflict…", true, None);
    let quit = MenuItem::new("Quit", true, None);
    let menu = Menu::new();
    menu.append_items(&[&take, &settings])
        .map_err(|e| format!("building tray menu: {e}"))?;
    if show_fix {
        menu.append(&fix)
            .map_err(|e| format!("building tray menu: {e}"))?;
    }
    menu.append_items(&[&PredefinedMenuItem::separator(), &quit])
        .map_err(|e| format!("building tray menu: {e}"))?;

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
        .with_menu(Box::new(menu.clone()))
        .with_menu_on_left_click(false)
        .with_tooltip("printaí")
        .with_icon(icon)
        .build()
        .map_err(|e| format!("creating tray icon: {e}"))?;

    Ok(Tray {
        take_id: take.id().clone(),
        settings_id: settings.id().clone(),
        fix_id: fix.id().clone(),
        quit_id: quit.id().clone(),
        fix_item: fix,
        menu,
        _icon: tray,
    })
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
