use crate::input::InputEvent;
use crate::model::{WindowEntry, WindowId};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    Closed,
    Opening,
    Visible,
    Closing,
}

/// Результат обработки события — что должен сделать вызывающий код.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    /// Событие проигнорировано (идемпотентность).
    Nothing,
    /// Панель нужно показать.
    Show,
    /// Изменилось выделение или список — перерисовать.
    Redraw,
    /// Панель нужно скрыть без активации.
    Hide,
    /// Скрыть панель и активировать окно.
    Activate(WindowId),
}

/// Чистая state machine выбора окна (без Win32).
#[derive(Debug)]
pub struct Switcher {
    state: State,
    windows: Vec<WindowEntry>,
    selected: usize,
}

impl Default for Switcher {
    fn default() -> Self {
        Self::new()
    }
}

impl Switcher {
    pub fn new() -> Self {
        Self {
            state: State::Closed,
            windows: Vec::new(),
            selected: 0,
        }
    }

    pub fn state(&self) -> State {
        self.state
    }

    pub fn windows(&self) -> &[WindowEntry] {
        &self.windows
    }

    pub fn selected_index(&self) -> Option<usize> {
        self.is_active().then_some(self.selected)
    }

    pub fn selected(&self) -> Option<&WindowEntry> {
        self.selected_index().and_then(|i| self.windows.get(i))
    }

    /// Выделение для отрисовки: пока панель закрывается, оно сохраняется (для анимации исчезновения).
    pub fn display_selection(&self) -> Option<usize> {
        (self.state != State::Closed && !self.windows.is_empty()).then_some(self.selected)
    }

    fn is_active(&self) -> bool {
        matches!(self.state, State::Opening | State::Visible)
    }

    /// Обрабатывает событие. `windows` вызывается только при открытии из Closed/Closing.
    pub fn handle(
        &mut self,
        event: InputEvent,
        windows: impl FnOnce() -> Vec<WindowEntry>,
    ) -> Outcome {
        match event {
            InputEvent::Open | InputEvent::OpenHeld if self.is_active() => self.step(1),
            InputEvent::Open | InputEvent::OpenHeld => self.open(windows()),
            InputEvent::Next => self.step(1),
            InputEvent::Previous => self.step(-1),
            InputEvent::Commit => self.commit(),
            InputEvent::Cancel => self.cancel(),
        }
    }

    /// Окончание анимации: Opening → Visible, Closing → Closed. В остальных состояниях no-op.
    pub fn transition_done(&mut self) {
        self.state = match self.state {
            State::Opening => State::Visible,
            State::Closing => {
                self.windows.clear();
                self.selected = 0;
                State::Closed
            }
            s => s,
        };
    }

    /// Обновление списка во время показа (FR-05). Выбранное окно сохраняется по HWND;
    /// если оно исчезло — выбор переходит на следующий элемент; пустой список закрывает панель.
    pub fn update_windows(&mut self, new: Vec<WindowEntry>) -> Outcome {
        if !self.is_active() {
            return Outcome::Nothing;
        }
        if new.is_empty() {
            self.windows.clear();
            self.selected = 0;
            self.state = State::Closing;
            return Outcome::Hide;
        }
        let prev_id = self.windows.get(self.selected).map(|w| w.hwnd);
        let new_selected = prev_id
            .and_then(|id| new.iter().position(|w| w.hwnd == id))
            // Выбранное окно исчезло: «следующий» элемент занял его позицию (с переносом в начало).
            .unwrap_or(self.selected % new.len());
        if new == self.windows && new_selected == self.selected {
            return Outcome::Nothing;
        }
        self.windows = new;
        self.selected = new_selected;
        Outcome::Redraw
    }

    fn open(&mut self, windows: Vec<WindowEntry>) -> Outcome {
        if windows.is_empty() {
            return Outcome::Nothing;
        }
        // Как в системном Alt+Tab: сразу выделено предыдущее окно, если оно есть.
        self.selected = usize::from(windows.len() > 1);
        self.windows = windows;
        self.state = State::Opening;
        Outcome::Show
    }

    fn step(&mut self, delta: isize) -> Outcome {
        if !self.is_active() || self.windows.is_empty() {
            return Outcome::Nothing;
        }
        let n = self.windows.len() as isize;
        self.selected = (self.selected as isize + delta).rem_euclid(n) as usize;
        Outcome::Redraw
    }

    /// Выделяет элемент по индексу (клик мышью). Вне диапазона или при закрытой панели — no-op.
    pub fn select(&mut self, index: usize) -> Outcome {
        if !self.is_active() || index >= self.windows.len() || index == self.selected {
            return Outcome::Nothing;
        }
        self.selected = index;
        Outcome::Redraw
    }

    fn commit(&mut self) -> Outcome {
        if !self.is_active() {
            return Outcome::Nothing;
        }
        let target = self.windows.get(self.selected).map(|w| w.hwnd);
        self.state = State::Closing;
        match target {
            Some(id) => Outcome::Activate(id),
            None => Outcome::Hide,
        }
    }

