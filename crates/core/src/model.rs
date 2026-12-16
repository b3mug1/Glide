/// Стабильный идентификатор окна (значение HWND).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct WindowId(pub isize);

/// Идентификатор монитора (значение HMONITOR).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct MonitorId(pub isize);

/// Ключ иконки. Пока это PID процесса; `icons` позже заменит его на ключ кэша.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct IconKey(pub u32);

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WindowEntry {
    pub hwnd: WindowId,
    pub pid: u32,
    pub title: String,
    pub icon_key: IconKey,
    pub monitor_id: MonitorId,
}
