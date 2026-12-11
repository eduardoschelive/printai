//! The Windows option that makes PrintScreen open Snipping Tool. It can't be
//! blocked by our keyboard hook, so it conflicts with screenxoter.

/// First Windows 11 build; there a missing value means the option is on.
const WINDOWS_11_BUILD: u32 = 22000;

/// Whether PrintScreen opens Snipping Tool, from the registry value
/// `HKCU\Control Panel\Keyboard\PrintScreenKeyForSnippingEnabled` (if
/// present) and the Windows build number.
pub fn snipping_enabled(value: Option<u32>, build: u32) -> bool {
    match value {
        Some(v) => v != 0,
        None => build >= WINDOWS_11_BUILD,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missing_value_means_on_in_windows_11() {
        assert!(snipping_enabled(None, 26300));
    }

    #[test]
    fn missing_value_means_off_in_windows_10() {
        assert!(!snipping_enabled(None, 19045));
    }

    #[test]
    fn explicit_value_wins() {
        assert!(!snipping_enabled(Some(0), 26300));
        assert!(snipping_enabled(Some(1), 19045));
    }
}
