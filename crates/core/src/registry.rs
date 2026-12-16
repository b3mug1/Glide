use std::collections::HashSet;

use crate::filter::{is_switchable, FilterConfig, RawWindow};
use crate::model::{IconKey, MonitorId, WindowEntry};

/// Источник сырых окон (Win32 `EnumWindows` в проде, мок в тестах).
pub trait WindowSource {
    fn enumerate(&mut self) -> Vec<RawWindow>;
}

/// Перечисление + фильтрация. Порядок источника (Z-order, сверху вниз) сохраняется,
/// идентификатор окна — HWND; дубликаты отбрасываются.
pub struct WindowRegistry<S> {
    source: S,
    filter: FilterConfig,
}

impl<S: WindowSource> WindowRegistry<S> {
    pub fn new(source: S, filter: FilterConfig) -> Self {
        Self { source, filter }
    }

    pub fn refresh(&mut self) -> Vec<WindowEntry> {
        let mut seen = HashSet::new();
        self.source
            .enumerate()
            .into_iter()
            .filter(|w| is_switchable(w, &self.filter))
            .filter_map(|w| {
                let hwnd = w.id?;
                seen.insert(hwnd).then(|| WindowEntry {
                    hwnd,
                    pid: w.pid,
                    icon_key: IconKey(w.pid),
                    monitor_id: w.monitor.unwrap_or(MonitorId(0)),
                    title: w.title,
                })
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::WindowId;

    struct Mock(Vec<RawWindow>);
    impl WindowSource for Mock {
        fn enumerate(&mut self) -> Vec<RawWindow> {
            self.0.clone()
        }
    }

    fn win(id: isize, title: &str) -> RawWindow {
        RawWindow {
            id: Some(WindowId(id)),
            pid: 200 + id as u32,
            title: title.into(),
            class_name: "X".into(),
            visible: true,
            ..Default::default()
        }
    }

    #[test]
    fn keeps_order_filters_and_dedups() {
        let mut hidden = win(3, "hidden");
        hidden.visible = false;
        let mut own = win(4, "own");
        own.pid = 1;
        let raw = vec![win(2, "b"), hidden, win(1, "a"), own, win(2, "b-dup")];
        let mut reg = WindowRegistry::new(Mock(raw), FilterConfig::new(1));
        let ids: Vec<_> = reg.refresh().iter().map(|e| e.hwnd.0).collect();
        assert_eq!(ids, vec![2, 1]);
    }

    #[test]
    fn empty_source_gives_empty_list() {
        let mut reg = WindowRegistry::new(Mock(vec![]), FilterConfig::new(1));
        assert!(reg.refresh().is_empty());
    }
}
