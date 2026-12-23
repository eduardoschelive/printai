//! Windows-only pieces: the PrintScreen keyboard hook, the single-instance
//! mutex, and the cursor position.

use super::hotkey::{HookDecision, KeyMsg, KeyState, Mods, decide};
use std::sync::OnceLock;
use std::sync::mpsc;
use std::thread::JoinHandle;
use windows::Win32::Foundation::{
    CloseHandle, ERROR_ALREADY_EXISTS, GetLastError, HANDLE, LPARAM, LRESULT, POINT, WAIT_OBJECT_0,
    WPARAM,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::{
    CreateEventW, CreateMutexW, EVENT_MODIFY_STATE, GetCurrentThreadId, INFINITE, OpenEventW,
    SetEvent, WaitForSingleObject,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, VK_LWIN, VK_MENU, VK_RWIN, VK_SNAPSHOT,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, GetCursorPos, GetMessageW, HC_ACTION, KBDLLHOOKSTRUCT, MSG, PostThreadMessageW,
    SetWindowsHookExW, UnhookWindowsHookEx, WH_KEYBOARD_LL, WM_KEYDOWN, WM_KEYUP, WM_QUIT,
    WM_SYSKEYDOWN, WM_SYSKEYUP,
};
use windows::core::w;

type Trigger = Box<dyn Fn() + Send + Sync>;

static TRIGGER: OnceLock<Trigger> = OnceLock::new();
static KEY_STATE: KeyState = KeyState::new();

/// Keeps the hook thread alive; dropping it removes the hook.
pub struct HookGuard {
    thread_id: u32,
    thread: Option<JoinHandle<()>>,
}

impl Drop for HookGuard {
    fn drop(&mut self) {
        // SAFETY: posting a message to a thread id we own; failure only means the
        // thread already exited.
        let _ = unsafe { PostThreadMessageW(self.thread_id, WM_QUIT, WPARAM(0), LPARAM(0)) };
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

/// Installs the low-level keyboard hook on its own thread. `on_trigger` runs
/// on that thread for each plain PrintScreen press and must return quickly.
/// Only one hook per process.
pub fn start_printscreen_hook(
    on_trigger: impl Fn() + Send + Sync + 'static,
) -> std::io::Result<HookGuard> {
    TRIGGER
        .set(Box::new(on_trigger))
        .map_err(|_| std::io::Error::other("PrintScreen hook already started"))?;

    let (tx, rx) = mpsc::channel::<Result<u32, String>>();
    let thread = std::thread::Builder::new()
        .name("printscreen-hook".into())
        .spawn(move || run_hook_thread(tx))?;

    match rx.recv() {
        Ok(Ok(thread_id)) => Ok(HookGuard {
            thread_id,
            thread: Some(thread),
        }),
        Ok(Err(e)) => Err(std::io::Error::other(e)),
        Err(_) => Err(std::io::Error::other("hook thread exited before starting")),
    }
}

fn run_hook_thread(ready: mpsc::Sender<Result<u32, String>>) {
    // SAFETY: plain Win32 calls with valid arguments; the hook procedure is a
    // `extern "system"` fn with the signature WH_KEYBOARD_LL expects.
    let hook = unsafe {
        let module = GetModuleHandleW(None).ok();
        SetWindowsHookExW(WH_KEYBOARD_LL, Some(hook_proc), module.map(Into::into), 0)
    };
    let hook = match hook {
        Ok(hook) => hook,
        Err(e) => {
            let _ = ready.send(Err(format!("SetWindowsHookExW failed: {e}")));
            return;
        }
    };
    // SAFETY: trivial query of the calling thread's id.
    let thread_id = unsafe { GetCurrentThreadId() };
    let _ = ready.send(Ok(thread_id));

    let mut msg = MSG::default();
    // SAFETY: standard message loop on this thread; `msg` outlives every call.
    // Low-level hooks are only called while this thread pumps messages.
    while unsafe { GetMessageW(&mut msg, None, 0, 0) }.as_bool() {}

    // SAFETY: `hook` was returned by SetWindowsHookExW on this thread.
    if let Err(e) = unsafe { UnhookWindowsHookEx(hook) } {
        log::warn!("UnhookWindowsHookEx failed: {e}");
    }
}

/// Runs for every key event system-wide. Must stay fast: Windows silently
/// drops hooks that exceed `LowLevelHooksTimeout`.
unsafe extern "system" fn hook_proc(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code == HC_ACTION as i32 {
        // SAFETY: for WH_KEYBOARD_LL with HC_ACTION, lparam points to a valid
        // KBDLLHOOKSTRUCT for the duration of this call.
        let info = unsafe { &*(lparam.0 as *const KBDLLHOOKSTRUCT) };
        let msg = match wparam.0 as u32 {
            WM_KEYDOWN | WM_SYSKEYDOWN => Some(KeyMsg::Down),
            WM_KEYUP | WM_SYSKEYUP => Some(KeyMsg::Up),
            _ => None,
        };
        if let Some(msg) = msg {
            let is_printscreen = info.vkCode == u32::from(VK_SNAPSHOT.0);
            let mods = if is_printscreen {
                current_mods()
            } else {
                Mods {
                    win: false,
                    alt: false,
                }
            };
            let decision = decide(is_printscreen, msg, mods, info.time, &KEY_STATE);
            match decision {
                HookDecision::PassThrough => {}
                HookDecision::Swallow => return LRESULT(1),
                HookDecision::SwallowAndTrigger => {
                    if let Some(trigger) = TRIGGER.get() {
                        trigger();
                    }
                    return LRESULT(1);
                }
            }
        }
    }
    // SAFETY: forwarding the untouched event to the next hook, as required.
    unsafe { CallNextHookEx(None, code, wparam, lparam) }
}

fn current_mods() -> Mods {
    // SAFETY: GetAsyncKeyState only reads key state; high bit set = pressed.
    let down = |vk: u16| unsafe { GetAsyncKeyState(i32::from(vk)) } < 0;
    Mods {
        win: down(VK_LWIN.0) || down(VK_RWIN.0),
        alt: down(VK_MENU.0),
    }
}

/// Owns the named mutex that marks the running instance.
pub struct InstanceGuard(HANDLE);

impl Drop for InstanceGuard {
    fn drop(&mut self) {
        // SAFETY: the handle came from CreateMutexW and is closed exactly once.
        let _ = unsafe { CloseHandle(self.0) };
    }
}

/// Returns `None` when another printaí is already running.
pub fn acquire_single_instance() -> std::io::Result<Option<InstanceGuard>> {
    // SAFETY: creating a named mutex with a static, NUL-terminated name.
    let handle = unsafe { CreateMutexW(None, false, w!("Local\\printai-single-instance")) }
        .map_err(std::io::Error::other)?;
    // SAFETY: reads the calling thread's last error, set by CreateMutexW above.
    if unsafe { GetLastError() } == ERROR_ALREADY_EXISTS {
        // SAFETY: we own this handle and don't keep it.
        let _ = unsafe { CloseHandle(handle) };
        return Ok(None);
    }
    Ok(Some(InstanceGuard(handle)))
}

/// The event a launch sets to have the running printaí open Settings.
const OPEN_SETTINGS: windows::core::PCWSTR = w!("Local\\printai-open-settings");

/// Asks the running printaí to open Settings; false when none listens.
pub fn ask_running_to_open_settings() -> bool {
    // SAFETY: opening a named event by a static, NUL-terminated name.
    let Ok(event) = (unsafe { OpenEventW(EVENT_MODIFY_STATE, false, OPEN_SETTINGS) }) else {
        return false;
    };
    // SAFETY: `event` is a live handle we own; it is closed right after.
    let asked = unsafe { SetEvent(event) }.is_ok();
    // SAFETY: closed exactly once.
    let _ = unsafe { CloseHandle(event) };
    asked
}

/// Calls `open` on a thread of its own each time another launch asks for
/// Settings (see `ask_running_to_open_settings`), for as long as the app
/// runs.
pub fn listen_for_open_settings(open: impl Fn() + Send + 'static) -> std::io::Result<()> {
    // SAFETY: an auto-reset, unsignalled event with a static name; its
    // handle is kept for the life of the process.
    let event = unsafe { CreateEventW(None, false, false, OPEN_SETTINGS) }
        .map_err(std::io::Error::other)?;
    // A raw handle is not `Send`; its value is.
    let raw = event.0 as isize;
    std::thread::Builder::new()
        .name("open-settings".into())
        .spawn(move || {
            let event = HANDLE(raw as *mut _);
            // SAFETY: the handle stays open for as long as the process runs.
            while unsafe { WaitForSingleObject(event, INFINITE) } == WAIT_OBJECT_0 {
                open();
            }
        })?;
    Ok(())
}

/// Hands this process's memory pages back to Windows (see `crate::idle`):
/// they go where Windows keeps memory it can give to anyone, and come back
/// one by one as the app touches them again.
pub fn release_idle_memory() {
    use windows::Win32::System::ProcessStatus::EmptyWorkingSet;
    use windows::Win32::System::Threading::GetCurrentProcess;
    // SAFETY: the current process's pseudo-handle is always valid and needs
    // no closing.
    if let Err(e) = unsafe { EmptyWorkingSet(GetCurrentProcess()) } {
        log::warn!("handing idle memory back: {e}");
    }
}

/// Cursor position in physical screen pixels.
pub fn cursor_position() -> Option<(i32, i32)> {
    let mut p = POINT::default();
    // SAFETY: `p` is a valid, writable POINT.
    unsafe { GetCursorPos(&mut p) }.ok()?;
    Some((p.x, p.y))
}

/// Keeps overlay windows out of the taskbar and Alt+Tab, and out of screen
/// captures, so pressing PrintScreen with the overlay open captures the
/// desktop underneath instead of the overlay itself.
pub fn tweak_overlay(window: &winit::window::Window) {
    use windows::Win32::Graphics::Dwm::{DWMWA_TRANSITIONS_FORCEDISABLED, DwmSetWindowAttribute};
    use windows::Win32::UI::WindowsAndMessaging::{
        SetWindowDisplayAffinity, WDA_EXCLUDEFROMCAPTURE,
    };
    use windows::core::BOOL;
    use winit::platform::windows::WindowExtWindows;
    use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};

    window.set_skip_taskbar(true);
    let hwnd = match window.window_handle().map(|h| h.as_raw()) {
        Ok(RawWindowHandle::Win32(h)) => windows::Win32::Foundation::HWND(h.hwnd.get() as *mut _),
        _ => {
            log::warn!("overlay has no Win32 handle; it may show up in recaptures");
            return;
        }
    };
    // SAFETY: `hwnd` is the live top-level window owned by `window`.
    if let Err(e) = unsafe { SetWindowDisplayAffinity(hwnd, WDA_EXCLUDEFROMCAPTURE) } {
        log::warn!("excluding overlay from capture: {e}");
    }
    // Open and close instantly: no DWM fade/zoom when shown or hidden.
    let disabled = BOOL::from(true);
    // SAFETY: `hwnd` is live; the attribute takes a BOOL and we pass a pointer
    // to one with its exact size.
    let result = unsafe {
        DwmSetWindowAttribute(
            hwnd,
            DWMWA_TRANSITIONS_FORCEDISABLED,
            (&raw const disabled).cast(),
            std::mem::size_of::<BOOL>() as u32,
        )
    };
    if let Err(e) = result {
        log::warn!("disabling overlay animations: {e}");
    }
}

const KEYBOARD_KEY: windows::core::PCWSTR = windows::core::w!("Control Panel\\Keyboard");
const SNIPPING_VALUE: windows::core::PCWSTR = windows::core::w!("PrintScreenKeyForSnippingEnabled");

/// `PrintScreenKeyForSnippingEnabled`, or `None` when it isn't set.
pub fn read_snipping_value() -> Option<u32> {
    use windows::Win32::System::Registry::{HKEY_CURRENT_USER, RRF_RT_REG_DWORD, RegGetValueW};
    let mut value: u32 = 0;
    let mut size = std::mem::size_of::<u32>() as u32;
    // SAFETY: `value`/`size` are valid for writes and `size` matches `value`.
    let status = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            KEYBOARD_KEY,
            SNIPPING_VALUE,
            RRF_RT_REG_DWORD,
            None,
            Some((&raw mut value).cast()),
            Some(&mut size),
        )
    };
    status.is_ok().then_some(value)
}

