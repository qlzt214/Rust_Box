//! 全局键盘事件监听（仅 Windows）。
//!
//! 用法：
//! ```ignore
//! // 第一个参数为 true 时阻塞当前线程；为 false 时内部起线程后立即返回
//! Key_sound::run(false, move |event| {
//!     println!("{event}");
//! });
//! ```
//!
//! 事件格式：
//! - 按键按下：`DD: <键名>`
//! - 按键抬起：`UP: <键名>`
//! - 组合键：`ZH: <键名1>+<键名2>+...`
//!
//! 说明：
//! - `run(true, ...)` 会安装 Windows 低级键盘钩子并运行消息循环，阻塞调用线程。
//! - `run(false, ...)` 会在新线程里安装钩子并运行消息循环，调用立即返回；
//!   此时需要保证进程继续存活（例如 Slint 的 `ui.run()`），否则进程退出后监听也会停止。
//! - 回调在监听线程中执行；`false` 模式下不要直接在回调里操作 Slint UI，
//!   请用 `slint::invoke_from_event_loop` 回到 UI 线程。
//! - 回调里不要做耗时操作，否则会拖慢系统的键盘输入。
//! - 在 Slint 中请在创建窗口之后再调用 `run`：winit 会注册键盘 Raw Input，
//!   而 Windows 会因此跳过同进程的低级键盘钩子；本模块会注销该 Raw Input 注册。

use std::sync::{Mutex, OnceLock};

use windows::Win32::Foundation::{HINSTANCE, HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::UI::Input::{RAWINPUTDEVICE, RIDEV_REMOVE, RegisterRawInputDevices};
use windows::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, DispatchMessageW, GetMessageW, SetWindowsHookExW, TranslateMessage,
    UnhookWindowsHookEx, HC_ACTION, HHOOK, KBDLLHOOKSTRUCT, MSG, WH_KEYBOARD_LL, WM_KEYDOWN,
    WM_KEYUP, WM_SYSKEYDOWN, WM_SYSKEYUP,
};

type Callback = Box<dyn FnMut(String) + Send + 'static>;

static CALLBACK: OnceLock<Mutex<Option<Callback>>> = OnceLock::new();
static PRESSED: Mutex<Vec<u32>> = Mutex::new(Vec::new());

/// 开始监听全局键盘事件。
///
/// - `block == true`：阻塞当前线程，直到消息循环退出。
/// - `block == false`：在单独线程中监听，本函数立即返回。
pub fn run<F>(block: bool, callback: F)
where
    F: FnMut(String) + Send + 'static,
{
    if block {
        run_blocking(callback);
    } else {
        std::thread::spawn(move || run_blocking(callback));
    }
}

