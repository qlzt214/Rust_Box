use display_info::DisplayInfo;   // 导入获取屏幕分辨率的库

// 获取屏幕长度
pub fn window_width() -> i32{
    let all_displays = DisplayInfo::all().unwrap();          // 获取全部显示器
    let primary = all_displays.iter().find(|d| d.is_primary).unwrap();         // 获取主显示器
    let screen_w = primary.width as i32;
    return screen_w;
}

// 获取屏幕高度
pub fn window_height() -> i32{
    let all_displays = DisplayInfo::all().unwrap();
    let primary = all_displays.iter().find(|d| d.is_primary).unwrap();
    let screen_h = primary.height as i32;
    return screen_h;
}

// 获取屏幕长度，转化成DIP值
pub fn window_dip_width() -> i32{
    let all_displays = DisplayInfo::all().unwrap();
    let primary = all_displays.iter().find(|d| d.is_primary).unwrap();
    let scale = primary.scale_factor;       // ===== 物理像素转 Slint DIP（逻辑px）=====
    let screen_w = primary.width as f32 / scale;
    return (screen_w as i32) + 1;
}

// 获取屏幕高度，转化成DIP值
pub fn window_dip_height() -> i32{
    let all_displays = DisplayInfo::all().unwrap();
    let primary = all_displays.iter().find(|d| d.is_primary).unwrap();
    let scale = primary.scale_factor;       // ===== 物理像素转 Slint DIP（逻辑px）=====
    let screen_h = primary.height as f32 / scale;

    return (screen_h as i32) + 1;
}