/// The Windows build number, e.g. 26100; 0 if unknown.
pub fn windows_build() -> u32 {
    use windows::Win32::System::Registry::{HKEY_LOCAL_MACHINE, RRF_RT_REG_SZ, RegGetValueW};
    let mut buf = [0u16; 16];
    let mut size = std::mem::size_of_val(&buf) as u32;
    // SAFETY: `buf`/`size` are valid for writes and `size` is the buffer's byte length.
    let status = unsafe {
        RegGetValueW(
            HKEY_LOCAL_MACHINE,
            windows::core::w!("SOFTWARE\\Microsoft\\Windows NT\\CurrentVersion"),
            windows::core::w!("CurrentBuildNumber"),
            RRF_RT_REG_SZ,
            None,
            Some(buf.as_mut_ptr().cast()),
            Some(&mut size),
        )
    };
    if status.is_err() {
        return 0;
    }
    let len = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    String::from_utf16_lossy(&buf[..len])
        .trim()
        .parse()
        .unwrap_or(0)
}

/// Turns off "Use the Print screen key to open screen capture", exactly as the
/// Settings app does: writes the value, then tells running apps that keyboard
/// settings changed so it applies immediately. Only call after the user agreed.
pub fn disable_snipping_printscreen() -> Result<(), String> {
    use windows::Win32::System::Registry::{HKEY_CURRENT_USER, REG_DWORD, RegSetKeyValueW};
    use windows::Win32::UI::WindowsAndMessaging::{
        HWND_BROADCAST, SMTO_ABORTIFHUNG, SendMessageTimeoutW, WM_SETTINGCHANGE,
    };
    let off: u32 = 0;
    // SAFETY: writes a DWORD from a valid pointer with its exact size.
    let status = unsafe {
        RegSetKeyValueW(
            HKEY_CURRENT_USER,
            KEYBOARD_KEY,
            SNIPPING_VALUE,
            REG_DWORD.0,
            Some((&raw const off).cast()),
            std::mem::size_of::<u32>() as u32,
        )
    };
    status
        .ok()
        .map_err(|e| format!("writing {SNIPPING_VALUE_NAME}: {e}"))?;
    let mut result = 0usize;
    // SAFETY: broadcast with a static NUL-terminated area name; `result` is writable.
    let sent = unsafe {
        SendMessageTimeoutW(
            HWND_BROADCAST,
            WM_SETTINGCHANGE,
            WPARAM(0),
            LPARAM(KEYBOARD_KEY.as_ptr() as isize),
            SMTO_ABORTIFHUNG,
            3000,
            Some(&mut result),
        )
    };
    if sent.0 == 0 {
        log::warn!("broadcasting the keyboard setting change timed out");
    }
    Ok(())
}

