// ============================================================================
// 无边框窗口：创建 + 透明/模糊效果 + 原生标题栏行为 + 关闭回调
//
//   * 拖动 / 双击最大化 -> Windows 原生（window_native.rs，WM_NCHITTEST -> HTCAPTION）
//   * 边缘缩放          -> Slint 的 Window.resize-border-width
//   * 透明 / 模糊       -> window_effect.rs（DWM 材质）
//
// 视觉参数（透明度 / 模糊材质 / 标题栏高度 / 标签）由 MyWindow.slint 的
// `WindowStyle` 这个 global 提供，Rust 侧通过 `ui.global::<WindowStyle>()` 读写。
// ============================================================================

use crate::{Backdrop, MainWindow, WindowStyle};

#[path = "window_size.rs"]
mod window_size;

#[cfg(target_os = "windows")]
#[path = "window_effect.rs"]
mod window_effect;

#[cfg(target_os = "windows")]
#[path = "window_native.rs"]
mod window_native;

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

    // WindowStyle.window_close 设为 true -> 关闭窗口（跨平台，走 Slint 的 hide）
    {
        let weak = ui.as_weak();
        ui.global::<WindowStyle>().on_close_window_requested(move || {
            if let Some(ui) = weak.upgrade() {
                // hide 会释放窗口强引用；作为唯一窗口时事件循环随之退出
                let _ = ui.hide();
            }
        });
    }

    // 如果在 Slint 的 init 里就把 window_close 设成了 true（那时 Rust 回调还没注册），
    // 这里补一次关闭；用 0ms 定时器是因为 main 里的 ui.run() 会先 show() 再跑事件循环。
    if ui.global::<WindowStyle>().get_window_close() {
        let weak = ui.as_weak();
        slint::Timer::single_shot(std::time::Duration::from_millis(0), move || {
            if let Some(ui) = weak.upgrade() {
                let _ = ui.hide();
            }
        });
    }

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

    // 标题栏拖动层请求 -> 启动系统原生窗口移动
    #[cfg(target_os = "windows")]
    {
        let weak = ui.as_weak();
        ui.global::<WindowStyle>().on_window_drag_requested(move || {
            if let Some(ui) = weak.upgrade() {
                imp::start_window_drag(&ui);
            }
        });
    }

    // 缩放开关 -> 同步给原生窗口过程
    #[cfg(target_os = "windows")]
    ui.global::<WindowStyle>()
        .on_resize_enabled_changed(|enabled| {
            window_native::set_resize_enabled(enabled);
        });

    // 窗口状态：window_qp / window_mini 变化 -> 实际最大化 / 最小化
    {
        let weak = ui.as_weak();
        ui.global::<WindowStyle>().on_maximize_requested(move |want| {
            if let Some(ui) = weak.upgrade() {
                let window = ui.window();
                if window.is_maximized() != want {
                    window.set_maximized(want);
                }
            }
        });
    }
    {
        let weak = ui.as_weak();
        ui.global::<WindowStyle>().on_minimize_requested(move |want| {
            if let Some(ui) = weak.upgrade() {
                let window = ui.window();
                if window.is_minimized() != want {
                    window.set_minimized(want);
                }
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
    use super::window_native;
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

        // 材质与缩放开关都是 Slint 侧配置的（main.slint 的 init 里写的），这里读出来用
        let style = ui.global::<WindowStyle>();
        let backdrop = style.get_backdrop();
        let enable_resize = style.get_enable_resize();

        ui.window().with_winit_window(move |winit_window| {
            let Some(hwnd) = hwnd_of(winit_window) else {
                return;
            };

            // 透明已经由 Slint/winit 打开，这里只加模糊 + 圆角
            window_effect::apply(hwnd, backdrop);

            // 关闭拉伸时，抑制边缘的原生缩放命中
            window_native::install(hwnd);
            window_native::set_resize_enabled(enable_resize);

            done2.set(true);
        });

        // 窗口已经建好了，把 init 里写的初始窗口状态应用上
        // （init 时 Rust 的回调还没注册，那里触发的 maximize-requested 会丢）
        if done.get() {
            let want_maximized = ui.global::<WindowStyle>().get_window_qp();
            if ui.window().is_maximized() != want_maximized {
                ui.window().set_maximized(want_maximized);
            }
            let want_minimized = ui.global::<WindowStyle>().get_window_mini();
            if ui.window().is_minimized() != want_minimized {
                ui.window().set_minimized(want_minimized);
            }
        }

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

    /// 标题栏拖动层按下并移动后调用：启动系统原生的窗口移动循环。
    /// winit 的 drag_window 会发 WM_NCLBUTTONDOWN(HTCAPTION)，
    /// 所以拖动、Aero Snap、从最大化拖出还原都是系统原生行为。
    pub fn start_window_drag(ui: &MainWindow) {
        ui.window().with_winit_window(|winit_window| {
            let _ = winit_window.drag_window();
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






