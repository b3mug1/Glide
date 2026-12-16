//! Сообщения пользователю: в release-сборке нет консоли.

use windows::core::PCWSTR;
use windows::Win32::UI::WindowsAndMessaging::{
    MessageBoxW, MB_ICONWARNING, MB_OK, MB_SETFOREGROUND,
};

/// Показывает предупреждение и блокирует вызывающий поток, пока окно не закрыто.
pub fn warn_blocking(text: &str) {
    let wide = |s: &str| s.encode_utf16().chain(Some(0)).collect::<Vec<u16>>();
    let (text, title) = (wide(text), wide("AeroSwitch — сообщение"));
    // SAFETY: обе строки заканчиваются нулём и живут до конца вызова.
    unsafe {
        MessageBoxW(
            None,
            PCWSTR(text.as_ptr()),
            PCWSTR(title.as_ptr()),
            MB_OK | MB_ICONWARNING | MB_SETFOREGROUND,
        );
    }
}

/// Показывает предупреждение из отдельного потока, не останавливая UI.
pub fn warn(text: String) {
    std::thread::spawn(move || warn_blocking(&text));
}
