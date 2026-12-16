//! UI-слой: модель отрисовки, раскладка и рисование горизонтальной панели на egui.
//! Слой не знает про Win32 и eframe — только `egui::Context`.

mod keys;
mod panel;

pub use keys::{keyboard_events, map_key};
pub use panel::{panel_size, show_panel, Metrics, PanelOutput, PanelStyle, UserAction};

use aeroswitch_core::{State, Switcher, WindowEntry};

/// Снимок состояния для рендера: что показывать и что выделено.
#[derive(Debug, PartialEq, Eq)]
pub struct RenderModel<'a> {
    pub state: State,
    pub items: &'a [WindowEntry],
    pub selected: Option<usize>,
}

impl<'a> RenderModel<'a> {
    pub fn from_switcher(s: &'a Switcher) -> Self {
        Self {
            state: s.state(),
            items: s.windows(),
            selected: s.display_selection(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn closed_switcher_has_empty_model() {
        let s = Switcher::new();
        let m = RenderModel::from_switcher(&s);
        assert!(m.items.is_empty() && m.selected.is_none() && m.state == State::Closed);
    }
}
