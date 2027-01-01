//! Windows 原生窗口：
//! 1. 关闭拉伸时抑制边缘命中（WM_NCHITTEST）；
//! 2. 窗口被拖动 / 系统移动时，把新位置实时同步回 WindowStyle.x / y（WM_MOVE）。
//!
//! 标题栏拖动 / 双击最大化已经移到 Slint 层（MyWindow.slint 标题栏里的
//! TouchArea 拖动层），这样标题栏在 Slint 的层级里位于普通控件之下，
//! 放在标题栏上的按钮可以正常交互。

use crate::{MainWindow, WindowStyle};
use slint::ComponentHandle;
use std::cell::{Cell, RefCell};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::UI::Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass};
use windows::Win32::UI::WindowsAndMessaging::{
    GetWindowRect, HTCLIENT, WM_MOVE, WM_NCDESTROY, WM_NCHITTEST,
};

/// 子类化过程的唯一 ID，避免和别家（Slint 自己也会子类化）冲突。
const SUBCLASS_ID: usize = 0xF2_0A11;

/// 窗口边缘的命中代码（HTLEFT..HTBOTTOMRIGHT）。
fn is_resize_code(code: isize) -> bool {
    (10..=17).contains(&code)
}

thread_local! {
    static ENABLE_RESIZE: Cell<bool> = const { Cell::new(true) };
    static INSTALLED: Cell<bool> = const { Cell::new(false) };
    /// 窗口移动时同步回 x/y 需要访问 Slint 的 WindowStyle。
    static MAIN_WINDOW: RefCell<Option<slint::Weak<MainWindow>>> = const { RefCell::new(None) };
}

/// 是否允许拖边缘缩放。Slint 侧 enable-resize 变化时调用。
pub fn set_resize_enabled(enabled: bool) {
    ENABLE_RESIZE.with(|e| e.set(enabled));
}

/// 给窗口挂上子类化过程，并记录用于位置同步的 Slint 窗口。
/// 窗口创建 / 重建之后调用（内部做了去重）。
pub fn install(hwnd: HWND, window: slint::Weak<MainWindow>) {
    MAIN_WINDOW.with(|w| *w.borrow_mut() = Some(window));
    if INSTALLED.with(|i| i.replace(true)) {
        return;
    }
    unsafe {
        let _ = SetWindowSubclass(hwnd, Some(subclass_proc), SUBCLASS_ID, 0);
    }
}

/// WM_MOVE 时把原生窗口位置换算成逻辑像素同步回 WindowStyle.x / y。
fn sync_position_to_style(hwnd: HWND) {
    let Some(ui) = MAIN_WINDOW.with(|w| w.borrow().as_ref().and_then(|w| w.upgrade())) else {
        return;
    };
    let mut rect = RECT::default();
    if unsafe { GetWindowRect(hwnd, &mut rect) }.is_err() {
        return;
    }
    let scale = ui.window().scale_factor();
    if scale <= 0.0 {
        return;
    }
    let x = rect.left as f32 / scale;
    let y = rect.top as f32 / scale;
    let style = ui.global::<WindowStyle>();
    if (style.get_x() - x).abs() > 0.25 {
        style.set_x(x);
    }
    if (style.get_y() - y).abs() > 0.25 {
        style.set_y(y);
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

            WM_MOVE => {
                let result = DefSubclassProc(hwnd, msg, wparam, lparam);
                sync_position_to_style(hwnd);
                result
            }

            WM_NCDESTROY => {
                let result = DefSubclassProc(hwnd, msg, wparam, lparam);
                let _ = RemoveWindowSubclass(hwnd, Some(subclass_proc), SUBCLASS_ID);
                INSTALLED.with(|i| i.set(false));
                MAIN_WINDOW.with(|w| w.borrow_mut().take());
                result
            }

            _ => DefSubclassProc(hwnd, msg, wparam, lparam),
        }
    }
}
