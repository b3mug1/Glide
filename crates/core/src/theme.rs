//! Темы: цветовые токены (раздел 8 ТЗ) и выбор Dark / Light / System.
//! Загрузка тем из файлов появится вместе с config-слоем; здесь — модель и санитизация цветов.

/// Цвет RGBA, не премультиплицированный.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rgba(pub [u8; 4]);

impl Rgba {
    /// Разбор `#RRGGBB` или `#RRGGBBAA`. Всё остальное — `None` (темы — данные, а не код).
    pub fn parse_hex(s: &str) -> Option<Rgba> {
        let h = s.strip_prefix('#')?;
        if !(h.len() == 6 || h.len() == 8) || !h.chars().all(|c| c.is_ascii_hexdigit()) {
            return None;
        }
        let byte = |i: usize| u8::from_str_radix(&h[i..i + 2], 16).ok();
        Some(Rgba([
            byte(0)?,
            byte(2)?,
            byte(4)?,
            if h.len() == 8 { byte(6)? } else { 255 },
        ]))
    }

    pub fn with_alpha(self, a: u8) -> Rgba {
        Rgba([self.0[0], self.0[1], self.0[2], a])
    }
}

/// Токены темы: background, foreground, accent, selection, border.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ThemeTokens {
    pub background: Rgba,
    pub foreground: Rgba,
    pub accent: Rgba,
    pub selection: Rgba,
    pub border: Rgba,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ThemeMode {
    Dark,
    Light,
    System,
}

impl ThemeMode {
    pub fn parse(s: &str) -> Option<ThemeMode> {
        match s.trim().to_ascii_lowercase().as_str() {
            "dark" => Some(Self::Dark),
            "light" => Some(Self::Light),
            "system" => Some(Self::System),
            _ => None,
        }
    }

    /// `system_dark` — результат опроса системной темы (используется только для `System`).
    pub fn resolve(self, system_dark: bool) -> ThemeTokens {
        match self {
            Self::Dark => ThemeTokens::DARK,
            Self::Light => ThemeTokens::LIGHT,
            Self::System if system_dark => ThemeTokens::DARK,
            Self::System => ThemeTokens::LIGHT,
        }
    }
}

impl ThemeTokens {
    pub const DARK: ThemeTokens = ThemeTokens {
        background: Rgba([28, 28, 32, 255]),
        foreground: Rgba([240, 240, 244, 255]),
        accent: Rgba([10, 132, 255, 255]),
        selection: Rgba([255, 255, 255, 46]),
        border: Rgba([255, 255, 255, 28]),
    };
    pub const LIGHT: ThemeTokens = ThemeTokens {
        background: Rgba([244, 244, 247, 255]),
        foreground: Rgba([28, 28, 32, 255]),
        accent: Rgba([0, 106, 220, 255]),
        selection: Rgba([0, 0, 0, 40]),
        border: Rgba([0, 0, 0, 36]),
    };
}

/// Относительная яркость (WCAG) для проверки контраста.
fn luminance(c: Rgba) -> f64 {
    let f = |v: u8| {
        let v = f64::from(v) / 255.0;
        if v <= 0.03928 {
            v / 12.92
        } else {
            ((v + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * f(c.0[0]) + 0.7152 * f(c.0[1]) + 0.0722 * f(c.0[2])
}

/// Коэффициент контраста WCAG двух цветов (1.0–21.0).
pub fn contrast_ratio(a: Rgba, b: Rgba) -> f64 {
    let (la, lb) = (luminance(a), luminance(b));
    let (hi, lo) = if la > lb { (la, lb) } else { (lb, la) };
    (hi + 0.05) / (lo + 0.05)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hex_parsing_is_strict() {
        assert_eq!(Rgba::parse_hex("#1c1c20"), Some(Rgba([28, 28, 32, 255])));
        assert_eq!(
            Rgba::parse_hex("#11223344"),
            Some(Rgba([0x11, 0x22, 0x33, 0x44]))
        );
        for bad in [
            "",
            "112233",
            "#12345",
            "#gggggg",
            "#1122334455",
            "rgb(1,2,3)",
            "#+12345",
        ] {
            assert_eq!(Rgba::parse_hex(bad), None, "{bad}");
        }
    }

    #[test]
    fn mode_resolution() {
        assert_eq!(ThemeMode::Dark.resolve(false), ThemeTokens::DARK);
        assert_eq!(ThemeMode::Light.resolve(true), ThemeTokens::LIGHT);
        assert_eq!(ThemeMode::System.resolve(true), ThemeTokens::DARK);
        assert_eq!(ThemeMode::System.resolve(false), ThemeTokens::LIGHT);
        assert_eq!(ThemeMode::parse(" System "), Some(ThemeMode::System));
        assert_eq!(ThemeMode::parse("x"), None);
    }

    #[test]
    fn builtin_themes_have_readable_text() {
        for t in [ThemeTokens::DARK, ThemeTokens::LIGHT] {
            assert!(contrast_ratio(t.background, t.foreground) >= 7.0);
        }
    }
}
