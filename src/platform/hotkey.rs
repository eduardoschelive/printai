//! What to do with a key event seen by the PrintScreen hook. Pure logic, so it
//! can be tested without installing a real hook.

use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeyMsg {
    Down,
    Up,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Mods {
    pub win: bool,
    pub alt: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HookDecision {
    PassThrough,
    Swallow,
    SwallowAndTrigger,
}

/// A PrintScreen down event arriving this long after the previous one is a
/// new press, not auto-repeat. Repeats come at most ~1 s apart (the longest
/// keyboard repeat delay), so this also recovers when another app swallowed
/// our key-up and `held` got stuck.
const NEW_PRESS_AFTER_MS: u32 = 1100;

/// What the hook remembers between events.
pub struct KeyState {
    /// We swallowed the press, so the matching release is ours too.
    held: AtomicBool,
    /// Hook timestamp (ms, wraps) of the last PrintScreen down event.
    last_down_ms: AtomicU32,
}

impl KeyState {
    pub const fn new() -> Self {
        Self {
            held: AtomicBool::new(false),
            last_down_ms: AtomicU32::new(0),
        }
    }
}

/// Decides what the hook does with one key event; `time_ms` is the event's
/// timestamp from the hook.
///
/// Plain PrintScreen is ours: the first press triggers, auto-repeat is
/// swallowed, and the release is swallowed too. Win+PrtSc and Alt+PrtSc keep
/// their Windows behavior.
pub fn decide(
    is_printscreen: bool,
    msg: KeyMsg,
    mods: Mods,
    time_ms: u32,
    state: &KeyState,
) -> HookDecision {
    if !is_printscreen {
        return HookDecision::PassThrough;
    }
    match msg {
        KeyMsg::Down => {
            let since_last =
                time_ms.wrapping_sub(state.last_down_ms.swap(time_ms, Ordering::Relaxed));
            let repeat = state.held.load(Ordering::Relaxed) && since_last < NEW_PRESS_AFTER_MS;
            if repeat {
                HookDecision::Swallow
            } else if mods.win || mods.alt {
                state.held.store(false, Ordering::Relaxed);
                HookDecision::PassThrough
            } else {
                state.held.store(true, Ordering::Relaxed);
                HookDecision::SwallowAndTrigger
            }
        }
        KeyMsg::Up if state.held.swap(false, Ordering::Relaxed) => HookDecision::Swallow,
        KeyMsg::Up => HookDecision::PassThrough,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const NO_MODS: Mods = Mods {
        win: false,
        alt: false,
    };

    fn held(state: &KeyState) -> bool {
        state.held.load(Ordering::Relaxed)
    }

    /// A state where PrintScreen went down at t=1000 and is still held.
    fn held_since_1000() -> KeyState {
        let state = KeyState::new();
        assert_eq!(
            decide(true, KeyMsg::Down, NO_MODS, 1000, &state),
            HookDecision::SwallowAndTrigger
        );
        state
    }

    #[test]
    fn first_down_triggers() {
        let state = held_since_1000();
        assert!(held(&state));
    }

    #[test]
    fn autorepeat_only_swallows() {
        let state = held_since_1000();
        // First repeat after the keyboard delay, then fast repeats.
        assert_eq!(
            decide(true, KeyMsg::Down, NO_MODS, 1900, &state),
            HookDecision::Swallow
        );
        assert_eq!(
            decide(true, KeyMsg::Down, NO_MODS, 1933, &state),
            HookDecision::Swallow
        );
        assert_eq!(
            decide(true, KeyMsg::Down, NO_MODS, 1966, &state),
            HookDecision::Swallow
        );
    }

    #[test]
    fn up_after_swallowed_down_is_swallowed_and_clears() {
        let state = held_since_1000();
        assert_eq!(
            decide(true, KeyMsg::Up, NO_MODS, 1100, &state),
            HookDecision::Swallow
        );
        assert!(!held(&state));
    }

    #[test]
    fn lost_release_recovers_on_next_press() {
        // Another app swallowed our key-up; a press 5 s later is a new press.
        let state = held_since_1000();
        assert_eq!(
            decide(true, KeyMsg::Down, NO_MODS, 6000, &state),
            HookDecision::SwallowAndTrigger
        );
    }

    #[test]
    fn recovery_survives_tick_count_wraparound() {
        let state = KeyState::new();
        assert_eq!(
            decide(true, KeyMsg::Down, NO_MODS, u32::MAX - 100, &state),
            HookDecision::SwallowAndTrigger
        );
        assert_eq!(
            decide(true, KeyMsg::Down, NO_MODS, 50, &state),
            HookDecision::Swallow
        );
        assert_eq!(
            decide(true, KeyMsg::Down, NO_MODS, 5000, &state),
            HookDecision::SwallowAndTrigger
        );
    }

    #[test]
    fn win_printscreen_passes() {
        let state = KeyState::new();
        let mods = Mods {
            win: true,
            alt: false,
        };
        assert_eq!(
            decide(true, KeyMsg::Down, mods, 1000, &state),
            HookDecision::PassThrough
        );
        assert!(!held(&state));
        assert_eq!(
            decide(true, KeyMsg::Up, mods, 1100, &state),
            HookDecision::PassThrough
        );
    }

    #[test]
    fn alt_printscreen_passes() {
        let state = KeyState::new();
        let mods = Mods {
            win: false,
            alt: true,
        };
        assert_eq!(
            decide(true, KeyMsg::Down, mods, 1000, &state),
            HookDecision::PassThrough
        );
    }

    #[test]
    fn other_keys_pass() {
        let state = held_since_1000();
        assert_eq!(
            decide(false, KeyMsg::Down, NO_MODS, 1100, &state),
            HookDecision::PassThrough
        );
        assert_eq!(
            decide(false, KeyMsg::Up, NO_MODS, 1200, &state),
            HookDecision::PassThrough
        );
        assert!(held(&state));
    }
}
