//! Опрос системных настроек: тема, анимации, прозрачность.

use windows::core::{w, PCWSTR};
use windows::Win32::System::Registry::{RegGetValueW, HKEY_CURRENT_USER, RRF_RT_REG_DWORD};
use windows::Win32::UI::WindowsAndMessaging::{
    SystemParametersInfoW, SPI_GETCLIENTAREAANIMATION, SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS,
};

const PERSONALIZE: PCWSTR = w!(r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize");

fn personalize_dword(name: PCWSTR) -> Option<u32> {
    let mut data = 0u32;
    let mut size = std::mem::size_of::<u32>() as u32;
    // SAFETY: буфер — локальный u32 с корректным размером.
    let err = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            PERSONALIZE,
            name,
            RRF_RT_REG_DWORD,
            None,
            Some(&mut data as *mut u32 as *mut _),
            Some(&mut size),
        )
    };
    err.is_ok().then_some(data)
}

/// `true`, если приложения Windows используют тёмную тему. Нет значения — считаем тёмной.
pub fn system_prefers_dark() -> bool {
    personalize_dword(w!("AppsUseLightTheme")).is_none_or(|v| v == 0)
}

/// Включена ли системная прозрачность («Эффекты прозрачности»). Нет значения — включена.
pub fn transparency_enabled() -> bool {
    personalize_dword(w!("EnableTransparency")).is_none_or(|v| v != 0)
}

/// Reduce Motion: `false`, если пользователь отключил анимации Windows.
pub fn animations_enabled() -> bool {
    let mut on = 1i32;
    // SAFETY: SPI_GETCLIENTAREAANIMATION пишет BOOL в pvParam.
    let ok = unsafe {
        SystemParametersInfoW(
            SPI_GETCLIENTAREAANIMATION,
            0,
            Some(&mut on as *mut i32 as *mut _),
            SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
        )
    };
    ok.is_err() || on != 0
}

#[cfg(test)]
mod tests {
    #[test]
    fn queries_do_not_panic() {
        let _ = super::system_prefers_dark();
        let _ = super::transparency_enabled();
        let _ = super::animations_enabled();
    }
}
