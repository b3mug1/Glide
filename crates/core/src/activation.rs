use std::fmt;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ActivationOutcome {
    Activated,
    /// Окно было свёрнуто, восстановлено и активировано.
    RestoredAndActivated,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ActivationError {
    /// Окно закрыто до активации (HWND невалиден).
    WindowGone,
    /// Windows отклонила смену foreground-окна.
    ForegroundDenied,
}

impl fmt::Display for ActivationError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::WindowGone => f.write_str("окно уже закрыто"),
            Self::ForegroundDenied => f.write_str("Windows не разрешила сделать окно активным"),
        }
    }
}

impl std::error::Error for ActivationError {}
