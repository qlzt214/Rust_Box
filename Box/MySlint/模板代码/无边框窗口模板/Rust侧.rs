#[path = "Box/MySlint/Rs/window_ct.rs"]
mod window_ct;


use window_ct::schedule_setup;
use window_size::{ window_dip_width , window_dip_height };


slint::include_modules!();


fn main() -> Result<(), slint::PlatformError> {
    let ui = window_ct::new_MainWindow()?;
    ui.run()

}