use crate::model::{MonitorId, WindowId};

/// Сырые свойства окна, собранные Win32-слоем. Чистые данные — фильтр тестируется без Windows.
#[derive(Clone, Debug, Default)]
pub struct RawWindow {
    pub id: Option<WindowId>,
    pub pid: u32,
    pub title: String,
    pub class_name: String,
    pub visible: bool,
    /// DWM-cloaked: окна на других виртуальных столах, приостановленные UWP.
    pub cloaked: bool,
    pub has_owner: bool,
    pub tool_window: bool,
    pub app_window: bool,
    pub no_activate: bool,
    pub monitor: Option<MonitorId>,
}

#[derive(Clone, Debug)]
pub struct FilterConfig {
    pub own_pid: u32,
    pub excluded_classes: Vec<String>,
}

impl FilterConfig {
    pub fn new(own_pid: u32) -> Self {
        let excluded_classes = [
            "Progman",
            "WorkerW",
            "Shell_TrayWnd",
            "Shell_SecondaryTrayWnd",
            "XamlExplorerHostIslandWindow",
        ]
        .into_iter()
        .map(String::from)
        .collect();
        Self {
            own_pid,
            excluded_classes,
        }
    }
}

/// FR-02: окно попадает в список, только если это пользовательское верхнеуровневое окно.
pub fn is_switchable(w: &RawWindow, cfg: &FilterConfig) -> bool {
    if w.id.is_none() || !w.visible || w.cloaked || w.no_activate {
        return false;
    }
    if w.pid == cfg.own_pid || w.title.trim().is_empty() {
        return false;
    }
    if w.tool_window && !w.app_window {
        return false;
    }
    if w.has_owner && !w.app_window {
        return false;
    }
    !cfg.excluded_classes.iter().any(|c| c == &w.class_name)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cfg() -> FilterConfig {
        FilterConfig::new(100)
    }

    fn good() -> RawWindow {
        RawWindow {
            id: Some(WindowId(1)),
            pid: 200,
            title: "Doc".into(),
            class_name: "Notepad".into(),
            visible: true,
            ..Default::default()
        }
    }

    #[test]
    fn normal_window_passes() {
        assert!(is_switchable(&good(), &cfg()));
    }

    #[test]
    fn matrix_of_rejected_windows() {
        let c = cfg();
        type Mutation = Box<dyn Fn(&mut RawWindow)>;
        let cases: Vec<(&str, Mutation)> = vec![
            ("hidden", Box::new(|w| w.visible = false)),
            ("cloaked", Box::new(|w| w.cloaked = true)),
            ("noactivate", Box::new(|w| w.no_activate = true)),
            ("own pid", Box::new(|w| w.pid = 100)),
            ("empty title", Box::new(|w| w.title = "  ".into())),
            ("tool window", Box::new(|w| w.tool_window = true)),
            ("owned", Box::new(|w| w.has_owner = true)),
            (
                "taskbar",
                Box::new(|w| w.class_name = "Shell_TrayWnd".into()),
            ),
            ("no id", Box::new(|w| w.id = None)),
        ];
        for (name, mutate) in cases {
            let mut w = good();
            mutate(&mut w);
            assert!(!is_switchable(&w, &c), "{name} must be rejected");
        }
    }

    #[test]
    fn app_window_flag_overrides_tool_and_owner() {
        let mut w = good();
        w.tool_window = true;
        w.has_owner = true;
        w.app_window = true;
        assert!(is_switchable(&w, &cfg()));
    }
}
