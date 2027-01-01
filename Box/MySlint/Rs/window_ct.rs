// ============================================================================
// 无边框窗口：创建 + 透明/模糊效果 + 原生标题栏行为 + 关闭回调
//
//   * 标题栏拖动 / 双击最大化 -> Slint 标题栏拖动层 + winit drag_window（跨平台）
//   * 边缘缩放          -> Slint 的 Window.resize-border-width；Windows 上另有原生边缘命中处理
//   * 透明 / 模糊       -> Windows 使用 window_effect.rs 的 DWM 材质；其他平台只有透明
//   * half_close        -> 隐藏 / 显示窗口（保留事件循环，窗口在后台）
//
// 视觉参数（透明度 / 模糊材质 / 标题栏高度 / 标签）由 MyWindow.slint 的
// `WindowStyle` 这个 global 提供，Rust 侧通过 `ui.global::<WindowStyle>()` 读写。
// ============================================================================

use crate::{Backdrop, MainWindow, WindowStyle};

#[path = "window_size.rs"]
mod window_size;

#[cfg(target_os = "windows")]
#[path = "private/window_ct/window_effect.rs"]
mod window_effect;

#[cfg(target_os = "windows")]
#[path = "private/window_ct/window_native.rs"]
mod window_native;

use slint::ComponentHandle;
use std::any::Any;
use std::cell::{Cell, RefCell};
use i_slint_backend_winit::WinitWindowAccessor;
use i_slint_backend_winit::winit::window::WindowLevel;

/// 窗口逻辑尺寸（DIP）。无边框窗口的尺寸 = 面板尺寸。
pub const WINDOW_WIDTH: f32 = 640.0;
pub const WINDOW_HEIGHT: f32 = 420.0;

/// 与 MyWindow.slint 中 x/y 的默认值保持一致；表示“未手动设置”，启动时该轴自动居中。
const POSITION_UNSET: f32 = -2147483648.0;

thread_local! {
    /// half_close 隐藏窗口期间额外持有的 keep-alive。
    ///
    /// Slint 里隐藏最后一个窗口会释放窗口自身的 keep-alive 并退出事件循环；
    /// 隐藏期间多占一个 keep-alive，事件循环就不会退出，之后才能把窗口再 show 回来。
    static HALF_CLOSE_KEEPALIVE: RefCell<Option<Box<dyn Any>>> = RefCell::new(None);
    /// 隐藏前窗口是否处于最大化；窗口重建后 Slint 不会自动把这个状态应用到新窗口。
    static HALF_CLOSE_MAXIMIZED: Cell<bool> = const { Cell::new(false) };
    /// half_close=false 的显示流程是否还在等待窗口重建。
    static HALF_CLOSE_SHOWING: Cell<bool> = const { Cell::new(false) };
    /// 显示流程的代号，防止多次显示/隐藏时旧的定时器误清状态。
    static HALF_CLOSE_SHOW_SEQ: Cell<u64> = const { Cell::new(0) };
    /// half_close 显示后紧接着调用的 now_up_window 请求（记录调用时的 up_tf），等窗口重建完成后再执行。
    static PENDING_NOW_UP: Cell<Option<bool>> = const { Cell::new(None) };
    /// 最近一次已知的逻辑窗口坐标；窗口不存在时，单轴修改用它保留另一轴。
    static LAST_LOGICAL_POSITION: Cell<Option<(f32, f32)>> = const { Cell::new(None) };
    /// 非 Windows 轮询同步时，上一次观察到的窗口位置。
    static LAST_OBSERVED_WINDOW_POSITION: Cell<Option<(f32, f32)>> = const { Cell::new(None) };
}

/// Slint 1.19 没有公开的 keep-alive API，这里通过 private_unstable_api 获取 context 的 keep_alive。
/// 项目锁定 slint =1.19.0，升级 Slint 版本时需要复查这里。
fn acquire_half_close_keepalive() {
    HALF_CLOSE_KEEPALIVE.with(|slot| {
        if slot.borrow().is_none() {
            if let Ok(ctx) = slint::private_unstable_api::ensure_context() {
                *slot.borrow_mut() = Some(Box::new(ctx.keep_alive()));
            }
        }
    });
}

