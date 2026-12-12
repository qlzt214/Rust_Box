use slint::{Image, Rgba8Pixel, SharedPixelBuffer, Window};



// 截取窗口，返回可直接赋给 image 属性的图片
pub fn window_picture(window: &Window) -> Image {
    match window.take_snapshot() {
        Ok(buffer) => Image::from_rgba8(buffer),
        Err(_) => Image::default(), // 失败时返回空图
    }
}




// 截取想要截取的窗口的区域，返回可直接赋给 image 属性的图片
pub fn capture_window_rect(window: &Window, x: u32, y: u32, width: u32, height: u32) -> Image {
    const BPP: usize = 4; // RGBA8 每像素 4 字节

    let full = match window.take_snapshot() {
        Ok(b) => b,
        Err(_) => return Image::default(),
    };
    let fw = full.width();
    let fh = full.height();

    if x >= fw || y >= fh || width == 0 || height == 0 {
        return Image::default();
    }

    let w = width.min(fw - x);
    let h = height.min(fh - y);

    let src = full.as_bytes();          // 整窗口像素，按字节读取
    let row_bytes = w as usize * BPP;   // 每行要拷贝的字节数

    let mut out = SharedPixelBuffer::<Rgba8Pixel>::new(w, h);
    let dst = out.make_mut_bytes();     // 目标缓冲区，按字节写入

    for row in 0..h {
        let s = (((y + row) * fw + x) as usize) * BPP;
        let d = row as usize * row_bytes;
        dst[d..d + row_bytes].copy_from_slice(&src[s..s + row_bytes]);
    }

    Image::from_rgba8(out)
}