const SNIPPING_VALUE_NAME: &str = "PrintScreenKeyForSnippingEnabled";

/// Shows a native Yes/No question on top of everything; true for Yes.
/// Blocks the calling thread, so call it off the event loop.
pub fn ask_yes_no(title: &str, text: &str) -> bool {
    use windows::Win32::UI::WindowsAndMessaging::{
        IDYES, MB_ICONQUESTION, MB_SETFOREGROUND, MB_TOPMOST, MB_YESNO, MessageBoxW,
    };
    let title: Vec<u16> = title.encode_utf16().chain(Some(0)).collect();
    let text: Vec<u16> = text.encode_utf16().chain(Some(0)).collect();
    // SAFETY: both strings are NUL-terminated and outlive the call.
    let answer = unsafe {
        MessageBoxW(
            None,
            windows::core::PCWSTR(text.as_ptr()),
            windows::core::PCWSTR(title.as_ptr()),
            MB_YESNO | MB_ICONQUESTION | MB_TOPMOST | MB_SETFOREGROUND,
        )
    };
    answer == IDYES
}

/// Segoe UI Semibold (or Segoe UI) from the Windows fonts folder, for the
/// overlay's text; `None` falls back to egui's built-in font.
pub fn ui_font() -> Option<Vec<u8>> {
    let fonts = std::path::PathBuf::from(std::env::var_os("WINDIR")?).join("Fonts");
    ["seguisb.ttf", "segoeui.ttf"]
        .iter()
        .find_map(|name| std::fs::read(fonts.join(name)).ok())
}