fn release_half_close_keepalive() {
    // 先取出再 drop，避免在 thread_local 的借用期间触发事件循环退出。
    let keepalive = HALF_CLOSE_KEEPALIVE.with(|slot| slot.borrow_mut().take());
    drop(keepalive);
}

/// 原来的主屏居中坐标（DIP）。未手动设置的 x/y 轴继续使用这个位置。
fn auto_center_position() -> (f32, f32) {
    let screen_w = window_size::window_dip_width() as f32;
    let screen_h = window_size::window_dip_height() as f32;
    (
        ((screen_w - WINDOW_WIDTH) / 2.0).max(0.0),
        ((screen_h - WINDOW_HEIGHT) / 2.0).max(0.0),
    )
}

/// 当前窗口的逻辑坐标（DIP）。窗口还不存在时返回 None（例如启动前或 half_close 销毁后）。
fn current_logical_position(ui: &MainWindow) -> Option<(f32, f32)> {
    if ui.window().with_winit_window(|_| ()).is_none() {
        return None;
    }
    let scale = ui.window().scale_factor();
    if scale <= 0.0 {
        return None;
    }
    let pos = ui.window().position();
    Some((pos.x as f32 / scale, pos.y as f32 / scale))
}

/// 取当前坐标；窗口不存在时退回最近一次已知坐标，最后再退回主屏居中。
fn current_or_last_logical_position(ui: &MainWindow) -> (f32, f32) {
    if let Some(pos) = current_logical_position(ui) {
        LAST_LOGICAL_POSITION.with(|p| p.set(Some(pos)));
        pos
    } else {
        LAST_LOGICAL_POSITION
            .with(|p| p.get())
            .unwrap_or_else(auto_center_position)
    }
}

fn set_logical_position(ui: &MainWindow, x: f32, y: f32) {
    LAST_LOGICAL_POSITION.with(|p| p.set(Some((x, y))));
    ui.window().set_position(slint::LogicalPosition::new(x, y));
}

fn apply_window_x(ui: &MainWindow, x: f32) {
    let (current_x, current_y) = current_or_last_logical_position(ui);
    // 从系统同步回 x 时，这个回调也可能被触发；位置已经一致就不要再 SetWindowPos。
    if (current_x - x).abs() <= 0.5 {
        return;
    }
    set_logical_position(ui, x, current_y);
}

fn apply_window_y(ui: &MainWindow, y: f32) {
    let (current_x, current_y) = current_or_last_logical_position(ui);
    if (current_y - y).abs() <= 0.5 {
        return;
    }
    set_logical_position(ui, current_x, y);
}

/// 非 Windows 平台没有 WM_MOVE 子类钩子，用低频轮询把外部移动同步回 x/y。
fn start_automatic_position_sync(weak: slint::Weak<MainWindow>) {
    slint::Timer::single_shot(std::time::Duration::from_millis(50), move || {
        let Some(ui) = weak.upgrade() else {
            return;
        };
        if let Some((cx, cy)) = current_logical_position(&ui) {
            let style = ui.global::<WindowStyle>();
            if let Some((lx, ly)) = LAST_OBSERVED_WINDOW_POSITION.with(|p| p.get()) {
                // 只有窗口实际位置变化了才回写，并且只在属性还停留在旧位置时回写，
                // 避免覆盖用户刚设置、尚未生效的 x/y。
                if (cx - lx).abs() > 0.25 && (style.get_x() - lx).abs() <= 0.5 {
                    style.set_x(cx);
                }
                if (cy - ly).abs() > 0.25 && (style.get_y() - ly).abs() <= 0.5 {
                    style.set_y(cy);
                }
            }
            LAST_OBSERVED_WINDOW_POSITION.with(|p| p.set(Some((cx, cy))));
            LAST_LOGICAL_POSITION.with(|p| p.set(Some((cx, cy))));
        }
        start_automatic_position_sync(weak.clone());
    });
}

