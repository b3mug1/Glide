//! Glide: фоновый переключатель окон. Ctrl+Alt+Space открывает горизонтальную панель.
//! Управление приложением — из трея. Release-сборка без консоли, debug-сборка — с ней.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod tray;

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::process::Command;
use std::sync::mpsc::{self, Receiver, Sender};
use std::thread;
use std::time::{Duration, Instant};

use eframe::egui::{self, Pos2, Vec2, ViewportCommand};
use glide_config::ConfigV1;
use glide_core::{
    ease_out, fit_rect, progress, AnimTimings, FilterConfig, Hotkey, IconKey, InputEvent, LruCache,
    Outcome, PxRect, State, Switcher, ThemeMode, ThemeTokens, WindowId, WindowRegistry,
};
use glide_ui::{
    keyboard_events, panel_size, show_panel, Metrics, PanelStyle, RenderModel, UserAction,
};
use glide_win32::dialog;
use glide_win32::AltTabHook;
use glide_win32::{
    active_monitor_work_area, animations_enabled, current_pid, find_window, set_backdrop,
    set_rounded_region, system_prefers_dark, transparency_enabled, ActivationService,
    HotkeyListener, IconService, Thumbnail, Win32Foreground, Win32WindowSource,
};
use tray::{Tray, TrayAction};

/// Позиция «припаркованного» окна.
const PARKING: Pos2 = Pos2::new(-32000.0, -32000.0);

/// Как часто обновляется список окон, пока панель открыта (FR-05).
/// Максимум иконок в кэше (≈ 128 × 64×64×4 байт на CPU + столько же текстур).
const ICON_CACHE_CAP: usize = 128;

const REFRESH_EVERY: Duration = Duration::from_millis(300);

struct App {
    switcher: Switcher,
    registry: WindowRegistry<Win32WindowSource>,
    activation: ActivationService<Win32Foreground>,
    rx: Receiver<(InputEvent, Instant)>,
    /// Момент хоткея, с которого меряется задержка появления (NFR-01).
    open_started: Option<Instant>,
    /// `None` — пауза или хоткей занят.
    hotkey: Option<HotkeyListener>,
    hotkey_def: Hotkey,
    /// Перехват Alt+Tab; `None` — выключен в настройках или пауза.
    alt_tab: Option<AltTabHook>,
    /// Commit, пришедший в одном кадре с Open: исполняется кадром позже, иначе отложенная
    /// команда Focus для панели перебила бы активацию выбранного окна.
    deferred: Vec<InputEvent>,
    /// Панель открыта по Alt+Tab. Фокус в этом режиме не запрашивается: winit для этого
    /// шлёт синтетическое нажатие Alt, которое хук принял бы за отпускание.
    held_mode: bool,
    hotkey_tx: Sender<InputEvent>,
    tray: Tray,
    config_dir: PathBuf,
    config: ConfigV1,
    metrics: Metrics,
    icon_service: IconService,
    icon_cache: LruCache<IconKey, egui::TextureHandle>,
    /// Ключи, для которых иконка уже запрошена (в т.ч. неудачно — повторно не просим).
    icon_requested: HashSet<IconKey>,
    /// Spike этапа 3: превью DWM-миниатюрой (`GLIDE_PREVIEW=dwm`), по умолчанию выключено.
    preview_enabled: bool,
    thumb: Option<(WindowId, Thumbnail)>,
    /// Окно, для которого превью уже не удалось — повторно не пробуем в этом показе.
    preview_failed: Option<WindowId>,
    preview_ready: bool,
    preview_dest: Option<PxRect>,
    /// Пользователь разрешил blur (`GLIDE_BLUR=off` отключает).
    blur_wanted: bool,
    /// Системный blur сейчас реально включён на окне.
    backdrop_active: bool,
    /// Последний размер региона скругления (физические пиксели).
    region_size: Option<(i32, i32)>,
    theme_mode: ThemeMode,
    theme: ThemeTokens,
    timings: AnimTimings,
    appear_started: Option<Instant>,
    closing_started: Option<Instant>,
    last_refresh: Instant,
    seen_focus: bool,
    pending_keys: Vec<InputEvent>,
    shown_count: usize,
    trace: bool,
}

