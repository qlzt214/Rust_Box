#[path = "Box/MySlint/Rs/window_ct.rs"]
mod window_ct;
use window_ct::schedule_setup;


slint::include_modules!();


fn main() -> Result<(), slint::PlatformError> {
    let ui = MainWindow::new()?;
    ui.window().set_position(slint::LogicalPosition::new(0.0, 0.0));
    #[cfg(target_os = "windows")]
    window_ct::schedule_setup(ui.as_weak());
    ui.run()
}