/// 彻底关闭窗口并结束事件循环。
fn close_session(ui: &MainWindow) {
    release_half_close_keepalive();
    let _ = ui.hide();
    let _ = slint::quit_event_loop();
}

/// 记录状态并隐藏窗口（供 half_close=true 使用）。
fn hide_window_for_half_close(ui: &MainWindow) {
    HALF_CLOSE_MAXIMIZED.with(|m| m.set(ui.window().is_maximized()));
    if let Some(pos) = current_logical_position(ui) {
        LAST_LOGICAL_POSITION.with(|p| p.set(Some(pos)));
    }
    // 每次 hide 前根据 half_close_fast 选择：保留窗口（快）还是销毁窗口（省内存）。
    let fast = ui.global::<WindowStyle>().get_half_close_fast();
    unsafe {
        if fast {
            std::env::remove_var("SLINT_DESTROY_WINDOW_ON_HIDE");
        } else {
            std::env::set_var("SLINT_DESTROY_WINDOW_ON_HIDE", "1");
        }
    }
    let _ = ui.hide();
}

/// half_close：true 隐藏窗口（保留事件循环），false 显示回来。
fn apply_half_close(ui: &MainWindow, hide: bool) {
    if hide {
        acquire_half_close_keepalive();
        if ui.window().is_visible() {
            hide_window_for_half_close(ui);
        } else {
            // 窗口还没显示（比如在 main 的 ui.run() 之前就设置了 half_close = true）：
            // 等 run() 里的 show() 执行完再隐藏。
            let weak = ui.as_weak();
            slint::Timer::single_shot(std::time::Duration::from_millis(0), move || {
                if let Some(ui) = weak.upgrade() {
                    if ui.global::<WindowStyle>().get_half_close() {
                        hide_window_for_half_close(&ui);
                    } else {
                        release_half_close_keepalive();
                    }
                }
            });
        }
    } else {
        let seq = HALF_CLOSE_SHOW_SEQ.with(|s| {
            let next = s.get().wrapping_add(1);
            s.set(next);
            next
        });
        HALF_CLOSE_SHOWING.with(|s| s.set(true));
        let was_maximized = HALF_CLOSE_MAXIMIZED.with(|m| m.replace(false));
        let _ = ui.show();
        release_half_close_keepalive();
        // 隐藏时原生窗口可能已被销毁；等 show 后新窗口建好，重新套上 DWM 材质 / 圆角 / 原生缩放开关。
        #[cfg(target_os = "windows")]
        schedule_setup(ui.as_weak());
        if was_maximized {
            restore_maximized_after_show(ui.as_weak(), 300);
        }
        reapply_up_tf_after_show(ui.as_weak(), 300, seq);
    }
}

/// half_close 隐藏时窗口被销毁，show 后窗口重建；
/// Slint 的 winit 后端不会自动把 maximized 重新应用到新窗口，这里等窗口就绪后强制刷新一次。
fn restore_maximized_after_show(weak: slint::Weak<MainWindow>, retries: u32) {
    slint::Timer::single_shot(std::time::Duration::from_millis(10), move || {
        let Some(ui) = weak.upgrade() else {
            return;
        };
        // 如果在等待期间又隐藏了，就不恢复了。
        if ui.global::<WindowStyle>().get_half_close() {
            return;
        }
        match ui.window().with_winit_window(|w| w.is_maximized()) {
            Some(true) => {} // 新窗口已经最大化了
            Some(false) => {
                // 先 false 再 true，绕过 Slint 内部缓存的 maximized 状态，让 winit 真正应用。
                ui.window().set_maximized(false);
                ui.window().set_maximized(true);
            }
            None => {
                if retries > 0 {
                    restore_maximized_after_show(weak, retries - 1);
                }
            }
        }
    });
}

/// 结束一次 half_close 的显示流程；只有最新一次显示流程能清掉标志。
fn finish_half_close_show(seq: u64) {
    if HALF_CLOSE_SHOW_SEQ.with(|s| s.get()) == seq {
        HALF_CLOSE_SHOWING.with(|s| s.set(false));
    }
}