impl App {
    fn new(
        cc: &eframe::CreationContext<'_>,
        config_dir: PathBuf,
        config: ConfigV1,
    ) -> Result<Self, Box<dyn std::error::Error + Send + Sync>> {
        cc.egui_ctx.set_visuals(egui::Visuals::dark());
        let (hk_tx, hk_rx) = mpsc::channel();
        let hotkey_def = env_or("GLIDE_HOTKEY", Hotkey::parse)
            .or_else(|| Hotkey::parse(&config.hotkey))
            .unwrap_or_default();
        let tray = Tray::new(&cc.egui_ctx)?;
        // Занятый хоткей не фатален: приложение остаётся в трее, откуда его можно переназначить.
        let alt_tab = if config.alt_tab {
            start_alt_tab(&hk_tx)
        } else {
            None
        };
        let hotkey = match HotkeyListener::spawn(hotkey_def, hk_tx.clone()) {
            Ok(listener) => Some(listener),
            Err(e) => {
                // С работающим Alt+Tab занятый хоткей не мешает — сообщение не нужно.
                if alt_tab.is_none() {
                    dialog::warn(hotkey_problem(&e));
                    tray.set_paused(true);
                }
                None
            }
        };
        // Мост: событие хоткея будит UI-поток, даже если окно скрыто.
        let (tx, rx) = mpsc::channel();
        let ctx = cc.egui_ctx.clone();
        let trace = std::env::var_os("GLIDE_TRACE").is_some();
        thread::Builder::new()
            .name("glide-bridge".into())
            .spawn(move || {
                for ev in hk_rx {
                    if trace {
                        eprintln!("[glide] hotkey event {ev:?}");
                    }
                    if tx.send((ev, Instant::now())).is_err() {
                        break;
                    }
                    ctx.request_repaint();
                }
            })?;
        let preview_enabled =
            env_or("GLIDE_PREVIEW", |v| Some(v == "dwm")).unwrap_or(config.previews.enabled);
        let icon_ctx = cc.egui_ctx.clone();
        let icon_service = IconService::spawn(move || icon_ctx.request_repaint())?;
        Ok(Self {
            switcher: Switcher::new(),
            registry: WindowRegistry::new(Win32WindowSource, FilterConfig::new(current_pid())),
            activation: ActivationService::win32(),
            rx,
            open_started: None,
            hotkey,
            hotkey_def,
            alt_tab,
            deferred: Vec::new(),
            held_mode: false,
            hotkey_tx: hk_tx,
            tray,
            config_dir,
            metrics: Metrics {
                icon: config.appearance.icon_size,
                radius: config.appearance.radius,
                preview_h: if preview_enabled { 150.0 } else { 0.0 },
                ..Metrics::default()
            },
            icon_service,
            icon_cache: LruCache::new(ICON_CACHE_CAP),
            icon_requested: HashSet::new(),
            preview_enabled,
            thumb: None,
            preview_failed: None,
            preview_ready: false,
            preview_dest: None,
            blur_wanted: env_or("GLIDE_BLUR", |v| Some(v != "off"))
                .unwrap_or(config.appearance.blur),
            backdrop_active: false,
            region_size: None,
            theme_mode: env_or("GLIDE_THEME", ThemeMode::parse)
                .or_else(|| ThemeMode::parse(&config.theme_id))
                .unwrap_or(ThemeMode::System),
            config,
            theme: ThemeTokens::DARK,
            timings: AnimTimings::DEFAULT,
            appear_started: None,
            closing_started: None,
            last_refresh: Instant::now(),
            seen_focus: false,
            pending_keys: Vec::new(),
            shown_count: 0,
            trace: std::env::var_os("GLIDE_TRACE").is_some(),
        })
    }

    fn log(&self, msg: impl FnOnce() -> String) {
        if self.trace {
            eprintln!("[glide] {}", msg());
        }
    }

    fn handle_tray(&mut self, ctx: &egui::Context) {
        while let Ok(action) = self.tray.actions.try_recv() {
            self.log(|| format!("tray {action:?}"));
            match action {
                TrayAction::Settings => {
                    let path = self.config_dir.join(glide_config::FILE_NAME);
                    if let Err(e) = Command::new("notepad.exe").arg(&path).spawn() {
                        dialog::warn(format!("Не удалось открыть {}: {e}", path.display()));
                    }
                }
                TrayAction::Pause => {
                    if self.listening() {
                        self.hotkey = None;
                        self.alt_tab = None;
                        self.dispatch(ctx, InputEvent::Cancel);
                    } else {
                        self.start_listening();
                    }
                    self.tray.set_paused(!self.listening());
                    self.log(|| format!("paused={}", !self.listening()));
                }
                TrayAction::Restart => {
                    // Хоткей освобождается до запуска нового процесса, иначе тот увидит конфликт.
                    let was_listening = self.listening();
                    self.hotkey = None;
                    self.alt_tab = None;
                    match std::env::current_exe().and_then(|exe| Command::new(exe).spawn()) {
                        Ok(_) => ctx.send_viewport_cmd(ViewportCommand::Close),
                        Err(e) => {
                            dialog::warn(format!("Не удалось перезапустить Glide: {e}"));
                            if was_listening {
                                self.start_listening();
                            }
                            self.tray.set_paused(!self.listening());
                        }
                    }
                }
                TrayAction::Quit => ctx.send_viewport_cmd(ViewportCommand::Close),
            }
        }
    }