fn run_blocking<F>(callback: F)
where
    F: FnMut(String) + Send + 'static,
{
    let slot = CALLBACK.get_or_init(|| Mutex::new(None));
    *slot.lock().unwrap_or_else(|e| e.into_inner()) = Some(Box::new(callback));

    unregister_raw_keyboard();

    let hook = unsafe {
        SetWindowsHookExW(WH_KEYBOARD_LL, Some(keyboard_proc), None::<&HINSTANCE>, 0)
            .expect("Key_sound: SetWindowsHookExW failed")
    };

    let mut msg = MSG::default();
    loop {
        // 低级键盘钩子依赖消息循环；GetMessageW 会在这里等待消息并触发钩子回调。
        let result = unsafe { GetMessageW(&mut msg, None::<&HWND>, 0, 0) };
        if result.0 <= 0 {
            break;
        }
        unsafe {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }

    let _ = unsafe { UnhookWindowsHookEx(hook) };
}

unsafe extern "system" fn keyboard_proc(
    n_code: i32,
    w_param: WPARAM,
    l_param: LPARAM,
) -> LRESULT {
    if n_code == HC_ACTION as i32 {
        let info = unsafe { &*(l_param.0 as *const KBDLLHOOKSTRUCT) };
        let message = w_param.0 as u32;
        let is_down = message == WM_KEYDOWN || message == WM_SYSKEYDOWN;
        let is_up = message == WM_KEYUP || message == WM_SYSKEYUP;

        if is_down || is_up {
            if let Some(event) = build_event(info.vkCode, is_down) {
                dispatch(event);
            }
        }
    }

    unsafe { CallNextHookEx(None::<&HHOOK>, n_code, w_param, l_param) }
}

fn build_event(vk: u32, is_down: bool) -> Option<String> {
    let mut pressed = PRESSED.lock().unwrap_or_else(|e| e.into_inner());

    if is_down {
        if pressed.contains(&vk) {
            // 按住不放时系统会重复发送 keydown，这里忽略，避免重复触发。
            return None;
        }

        pressed.push(vk);
        if pressed.len() == 1 {
            Some(format!("DD: {}", key_name(vk)))
        } else {
            Some(format!("ZH: {}", combo_name(&pressed)))
        }
    } else {
        pressed.retain(|&key| key != vk);
        Some(format!("UP: {}", key_name(vk)))
    }
}

/// 取消本进程的键盘 Raw Input 注册。
///
/// winit（Slint 的窗口后端）创建事件循环时会为键盘注册 Raw Input。
/// Windows 在这种情况下会跳过同一进程的 WH_KEYBOARD_LL 钩子，
/// 表现为本程序的窗口获得焦点后监听不到按键。
/// 这里注销键盘的 Raw Input，让低级键盘钩子恢复正常；鼠标的 Raw Input 不受影响。
fn unregister_raw_keyboard() {
    let device = RAWINPUTDEVICE {
        usUsagePage: 1, // HID_USAGE_PAGE_GENERIC
        usUsage: 6,     // HID_USAGE_GENERIC_KEYBOARD
        dwFlags: RIDEV_REMOVE,
        hwndTarget: HWND::default(),
    };

    unsafe {
        let _ = RegisterRawInputDevices(&[device], std::mem::size_of::<RAWINPUTDEVICE>() as u32);
    }
}

fn dispatch(event: String) {
    let Some(slot) = CALLBACK.get() else {
        return;
    };

    let mut guard = slot.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(callback) = guard.as_mut() {
        callback(event);
    }
}

/// 组合键中的修饰键按 Ctrl、Alt、Shift、Win 的固定顺序排在前面，
/// 其余键按按下顺序排列；同名的左右修饰键只保留一个。
fn combo_name(pressed: &[u32]) -> String {
    let mut parts: Vec<(u8, usize, String)> = pressed
        .iter()
        .enumerate()
        .map(|(index, &vk)| {
            let name = key_name(vk);
            let rank = match name.as_str() {
                "Ctrl" => 0,
                "Alt" => 1,
                "Shift" => 2,
                "Win" => 3,
                _ => 4,
            };
            (rank, index, name)
        })
        .collect();

    parts.sort_by_key(|(rank, index, _)| (*rank, *index));

    let mut names: Vec<String> = Vec::new();
    for (_, _, name) in parts {
        if !names.contains(&name) {
            names.push(name);
        }
    }

    names.join("+")
}

fn key_name(vk: u32) -> String {
    match vk {
        0x03 => "Cancel".into(),
        0x08 => "Backspace".into(),
        0x09 => "Tab".into(),
        0x0C => "Clear".into(),
        0x0D => "Enter".into(),
        0x10 | 0xA0 | 0xA1 => "Shift".into(),
        0x11 | 0xA2 | 0xA3 => "Ctrl".into(),
        0x12 | 0xA4 | 0xA5 => "Alt".into(),
        0x13 => "Pause".into(),
        0x14 => "CapsLock".into(),
        0x1B => "Esc".into(),
        0x20 => "Space".into(),
        0x21 => "PageUp".into(),
        0x22 => "PageDown".into(),
        0x23 => "End".into(),
        0x24 => "Home".into(),
        0x25 => "Left".into(),
        0x26 => "Up".into(),
        0x27 => "Right".into(),
        0x28 => "Down".into(),
        0x2C => "PrintScreen".into(),
        0x2D => "Insert".into(),
        0x2E => "Delete".into(),
        0x5B | 0x5C => "Win".into(),
        0x5D => "Menu".into(),
        0x6A => "NumpadMultiply".into(),
        0x6B => "NumpadAdd".into(),
        0x6D => "NumpadSubtract".into(),
        0x6E => "NumpadDecimal".into(),
        0x6F => "NumpadDivide".into(),
        0x90 => "NumLock".into(),
        0x91 => "ScrollLock".into(),
        0xA6 => "BrowserBack".into(),
        0xA7 => "BrowserForward".into(),
        0xA8 => "BrowserRefresh".into(),
        0xA9 => "BrowserStop".into(),
        0xAA => "BrowserSearch".into(),
        0xAB => "BrowserFavorites".into(),
        0xAC => "BrowserHome".into(),
        0xAD => "VolumeMute".into(),
        0xAE => "VolumeDown".into(),
        0xAF => "VolumeUp".into(),
        0xB0 => "MediaNextTrack".into(),
        0xB1 => "MediaPrevTrack".into(),
        0xB2 => "MediaStop".into(),
        0xB3 => "MediaPlayPause".into(),
        0xBA => "Semicolon".into(),
        0xBB => "Equal".into(),
        0xBC => "Comma".into(),
        0xBD => "Minus".into(),
        0xBE => "Period".into(),
        0xBF => "Slash".into(),
        0xC0 => "Backquote".into(),
        0xDB => "BracketLeft".into(),
        0xDC => "Backslash".into(),
        0xDD => "BracketRight".into(),
        0xDE => "Quote".into(),
        0xE2 => "Oem102".into(),
        0x30..=0x39 | 0x41..=0x5A => char::from_u32(vk).unwrap().to_string(),
        0x60..=0x69 => format!("Numpad{}", vk - 0x60),
        0x70..=0x87 => format!("F{}", vk - 0x70 + 1),
        _ => format!("VK_{vk:02X}"),
    }
}
