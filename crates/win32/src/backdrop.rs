//! Системный blur окна (раздел 6, FR-09; ADR 0001): документированный
//! `DWMWA_SYSTEMBACKDROP_TYPE` (Acrylic для временных окон, Windows 11 22H2+).
//! Любая ошибка означает «не поддерживается» — вызывающий код переходит на непрозрачный fallback.

use std::ffi::c_void;
use std::fmt;

use windows::Win32::Foundation::HWND;
use windows::Win32::Graphics::Dwm::{
    DwmExtendFrameIntoClientArea, DwmSetWindowAttribute, DWMSBT_NONE, DWMSBT_TRANSIENTWINDOW,
    DWMWA_SYSTEMBACKDROP_TYPE, DWMWA_USE_IMMERSIVE_DARK_MODE, DWMWA_WINDOW_CORNER_PREFERENCE,
    DWMWCP_DONOTROUND, DWM_SYSTEMBACKDROP_TYPE,
};
use windows::Win32::Graphics::Gdi::{CreateRoundRectRgn, SetWindowRgn};
use windows::Win32::UI::Controls::MARGINS;
use windows::Win32::UI::WindowsAndMessaging::{FindWindowExW, GetWindowThreadProcessId};

#[derive(Debug)]
pub struct BackdropError(pub windows::core::Error);

impl fmt::Display for BackdropError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "системный blur недоступен: {}", self.0)
    }
}

impl std::error::Error for BackdropError {}

/// Окно текущего процесса по заголовку (окно создаёт eframe, HWND напрямую недоступен слою
/// приложения). Чужие окна с тем же заголовком пропускаются.
pub fn find_window(title: &str) -> Option<HWND> {
    let wide: Vec<u16> = title.encode_utf16().chain(Some(0)).collect();
    // SAFETY: строка заканчивается нулём и живёт до конца вызова.
    unsafe {
        let title = windows::core::PCWSTR(wide.as_ptr());
        let mut after = None;
        while let Ok(hwnd) = FindWindowExW(None, after, None, title) {
            let mut pid = 0u32;
            GetWindowThreadProcessId(hwnd, Some(&mut pid));
            if pid == crate::current_pid() {
                return Some(hwnd);
            }
            after = Some(hwnd);
        }
        None
    }
}

fn set_attr<T>(
    hwnd: HWND,
    attr: windows::Win32::Graphics::Dwm::DWMWINDOWATTRIBUTE,
    v: &T,
) -> windows::core::Result<()> {
    // SAFETY: указатель и размер описывают переданное значение.
    unsafe {
        DwmSetWindowAttribute(
            hwnd,
            attr,
            v as *const T as *const c_void,
            std::mem::size_of::<T>() as u32,
        )
    }
}

/// Включает (`on`) или выключает Acrylic-подложку. `dark` выбирает тёмный/светлый оттенок.
pub fn set_backdrop(hwnd: HWND, on: bool, dark: bool) -> Result<(), BackdropError> {
    let run = || -> windows::core::Result<()> {
        // Рамку и скругление рисуем сами (скруглённый регион + egui).
        set_attr(hwnd, DWMWA_WINDOW_CORNER_PREFERENCE, &DWMWCP_DONOTROUND)?;
        set_attr(hwnd, DWMWA_USE_IMMERSIVE_DARK_MODE, &i32::from(dark))?;
        let kind: DWM_SYSTEMBACKDROP_TYPE = if on {
            DWMSBT_TRANSIENTWINDOW
        } else {
            DWMSBT_NONE
        };
        let margin = if on { -1 } else { 0 };
        let margins = MARGINS {
            cxLeftWidth: margin,
            cxRightWidth: margin,
            cyTopHeight: margin,
            cyBottomHeight: margin,
        };
        // SAFETY: margins живёт до конца вызова.
        unsafe { DwmExtendFrameIntoClientArea(hwnd, &margins)? };
        set_attr(hwnd, DWMWA_SYSTEMBACKDROP_TYPE, &kind)
    };
    run().map_err(BackdropError)
}

/// Обрезает окно скруглённым регионом (физические пиксели). Регион переходит во владение системы.
/// `None` вместо размера снимает регион.
pub fn set_rounded_region(hwnd: HWND, size_px: Option<(i32, i32, i32)>) {
    // SAFETY: регион создаётся здесь и передаётся SetWindowRgn, которая забирает владение.
    unsafe {
        let rgn = size_px.map(|(w, h, r)| CreateRoundRectRgn(0, 0, w + 1, h + 1, r * 2, r * 2));
        SetWindowRgn(hwnd, rgn, true);
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn missing_window_is_none() {
        assert!(super::find_window("Glide-no-such-window-title").is_none());
    }
}
