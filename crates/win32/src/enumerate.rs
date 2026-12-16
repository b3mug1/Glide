use std::ffi::c_void;

use aeroswitch_core::{MonitorId, RawWindow, WindowSource};
use windows::core::BOOL;
use windows::Win32::Foundation::{HWND, LPARAM};
use windows::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_CLOAKED};
use windows::Win32::Graphics::Gdi::{MonitorFromWindow, MONITOR_DEFAULTTONEAREST};
use windows::Win32::UI::WindowsAndMessaging::{
    EnumWindows, GetClassNameW, GetWindow, GetWindowLongPtrW, GetWindowTextW,
    GetWindowThreadProcessId, IsWindowVisible, GWL_EXSTYLE, GW_OWNER, WS_EX_APPWINDOW,
    WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW,
};

use crate::to_id;

/// Источник окон на базе `EnumWindows` (порядок — Z-order сверху вниз).
#[derive(Default)]
pub struct Win32WindowSource;

impl WindowSource for Win32WindowSource {
    fn enumerate(&mut self) -> Vec<RawWindow> {
        let mut out: Vec<RawWindow> = Vec::new();
        // SAFETY: колбэк вызывается синхронно внутри EnumWindows, указатель на `out` живёт всё это время.
        let res = unsafe {
            EnumWindows(
                Some(collect),
                LPARAM(&mut out as *mut Vec<RawWindow> as isize),
            )
        };
        if res.is_err() {
            // Частичный список лучше падения; следующий refresh попробует снова.
            return out;
        }
        out
    }
}

unsafe extern "system" fn collect(hwnd: HWND, lparam: LPARAM) -> BOOL {
    // SAFETY: lparam создан в `enumerate` из `&mut Vec<RawWindow>`.
    let out = unsafe { &mut *(lparam.0 as *mut Vec<RawWindow>) };
    out.push(read_window(hwnd));
    BOOL(1)
}

fn read_window(hwnd: HWND) -> RawWindow {
    // SAFETY: все вызовы принимают произвольный HWND и сообщают об ошибке значением/Result;
    // окно может исчезнуть в любой момент — это учтено значениями по умолчанию.
    unsafe {
        let mut pid = 0u32;
        GetWindowThreadProcessId(hwnd, Some(&mut pid));

        let mut title = [0u16; 512];
        let n = GetWindowTextW(hwnd, &mut title).max(0) as usize;
        let mut class = [0u16; 256];
        let c = GetClassNameW(hwnd, &mut class).max(0) as usize;

        let ex = GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32;
        let mut cloaked = 0u32;
        let cloaked_ok = DwmGetWindowAttribute(
            hwnd,
            DWMWA_CLOAKED,
            &mut cloaked as *mut u32 as *mut c_void,
            std::mem::size_of::<u32>() as u32,
        )
        .is_ok();
        let has_owner = GetWindow(hwnd, GW_OWNER).is_ok_and(|h| !h.0.is_null());
        let monitor = MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST);

        RawWindow {
            id: Some(to_id(hwnd)),
            pid,
            title: String::from_utf16_lossy(&title[..n]),
            class_name: String::from_utf16_lossy(&class[..c]),
            visible: IsWindowVisible(hwnd).as_bool(),
            cloaked: cloaked_ok && cloaked != 0,
            has_owner,
            tool_window: ex & WS_EX_TOOLWINDOW.0 != 0,
            app_window: ex & WS_EX_APPWINDOW.0 != 0,
            no_activate: ex & WS_EX_NOACTIVATE.0 != 0,
            monitor: Some(MonitorId(monitor.0 as isize)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use aeroswitch_core::{FilterConfig, WindowRegistry};

    #[test]
    fn real_enumeration_does_not_panic_and_excludes_own_pid() {
        let own = crate::current_pid();
        let mut reg = WindowRegistry::new(Win32WindowSource, FilterConfig::new(own));
        let list = reg.refresh();
        assert!(list.iter().all(|e| e.pid != own && !e.title.is_empty()));
    }
}
