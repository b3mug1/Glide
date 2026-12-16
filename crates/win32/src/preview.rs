//! Backend A превью: DWM thumbnails (`DwmRegisterThumbnail`, ADR 0001). RAII: деструктор снимает регистрацию.

use std::fmt;

use aeroswitch_core::{PxRect, WindowId};
use windows::core::BOOL;
use windows::Win32::Foundation::{HWND, RECT};
use windows::Win32::Graphics::Dwm::{
    DwmQueryThumbnailSourceSize, DwmRegisterThumbnail, DwmUnregisterThumbnail,
    DwmUpdateThumbnailProperties, DWM_THUMBNAIL_PROPERTIES, DWM_TNP_OPACITY,
    DWM_TNP_RECTDESTINATION, DWM_TNP_SOURCECLIENTAREAONLY, DWM_TNP_VISIBLE,
};

use crate::to_hwnd;

#[derive(Debug)]
pub struct PreviewError(pub windows::core::Error);

impl fmt::Display for PreviewError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "превью недоступно: {}", self.0)
    }
}

impl std::error::Error for PreviewError {}

/// Живая миниатюра окна-источника, нарисованная DWM поверх окна-приёмника.
pub struct Thumbnail {
    id: isize,
}

impl Thumbnail {
    /// Регистрирует миниатюру `source` в окне `dest` (окно этого же процесса).
    pub fn register(dest: HWND, source: WindowId) -> Result<Self, PreviewError> {
        // SAFETY: оба HWND — обычные значения; ошибка (закрытое окно и т.п.) возвращается как Err.
        let id = unsafe { DwmRegisterThumbnail(dest, to_hwnd(source)) }.map_err(PreviewError)?;
        Ok(Self { id })
    }

    /// Размер окна-источника в пикселях. У свёрнутых окон DWM может вернуть нулевой размер.
    pub fn source_size(&self) -> Option<(i32, i32)> {
        // SAFETY: id — живая регистрация, принадлежащая self.
        let size = unsafe { DwmQueryThumbnailSourceSize(self.id) }.ok()?;
        Some((size.cx, size.cy))
    }

    /// Задаёт прямоугольник назначения (в пикселях клиентской области `dest`) и видимость.
    pub fn update(&self, dest: PxRect, opacity: u8, visible: bool) -> Result<(), PreviewError> {
        let props = DWM_THUMBNAIL_PROPERTIES {
            dwFlags: DWM_TNP_RECTDESTINATION
                | DWM_TNP_OPACITY
                | DWM_TNP_VISIBLE
                | DWM_TNP_SOURCECLIENTAREAONLY,
            rcDestination: RECT {
                left: dest.left,
                top: dest.top,
                right: dest.right,
                bottom: dest.bottom,
            },
            opacity,
            fVisible: BOOL::from(visible),
            fSourceClientAreaOnly: BOOL::from(false),
            ..Default::default()
        };
        // SAFETY: props живёт до конца вызова.
        unsafe { DwmUpdateThumbnailProperties(self.id, &props) }.map_err(PreviewError)
    }
}

impl Drop for Thumbnail {
    fn drop(&mut self) {
        // SAFETY: id получен из DwmRegisterThumbnail и ещё не освобождён.
        unsafe {
            let _ = DwmUnregisterThumbnail(self.id);
        }
    }
}
