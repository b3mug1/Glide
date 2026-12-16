//! Win32-слой Glide: перечисление окон, глобальный хоткей, активация.

pub mod activation;
pub mod alt_tab;
pub mod backdrop;
pub mod dialog;
pub mod enumerate;
pub mod hotkey;
pub mod icons;
pub mod monitor;
pub mod preview;
pub mod system;

pub use activation::{ActivationService, ForegroundApi, Win32Foreground};
pub use alt_tab::AltTabHook;
pub use backdrop::{find_window, set_backdrop, set_rounded_region, BackdropError};
pub use enumerate::Win32WindowSource;
pub use hotkey::{HotkeyError, HotkeyListener};
pub use icons::{extract_icon, IconResult, IconService};
pub use monitor::active_monitor_work_area;
pub use preview::{PreviewError, Thumbnail};
pub use system::{animations_enabled, system_prefers_dark, transparency_enabled};

use std::ffi::c_void;

use glide_core::WindowId;
use windows::Win32::Foundation::HWND;

pub(crate) fn to_hwnd(id: WindowId) -> HWND {
    HWND(id.0 as *mut c_void)
}

pub(crate) fn to_id(hwnd: HWND) -> WindowId {
    WindowId(hwnd.0 as isize)
}

/// PID текущего процесса (для исключения собственного окна из списка).
pub fn current_pid() -> u32 {
    // SAFETY: функция без параметров, всегда успешна.
    unsafe { windows::Win32::System::Threading::GetCurrentProcessId() }
}
