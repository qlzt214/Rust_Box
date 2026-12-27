/* -------------------------本地工具包--------------------------- */
#[path = "Box/MySlint/Rs/window_ct.rs"]
mod window_ct;

// Key_sound 使用 Windows 低级键盘钩子，仅 Windows 平台编译。
#[cfg(target_os = "windows")]
#[path = "Box/Rust_Box/Rs_Box/Key_sound.rs"]
#[allow(non_snake_case)]
mod Key_sound;

#[path = "Box/Rust_Box/Rs_Box/TJIO.rs"]
#[allow(non_snake_case, dead_code)]
mod TJIO;
/* ------------------------------------------------------------- */


slint::include_modules!();


fn main() -> Result<(), slint::PlatformError> {
    let ui = window_ct::new_MainWindow()?;

    // 监听键盘事件（Key_sound 目前仅支持 Windows；Linux / macOS 上跳过）
    #[cfg(target_os = "windows")]
    {
        let ui_weak = ui.as_weak();
        Key_sound::run(false, move |event| {
            let _ = ui_weak.upgrade_in_event_loop(move |ui| {
                let event_type :&str = &event[0..2];
                let event_key :String = ( &event[4..] ).to_string();
                if event_type == "UP" {
                    ui.invoke_Up_KeySound(event_key.into());
                } else if event_type == "DD" {
                    ui.invoke_Down_KeySound(event_key.into());
                } else if event_type == "ZH" {
                    ui.invoke_Zh_KeySound(event_key.into());
                }
            });
        });
    }

    ui.run()?;
    Ok(())
}