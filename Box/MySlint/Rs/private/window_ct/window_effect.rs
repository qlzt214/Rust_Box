//! Windows：给无边框窗口加「透明 + 模糊 + 圆角」。
//!
//! 材质由 Slint 侧的 `WindowStyle.backdrop`（枚举）决定，Rust 只负责把它翻译成
//! DWM 调用：
//!   * Windows 11 22H2+ : DwmSetWindowAttribute(DWMWA_SYSTEMBACKDROP_TYPE)
//!   * Windows 10 1803+ / 更早 : SetWindowCompositionAttribute(ACCENT_*)
//!
//! 透明本身不在这里处理：Slint 的 `background: transparent` 已经让 winit 在创建
//! 窗口时调用 DwmEnableBlurBehindWindow 打开了逐像素透明。

use crate::Backdrop;
use windows::Win32::Foundation::HWND;
use windows::Win32::Graphics::Dwm::{
    DwmSetWindowAttribute, DWMWA_SYSTEMBACKDROP_TYPE, DWMWA_USE_IMMERSIVE_DARK_MODE,
    DWMWA_WINDOW_CORNER_PREFERENCE,
};

// DWM_SYSTEMBACKDROP_TYPE
const DWMSBT_NONE: i32 = 1;
const DWMSBT_MAINWINDOW: i32 = 2; // Mica
const DWMSBT_TRANSIENTWINDOW: i32 = 3; // Acrylic
const DWMSBT_TABBEDWINDOW: i32 = 4; // Tabbed

// DWMWA_WINDOW_CORNER_PREFERENCE
const DWMWCP_ROUND: i32 = 2;

/// 亚克力底色 0xAABBGGRR（只有 Win10 的 accent 路径用得到，Win11 的色调由 DWM 决定）
const ACRYLIC_TINT: u32 = 0x99202024;

/// 对已经创建好的原生窗口应用视觉效果。必须在窗口创建之后调用一次。
pub fn apply(hwnd: HWND, backdrop: Backdrop) {
    unsafe {
        // 注意：不要调用 DwmExtendFrameIntoClientArea(-1)。
        // 它会把 DWM 的“边框/标题栏”连同标题栏按钮一起铺进客户区，
        // 画在 Slint 内容下面 —— 半透明时就会透出 ─ □ ✕。

        // Win11 圆角。半径由系统决定（约 8px），fz.slint 的 corner-radius 默认也是 8px。
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_WINDOW_CORNER_PREFERENCE,
            &DWMWCP_ROUND as *const i32 as *const _,
            std::mem::size_of::<i32>() as u32,
        );

        // 深色材质，避免浅色主题下出现白色边框
        let dark = windows::Win32::Foundation::BOOL::from(true);
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_USE_IMMERSIVE_DARK_MODE,
            &dark as *const windows::Win32::Foundation::BOOL as *const _,
            std::mem::size_of::<windows::Win32::Foundation::BOOL>() as u32,
        );

        apply_backdrop(hwnd, backdrop);
    }
}

/// 只切换背景材质（运行时改 WindowStyle.backdrop 时调用）。
pub fn apply_backdrop(hwnd: HWND, backdrop: Backdrop) {
    unsafe {
        match backdrop {
        Backdrop::None => {
            let _ = set_system_backdrop(hwnd, DWMSBT_NONE);
            let _ = set_accent(hwnd, ACCENT_DISABLED);
        }
        // Win10 上是“纯模糊”；Win11 没有纯模糊，退化成 Acrylic
        Backdrop::Blur => {
            if !set_accent(hwnd, ACCENT_ENABLE_BLURBEHIND) {
                let _ = set_system_backdrop(hwnd, DWMSBT_TRANSIENTWINDOW);
            }
        }
        Backdrop::Acrylic => {
            if !set_system_backdrop(hwnd, DWMSBT_TRANSIENTWINDOW)
                && !set_accent(hwnd, ACCENT_ENABLE_ACRYLICBLURBEHIND)
            {
                let _ = set_accent(hwnd, ACCENT_ENABLE_BLURBEHIND);
            }
        }
        Backdrop::Mica => {
            if !set_system_backdrop(hwnd, DWMSBT_MAINWINDOW) {
                let _ = set_accent(hwnd, ACCENT_ENABLE_BLURBEHIND);
            }
        }
        Backdrop::Tabbed => {
            if !set_system_backdrop(hwnd, DWMSBT_TABBEDWINDOW)
                && !set_accent(hwnd, ACCENT_ENABLE_ACRYLICBLURBEHIND)
            {
                let _ = set_accent(hwnd, ACCENT_ENABLE_BLURBEHIND);
            }
        }
        }
    }
}

fn set_system_backdrop(hwnd: HWND, kind: i32) -> bool {
    unsafe {
        DwmSetWindowAttribute(
            hwnd,
            DWMWA_SYSTEMBACKDROP_TYPE,
            &kind as *const i32 as *const _,
            std::mem::size_of::<i32>() as u32,
        )
        .is_ok()
    }
}

// ---------------------------------------------------------------------------
// SetWindowCompositionAttribute（未公开 API，Win10 的模糊就靠它）
// ---------------------------------------------------------------------------

const WCA_ACCENT_POLICY: i32 = 19;
const ACCENT_DISABLED: i32 = 0;
const ACCENT_ENABLE_BLURBEHIND: i32 = 3;
const ACCENT_ENABLE_ACRYLICBLURBEHIND: i32 = 4;

#[repr(C)]
struct AccentPolicy {
    state: i32,
    flags: i32,
    gradient_color: u32, // 0xAABBGGRR
    animation_id: i32,
}

#[repr(C)]
struct WindowCompositionAttributeData {
    attribute: i32,
    data: *mut core::ffi::c_void,
    size: usize,
}

type SetWindowCompositionAttributeFn =
    unsafe extern "system" fn(HWND, *mut WindowCompositionAttributeData) -> i32;

/// `SetWindowCompositionAttribute` 没有公开的导入库，只能运行时从 user32.dll 里取。
fn set_window_composition_attribute() -> Option<SetWindowCompositionAttributeFn> {
    use windows::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress};
    use windows::core::{PCSTR, w};

    unsafe {
        let module = GetModuleHandleW(w!("user32.dll")).ok()?;
        let proc = GetProcAddress(module, PCSTR(b"SetWindowCompositionAttribute\0".as_ptr()))?;
        Some(std::mem::transmute::<
            unsafe extern "system" fn() -> isize,
            SetWindowCompositionAttributeFn,
        >(proc))
    }
}

unsafe fn set_accent(hwnd: HWND, state: i32) -> bool {
    let Some(func) = set_window_composition_attribute() else {
        return false;
    };

    let mut policy = AccentPolicy {
        state,
        flags: 0,
        gradient_color: ACRYLIC_TINT,
        animation_id: 0,
    };
    let mut data = WindowCompositionAttributeData {
        attribute: WCA_ACCENT_POLICY,
        data: &mut policy as *mut AccentPolicy as *mut core::ffi::c_void,
        size: core::mem::size_of::<AccentPolicy>(),
    };
    unsafe { func(hwnd, &mut data) != 0 }
}
