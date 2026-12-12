// ============================================================================
// 无边框窗口：创建 + 透明/模糊效果 + 关闭回调
//
// 拖动和边缘缩放都不在这里做：
//   * 拖动 -> Slint 的 WindowMoveArea（fz.slint）
//   * 缩放 -> Slint 的 Window.resize-border-width（fz.slint）
// 这样 Aero Snap、双击最大化、多显示器、键盘移动都是系统原生行为。
//
// 视觉参数（透明度 / 模糊材质 / 标题栏高度 / 标签）由 fz.slint 的
// `WindowStyle` 这个 global 提供，Rust 侧通过
// `ui.global::<WindowStyle>()` 读写。
// ============================================================================

use crate::{Backdrop, MainWindow, WindowStyle};

#[path = "window_size.rs"]
mod window_size;

#[cfg(target_os = "windows")]
#[path = "window_effect.rs"]
mod window_effect;

use slint::ComponentHandle;

/// 窗口逻辑尺寸（DIP）。无边框窗口的尺寸 = 面板尺寸。
pub const WINDOW_WIDTH: f32 = 640.0;
pub const WINDOW_HEIGHT: f32 = 420.0;

/// 创建并配置无边框透明窗口。
pub fn new_MainWindow() -> Result<MainWindow, slint::PlatformError> {
    let ui = MainWindow::new()?;

    // 关闭按钮（main.slint 里根组件声明的 callback quit()）
    ui.on_quit({
        let weak = ui.as_weak();
        move || {
            if let Some(ui) = weak.upgrade() {
                // hide 会释放窗口强引用；作为唯一窗口时事件循环随之退出
                let _ = ui.hide();
            }
        }
    });

    // 运行时改 WindowStyle.backdrop 时，Slint 会回调这里重新设置 DWM 材质
    #[cfg(target_os = "windows")]
    {
        let weak = ui.as_weak();
        ui.global::<WindowStyle>().on_backdrop_changed(move |backdrop| {
            if let Some(ui) = weak.upgrade() {
                imp::reapply_backdrop(&ui, backdrop);
            }
        });
    }

    // 主屏居中
    let screen_w = window_size::window_dip_width() as f32;
    let screen_h = window_size::window_dip_height() as f32;
    ui.window().set_position(slint::LogicalPosition::new(
        ((screen_w - WINDOW_WIDTH) / 2.0).max(0.0),
        ((screen_h - WINDOW_HEIGHT) / 2.0).max(0.0),
    ));

    #[cfg(target_os = "windows")]
    schedule_setup(ui.as_weak());

    Ok(ui)
}

/// 原生窗口要等 winit 建好才能拿 HWND，所以用定时器重试（而不是轮询整屏）。
#[cfg(target_os = "windows")]
fn schedule_setup(weak: slint::Weak<MainWindow>) {
    use std::time::Duration;
    slint::Timer::single_shot(Duration::from_millis(10), move || {
        if let Some(ui) = weak.upgrade() {
            if !imp::setup(&ui) {
                schedule_setup(ui.as_weak());
            }
        }
    });
}

#[cfg(target_os = "windows")]
mod imp {
    use super::window_effect;
    use super::{Backdrop, MainWindow, WindowStyle};
    use i_slint_backend_winit::WinitWindowAccessor;
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    use slint::ComponentHandle;
    use std::cell::Cell;
    use std::rc::Rc;
    use windows::Win32::Foundation::HWND;

    /// 返回 true 表示窗口已就绪、效果已应用。
    pub fn setup(ui: &MainWindow) -> bool {
        let done = Rc::new(Cell::new(false));
        let done2 = done.clone();

        // 材质是 Slint 侧配置的（main.slint 的 init 里写的），这里读出来用
        let backdrop = ui.global::<WindowStyle>().get_backdrop();

        ui.window().with_winit_window(move |winit_window| {
            let Some(hwnd) = hwnd_of(winit_window) else {
                return;
            };

            // 透明已经由 Slint/winit 打开，这里只加模糊 + 圆角
            window_effect::apply(hwnd, backdrop);
            done2.set(true);
        });

        done.get()
    }

    /// 运行时切换材质：只重设背景，不重复设置圆角/暗色。
    pub fn reapply_backdrop(ui: &MainWindow, backdrop: Backdrop) {
        ui.window().with_winit_window(move |winit_window| {
            if let Some(hwnd) = hwnd_of(winit_window) {
                window_effect::apply_backdrop(hwnd, backdrop);
            }
        });
    }

    fn hwnd_of(winit_window: &impl HasWindowHandle) -> Option<HWND> {
        let handle = winit_window.window_handle().ok()?;
        let RawWindowHandle::Win32(h) = handle.as_raw() else {
            return None;
        };
        Some(HWND(h.hwnd.get() as *mut core::ffi::c_void))
    }
}