/// half_close 后窗口销毁再重建时，Slint 内部缓存的 always-on-top 状态不会自动重新
/// 应用到新窗口。这里直接通过 winit 按当前 up_tf 重新设置一次窗口层级。
fn reapply_up_tf_after_show(weak: slint::Weak<MainWindow>, retries: u32, seq: u64) {
    slint::Timer::single_shot(std::time::Duration::from_millis(10), move || {
        if HALF_CLOSE_SHOW_SEQ.with(|s| s.get()) != seq {
            return;
        }
        let Some(ui) = weak.upgrade() else {
            finish_half_close_show(seq);
            return;
        };
        // 等待期间又被隐藏了，就不要把旧窗口层级套回去。
        if ui.global::<WindowStyle>().get_half_close() {
            finish_half_close_show(seq);
            return;
        }
        let up = ui.global::<WindowStyle>().get_up_tf();
        let applied = ui.window().with_winit_window(|winit_window| {
            winit_window.set_window_level(if up {
                WindowLevel::AlwaysOnTop
            } else {
                WindowLevel::Normal
            });
        });
        if applied.is_some() {
            finish_half_close_show(seq);
        } else if retries > 0 {
            reapply_up_tf_after_show(weak, retries - 1, seq);
        } else {
            finish_half_close_show(seq);
        }
    });
}

/// 标题栏拖动层按下左键后调用：启动系统原生的窗口移动循环。
/// winit 的 drag_window 在 X11、Wayland 和 macOS 上都有实现。
fn start_window_drag(ui: &MainWindow) {
    ui.window().with_winit_window(|winit_window| {
        let _ = winit_window.drag_window();
    });
}

/// 立即执行 now_up_window（要求窗口当前已建好且可见）。
fn apply_now_up_window(ui: &MainWindow, up_window: bool) {
    #[cfg(target_os = "windows")]
    {
        imp::now_up_window(ui, up_window);
    }
    #[cfg(not(target_os = "windows"))]
    {
        ui.window().with_winit_window(|winit_window| {
            winit_window.set_window_level(if up_window {
                WindowLevel::AlwaysOnTop
            } else {
                WindowLevel::Normal
            });
            // winit 没有单独的 raise 接口；非 Windows 用 focus 做最佳努力抬起，会激活窗口。
            winit_window.focus_window();
        });
    }
}

/// 当前是否可以立即执行 now_up_window：
/// 不在 half_close 的显示流程中，且窗口已经建好并可见。
fn now_up_window_ready(ui: &MainWindow) -> bool {
    !HALF_CLOSE_SHOWING.with(|s| s.get())
        && ui
            .window()
            .with_winit_window(|w| w.is_visible().unwrap_or(true))
            .unwrap_or(false)
}

/// 延迟到窗口重建完成后再执行 now_up_window（针对 half_close 显示后立即调用的场景）。
fn schedule_pending_now_up(weak: slint::Weak<MainWindow>, retries: u32) {
    slint::Timer::single_shot(std::time::Duration::from_millis(10), move || {
        if PENDING_NOW_UP.with(|p| p.get().is_none()) {
            return;
        }
        let Some(ui) = weak.upgrade() else {
            return;
        };
        if now_up_window_ready(&ui) {
            if let Some(up_window) = PENDING_NOW_UP.with(|p| p.take()) {
                apply_now_up_window(&ui, up_window);
            }
        } else if retries > 0 {
            schedule_pending_now_up(weak, retries - 1);
        } else {
            PENDING_NOW_UP.with(|p| p.set(None));
        }
    });
}

/// now_up_window 的实现：按当前 up_tf 决定抬到置顶层还是普通层，不修改 up_tf。
/// 如果紧接着 half_close=false 调用，窗口可能还在重建，这里会等窗口就绪后再执行。
fn now_up_window_action(ui: &MainWindow) {
    let up_window = ui.global::<WindowStyle>().get_up_tf();
    PENDING_NOW_UP.with(|p| p.set(Some(up_window)));
    if now_up_window_ready(ui) {
        if let Some(target) = PENDING_NOW_UP.with(|p| p.take()) {
            apply_now_up_window(ui, target);
        }
        return;
    }
    schedule_pending_now_up(ui.as_weak(), 300);
}

