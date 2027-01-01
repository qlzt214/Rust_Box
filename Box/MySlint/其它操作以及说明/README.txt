/* -------------------------------------------各个文件夹的作用---------------------------------------------- */
{
    Slint               : 存放slint文件的封装
    Rs                  : 存放Rust文件的封装
    其它操作以及说明       : 所有模块的可运行代码使用演示
    模板代码              : 一些重复的代码的模板但又不好封装，避免重复编写
}


/* ---------------------------------------------------描述各个模块的作用-------------------------------------- */
Slint {
    stretch_move.slint              : 一个提供了控件的移动和拉伸的模块
    VariantAnimation.slint          : 一个封装了animate的模块，相当于给animate添加了两个事件回调函数
    MyWindow.slint                  : 一个无边框窗口的封装
}
Rs {
    封装库 {
        window_size.rs : 用来获取屏幕的分辨率，里面也有自动转化slint的DIP值的方法
        window_ct.rs : 一个全部由AI编写的模块，提供了主窗口背景的事件穿透功能
    }
    只在Rs内部的private文件夹内的被依赖文件 {
        window_effect.rs {
            window_ct.rs
        }
        window_native.rs {
            window_ct.rs
        }
    }
}

/* --------------------------------------------------封装库之间的依赖关系------------------------------------------- */
// <库名> => <库路径>
Slint {
    MyWindow.slint => {
        window_ct => Box/MySlint/Rs/window_ct.rs
    }
}


/* --------------------------------------------- 描述各个模块需要的toml依赖 ------------------------------------------- */
Slint {
    stretch_move.slint => {
        [dependencies]
        slint = { version = "1.18.1", features = ["renderer-femtovg"] }
    }
}
Rs {
    封装库 {
        window_size.rs => {
            [dependencies]
            display-info = "0.5.7"
        }
        window_ct.rs => {
            [dependencies]
            i-slint-backend-winit = "1.18"
            raw-window-handle = "0.6"

            [target.'cfg(windows)'.dependencies]
            windows = { version = "0.58", features = [
                "Win32_Foundation",
                "Win32_UI_WindowsAndMessaging",
                "Win32_UI_Input_KeyboardAndMouse",
            ] }
        }
    }
    只在Rs内部被依赖文件 {
         window_effect.rs => {
            windows = { version = "0.58", features = [
                "Win32_Graphics_Dwm",
                "Win32_System_LibraryLoader"
            ] }
         }
    }
}


/* ---------------------------------------------总toml依赖代码------------------------------------------ */

[dependencies]
slint = { version = "=1.19.0", features = ["renderer-femtovg-wgpu"] }
display-info = "0.5.7"
i-slint-backend-winit = "=1.19.0"
raw-window-handle = "0.6"

[target.'cfg(windows)'.dependencies]
windows = { version = "0.58", features = [
    "Win32_Foundation",
    "Win32_UI_WindowsAndMessaging",
    "Win32_UI_Input_KeyboardAndMouse",
    "Win32_Graphics_Dwm",
    "Win32_Graphics_Gdi",
    "Win32_System_LibraryLoader",
    "Win32_UI_Shell",
    "Win32_UI_HiDpi",
] }


[build-dependencies]
slint-build = "=1.19.0"