/// Gives an overlay keyboard focus without faking key presses. A process
/// in the background can't simply take the foreground, and winit works
/// around that by injecting an Alt press, which can leave the previous app's
/// menu bar active. Instead, briefly attach our input queue to the
/// foreground window's thread, which makes the switch allowed.
pub fn focus_overlay(window: &winit::window::Window) {
    use windows::Win32::System::Threading::{AttachThreadInput, GetCurrentThreadId};
    use windows::Win32::UI::Input::KeyboardAndMouse::SetFocus;
    use windows::Win32::UI::WindowsAndMessaging::{
        BringWindowToTop, GetForegroundWindow, GetWindowThreadProcessId, SetForegroundWindow,
    };
    use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};

    let hwnd = match window.window_handle().map(|h| h.as_raw()) {
        Ok(RawWindowHandle::Win32(h)) => windows::Win32::Foundation::HWND(h.hwnd.get() as *mut _),
        _ => return,
    };
    // SAFETY: plain Win32 calls on live windows/threads; the attach is
    // undone before returning.
    unsafe {
        let ours = GetCurrentThreadId();
        let theirs = GetWindowThreadProcessId(GetForegroundWindow(), None);
        let attach = theirs != 0 && theirs != ours;
        if attach {
            let _ = AttachThreadInput(ours, theirs, true);
        }
        let _ = BringWindowToTop(hwnd);
        if !SetForegroundWindow(hwnd).as_bool() {
            log::warn!("could not bring the overlay to the foreground");
        }
        let _ = SetFocus(Some(hwnd));
        if attach {
            let _ = AttachThreadInput(ours, theirs, false);
        }
    }
}