    fn listening(&self) -> bool {
        self.hotkey.is_some() || self.alt_tab.is_some()
    }

    fn start_listening(&mut self) {
        if self.config.alt_tab {
            self.alt_tab = start_alt_tab(&self.hotkey_tx);
        }
        match HotkeyListener::spawn(self.hotkey_def, self.hotkey_tx.clone()) {
            Ok(listener) => self.hotkey = Some(listener),
            Err(e) if self.alt_tab.is_none() => dialog::warn(hotkey_problem(&e)),
            Err(_) => {}
        }
    }

    fn dispatch(&mut self, ctx: &egui::Context, event: InputEvent) {
        let registry = &mut self.registry;
        let outcome = self.switcher.handle(event, || registry.refresh());
        self.apply(ctx, outcome);
    }

    fn apply(&mut self, ctx: &egui::Context, outcome: Outcome) {
        self.log(|| format!("{outcome:?} state={:?}", self.switcher.state()));
        match outcome {
            Outcome::Nothing => {}
            Outcome::Show => {
                // Тема и Reduce Motion опрашиваются при каждом показе: смена применяется без перезапуска.
                self.theme = self.theme_mode.resolve(system_prefers_dark());
                self.timings =
                    AnimTimings::for_motion(animations_enabled() && self.config.animation.enabled)
                        .scaled(self.config.animation.duration_scale);
                ctx.set_visuals(if self.theme == ThemeTokens::LIGHT {
                    egui::Visuals::light()
                } else {
                    egui::Visuals::dark()
                });
                self.update_backdrop();
                self.closing_started = None;
                self.appear_started = Some(Instant::now());
                self.show_window(ctx);
                self.sync_icons();
                if self.timings.appear.is_zero() {
                    self.finish_opening();
                }
            }
            Outcome::Redraw => {
                self.sync_icons();
                if self.switcher.windows().len() != self.shown_count {
                    self.resize_and_center(ctx);
                }
            }
            Outcome::Hide => self.start_closing(ctx),
            Outcome::Activate(id) => {
                // Активируем сразу, панель при этом плавно исчезает поверх (без фокуса).
                if let Err(e) = self.activation.activate(id) {
                    eprintln!("[glide] активация не удалась: {e}");
                }
                self.start_closing(ctx);
            }
        }
    }

    /// Инвалидирует иконки закрывшихся окон и запрашивает недостающие у рабочего потока.
    fn sync_icons(&mut self) {
        let present: HashSet<IconKey> =
            self.switcher.windows().iter().map(|w| w.icon_key).collect();
        self.icon_cache.retain(|k| present.contains(k));
        self.icon_requested.retain(|k| present.contains(k));
        for w in self.switcher.windows() {
            if self.icon_requested.insert(w.icon_key) {
                self.icon_service.request(w.icon_key, w.hwnd, w.pid);
            }
        }
    }

    /// Забирает готовые иконки и превращает их в текстуры (в потоке UI).
    fn collect_icons(&mut self, ctx: &egui::Context) {
        while let Ok((key, image)) = self.icon_service.results.try_recv() {
            // Ответ мог прийти для окна, которое уже закрылось: тогда запись не нужна.
            if !self.icon_requested.contains(&key) {
                continue;
            }
            self.log(|| format!("icon pid={} loaded={}", key.0, image.is_some()));
            if let Some(img) = image {
                let color = egui::ColorImage::from_rgba_unmultiplied(
                    [img.width as usize, img.height as usize],
                    &img.rgba,
                );
                let tex = ctx.load_texture(
                    format!("icon-{}", key.0),
                    color,
                    egui::TextureOptions::LINEAR,
                );
                self.icon_cache.insert(key, tex);
            }
        }
    }

