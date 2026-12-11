//! Windows-only pieces: the PrintScreen keyboard hook, the single-instance
//! mutex, and the cursor position.

use super::hotkey::{HookDecision, KeyMsg, KeyState, Mods, decide};
use std::sync::OnceLock;
use std::sync::mpsc;
use std::thread::JoinHandle;
use windows::Win32::Foundation::{
    CloseHandle, ERROR_ALREADY_EXISTS, GetLastError, HANDLE, LPARAM, LRESULT, POINT, WPARAM,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::{CreateMutexW, GetCurrentThreadId};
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

/// Returns `None` when another screenxoter is already running.
pub fn acquire_single_instance() -> std::io::Result<Option<InstanceGuard>> {
    // SAFETY: creating a named mutex with a static, NUL-terminated name.
    let handle = unsafe { CreateMutexW(None, false, w!("Local\\screenxoter-single-instance")) }
        .map_err(std::io::Error::other)?;
    // SAFETY: reads the calling thread's last error, set by CreateMutexW above.
    if unsafe { GetLastError() } == ERROR_ALREADY_EXISTS {
        // SAFETY: we own this handle and don't keep it.
        let _ = unsafe { CloseHandle(handle) };
        return Ok(None);
    }
    Ok(Some(InstanceGuard(handle)))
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
