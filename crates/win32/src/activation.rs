use aeroswitch_core::{ActivationError, ActivationOutcome, WindowId};
use windows::Win32::UI::Input::KeyboardAndMouse::{keybd_event, KEYEVENTF_KEYUP, VK_MENU};
use windows::Win32::UI::WindowsAndMessaging::{
    IsIconic, IsWindow, SetForegroundWindow, ShowWindow, SW_RESTORE,
};

use crate::to_hwnd;

/// Минимальная поверхность Win32, нужная активации (подменяется в тестах).
pub trait ForegroundApi {
    fn is_window(&self, id: WindowId) -> bool;
    fn is_minimized(&self, id: WindowId) -> bool;
    fn restore(&self, id: WindowId);
    fn set_foreground(&self, id: WindowId) -> bool;
    /// Синтетическое нажатие Alt: стандартный способ снять foreground lock у процесса,
    /// получившего пользовательский ввод.
    fn nudge_input(&self);
}

pub struct Win32Foreground;

impl ForegroundApi for Win32Foreground {
    fn is_window(&self, id: WindowId) -> bool {
        // SAFETY: IsWindow безопасна для любого значения HWND.
        unsafe { IsWindow(Some(to_hwnd(id))).as_bool() }
    }
    fn is_minimized(&self, id: WindowId) -> bool {
        // SAFETY: см. выше.
        unsafe { IsIconic(to_hwnd(id)).as_bool() }
    }
    fn restore(&self, id: WindowId) {
        // SAFETY: ShowWindow с невалидным HWND просто вернёт FALSE.
        unsafe {
            let _ = ShowWindow(to_hwnd(id), SW_RESTORE);
        }
    }
    fn set_foreground(&self, id: WindowId) -> bool {
        // SAFETY: см. выше.
        unsafe { SetForegroundWindow(to_hwnd(id)).as_bool() }
    }
    fn nudge_input(&self) {
        // SAFETY: событие клавиши без побочных указателей.
        unsafe {
            keybd_event(VK_MENU.0 as u8, 0, Default::default(), 0);
            keybd_event(VK_MENU.0 as u8, 0, KEYEVENTF_KEYUP, 0);
        }
    }
}

pub struct ActivationService<A> {
    api: A,
}

impl ActivationService<Win32Foreground> {
    pub fn win32() -> Self {
        Self::new(Win32Foreground)
    }
}

impl<A: ForegroundApi> ActivationService<A> {
    pub fn new(api: A) -> Self {
        Self { api }
    }

    /// Best-effort активация: проверка HWND → восстановление свёрнутого → одна попытка +
    /// одна повторная после «подталкивания» ввода. Дальше — явная ошибка, без цикла и без
    /// повторного кражи фокуса (FR-04).
    pub fn activate(&self, id: WindowId) -> Result<ActivationOutcome, ActivationError> {
        if !self.api.is_window(id) {
            return Err(ActivationError::WindowGone);
        }
        let restored = self.api.is_minimized(id);
        if restored {
            self.api.restore(id);
        }
        let ok = self.api.set_foreground(id) || {
            self.api.nudge_input();
            self.api.set_foreground(id)
        };
        match (ok, restored) {
            // Окно могло закрыться между проверкой и вызовом — различаем причину.
            (false, _) if !self.api.is_window(id) => Err(ActivationError::WindowGone),
            (false, _) => Err(ActivationError::ForegroundDenied),
            (true, true) => Ok(ActivationOutcome::RestoredAndActivated),
            (true, false) => Ok(ActivationOutcome::Activated),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::{Cell, RefCell};

    struct Mock {
        alive: Cell<bool>,
        minimized: bool,
        /// Сколько первых вызовов set_foreground завершатся неудачей.
        fail_first: Cell<u32>,
        calls: RefCell<Vec<&'static str>>,
    }

    impl Mock {
        fn new(minimized: bool, fail_first: u32) -> Self {
            Self {
                alive: Cell::new(true),
                minimized,
                fail_first: Cell::new(fail_first),
                calls: RefCell::default(),
            }
        }
    }

    impl ForegroundApi for &Mock {
        fn is_window(&self, _: WindowId) -> bool {
            self.alive.get()
        }
        fn is_minimized(&self, _: WindowId) -> bool {
            self.minimized
        }
        fn restore(&self, _: WindowId) {
            self.calls.borrow_mut().push("restore");
        }
        fn set_foreground(&self, _: WindowId) -> bool {
            self.calls.borrow_mut().push("fg");
            let left = self.fail_first.get();
            if left > 0 {
                self.fail_first.set(left - 1);
                return false;
            }
            true
        }
        fn nudge_input(&self) {
            self.calls.borrow_mut().push("nudge");
        }
    }

    const ID: WindowId = WindowId(1);

    #[test]
    fn plain_activation() {
        let m = Mock::new(false, 0);
        assert_eq!(
            ActivationService::new(&m).activate(ID),
            Ok(ActivationOutcome::Activated)
        );
        assert_eq!(*m.calls.borrow(), vec!["fg"]);
    }

    #[test]
    fn minimized_window_is_restored_first() {
        let m = Mock::new(true, 0);
        assert_eq!(
            ActivationService::new(&m).activate(ID),
            Ok(ActivationOutcome::RestoredAndActivated)
        );
        assert_eq!(*m.calls.borrow(), vec!["restore", "fg"]);
    }

    #[test]
    fn one_retry_after_nudge_then_success() {
        let m = Mock::new(false, 1);
        assert_eq!(
            ActivationService::new(&m).activate(ID),
            Ok(ActivationOutcome::Activated)
        );
        assert_eq!(*m.calls.borrow(), vec!["fg", "nudge", "fg"]);
    }

    #[test]
    fn denied_after_single_retry_does_not_loop() {
        let m = Mock::new(false, 99);
        assert_eq!(
            ActivationService::new(&m).activate(ID),
            Err(ActivationError::ForegroundDenied)
        );
        assert_eq!(m.calls.borrow().len(), 3);
    }

    #[test]
    fn dead_window_is_reported_without_touching_foreground() {
        let m = Mock::new(false, 0);
        m.alive.set(false);
        assert_eq!(
            ActivationService::new(&m).activate(ID),
            Err(ActivationError::WindowGone)
        );
        assert!(m.calls.borrow().is_empty());
    }
}