    fn cancel(&mut self) -> Outcome {
        if !self.is_active() {
            return Outcome::Nothing;
        }
        self.state = State::Closing;
        Outcome::Hide
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{IconKey, MonitorId};

    fn w(id: isize) -> WindowEntry {
        WindowEntry {
            hwnd: WindowId(id),
            pid: id as u32,
            title: format!("w{id}"),
            icon_key: IconKey(id as u32),
            monitor_id: MonitorId(0),
        }
    }

    fn list(ids: &[isize]) -> Vec<WindowEntry> {
        ids.iter().map(|&i| w(i)).collect()
    }

    fn opened(ids: &[isize]) -> Switcher {
        let mut s = Switcher::new();
        assert_eq!(s.handle(InputEvent::Open, || list(ids)), Outcome::Show);
        s.transition_done();
        s
    }

    #[test]
    fn open_selects_previous_window_and_walks_states() {
        let mut s = Switcher::new();
        assert_eq!(
            s.handle(InputEvent::Open, || list(&[1, 2, 3])),
            Outcome::Show
        );
        assert_eq!(s.state(), State::Opening);
        s.transition_done();
        assert_eq!(s.state(), State::Visible);
        assert_eq!(s.selected_index(), Some(1));
    }

    #[test]
    fn single_window_selected_at_zero() {
        assert_eq!(opened(&[7]).selected_index(), Some(0));
    }

    #[test]
    fn open_with_empty_list_stays_closed() {
        let mut s = Switcher::new();
        assert_eq!(s.handle(InputEvent::Open, Vec::new), Outcome::Nothing);
        assert_eq!(s.state(), State::Closed);
    }

    #[test]
    fn repeated_hotkey_moves_selection_without_reenumerating() {
        let mut s = opened(&[1, 2, 3]);
        let out = s.handle(InputEvent::Open, || panic!("must not enumerate"));
        assert_eq!(out, Outcome::Redraw);
        assert_eq!(s.selected_index(), Some(2));
    }

    #[test]
    fn navigation_wraps_both_ways_without_skipping() {
        let mut s = opened(&[1, 2, 3]); // selected 1
        let mut seen = vec![];
        for _ in 0..3 {
            s.handle(InputEvent::Next, Vec::new);
            seen.push(s.selected_index().unwrap());
        }
        assert_eq!(seen, vec![2, 0, 1]);
        s.handle(InputEvent::Previous, Vec::new);
        s.handle(InputEvent::Previous, Vec::new);
        assert_eq!(s.selected_index(), Some(2));
    }

    #[test]
    fn commit_activates_selected_and_is_idempotent() {
        let mut s = opened(&[1, 2, 3]);
        assert_eq!(
            s.handle(InputEvent::Commit, Vec::new),
            Outcome::Activate(WindowId(2))
        );
        assert_eq!(s.state(), State::Closing);
        assert_eq!(s.handle(InputEvent::Commit, Vec::new), Outcome::Nothing);
        assert_eq!(s.handle(InputEvent::Next, Vec::new), Outcome::Nothing);
        s.transition_done();
        assert_eq!(s.state(), State::Closed);
        assert_eq!(s.handle(InputEvent::Commit, Vec::new), Outcome::Nothing);
    }

    #[test]
    fn cancel_hides_without_activation_and_is_idempotent() {
        let mut s = opened(&[1, 2]);
        assert_eq!(s.handle(InputEvent::Cancel, Vec::new), Outcome::Hide);
        assert_eq!(s.handle(InputEvent::Cancel, Vec::new), Outcome::Nothing);
    }

    #[test]
    fn events_on_closed_are_ignored() {
        let mut s = Switcher::new();
        for e in [
            InputEvent::Next,
            InputEvent::Previous,
            InputEvent::Commit,
            InputEvent::Cancel,
        ] {
            assert_eq!(s.handle(e, Vec::new), Outcome::Nothing);
        }
        s.transition_done();
        assert_eq!(s.state(), State::Closed);
    }

    #[test]
    fn can_reopen_while_closing() {
        let mut s = opened(&[1, 2]);
        s.handle(InputEvent::Cancel, Vec::new);
        assert_eq!(s.handle(InputEvent::Open, || list(&[5, 6])), Outcome::Show);
        assert_eq!(s.windows().len(), 2);
        assert_eq!(s.windows()[0].hwnd, WindowId(5));
    }

    #[test]
    fn update_keeps_selection_on_same_hwnd() {
        let mut s = opened(&[1, 2, 3]); // selected = window 2
        assert_eq!(s.update_windows(list(&[9, 1, 2, 3])), Outcome::Redraw);
        assert_eq!(s.selected().unwrap().hwnd, WindowId(2));
    }

    #[test]
    fn update_moves_to_next_when_selected_disappears() {
        let mut s = opened(&[1, 2, 3]); // selected = 2 (index 1)
        s.update_windows(list(&[1, 3]));
        assert_eq!(s.selected().unwrap().hwnd, WindowId(3));
    }

    #[test]
    fn update_wraps_when_last_selected_disappears() {
        let mut s = opened(&[1, 2, 3]);
        s.handle(InputEvent::Next, Vec::new); // index 2 = window 3
        s.update_windows(list(&[1, 2]));
        assert_eq!(s.selected().unwrap().hwnd, WindowId(1));
    }

    #[test]
    fn update_to_empty_closes_panel() {
        let mut s = opened(&[1, 2]);
        assert_eq!(s.update_windows(vec![]), Outcome::Hide);
        assert_eq!(s.state(), State::Closing);
        assert_eq!(s.handle(InputEvent::Commit, Vec::new), Outcome::Nothing);
    }

    #[test]
    fn select_by_index_validates_range() {
        let mut s = opened(&[1, 2, 3]);
        assert_eq!(s.select(0), Outcome::Redraw);
        assert_eq!(s.select(0), Outcome::Nothing);
        assert_eq!(s.select(3), Outcome::Nothing);
        assert_eq!(
            s.handle(InputEvent::Commit, Vec::new),
            Outcome::Activate(WindowId(1))
        );
        assert_eq!(Switcher::new().select(0), Outcome::Nothing);
    }

    #[test]
    fn identical_update_is_noop_and_closed_update_ignored() {
        let mut s = opened(&[1, 2]);
        assert_eq!(s.update_windows(list(&[1, 2])), Outcome::Nothing);
        let mut c = Switcher::new();
        assert_eq!(c.update_windows(list(&[1])), Outcome::Nothing);
    }
}
