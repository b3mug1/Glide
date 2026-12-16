//! Перехват Alt+Tab низкоуровневым хуком клавиатуры (FR-14, включается настройкой `alt_tab`).
//! Хук живёт на своём потоке с message loop; Drop снимает его, и Alt+Tab снова системный.

use std::cell::RefCell;
use std::sync::mpsc::{self, Sender};
use std::thread::{self, JoinHandle};

use glide_core::alt_tab::{AltTab, Mods};
use glide_core::InputEvent;
use windows::Win32::Foundation::{LPARAM, LRESULT, WPARAM};
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYBD_EVENT_FLAGS,
    KEYEVENTF_KEYUP, VIRTUAL_KEY, VK_CONTROL, VK_LWIN, VK_RWIN, VK_SHIFT,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, GetMessageW, PeekMessageW, PostThreadMessageW, SetWindowsHookExW,
    UnhookWindowsHookEx, KBDLLHOOKSTRUCT, LLKHF_ALTDOWN, LLKHF_UP, MSG, PM_NOREMOVE,
    WH_KEYBOARD_LL, WM_APP, WM_QUIT,
};

/// Просьба потоку хука нажать клавишу-маску (из самого колбэка SendInput не вызываем).
const WM_MASK: u32 = WM_APP + 1;
/// Неназначенный виртуальный код. Без него отпускание Alt после скрытого Tab
/// выглядит для приложения как одиночный Alt и открывает его меню.
const MASK_VK: u16 = 0xE8;

struct Ctx {
    logic: AltTab,
    tx: Sender<InputEvent>,
    thread_id: u32,
}

thread_local! {
    static CTX: RefCell<Option<Ctx>> = const { RefCell::new(None) };
}

fn pressed(vk: VIRTUAL_KEY) -> bool {
    // SAFETY: функция без указателей.
    unsafe { GetAsyncKeyState(i32::from(vk.0)) < 0 }
}

unsafe extern "system" fn proc(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code >= 0 {
        // SAFETY: для WH_KEYBOARD_LL при code >= 0 lparam указывает на KBDLLHOOKSTRUCT.
        let info = unsafe { &*(lparam.0 as *const KBDLLHOOKSTRUCT) };
        if info.vkCode != u32::from(MASK_VK) {
            let mods = Mods {
                alt: info.flags.contains(LLKHF_ALTDOWN),
                shift: pressed(VK_SHIFT),
                ctrl: pressed(VK_CONTROL),
                win: pressed(VK_LWIN) || pressed(VK_RWIN),
            };
            let swallow = CTX.with_borrow_mut(|ctx| {
                let Some(ctx) = ctx.as_mut() else {
                    return false;
                };
                let d = ctx
                    .logic
                    .key(info.vkCode, !info.flags.contains(LLKHF_UP), mods);
                // Маска при открытии гасит меню приложения, при Commit — даёт процессу право
                // вывести выбранное окно на передний план.
                if matches!(
                    d.events.first(),
                    Some(InputEvent::OpenHeld | InputEvent::Commit)
                ) {
                    // SAFETY: сообщение своему же потоку.
                    let _ =
                        unsafe { PostThreadMessageW(ctx.thread_id, WM_MASK, WPARAM(0), LPARAM(0)) };
                }
                for &ev in d.events {
                    let _ = ctx.tx.send(ev);
                }
                d.swallow
            });
            if swallow {
                return LRESULT(1);
            }
        }
    }
    // SAFETY: передача события дальше по цепочке хуков.
    unsafe { CallNextHookEx(None, code, wparam, lparam) }
}

fn tap_mask_key() {
    let key = |flags: KEYBD_EVENT_FLAGS| INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: VIRTUAL_KEY(MASK_VK),
                dwFlags: flags,
                ..Default::default()
            },
        },
    };
    // SAFETY: массив корректно заполненных INPUT.
    unsafe {
        SendInput(
            &[key(KEYBD_EVENT_FLAGS(0)), key(KEYEVENTF_KEYUP)],
            size_of::<INPUT>() as i32,
        );
    }
}

pub struct AltTabHook {
    thread_id: u32,
    handle: Option<JoinHandle<()>>,
}

impl AltTabHook {
    pub fn spawn(tx: Sender<InputEvent>) -> Result<Self, String> {
        let (ready_tx, ready_rx) = mpsc::channel::<Result<u32, String>>();
        let handle = thread::Builder::new()
            .name("glide-alt-tab".into())
            .spawn(move || run(tx, ready_tx))
            .map_err(|e| e.to_string())?;
        match ready_rx.recv() {
            Ok(Ok(thread_id)) => Ok(Self {
                thread_id,
                handle: Some(handle),
            }),
            Ok(Err(e)) => Err(e),
            Err(_) => Err("поток перехвата Alt+Tab не запустился".into()),
        }
    }
}

fn run(tx: Sender<InputEvent>, ready: Sender<Result<u32, String>>) {
    // SAFETY: стандартный message loop; хук ставится и снимается на этом же потоке.
    unsafe {
        let mut msg = MSG::default();
        let _ = PeekMessageW(&mut msg, None, 0, 0, PM_NOREMOVE);
        let thread_id = GetCurrentThreadId();
        CTX.set(Some(Ctx {
            logic: AltTab::default(),
            tx,
            thread_id,
        }));
        let hook = match SetWindowsHookExW(WH_KEYBOARD_LL, Some(proc), None, 0) {
            Ok(h) => h,
            Err(e) => {
                let _ = ready.send(Err(e.to_string()));
                return;
            }
        };
        if ready.send(Ok(thread_id)).is_ok() {
            while GetMessageW(&mut msg, None, 0, 0).0 > 0 {
                if msg.message == WM_MASK {
                    tap_mask_key();
                }
            }
        }
        let _ = UnhookWindowsHookEx(hook);
    }
}

impl Drop for AltTabHook {
    fn drop(&mut self) {
        // SAFETY: отправка WM_QUIT потоку с живой очередью сообщений.
        unsafe {
            let _ = PostThreadMessageW(self.thread_id, WM_QUIT, WPARAM(0), LPARAM(0));
        }
        if let Some(h) = self.handle.take() {
            let _ = h.join();
        }
    }
}
