//! Извлечение иконок окон (раздел 7.1): WM_GETICON → иконка класса → иконка exe → ничего (fallback в UI).
//! Все GDI-ресурсы освобождаются RAII-обёртками. Вызывать из рабочего потока, не из кадра UI.

use std::ffi::c_void;
use std::sync::mpsc::{self, Receiver, Sender};
use std::thread;

use aeroswitch_core::{alpha_from_mask_if_missing, bgra_to_rgba, IconImage, IconKey, WindowId};
use windows::core::PWSTR;
use windows::Win32::Foundation::{CloseHandle, HANDLE, LPARAM, WPARAM};
use windows::Win32::Graphics::Gdi::{
    CreateCompatibleDC, DeleteDC, DeleteObject, GetDIBits, GetObjectW, BITMAP, BITMAPINFO,
    BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS, HBITMAP, HDC, HGDIOBJ,
};
use windows::Win32::Storage::FileSystem::FILE_FLAGS_AND_ATTRIBUTES;
use windows::Win32::System::Threading::{
    OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
};
use windows::Win32::UI::Shell::{SHGetFileInfoW, SHFILEINFOW, SHGFI_ICON, SHGFI_LARGEICON};
use windows::Win32::UI::WindowsAndMessaging::{
    DestroyIcon, GetClassLongPtrW, GetIconInfo, SendMessageTimeoutW, GCLP_HICON, HICON, ICONINFO,
    ICON_BIG, SMTO_ABORTIFHUNG, SMTO_BLOCK, WM_GETICON,
};

use crate::to_hwnd;

/// Максимальное ожидание ответа окна на WM_GETICON (зависшее окно не должно вешать сервис).
const GETICON_TIMEOUT_MS: u32 = 100;

struct Bitmap(HBITMAP);
impl Drop for Bitmap {
    fn drop(&mut self) {
        // SAFETY: bitmap создан GetIconInfo и принадлежит нам.
        unsafe {
            let _ = DeleteObject(HGDIOBJ(self.0 .0));
        }
    }
}

struct Dc(HDC);
impl Drop for Dc {
    fn drop(&mut self) {
        // SAFETY: DC создан CreateCompatibleDC.
        unsafe {
            let _ = DeleteDC(self.0);
        }
    }
}

struct ProcessHandle(HANDLE);
impl Drop for ProcessHandle {
    fn drop(&mut self) {
        // SAFETY: handle получен из OpenProcess.
        unsafe {
            let _ = CloseHandle(self.0);
        }
    }
}

/// Иконка, которой мы владеем и которую нужно уничтожить (в отличие от иконки окна/класса).
struct OwnedIcon(HICON);
impl Drop for OwnedIcon {
    fn drop(&mut self) {
        // SAFETY: HICON получен из SHGetFileInfoW и принадлежит нам.
        unsafe {
            let _ = DestroyIcon(self.0);
        }
    }
}

/// Извлекает иконку окна или, если окно её не отдаёт, иконку исполняемого файла процесса.
pub fn extract_icon(hwnd: WindowId, pid: u32) -> Option<IconImage> {
    if let Some(h) = window_icon(hwnd) {
        // Иконка окна/класса принадлежит системе — не уничтожаем.
        if let Some(img) = icon_to_image(h) {
            return Some(img);
        }
    }
    let owned = exe_icon(pid)?;
    icon_to_image(owned.0)
}

fn window_icon(hwnd: WindowId) -> Option<HICON> {
    let h = to_hwnd(hwnd);
    let mut result = 0usize;
    // SAFETY: result — локальная переменная; окно может быть невалидным, тогда вызов вернёт 0.
    let sent = unsafe {
        SendMessageTimeoutW(
            h,
            WM_GETICON,
            WPARAM(ICON_BIG as usize),
            LPARAM(0),
            SMTO_ABORTIFHUNG | SMTO_BLOCK,
            GETICON_TIMEOUT_MS,
            Some(&mut result),
        )
    };
    if sent.0 != 0 && result != 0 {
        return Some(HICON(result as *mut c_void));
    }
    // SAFETY: GetClassLongPtrW безопасна для любого HWND.
    let class_icon = unsafe { GetClassLongPtrW(h, GCLP_HICON) };
    (class_icon != 0).then_some(HICON(class_icon as *mut c_void))
}

fn exe_icon(pid: u32) -> Option<OwnedIcon> {
    // SAFETY: стандартная последовательность Win32; буфер пути ограничен длиной.
    unsafe {
        let proc = ProcessHandle(OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?);
        let mut buf = [0u16; 1024];
        let mut len = buf.len() as u32;
        QueryFullProcessImageNameW(
            proc.0,
            PROCESS_NAME_WIN32,
            PWSTR(buf.as_mut_ptr()),
            &mut len,
        )
        .ok()?;
        buf[len as usize] = 0; // len < buf.len() при успехе
        let mut info = SHFILEINFOW::default();
        let r = SHGetFileInfoW(
            windows::core::PCWSTR(buf.as_ptr()),
            FILE_FLAGS_AND_ATTRIBUTES(0),
            Some(&mut info),
            std::mem::size_of::<SHFILEINFOW>() as u32,
            SHGFI_ICON | SHGFI_LARGEICON,
        );
        (r != 0 && !info.hIcon.is_invalid()).then_some(OwnedIcon(info.hIcon))
    }
}