    /// Spike A: держит DWM-миниатюру выбранного окна в области превью панели.
    fn sync_preview(&mut self, ctx: &egui::Context, area: Option<egui::Rect>) {
        if !self.preview_enabled {
            return;
        }
        let selected = self.switcher.selected().map(|w| (w.hwnd, w.pid));
        let Some((id, pid)) = selected.filter(|_| area.is_some()) else {
            self.thumb = None;
            self.preview_failed = None;
            self.set_preview_ready(ctx, false);
            return;
        };
        if self.thumb.as_ref().is_some_and(|(cur, _)| *cur != id) {
            self.thumb = None;
            self.preview_dest = None;
        }
        if self.thumb.is_none() && self.preview_failed != Some(id) {
            let t0 = Instant::now();
            let reg = find_window("Glide")
                .ok_or_else(|| "окно панели не найдено".to_string())
                .and_then(|dest| Thumbnail::register(dest, id).map_err(|e| e.to_string()));
            match reg {
                Ok(t) => {
                    let size = t.source_size();
                    self.log(|| {
                        format!(
                            "preview pid={pid} src={size:?} register_ms={:.2}",
                            t0.elapsed().as_secs_f64() * 1e3
                        )
                    });
                    if size.is_some_and(|(w, h)| w > 0 && h > 0) {
                        self.thumb = Some((id, t));
                    } else {
                        self.preview_failed = Some(id); // свёрнуто/нулевой размер → placeholder
                    }
                }
                Err(e) => {
                    self.log(|| format!("preview pid={pid} error: {e}"));
                    self.preview_failed = Some(id);
                }
            }
        }
        let ppp = ctx.pixels_per_point();
        let ready = match (&self.thumb, area) {
            (Some((_, t)), Some(a)) => {
                let px = PxRect {
                    left: (a.min.x * ppp).round() as i32,
                    top: (a.min.y * ppp).round() as i32,
                    right: (a.max.x * ppp).round() as i32,
                    bottom: (a.max.y * ppp).round() as i32,
                };
                match t.source_size().and_then(|(w, h)| fit_rect(w, h, px, 1.0)) {
                    Some(dest) => {
                        let alpha = (self.opacity() * 255.0).round() as u8;
                        if self.preview_dest != Some(dest) || self.opacity() < 1.0 {
                            let _ = t.update(dest, alpha, true);
                            self.preview_dest = Some(dest);
                        }
                        true
                    }
                    None => false,
                }
            }
            _ => false,
        };
        self.set_preview_ready(ctx, ready);
    }

    fn set_preview_ready(&mut self, ctx: &egui::Context, ready: bool) {
        if self.preview_ready != ready {
            self.preview_ready = ready;
            ctx.request_repaint(); // перерисовать placeholder
        }
    }

    fn finish_opening(&mut self) {
        self.appear_started = None;
        if self.switcher.state() == State::Opening {
            self.switcher.transition_done();
        }
    }

    fn start_closing(&mut self, ctx: &egui::Context) {
        self.appear_started = None;
        if self.timings.disappear.is_zero() || self.switcher.windows().is_empty() {
            self.finish_closing(ctx);
        } else {
            self.closing_started = Some(Instant::now());
        }
    }

    fn finish_closing(&mut self, ctx: &egui::Context) {
        self.closing_started = None;
        self.hide_window(ctx);
        self.switcher.transition_done();
    }

    /// Непрозрачность панели по фазе анимации появления/исчезновения.
    fn opacity(&self) -> f32 {
        if let Some(t) = self.appear_started {
            ease_out(progress(t.elapsed(), self.timings.appear))
        } else if let Some(t) = self.closing_started {
            1.0 - ease_out(progress(t.elapsed(), self.timings.disappear))
        } else {
            1.0
        }
    }

    fn resize_and_center(&mut self, ctx: &egui::Context) {
        let ppp = ctx.pixels_per_point();
        let work = active_monitor_work_area().map(|(l, t, r, b)| {
            (
                l as f32 / ppp,
                t as f32 / ppp,
                r as f32 / ppp,
                b as f32 / ppp,
            )
        });
        let (l, t, r, b) = work.unwrap_or((0.0, 0.0, 1280.0, 720.0));
        let n = self.switcher.windows().len();
        let size = panel_size(n, &self.metrics, (r - l) * 0.9);
        let pos = Pos2::new(l + ((r - l) - size.x) / 2.0, t + ((b - t) - size.y) / 2.0);
        ctx.send_viewport_cmd(ViewportCommand::InnerSize(size));
        ctx.send_viewport_cmd(ViewportCommand::OuterPosition(pos));
        self.log(|| format!("ppp={ppp} work={work:?} size={size:?} pos={pos:?}"));
        self.shown_count = n;
    }