const RUN_KEY: windows::core::PCWSTR =
    windows::core::w!("Software\\Microsoft\\Windows\\CurrentVersion\\Run");
const RUN_VALUE: windows::core::PCWSTR = windows::core::w!("printai");

/// printaí's command under the current user's Run key, if any.
pub(crate) fn read_run_value() -> Option<String> {
    use windows::Win32::System::Registry::{HKEY_CURRENT_USER, RRF_RT_REG_SZ, RegGetValueW};
    let mut buf = [0u16; 1024];
    let mut size = std::mem::size_of_val(&buf) as u32;
    // SAFETY: `buf`/`size` are valid for writes and `size` is the buffer's byte length.
    let status = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            RUN_KEY,
            RUN_VALUE,
            RRF_RT_REG_SZ,
            None,
            Some(buf.as_mut_ptr().cast()),
            Some(&mut size),
        )
    };
    if status.is_err() {
        return None;
    }
    let len = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    Some(String::from_utf16_lossy(&buf[..len]))
}

/// Writes (`Some`) or removes (`None`) printaí's command under the Run key.
pub(crate) fn write_run_value(command: Option<&str>) -> Result<(), String> {
    use windows::Win32::Foundation::ERROR_FILE_NOT_FOUND;
    use windows::Win32::System::Registry::{
        HKEY_CURRENT_USER, REG_SZ, RegDeleteKeyValueW, RegSetKeyValueW,
    };
    let status = match command {
        Some(command) => {
            let wide: Vec<u16> = command.encode_utf16().chain(Some(0)).collect();
            // SAFETY: writes a NUL-terminated UTF-16 string with its exact byte size.
            unsafe {
                RegSetKeyValueW(
                    HKEY_CURRENT_USER,
                    RUN_KEY,
                    RUN_VALUE,
                    REG_SZ.0,
                    Some(wide.as_ptr().cast()),
                    (wide.len() * 2) as u32,
                )
            }
        }
        // SAFETY: removes one named value under a static key path.
        None => match unsafe { RegDeleteKeyValueW(HKEY_CURRENT_USER, RUN_KEY, RUN_VALUE) } {
            e if e == ERROR_FILE_NOT_FOUND => return Ok(()),
            e => e,
        },
    };
    status
        .ok()
        .map_err(|e| format!("updating the startup entry: {e}"))
}

/// Opens `dir` in Explorer.
pub fn open_folder(dir: &std::path::Path) {
    if let Err(e) = std::fs::create_dir_all(dir).and_then(|()| {
        std::process::Command::new("explorer")
            .arg(dir)
            .spawn()
            .map(drop)
    }) {
        log::error!("opening {}: {e}", dir.display());
    }
}