/// HICON → RGBA. `None` для монохромных/повреждённых иконок.
fn icon_to_image(icon: HICON) -> Option<IconImage> {
    // SAFETY: ICONINFO заполняется системой; обе bitmap освобождаются RAII-обёртками.
    unsafe {
        let mut info = ICONINFO::default();
        GetIconInfo(icon, &mut info).ok()?;
        let color = Bitmap(info.hbmColor);
        let mask = Bitmap(info.hbmMask);
        if color.0.is_invalid() {
            return None;
        }
        let mut bm = BITMAP::default();
        let got = GetObjectW(
            HGDIOBJ(color.0 .0),
            std::mem::size_of::<BITMAP>() as i32,
            Some(&mut bm as *mut BITMAP as *mut c_void),
        );
        if got == 0 || bm.bmWidth <= 0 || bm.bmHeight <= 0 || bm.bmWidth > 512 || bm.bmHeight > 512
        {
            return None;
        }
        let (w, h) = (bm.bmWidth as u32, bm.bmHeight as u32);
        let dc = Dc(CreateCompatibleDC(None));
        let mut rgba = read_bits(&dc, color.0, w, h)?;
        let mask_bgra = if mask.0.is_invalid() {
            None
        } else {
            read_bits(&dc, mask.0, w, h)
        };
        bgra_to_rgba(&mut rgba);
        if let Some(m) = mask_bgra {
            // Маска читается тем же 32-bpp путём, но в BGRA-порядке; сравниваем только нули/единицы.
            alpha_from_mask_if_missing(&mut rgba, &m);
        }
        Some(IconImage {
            width: w,
            height: h,
            rgba,
        })
    }
}

/// Читает bitmap как 32-bpp top-down BGRA.
fn read_bits(dc: &Dc, bmp: HBITMAP, w: u32, h: u32) -> Option<Vec<u8>> {
    let mut bmi = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: w as i32,
            biHeight: -(h as i32), // отрицательная высота — строки сверху вниз
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            ..Default::default()
        },
        ..Default::default()
    };
    let mut buf = vec![0u8; (w * h * 4) as usize];
    // SAFETY: buf имеет ровно w*h*4 байт, как заявлено в bmi.
    let lines = unsafe {
        GetDIBits(
            dc.0,
            bmp,
            0,
            h,
            Some(buf.as_mut_ptr() as *mut c_void),
            &mut bmi,
            DIB_RGB_COLORS,
        )
    };
    (lines != 0).then_some(buf)
}

/// Результат работы сервиса: `None` — иконку получить не удалось (UI покажет fallback).
pub type IconResult = (IconKey, Option<IconImage>);

/// Рабочий поток извлечения иконок: UI шлёт запросы и забирает готовые результаты без блокировок.
pub struct IconService {
    requests: Sender<(IconKey, WindowId, u32)>,
    pub results: Receiver<IconResult>,
}

impl IconService {
    /// `wake` вызывается после каждого результата (например, `ctx.request_repaint()`).
    pub fn spawn(wake: impl Fn() + Send + 'static) -> std::io::Result<Self> {
        let (req_tx, req_rx) = mpsc::channel::<(IconKey, WindowId, u32)>();
        let (res_tx, res_rx) = mpsc::channel();
        thread::Builder::new()
            .name("aeroswitch-icons".into())
            .spawn(move || {
                for (key, hwnd, pid) in req_rx {
                    if res_tx.send((key, extract_icon(hwnd, pid))).is_err() {
                        break;
                    }
                    wake();
                }
            })?;
        Ok(Self {
            requests: req_tx,
            results: res_rx,
        })
    }

    pub fn request(&self, key: IconKey, hwnd: WindowId, pid: u32) {
        let _ = self.requests.send((key, hwnd, pid));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Проверка на реальных окнах: хотя бы одно окно рабочего стола отдаёт иконку без паники.
    #[test]
    fn extracts_some_icon_from_real_windows() {
        use aeroswitch_core::{FilterConfig, WindowRegistry};
        let mut reg = WindowRegistry::new(
            crate::Win32WindowSource,
            FilterConfig::new(crate::current_pid()),
        );
        let windows = reg.refresh();
        if windows.is_empty() {
            return; // нечего проверять на пустой сессии
        }
        let ok = windows
            .iter()
            .filter_map(|w| extract_icon(w.hwnd, w.pid))
            .inspect(|i| {
                assert_eq!(i.rgba.len(), (i.width * i.height * 4) as usize);
            })
            .count();
        assert!(ok > 0, "ни одно из {} окон не отдало иконку", windows.len());
    }
}
