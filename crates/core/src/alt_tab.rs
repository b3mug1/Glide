//! Разбор клавиш для режима Alt+Tab (FR-14). Чистая логика без Win32: хук передаёт сюда
//! нажатия и по ответу решает, скрыть ли клавишу от системы и что отправить переключателю.

use crate::input::InputEvent::{self, Cancel, Commit, Next, OpenHeld, Previous};

pub const VK_TAB: u32 = 0x09;
pub const VK_ENTER: u32 = 0x0D;
pub const VK_ESCAPE: u32 = 0x1B;
pub const VK_LEFT: u32 = 0x25;
pub const VK_UP: u32 = 0x26;
pub const VK_RIGHT: u32 = 0x27;
pub const VK_DOWN: u32 = 0x28;

fn is_alt(vk: u32) -> bool {
    matches!(vk, 0x12 | 0xA4 | 0xA5)
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Mods {
    pub alt: bool,
    pub shift: bool,
    pub ctrl: bool,
    pub win: bool,
}

#[derive(Debug, Default, PartialEq, Eq)]
pub struct Decision {
    /// Не передавать клавишу системе и приложениям.
    pub swallow: bool,
    pub events: &'static [InputEvent],
}

#[derive(Debug, Default)]
pub struct AltTab {
    active: bool,
    /// Клавиши, нажатие которых скрыто: их отпускание тоже надо скрыть.
    held: Vec<u32>,
}

impl AltTab {
    pub fn key(&mut self, vk: u32, down: bool, mods: Mods) -> Decision {
        if !down {
            if let Some(i) = self.held.iter().position(|&k| k == vk) {
                self.held.swap_remove(i);
                return swallow(&[]);
            }
            if is_alt(vk) && self.active {
                self.active = false;
                // Отпускание Alt всегда доходит до системы, иначе модификатор «залипнет».
                return Decision {
                    swallow: false,
                    events: &[Commit],
                };
            }
            return Decision::default();
        }
        if !mods.alt || mods.ctrl || mods.win {
            return Decision::default(); // в т.ч. Ctrl+Alt+Tab остаётся системным
        }
        let events: &'static [InputEvent] = match (vk, self.active) {
            (VK_TAB, false) => {
                self.active = true;
                if mods.shift {
                    // Open выделяет второе окно; два шага назад дают последнее.
                    &[OpenHeld, Previous, Previous]
                } else {
                    &[OpenHeld]
                }
            }
            (VK_TAB, true) if mods.shift => &[Previous],
            (VK_TAB | VK_RIGHT | VK_DOWN, true) => &[Next],
            (VK_LEFT | VK_UP, true) => &[Previous],
            (VK_ENTER, true) => {
                self.active = false;
                &[Commit]
            }
            (VK_ESCAPE, true) => {
                self.active = false;
                &[Cancel]
            }
            _ => return Decision::default(),
        };
        if !self.held.contains(&vk) {
            self.held.push(vk);
        }
        swallow(events)
    }
}

fn swallow(events: &'static [InputEvent]) -> Decision {
    Decision {
        swallow: true,
        events,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ALT: Mods = Mods {
        alt: true,
        shift: false,
        ctrl: false,
        win: false,
    };
    const LALT: u32 = 0xA4;

    #[test]
    fn hold_cycle_release_commits() {
        let mut s = AltTab::default();
        assert_eq!(s.key(VK_TAB, true, ALT), swallow(&[OpenHeld]));
        assert_eq!(s.key(VK_TAB, false, ALT), swallow(&[]));
        assert_eq!(s.key(VK_TAB, true, ALT), swallow(&[Next]));
        let shift = Mods { shift: true, ..ALT };
        assert_eq!(s.key(VK_TAB, true, shift), swallow(&[Previous]));
        let up = s.key(LALT, false, Mods::default());
        assert_eq!((up.swallow, up.events), (false, &[Commit][..]));
    }

    #[test]
    fn shift_alt_tab_opens_backwards() {
        let mut s = AltTab::default();
        let shift = Mods { shift: true, ..ALT };
        assert_eq!(
            s.key(VK_TAB, true, shift),
            swallow(&[OpenHeld, Previous, Previous])
        );
    }

    #[test]
    fn escape_cancels_and_alt_release_does_not_commit() {
        let mut s = AltTab::default();
        s.key(VK_TAB, true, ALT);
        assert_eq!(s.key(VK_ESCAPE, true, ALT), swallow(&[Cancel]));
        assert_eq!(s.key(LALT, false, Mods::default()), Decision::default());
    }

    #[test]
    fn swallowed_key_release_stays_hidden_after_alt_is_up() {
        let mut s = AltTab::default();
        s.key(VK_TAB, true, ALT);
        s.key(LALT, false, Mods::default());
        assert!(s.key(VK_TAB, false, Mods::default()).swallow);
    }

    #[test]
    fn unrelated_keys_pass_through() {
        let mut s = AltTab::default();
        for (vk, m) in [
            (VK_TAB, Mods::default()),
            (VK_TAB, Mods { ctrl: true, ..ALT }),
            (VK_TAB, Mods { win: true, ..ALT }),
            (VK_ESCAPE, ALT),
            (VK_LEFT, ALT),
            (0x73, ALT), // Alt+F4
        ] {
            assert_eq!(s.key(vk, true, m), Decision::default(), "{vk:#x} {m:?}");
        }
        assert_eq!(s.key(LALT, false, Mods::default()), Decision::default());
    }
}
