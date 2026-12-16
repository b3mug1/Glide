//! Модель превью (раздел 7.2 ТЗ): состояние и геометрия. Backend-ы живут в `win32`.

/// Прямоугольник в целых пикселях: `left/top` включительно, `right/bottom` исключительно.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PxRect {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

impl PxRect {
    pub fn width(&self) -> i32 {
        self.right - self.left
    }
    pub fn height(&self) -> i32 {
        self.bottom - self.top
    }
}

/// Состояние превью выбранного окна (`PreviewRequest → PreviewState`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PreviewState {
    /// Превью отключено настройками.
    Off,
    /// Backend не смог показать окно (свёрнуто, защищено, закрылось) — показывается placeholder.
    Unavailable,
    /// Превью показывается; размер источника в пикселях.
    Ready { source_w: i32, source_h: i32 },
}

/// Вписывает источник `src_w × src_h` в `area` с сохранением пропорций и центрированием.
/// Источник не увеличивается сверх `max_scale` (1.0 — не больше натурального размера).
pub fn fit_rect(src_w: i32, src_h: i32, area: PxRect, max_scale: f32) -> Option<PxRect> {
    if src_w <= 0 || src_h <= 0 || area.width() <= 0 || area.height() <= 0 {
        return None;
    }
    let scale = (area.width() as f32 / src_w as f32)
        .min(area.height() as f32 / src_h as f32)
        .min(max_scale);
    let w = ((src_w as f32 * scale).round() as i32).max(1);
    let h = ((src_h as f32 * scale).round() as i32).max(1);
    let left = area.left + (area.width() - w) / 2;
    let top = area.top + (area.height() - h) / 2;
    Some(PxRect {
        left,
        top,
        right: left + w,
        bottom: top + h,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const AREA: PxRect = PxRect {
        left: 100,
        top: 50,
        right: 500,
        bottom: 250,
    }; // 400×200

    #[test]
    fn wide_source_fits_by_width_and_is_centered() {
        let r = fit_rect(1600, 400, AREA, 1.0).unwrap(); // 4:1 → 400×100
        assert_eq!((r.width(), r.height()), (400, 100));
        assert_eq!((r.left, r.top), (100, 100));
    }

    #[test]
    fn tall_source_fits_by_height() {
        let r = fit_rect(500, 1000, AREA, 1.0).unwrap(); // 1:2 → 100×200
        assert_eq!((r.width(), r.height()), (100, 200));
        assert_eq!(r.left, 250);
    }

    #[test]
    fn small_source_is_not_upscaled_past_max_scale() {
        let r = fit_rect(100, 50, AREA, 1.0).unwrap();
        assert_eq!((r.width(), r.height()), (100, 50));
        let up = fit_rect(100, 50, AREA, 2.0).unwrap();
        assert_eq!((up.width(), up.height()), (200, 100));
    }

    #[test]
    fn degenerate_inputs_give_none() {
        assert_eq!(fit_rect(0, 10, AREA, 1.0), None);
        assert_eq!(fit_rect(10, -1, AREA, 1.0), None);
        let empty = PxRect {
            left: 0,
            top: 0,
            right: 0,
            bottom: 5,
        };
        assert_eq!(fit_rect(10, 10, empty, 1.0), None);
    }
}
