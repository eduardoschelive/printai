//! Starting printaí when the user signs in to Windows: a value under
//! `HKCU\Software\Microsoft\Windows\CurrentVersion\Run`, changed only when the
//! user flips the switch in Settings.

use std::path::Path;

/// The command Windows runs at sign-in: the executable, quoted.
pub fn run_command(exe: &Path) -> String {
    format!("\"{}\"", exe.display())
}

/// Whether the stored command starts this very executable (Windows paths
/// are case-insensitive).
pub fn points_to(command: Option<&str>, exe: &Path) -> bool {
    command.is_some_and(|c| c.trim().eq_ignore_ascii_case(&run_command(exe)))
}

/// Starts with Windows right now (pointing at this executable).
pub fn is_enabled() -> bool {
    std::env::current_exe()
        .is_ok_and(|exe| points_to(super::windows::read_run_value().as_deref(), &exe))
}

/// Turns starting with Windows on or off. Only call when the user asks.
pub fn set_enabled(on: bool) -> Result<(), String> {
    if on {
        let exe = std::env::current_exe().map_err(|e| format!("finding printai.exe: {e}"))?;
        super::windows::write_run_value(Some(&run_command(&exe)))
    } else {
        super::windows::write_run_value(None)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    #[test]
    fn the_command_quotes_the_executable_path() {
        let exe = Path::new(r"C:\Program Files\printai\printai.exe");
        assert_eq!(
            run_command(exe),
            r#""C:\Program Files\printai\printai.exe""#
        );
    }

    #[test]
    fn only_a_command_for_this_executable_counts_as_enabled() {
        let exe = Path::new(r"C:\Apps\printai.exe");
        assert!(points_to(Some(r#""C:\Apps\printai.exe""#), exe));
        assert!(points_to(Some(r#""c:\apps\PRINTAI.exe""#), exe));
        assert!(!points_to(Some(r#""D:\Old\printai.exe""#), exe));
        assert!(!points_to(None, exe));
    }
}
