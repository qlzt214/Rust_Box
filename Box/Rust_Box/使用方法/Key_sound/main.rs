#[path = "Box/Rust_Box/Rs_Box/Key_sound.rs"]
#[allow(non_snake_case)]
mod Key_sound;

fn main() {
    // 几行代码，开启事件监听，UP是按键抬起，DD是按键按下，ZH是组合键。
    Key_sound::run(true , move|event|{
        println!("{:?}", event);
    })
}