    fn show_window(&mut self, ctx: &egui::Context) {
        self.resize_and_center(ctx);
        self.seen_focus = false;
        self.last_refresh = Instant::now();
        if !self.held_mode {
            ctx.send_viewport_cmd(ViewportCommand::Focus);
        }
    }

    /// «Скрытие» — окно 1×1 за пределами экрана. `Visible(false)` не годится: скрытое окно
    /// не получает перерисовки, и хоткей не смог бы разбудить UI-поток.
    fn hide_window(&mut self, ctx: &egui::Context) {
        ctx.send_viewport_cmd(ViewportCommand::InnerSize(Vec2::splat(1.0)));
        ctx.send_viewport_cmd(ViewportCommand::OuterPosition(PARKING));
        self.shown_count = 0;
    }

    /// Включает/выключает системный blur по настройкам и состоянию системы. Любая неудача
    /// (старая Windows, выключена прозрачность) — непрозрачный фон (fallback из ТЗ).
    fn update_backdrop(&mut self) {
        let want = self.blur_wanted && transparency_enabled();
        let Some(hwnd) = find_window("Glide") else {
            self.backdrop_active = false;
            return;
        };
        let dark = self.theme != ThemeTokens::LIGHT;
        let applied = set_backdrop(hwnd, want, dark);
        if let Err(e) = &applied {
            if want {
                self.log(|| format!("{e}; используется непрозрачный фон"));
            }
        }
        self.backdrop_active = want && applied.is_ok();
        if !self.backdrop_active {
            set_rounded_region(hwnd, None);
            self.region_size = None;
        }
        self.log(|| format!("backdrop_active={}", self.backdrop_active));
    }

    /// Держит скруглённый регион окна в соответствии с его размером (нужен, пока включён blur).
    fn sync_region(&mut self, ctx: &egui::Context) {
        if !self.backdrop_active {
            return;
        }
        let ppp = ctx.pixels_per_point();
        let size = ctx.input(|i| i.screen_rect().size());
        let px = ((size.x * ppp).round() as i32, (size.y * ppp).round() as i32);
        if self.region_size == Some(px) || px.0 < 8 {
            return;
        }
        if let Some(hwnd) = find_window("Glide") {
            let radius = (f32::from(self.metrics.radius) * ppp).round() as i32;
            set_rounded_region(hwnd, Some((px.0, px.1, radius)));
            self.region_size = Some(px);
        }
    }

    /// Фон панели: с blur — полупрозрачный, без него — непрозрачный (контраст гарантирован).
    fn background_alpha(&self) -> u8 {
        if self.backdrop_active {
            150
        } else {
            255
        }
    }

    fn is_active(&self) -> bool {
        self.switcher.selected_index().is_some()
    }
}