/// now_down_window 的实现：一次性在当前层级内下降一个可见位置，不修改 up_tf。
fn now_down_window_action(ui: &MainWindow) {
    #[cfg(target_os = "windows")]
    {
        imp::now_down_window(ui);
    }
    #[cfg(not(target_os = "windows"))]
    {
        // winit 没有跨平台的“下降一个位置”接口；其他平台暂不处理。
        let _ = ui;
    }
}

/// 窗口第一次建好后，把 init 里写的 window_qp / window_mini 应用上。
/// init 阶段 Rust 回调还没注册；Windows 上 imp::setup 也会做一次，其他平台需要这里补。
fn schedule_initial_window_state(weak: slint::Weak<MainWindow>, retries: u32) {
    slint::Timer::single_shot(std::time::Duration::from_millis(10), move || {
        let Some(ui) = weak.upgrade() else {
            return;
        };
        if ui.window().with_winit_window(|_| ()).is_none() {
            if retries > 0 {
                schedule_initial_window_state(weak, retries - 1);
            }
            return;
        }
        let want_maximized = ui.global::<WindowStyle>().get_window_qp();
        if ui.window().is_maximized() != want_maximized {
            ui.window().set_maximized(want_maximized);
        }
        let want_minimized = ui.global::<WindowStyle>().get_window_mini();
        if ui.window().is_minimized() != want_minimized {
            ui.window().set_minimized(want_minimized);
        }
    });
}

