//! What to do with a key event seen by the PrintScreen hook. Pure logic, so it
//! can be tested without installing a real hook.

use std::sync::atomic::{AtomicBool, Ordering};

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

/// Decides what the hook does with one key event.
///
/// Plain PrintScreen is ours: the first press triggers, auto-repeat is
/// swallowed, and the release is swallowed too. Win+PrtSc and Alt+PrtSc keep
/// their Windows behavior. `held` remembers whether we swallowed the press, so
/// the matching release is treated the same way.
pub fn decide(is_printscreen: bool, msg: KeyMsg, mods: Mods, held: &AtomicBool) -> HookDecision {
    if !is_printscreen {
        return HookDecision::PassThrough;
    }
    match msg {
        KeyMsg::Down if held.load(Ordering::Relaxed) => HookDecision::Swallow,
        KeyMsg::Down if mods.win || mods.alt => HookDecision::PassThrough,
        KeyMsg::Down => {
            held.store(true, Ordering::Relaxed);
            HookDecision::SwallowAndTrigger
        }
        KeyMsg::Up if held.swap(false, Ordering::Relaxed) => HookDecision::Swallow,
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

    #[test]
    fn first_down_triggers() {
        let held = AtomicBool::new(false);
        assert_eq!(
            decide(true, KeyMsg::Down, NO_MODS, &held),
            HookDecision::SwallowAndTrigger
        );
        assert!(held.load(Ordering::Relaxed));
    }

    #[test]
    fn autorepeat_only_swallows() {
        let held = AtomicBool::new(true);
        assert_eq!(
            decide(true, KeyMsg::Down, NO_MODS, &held),
            HookDecision::Swallow
        );
    }

    #[test]
    fn up_after_swallowed_down_is_swallowed_and_clears() {
        let held = AtomicBool::new(true);
        assert_eq!(
            decide(true, KeyMsg::Up, NO_MODS, &held),
            HookDecision::Swallow
        );
        assert!(!held.load(Ordering::Relaxed));
    }

    #[test]
    fn win_printscreen_passes() {
        let held = AtomicBool::new(false);
        let mods = Mods {
            win: true,
            alt: false,
        };
        assert_eq!(
            decide(true, KeyMsg::Down, mods, &held),
            HookDecision::PassThrough
        );
        assert!(!held.load(Ordering::Relaxed));
        assert_eq!(
            decide(true, KeyMsg::Up, mods, &held),
            HookDecision::PassThrough
        );
    }

    #[test]
    fn alt_printscreen_passes() {
        let held = AtomicBool::new(false);
        let mods = Mods {
            win: false,
            alt: true,
        };
        assert_eq!(
            decide(true, KeyMsg::Down, mods, &held),
            HookDecision::PassThrough
        );
    }

    #[test]
    fn other_keys_pass() {
        let held = AtomicBool::new(true);
        assert_eq!(
            decide(false, KeyMsg::Down, NO_MODS, &held),
            HookDecision::PassThrough
        );
        assert_eq!(
            decide(false, KeyMsg::Up, NO_MODS, &held),
            HookDecision::PassThrough
        );
        assert!(held.load(Ordering::Relaxed));
    }
}
