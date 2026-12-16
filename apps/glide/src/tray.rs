//! Иконка в трее (FR-13): настройки, пауза, перезапуск, выход.
//! Создаётся в UI-потоке (его message loop обслуживает меню); выбор пункта приходит через канал.

use std::sync::mpsc::{self, Receiver};

use eframe::egui;
use tray_icon::menu::{CheckMenuItem, Menu, MenuEvent, MenuItem, PredefinedMenuItem};
use tray_icon::{Icon, TrayIcon, TrayIconBuilder};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TrayAction {
    Settings,
    Pause,
    Restart,
    Quit,
}

const ACTIONS: [(&str, TrayAction); 4] = [
    ("settings", TrayAction::Settings),
    ("pause", TrayAction::Pause),
    ("restart", TrayAction::Restart),
    ("quit", TrayAction::Quit),
];

pub struct Tray {
    _icon: TrayIcon,
    pause: CheckMenuItem,
    pub actions: Receiver<TrayAction>,
}

impl Tray {
    pub fn new(ctx: &egui::Context) -> Result<Self, Box<dyn std::error::Error + Send + Sync>> {
        let settings = MenuItem::with_id("settings", "Открыть настройки", true, None);
        let pause = CheckMenuItem::with_id("pause", "Пауза", true, false, None);
        let restart = MenuItem::with_id("restart", "Перезапустить", true, None);
        let quit = MenuItem::with_id("quit", "Выход", true, None);
        let menu = Menu::with_items(&[
            &settings,
            &pause,
            &restart,
            &PredefinedMenuItem::separator(),
            &quit,
        ])?;

        let (tx, rx) = mpsc::channel();
        let ctx = ctx.clone();
        MenuEvent::set_event_handler(Some(std::sync::Arc::new(move |event: MenuEvent| {
            if let Some((_, action)) = ACTIONS.iter().find(|(id, _)| event.id == *id) {
                let _ = tx.send(*action);
                ctx.request_repaint();
            }
        })));

        let icon = TrayIconBuilder::new()
            .with_tooltip("Glide")
            .with_icon(Icon::from_rgba(icon_rgba(), SIZE, SIZE)?)
            .with_menu(Box::new(menu))
            .build()?;
        Ok(Self {
            _icon: icon,
            pause,
            actions: rx,
        })
    }

    pub fn set_paused(&self, paused: bool) {
        self.pause.set_checked(paused);
    }
}

const SIZE: u32 = 32;

/// Логотип 32×32, RGBA (assets/tray.rgba).
fn icon_rgba() -> Vec<u8> {
    include_bytes!("../../../assets/tray.rgba").to_vec()
}
