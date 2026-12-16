use aeroswitch_core::InputEvent;
use egui::{Event, Key, Modifiers};

/// FR-03: Tab/Shift+Tab и стрелки — навигация, Enter — подтверждение, Escape — отмена.
pub fn map_key(key: Key, modifiers: Modifiers) -> Option<InputEvent> {
    match key {
        Key::Tab if modifiers.shift => Some(InputEvent::Previous),
        Key::Tab | Key::ArrowRight | Key::ArrowDown => Some(InputEvent::Next),
        Key::ArrowLeft | Key::ArrowUp => Some(InputEvent::Previous),
        Key::Enter => Some(InputEvent::Commit),
        Key::Escape => Some(InputEvent::Cancel),
        _ => None,
    }
}

/// Преобразует сырые события egui в события переключателя (автоповтор включён).
/// Вызывать надо до обработки ввода egui (`App::raw_input_hook`): egui забирает Tab и стрелки
/// себе для навигации по фокусу, и в `ctx.input` их уже нет.
pub fn keyboard_events(events: &[Event]) -> Vec<InputEvent> {
    events
        .iter()
        .filter_map(|e| match e {
            Event::Key {
                key,
                pressed: true,
                modifiers,
                ..
            } => map_key(*key, *modifiers),
            _ => None,
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mapping_matches_spec() {
        let none = Modifiers::NONE;
        let shift = Modifiers::SHIFT;
        assert_eq!(map_key(Key::Tab, none), Some(InputEvent::Next));
        assert_eq!(map_key(Key::Tab, shift), Some(InputEvent::Previous));
        assert_eq!(map_key(Key::ArrowRight, none), Some(InputEvent::Next));
        assert_eq!(map_key(Key::ArrowLeft, none), Some(InputEvent::Previous));
        assert_eq!(map_key(Key::Enter, none), Some(InputEvent::Commit));
        assert_eq!(map_key(Key::Escape, none), Some(InputEvent::Cancel));
        assert_eq!(map_key(Key::A, none), None);
    }

    #[test]
    fn only_key_presses_are_converted() {
        let key = |pressed| Event::Key {
            key: Key::Tab,
            physical_key: None,
            pressed,
            repeat: false,
            modifiers: Modifiers::NONE,
        };
        let evs = [key(true), key(false), Event::Text("x".into())];
        assert_eq!(keyboard_events(&evs), vec![InputEvent::Next]);
    }
}
