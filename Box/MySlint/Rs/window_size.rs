use display_info::DisplayInfo;   // 导入获取屏幕分辨率的库

// 获取主显示器。
// 注意：有些平台（例如 Linux Wayland）不会把任何显示器标记为 primary，
// 这时退回到第一个显示器，避免直接 unwrap 导致启动时 panic。
fn primary_display() -> Option<DisplayInfo> {
    let all_displays = DisplayInfo::all().ok()?;
    all_displays
        .iter()
        .find(|d| d.is_primary)
        .or_else(|| all_displays.first())
        .cloned()
}

// 获取屏幕长度
pub fn window_width() -> i32 {
    primary_display().map(|d| d.width as i32).unwrap_or(0)
}

// 获取屏幕高度
pub fn window_height() -> i32 {
    primary_display().map(|d| d.height as i32).unwrap_or(0)
}

// 获取屏幕长度，转化成DIP值
pub fn window_dip_width() -> i32 {
    match primary_display() {
        Some(d) => {
            let scale = if d.scale_factor > 0.0 { d.scale_factor } else { 1.0 };
            let screen_w = d.width as f32 / scale;
            (screen_w as i32) + 1
        }
        None => 0,
    }
}

// 获取屏幕高度，转化成DIP值
pub fn window_dip_height() -> i32 {
    match primary_display() {
        Some(d) => {
            let scale = if d.scale_factor > 0.0 { d.scale_factor } else { 1.0 };
            let screen_h = d.height as f32 / scale;
            (screen_h as i32) + 1
        }
        None => 0,
    }
}
