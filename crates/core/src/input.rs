/// События ввода, которые понимает контроллер переключателя.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InputEvent {
    Open,
    /// Открытие по Alt+Tab: панель живёт, пока зажат Alt, и фокус не забирает.
    OpenHeld,
    Next,
    Previous,
    Commit,
    Cancel,
}

/// Описание глобального хоткея (виртуальный код клавиши Windows + модификаторы).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Hotkey {
    pub ctrl: bool,
    pub alt: bool,
    pub shift: bool,
    pub win: bool,
    pub vk: u32,
}

impl Hotkey {
    /// FR-01: Ctrl+Alt+Space.
    pub const DEFAULT: Hotkey = Hotkey {
        ctrl: true,
        alt: true,
        shift: false,
        win: false,
        vk: 0x20, // VK_SPACE
    };
}

impl Hotkey {
    /// Разбор строки вида `ctrl+alt+space`, `ctrl+shift+f11`, `win+k`. Регистр не важен.
    /// Нужна ровно одна основная клавиша: буква, цифра, F1–F24 или `space`.
    pub fn parse(s: &str) -> Option<Hotkey> {
        let mut h = Hotkey {
            ctrl: false,
            alt: false,
            shift: false,
            win: false,
            vk: 0,
        };
        for part in s.split('+').map(|p| p.trim().to_ascii_lowercase()) {
            match part.as_str() {
                "ctrl" | "control" => h.ctrl = true,
                "alt" => h.alt = true,
                "shift" => h.shift = true,
                "win" | "super" => h.win = true,
                key if h.vk == 0 => h.vk = parse_key(key)?,
                _ => return None,
            }
        }
        (h.vk != 0 && (h.ctrl || h.alt || h.shift || h.win)).then_some(h)
    }
}

fn parse_key(k: &str) -> Option<u32> {
    let mut chars = k.chars();
    match (chars.next()?, chars.next()) {
        (c, None) if c.is_ascii_alphanumeric() => Some(c.to_ascii_uppercase() as u32),
        ('f', Some(_)) => k[1..]
            .parse::<u32>()
            .ok()
            .filter(|n| (1..=24).contains(n))
            .map(|n| 0x6F + n),
        _ if k == "space" => Some(0x20),
        _ => None,
    }
}

impl Default for Hotkey {
    fn default() -> Self {
        Self::DEFAULT
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_default_and_function_keys() {
        assert_eq!(Hotkey::parse("Ctrl+Alt+Space"), Some(Hotkey::DEFAULT));
        let h = Hotkey::parse("ctrl+shift+f11").unwrap();
        assert!(h.ctrl && h.shift && !h.alt);
        assert_eq!(h.vk, 0x7A);
        assert_eq!(Hotkey::parse("alt+k").unwrap().vk, 'K' as u32);
    }

    #[test]
    fn rejects_invalid() {
        for bad in ["", "space", "ctrl+", "ctrl+a+b", "ctrl+f25", "ctrl+enter"] {
            assert_eq!(Hotkey::parse(bad), None, "{bad}");
        }
    }
}