/// Opens Explorer on `file`'s folder with the file selected.
pub fn show_in_folder(file: &std::path::Path) {
    use std::os::windows::process::CommandExt;
    // Explorer wants `/select,"path"` exactly as written, which the usual
    // argument quoting would not produce.
    let arg = format!("/select,\"{}\"", file.display());
    if let Err(e) = std::process::Command::new("explorer").raw_arg(arg).spawn() {
        log::error!("showing {}: {e}", file.display());
    }
}

/// Opens a web address in the default browser.
pub fn open_url(url: &str) {
    if let Err(e) = std::process::Command::new("explorer").arg(url).spawn() {
        log::error!("opening {url}: {e}");
    }
}

/// Shows the system folder picker; blocks until it closes.
pub fn pick_folder(start: Option<&std::path::Path>) -> Option<std::path::PathBuf> {
    let mut dialog = rfd::FileDialog::new().set_title("Where to save screenshots");
    if let Some(start) = start {
        dialog = dialog.set_directory(start);
    }
    dialog.pick_folder()
}

/// For the tray menu: what overlays get (no taskbar button, never in a
/// capture, no DWM show/hide animation), plus Windows 11's rounded corners
/// with a border in the menu's own tone.
pub fn tweak_menu_window(window: &winit::window::Window) {
    use windows::Win32::Graphics::Dwm::{
        DWM_WINDOW_CORNER_PREFERENCE, DWMWA_BORDER_COLOR, DWMWA_WINDOW_CORNER_PREFERENCE,
        DWMWCP_ROUND, DwmSetWindowAttribute,
    };
    use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};

    tweak_overlay(window);
    let hwnd = match window.window_handle().map(|h| h.as_raw()) {
        Ok(RawWindowHandle::Win32(h)) => windows::Win32::Foundation::HWND(h.hwnd.get() as *mut _),
        _ => return,
    };
    let round = DWMWCP_ROUND;
    // COLORREF is 0x00BBGGRR: rgb(52, 48, 62).
    let border: u32 = 0x003E_3034;
    // SAFETY: `hwnd` is live; each attribute gets a pointer to a value of the
    // type it expects, with its exact size. Both fail harmlessly before
    // Windows 11.
    unsafe {
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_WINDOW_CORNER_PREFERENCE,
            (&raw const round).cast(),
            std::mem::size_of::<DWM_WINDOW_CORNER_PREFERENCE>() as u32,
        );
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_BORDER_COLOR,
            (&raw const border).cast(),
            std::mem::size_of::<u32>() as u32,
        );
    }
}

/// Windows 11 touches for the settings window: rounded corners, the dark
/// title-bar theme, and the app icon in the taskbar.
pub fn tweak_settings_window(window: &winit::window::Window) {
    use windows::Win32::Graphics::Dwm::{
        DWM_WINDOW_CORNER_PREFERENCE, DWMWA_USE_IMMERSIVE_DARK_MODE,
        DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND, DwmSetWindowAttribute,
    };
    use winit::platform::windows::{IconExtWindows, WindowExtWindows};
    use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};

    if let Ok(icon) = winit::window::Icon::from_resource(1, None) {
        window.set_window_icon(Some(icon.clone()));
        window.set_taskbar_icon(Some(icon));
    }
    let hwnd = match window.window_handle().map(|h| h.as_raw()) {
        Ok(RawWindowHandle::Win32(h)) => windows::Win32::Foundation::HWND(h.hwnd.get() as *mut _),
        _ => return,
    };
    let round = DWMWCP_ROUND;
    let dark = windows::core::BOOL::from(true);
    // SAFETY: `hwnd` is live; each attribute gets a pointer to a value of the
    // type it expects, with its exact size.
    unsafe {
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_WINDOW_CORNER_PREFERENCE,
            (&raw const round).cast(),
            std::mem::size_of::<DWM_WINDOW_CORNER_PREFERENCE>() as u32,
        );
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_USE_IMMERSIVE_DARK_MODE,
            (&raw const dark).cast(),
            std::mem::size_of::<windows::core::BOOL>() as u32,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Read-only; runs on the real Windows machine.
    #[test]
    #[ignore]
    fn reads_snipping_option_and_build() {
        let build = windows_build();
        println!("build {build}, snipping value {:?}", read_snipping_value());
        assert!(build > 10000);
    }
}