impl eframe::App for App {
    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        [0.0; 4] // прозрачный фон окна: скругления рисует сама панель
    }

    fn raw_input_hook(&mut self, _ctx: &egui::Context, raw_input: &mut egui::RawInput) {
        if self.is_active() {
            self.pending_keys.extend(keyboard_events(&raw_input.events));
        }
    }

    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.handle_tray(ctx);
        self.collect_icons(ctx);
        self.sync_region(ctx);

        for ev in std::mem::take(&mut self.deferred) {
            self.dispatch(ctx, ev);
        }
        let mut opened_now = false;
        while let Ok((ev, at)) = self.rx.try_recv() {
            if matches!(ev, InputEvent::Open | InputEvent::OpenHeld) && !self.is_active() {
                self.held_mode = ev == InputEvent::OpenHeld;
                self.open_started = Some(at);
                opened_now = true;
            }
            if opened_now && (ev == InputEvent::Commit || !self.deferred.is_empty()) {
                self.deferred.push(ev);
                ctx.request_repaint();
                continue;
            }
            self.dispatch(ctx, ev);
        }

        for ev in std::mem::take(&mut self.pending_keys) {
            self.dispatch(ctx, ev);
        }

        if self.is_active() {
            // Потеря фокуса (клик в другое окно) отменяет выбор.
            if ctx.input(|i| i.focused) {
                self.seen_focus = true;
            } else if self.seen_focus {
                self.dispatch(ctx, InputEvent::Cancel);
            }
        }

        if let Some(t) = self.appear_started {
            if t.elapsed() >= self.timings.appear {
                self.finish_opening();
            }
        }
        if let Some(t) = self.closing_started {
            if t.elapsed() >= self.timings.disappear {
                self.finish_closing(ctx);
            }
        }
        if self.appear_started.is_some() || self.closing_started.is_some() {
            ctx.request_repaint(); // кадры идут только пока длится анимация
        }

        if self.is_active() {
            if self.last_refresh.elapsed() >= REFRESH_EVERY {
                self.last_refresh = Instant::now();
                let fresh = self.registry.refresh();
                let outcome = self.switcher.update_windows(fresh);
                self.apply(ctx, outcome);
            }
            ctx.request_repaint_after(REFRESH_EVERY);
        }

        if self.switcher.state() == State::Closed {
            // Нечего показывать: полностью прозрачный кадр.
            self.open_started = None;
            egui::CentralPanel::default()
                .frame(egui::Frame::NONE)
                .show(ctx, |_| {});
            return;
        }
        let icons: HashMap<IconKey, egui::TextureId> = self
            .switcher
            .windows()
            .iter()
            .filter_map(|w| {
                let key = w.icon_key;
                self.icon_cache.get(&key).map(|t| (key, t.id()))
            })
            .collect();
        let action = {
            let model = RenderModel::from_switcher(&self.switcher);
            let style = PanelStyle {
                metrics: self.metrics,
                theme: self.theme,
                background_alpha: self.background_alpha(),
                opacity: self.opacity(),
                select_secs: self.timings.select.as_secs_f32(),
                preview_ready: self.preview_ready,
            };
            show_panel(ctx, &model, &style, &icons)
        };
        self.sync_preview(ctx, action.preview_rect);
        if let Some(t) = self.open_started.take() {
            // Конец кадра с панелью — приближение к «панель на экране» (до present).
            self.log(|| format!("open_latency_ms={:.1}", t.elapsed().as_secs_f64() * 1e3));
        }
        match action.action {
            Some(UserAction::Click(i)) => {
                let outcome = self.switcher.select(i);
                self.apply(ctx, outcome);
                self.dispatch(ctx, InputEvent::Commit);
            }
            Some(UserAction::Input(ev)) => self.dispatch(ctx, ev),
            None => {}
        }
    }
}

/// Переменные окружения имеют приоритет над config.toml (замеры, отладка).
fn env_or<T>(name: &str, parse: impl FnOnce(&str) -> Option<T>) -> Option<T> {
    std::env::var(name).ok().and_then(|v| parse(&v))
}

fn start_alt_tab(tx: &Sender<InputEvent>) -> Option<AltTabHook> {
    AltTabHook::spawn(tx.clone())
        .map_err(|e| dialog::warn(format!("Не удалось включить Alt+Tab: {e}")))
        .ok()
}

fn hotkey_problem(e: &glide_win32::HotkeyError) -> String {
    format!(
        "{e}.\n\nВыберите другую комбинацию: значок Glide в трее → «Открыть настройки», \
         измените hotkey, сохраните файл и нажмите «Перезапустить»."
    )
}

fn main() {
    let Some(config_dir) = glide_config::config_dir() else {
        dialog::warn_blocking(
            "Не удалось определить папку настроек: переменная APPDATA не задана.",
        );
        std::process::exit(1);
    };
    if std::env::var_os("GLIDE_CONFIG_DIR").is_none() {
        if let Err(e) = glide_config::migrate_legacy(&config_dir) {
            dialog::warn(format!("Не удалось перенести настройки из AeroSwitch: {e}"));
        }
    }
    let loaded = glide_config::load(&config_dir);
    if let Some(warning) = loaded.warning {
        dialog::warn(warning);
    }
    let config = loaded.config;
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size(Vec2::splat(1.0))
            .with_position(PARKING)
            .with_decorations(false)
            .with_transparent(true)
            .with_always_on_top()
            .with_taskbar(false)
            .with_resizable(false),
        ..Default::default()
    };
    let result = eframe::run_native(
        "Glide",
        options,
        Box::new(move |cc| Ok(Box::new(App::new(cc, config_dir, config)?))),
    );
    if let Err(e) = result {
        dialog::warn_blocking(&format!("Ошибка запуска Glide: {e}"));
        std::process::exit(1);
    }
}
