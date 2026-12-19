//! Windows 原生窗口：关闭拉伸时抑制边缘命中。
//!
//! 标题栏拖动 / 双击最大化已经移到 Slint 层（MyWindow.slint 标题栏里的
//! TouchArea 拖动层），这样标题栏在 Slint 的层级里位于普通控件之下，
//! 放在标题栏上的按钮可以正常交互。
//!
//! 原生这边只保留一件事：当 `enable-resize = false` 时，把 DefWindowProc
//! 给出的边缘缩放命中码（HTLEFT..HTBOTTOMRIGHT）改回 HTCLIENT，让边缘不可拖。

use std::cell::Cell;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::UI::Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass};
use windows::Win32::UI::WindowsAndMessaging::{HTCLIENT, WM_NCDESTROY, WM_NCHITTEST};

/// 子类化过程的唯一 ID，避免和别家（Slint 自己也会子类化）冲突。
const SUBCLASS_ID: usize = 0xF2_0A11;

/// 窗口边缘的命中代码（HTLEFT..HTBOTTOMRIGHT）。
fn is_resize_code(code: isize) -> bool {
    (10..=17).contains(&code)
}

thread_local! {
    static ENABLE_RESIZE: Cell<bool> = const { Cell::new(true) };
    static INSTALLED: Cell<bool> = const { Cell::new(false) };
}

/// 是否允许拖边缘缩放。Slint 侧 enable-resize 变化时调用。
pub fn set_resize_enabled(enabled: bool) {
    ENABLE_RESIZE.with(|e| e.set(enabled));
}

/// 给窗口挂上子类化过程。窗口创建之后调用一次即可（内部做了去重）。
pub fn install(hwnd: HWND) {
    if INSTALLED.with(|i| i.replace(true)) {
        return;
    }
    unsafe {
        let _ = SetWindowSubclass(hwnd, Some(subclass_proc), SUBCLASS_ID, 0);
    }
}

unsafe extern "system" fn subclass_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
    _id: usize,
    _data: usize,
) -> LRESULT {
    unsafe {
        match msg {
            WM_NCHITTEST => {
                let result = DefSubclassProc(hwnd, msg, wparam, lparam);
                if !ENABLE_RESIZE.with(|e| e.get()) && is_resize_code(result.0) {
                    return LRESULT(HTCLIENT as isize);
                }
                result
            }

            WM_NCDESTROY => {
                let result = DefSubclassProc(hwnd, msg, wparam, lparam);
                let _ = RemoveWindowSubclass(hwnd, Some(subclass_proc), SUBCLASS_ID);
                INSTALLED.with(|i| i.set(false));
                result
            }

            _ => DefSubclassProc(hwnd, msg, wparam, lparam),
        }
    }
}