/// 创建并配置无边框透明窗口。
pub fn new_MainWindow() -> Result<MainWindow, slint::PlatformError> {
    // half_close 隐藏时希望能真正释放原生窗口和渲染资源（省内存）：
    // Slint 1.19 的 winit 后端默认 hide() 只是 set_visible(false)；
    // 设置这个内部环境变量后 hide() 会销毁原生窗口并 suspend 渲染器，show() 时再重建。
    // 这里先按默认的最省内存模式启动；之后每次 half_close 隐藏前会按 half_close_fast 重新调整。
    // 必须在创建任何窗口之前设置；未来 Slint 若不再识别它，也只是退回“只隐藏”，不影响功能。
    unsafe {
        std::env::set_var("SLINT_DESTROY_WINDOW_ON_HIDE", "1");
    }

    let ui = MainWindow::new()?;

    // 关闭按钮（main.slint 里根组件声明的 callback quit()）
    ui.on_quit({
        let weak = ui.as_weak();
        move || {
            if let Some(ui) = weak.upgrade() {
                close_session(&ui);
            }
        }
    });

    // WindowStyle.window_close 设为 true -> 关闭窗口（跨平台，走 Slint 的 hide）
    {
        let weak = ui.as_weak();
        ui.global::<WindowStyle>().on_close_window_requested(move || {
            if let Some(ui) = weak.upgrade() {
                close_session(&ui);
            }
        });
    }

    // half_close：true 隐藏窗口到后台，false 显示回来（保持事件循环存活）
    {
        let weak = ui.as_weak();
        ui.global::<WindowStyle>().on_half_close_changed(move |hide| {
            if let Some(ui) = weak.upgrade() {
                apply_half_close(&ui, hide);
            }
        });
    }

    // icon_tf：true = 显示任务栏图标，false = 隐藏任务栏图标（仅 Windows；half_close 隐藏时优先级更高）
    #[cfg(target_os = "windows")]
    {
        let weak = ui.as_weak();
        ui.global::<WindowStyle>().on_icon_tf_changed(move |show| {
            if let Some(ui) = weak.upgrade() {
                // half_close 优先级更高：窗口处于后台隐藏状态时，不允许把任务栏图标加回来
                let show = show && !ui.global::<WindowStyle>().get_half_close();
                imp::set_taskbar_icon(&ui, show);
            }
        });
    }

    // 如果在 Slint 的 init 里就把 window_close 设成了 true（那时 Rust 回调还没注册），
    // 这里补一次关闭；用 0ms 定时器是因为 main 里的 ui.run() 会先 show() 再跑事件循环。
    if ui.global::<WindowStyle>().get_window_close() {
        let weak = ui.as_weak();
        slint::Timer::single_shot(std::time::Duration::from_millis(0), move || {
            if let Some(ui) = weak.upgrade() {
                close_session(&ui);
            }
        });
    }

    // 同理：init 里就把 half_close 设成 true 的话，等 run() show 之后再隐藏。
    if ui.global::<WindowStyle>().get_half_close() {
        apply_half_close(&ui, true);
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

    // 标题栏拖动层请求 -> 启动系统原生的窗口移动循环（winit 跨平台）
    {
        let weak = ui.as_weak();
        ui.global::<WindowStyle>().on_window_drag_requested(move || {
            if let Some(ui) = weak.upgrade() {
                start_window_drag(&ui);
            }
        });
    }

    // now_up_window / now_down_window：一次性改变 Z 序/实际层级，不修改 up_tf。
    {
        let weak = ui.as_weak();
        ui.global::<WindowStyle>().on_now_up_window(move || {
            if let Some(ui) = weak.upgrade() {
                now_up_window_action(&ui);
            }
        });
    }
    {
        let weak = ui.as_weak();
        ui.global::<WindowStyle>().on_now_down_window(move || {
            if let Some(ui) = weak.upgrade() {
                now_down_window_action(&ui);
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

    // 初始位置：被手动设置过的 x/y 轴使用设置值，未设置的轴沿用原来的主屏居中。
    // 先应用位置并回写实际坐标，再注册 x/y 回调，避免把这次初始化回写当成用户修改。
    let (auto_x, auto_y) = auto_center_position();
    let style = ui.global::<WindowStyle>();
    let raw_x = style.get_x();
    let raw_y = style.get_y();
    let init_x = if raw_x == POSITION_UNSET { auto_x } else { raw_x };
    let init_y = if raw_y == POSITION_UNSET { auto_y } else { raw_y };
    set_logical_position(&ui, init_x, init_y);
    style.set_x(init_x);
    style.set_y(init_y);

    // x/y 变化 -> 只更新对应轴，另一轴保持当前窗口位置。
    {
        let weak = ui.as_weak();
        ui.global::<WindowStyle>().on_x_changed(move |x| {
            if let Some(ui) = weak.upgrade() {
                apply_window_x(&ui, x);
            }
        });
    }
    {
        let weak = ui.as_weak();
        ui.global::<WindowStyle>().on_y_changed(move |y| {
            if let Some(ui) = weak.upgrade() {
                apply_window_y(&ui, y);
            }
        });
    }

    // Windows 用 WM_MOVE 子类处理实时同步；其他平台用定时器同步。
    LAST_OBSERVED_WINDOW_POSITION.with(|p| p.set(Some((init_x, init_y))));
    if !cfg!(target_os = "windows") && std::env::var_os("WAYLAND_DISPLAY").is_none() {
        start_automatic_position_sync(ui.as_weak());
    }

    #[cfg(target_os = "windows")]
    schedule_setup(ui.as_weak());

    // 应用 init 里可能设置的初始最大化 / 最小化状态（Windows 的 imp::setup 也会应用一次）。
    schedule_initial_window_state(ui.as_weak(), 300);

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
    use super::{Backdrop, MainWindow, WindowStyle, WindowLevel};
    use i_slint_backend_winit::WinitWindowAccessor;
    use i_slint_backend_winit::winit::platform::windows::WindowExtWindows;
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    use slint::ComponentHandle;
    use std::cell::Cell;
    use std::rc::Rc;
    use windows::Win32::Foundation::HWND;
    use windows::Win32::UI::WindowsAndMessaging::{
        GetWindow, GetWindowLongPtrW, GW_HWNDNEXT, GWL_EXSTYLE, HWND_TOP, HWND_TOPMOST,
        IsWindowVisible, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SetWindowPos, WS_EX_TOPMOST,
    };

    /// 返回 true 表示窗口已就绪、效果已应用。
    pub fn setup(ui: &MainWindow) -> bool {
        let done = Rc::new(Cell::new(false));
        let done2 = done.clone();

        // 材质与缩放开关都是 Slint 侧配置的（main.slint 的 init 里写的），这里读出来用
        let style = ui.global::<WindowStyle>();
        let backdrop = style.get_backdrop();
        let enable_resize = style.get_enable_resize();
        let icon_tf = style.get_icon_tf();
        let window_weak = ui.as_weak();

        ui.window().with_winit_window(move |winit_window| {
            let Some(hwnd) = hwnd_of(winit_window) else {
                return;
            };

            // 任务栏图标：icon_tf=false 时 skip taskbar；窗口重建（如 half_close 后显示）时也要重新应用
            winit_window.set_skip_taskbar(!icon_tf);

            // 透明已经由 Slint/winit 打开，这里只加模糊 + 圆角
            window_effect::apply(hwnd, backdrop);

            // 关闭拉伸时，抑制边缘的原生缩放命中
            window_native::install(hwnd, window_weak);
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

    /// 运行时切换任务栏图标：show=true 显示，show=false 不显示。
    pub fn set_taskbar_icon(ui: &MainWindow, show: bool) {
        ui.window().with_winit_window(move |winit_window| {
            winit_window.set_skip_taskbar(!show);
        });
    }

    /// now_up_window 的 Windows 实现：按 up_window 抬到置顶层或普通层最上；不修改 up_tf。
    pub fn now_up_window(ui: &MainWindow, up_window: bool) {
        let level = if up_window {
            WindowLevel::AlwaysOnTop
        } else {
            WindowLevel::Normal
        };
        ui.window().with_winit_window(|winit_window| {
            // Windows 会拒绝后台进程的置顶/抬升请求（窗口会被固定在焦点窗口下面）。
            // 先激活窗口再设置层级和 Z 序；winit 的 focus_window 在必要时会模拟 Alt 键取得前台权限。
            winit_window.focus_window();
            // 让 winit 内部的窗口层级状态和目标保持一致，避免之后 winit 更新窗口样式时改回去。
            winit_window.set_window_level(level);
            let Some(hwnd) = hwnd_of(winit_window) else {
                return;
            };
            // 再强制一次 Z 序：即使本来就在目标层级，也要抬到该层最上。
            let insert_after = if up_window { HWND_TOPMOST } else { HWND_TOP };
            let _ = unsafe {
                SetWindowPos(
                    hwnd,
                    insert_after,
                    0,
                    0,
                    0,
                    0,
                    SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
                )
            };
        });
    }

    /// now_down_window 的 Windows 实现：在当前层级内下降一个可见窗口位置。
    pub fn now_down_window(ui: &MainWindow) {
        ui.window().with_winit_window(|winit_window| {
            let Some(hwnd) = hwnd_of(winit_window) else {
                return;
            };
            let topmost = is_topmost(hwnd);
            let Some(next) = next_visible_same_band(hwnd, topmost) else {
                return;
            };
            let _ = unsafe {
                SetWindowPos(
                    hwnd,
                    next,
                    0,
                    0,
                    0,
                    0,
                    SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
                )
            };
        });
    }

    fn is_topmost(hwnd: HWND) -> bool {
        (unsafe { GetWindowLongPtrW(hwnd, GWL_EXSTYLE) } & WS_EX_TOPMOST.0 as isize) != 0
    }

    /// 找到当前窗口下面第一个“同一置顶层/普通层”且可见的窗口。
    fn next_visible_same_band(hwnd: HWND, topmost: bool) -> Option<HWND> {
        let mut current = hwnd;
        loop {
            let next = unsafe { GetWindow(current, GW_HWNDNEXT) }.ok()?;
            if next.0.is_null() || is_topmost(next) != topmost {
                return None;
            }
            if unsafe { IsWindowVisible(next) }.as_bool() {
                return Some(next);
            }
            current = next;
        }
    }

    fn hwnd_of(winit_window: &impl HasWindowHandle) -> Option<HWND> {
        let handle = winit_window.window_handle().ok()?;
        let RawWindowHandle::Win32(h) = handle.as_raw() else {
            return None;
        };
        Some(HWND(h.hwnd.get() as *mut core::ffi::c_void))
    }
}






