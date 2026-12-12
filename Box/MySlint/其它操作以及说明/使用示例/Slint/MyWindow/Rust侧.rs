/* -------------------------本地工具包--------------------------- */
#[path = "Box/MySlint/Rs/window_ct.rs"]
mod window_ct;
/* ------------------------------------------------------------- */


slint::include_modules!();


fn main() -> Result<(), slint::PlatformError> {
    let ui = window_ct::new_MainWindow()?;         // 就这里不同
    ui.run()
}