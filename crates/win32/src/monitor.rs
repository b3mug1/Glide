use windows::Win32::Graphics::Gdi::{
    GetMonitorInfoW, MonitorFromWindow, MONITORINFO, MONITOR_DEFAULTTOPRIMARY,
};
use windows::Win32::UI::WindowsAndMessaging::GetForegroundWindow;

/// Рабочая область активного монитора (того, где находится foreground-окно) в физических
/// пикселях: `(left, top, right, bottom)`. Без foreground-окна — основной монитор.
pub fn active_monitor_work_area() -> Option<(i32, i32, i32, i32)> {
    // SAFETY: MonitorFromWindow принимает любой HWND (в т.ч. нулевой) и возвращает монитор
    // по умолчанию; MONITORINFO инициализирован с корректным cbSize.
    unsafe {
        let monitor = MonitorFromWindow(GetForegroundWindow(), MONITOR_DEFAULTTOPRIMARY);
        let mut info = MONITORINFO {
            cbSize: std::mem::size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        GetMonitorInfoW(monitor, &mut info).as_bool().then_some((
            info.rcWork.left,
            info.rcWork.top,
            info.rcWork.right,
            info.rcWork.bottom,
        ))
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn work_area_is_non_empty() {
        let (l, t, r, b) = super::active_monitor_work_area().expect("monitor");
        assert!(r > l && b > t);
    }
}
