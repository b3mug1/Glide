use std::fmt;
use std::sync::mpsc::{self, Sender};
use std::thread::{self, JoinHandle};

use aeroswitch_core::{Hotkey, InputEvent};
use windows::Win32::Foundation::{ERROR_HOTKEY_ALREADY_REGISTERED, LPARAM, WPARAM};
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    RegisterHotKey, UnregisterHotKey, HOT_KEY_MODIFIERS, MOD_ALT, MOD_CONTROL, MOD_NOREPEAT,
    MOD_SHIFT, MOD_WIN,
};
use windows::Win32::UI::WindowsAndMessaging::{
    GetMessageW, PeekMessageW, PostThreadMessageW, MSG, PM_NOREMOVE, WM_HOTKEY, WM_QUIT,
};

const HOTKEY_ID: i32 = 1;

#[derive(Debug)]
pub enum HotkeyError {
    /// Комбинация занята другим приложением (FR-01: предложить переназначение).
    Conflict,
    Os(windows::core::Error),
    /// Поток сообщений завершился до готовности.
    ThreadFailed,
}

impl fmt::Display for HotkeyError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Conflict => f.write_str("хоткей уже занят другим приложением"),
            Self::Os(e) => write!(f, "не удалось зарегистрировать хоткей: {e}"),
            Self::ThreadFailed => f.write_str("поток хоткея не запустился"),
        }
    }
}

impl std::error::Error for HotkeyError {}

/// Глобальный хоткей на отдельном потоке с собственным message loop.
/// Основной поток не блокируется; события приходят через канал. Drop снимает хоткей.
pub struct HotkeyListener {
    thread_id: u32,
    handle: Option<JoinHandle<()>>,
}

/// Снимает регистрацию при любом выходе из потока (RAII).
struct Registered;
impl Drop for Registered {
    fn drop(&mut self) {
        // SAFETY: вызывается на том же потоке, который регистрировал хоткей.
        unsafe {
            let _ = UnregisterHotKey(None, HOTKEY_ID);
        }
    }
}

fn modifiers(h: &Hotkey) -> HOT_KEY_MODIFIERS {
    let mut m = MOD_NOREPEAT;
    for (on, flag) in [
        (h.ctrl, MOD_CONTROL),
        (h.alt, MOD_ALT),
        (h.shift, MOD_SHIFT),
        (h.win, MOD_WIN),
    ] {
        if on {
            m |= flag;
        }
    }
    m
}

impl HotkeyListener {
    pub fn spawn(hotkey: Hotkey, tx: Sender<InputEvent>) -> Result<Self, HotkeyError> {
        let (ready_tx, ready_rx) = mpsc::channel::<Result<u32, HotkeyError>>();
        let handle = thread::Builder::new()
            .name("aeroswitch-hotkey".into())
            .spawn(move || run(hotkey, tx, ready_tx))
            .map_err(|_| HotkeyError::ThreadFailed)?;
        match ready_rx.recv() {
            Ok(Ok(thread_id)) => Ok(Self {
                thread_id,
                handle: Some(handle),
            }),
            Ok(Err(e)) => {
                let _ = handle.join();
                Err(e)
            }
            Err(_) => Err(HotkeyError::ThreadFailed),
        }
    }
}

fn run(hotkey: Hotkey, tx: Sender<InputEvent>, ready: Sender<Result<u32, HotkeyError>>) {
    // SAFETY: стандартный message loop потока; MSG инициализируется системой.
    unsafe {
        // Первый вызов PeekMessage создаёт очередь сообщений потока.
        let mut msg = MSG::default();
        let _ = PeekMessageW(&mut msg, None, 0, 0, PM_NOREMOVE);

        if let Err(e) = RegisterHotKey(None, HOTKEY_ID, modifiers(&hotkey), hotkey.vk) {
            let err = if e.code() == ERROR_HOTKEY_ALREADY_REGISTERED.to_hresult() {
                HotkeyError::Conflict
            } else {
                HotkeyError::Os(e)
            };
            let _ = ready.send(Err(err));
            return;
        }
        let _guard = Registered;
        if ready.send(Ok(GetCurrentThreadId())).is_err() {
            return;
        }
        while GetMessageW(&mut msg, None, 0, 0).0 > 0 {
            if msg.message == WM_HOTKEY
                && msg.wParam.0 as i32 == HOTKEY_ID
                && tx.send(InputEvent::Open).is_err()
            {
                break; // приёмник закрыт — завершаемся
            }
        }
    }
}

impl Drop for HotkeyListener {
    fn drop(&mut self) {
        // SAFETY: отправка WM_QUIT потоку с живой очередью сообщений.
        unsafe {
            let _ = PostThreadMessageW(self.thread_id, WM_QUIT, WPARAM(0), LPARAM(0));
        }
        if let Some(h) = self.handle.take() {
            let _ = h.join();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // Редкая комбинация, чтобы тест не конфликтовал с пользовательскими хоткеями.
    const TEST_KEY: Hotkey = Hotkey {
        ctrl: true,
        alt: true,
        shift: true,
        win: false,
        vk: 0x7B, // F12
    };

    #[test]
    fn second_registration_reports_conflict_and_drop_releases() {
        let (tx, _rx) = mpsc::channel();
        let first = match HotkeyListener::spawn(TEST_KEY, tx.clone()) {
            Ok(l) => l,
            // Комбинация уже занята в системе — проверить регистрацию нечем.
            Err(HotkeyError::Conflict) => return,
            Err(e) => panic!("{e}"),
        };
        assert!(matches!(
            HotkeyListener::spawn(TEST_KEY, tx.clone()),
            Err(HotkeyError::Conflict)
        ));
        drop(first);
        // После Drop регистрация снята и комбинацию можно занять снова.
        assert!(HotkeyListener::spawn(TEST_KEY, tx).is_ok());
    }
}
