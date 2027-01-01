#[path = "../../Rs_Box/notify_fz.rs"]
mod notify_fz;


/*
返回的结构体面貌:
    pub struct event {
    pub name: String,             // 该文件名
    pub hear_path: String,        // 本次监听的文件夹或文件的路径（规范化后的绝对路径）
    pub path: String,             // 该文件的绝对路径
    pub path_xd: String,          // 相对于监听的文件夹的路径；如果只是监听这个文件则只显示文件名
    pub ranking: i32,             // 该文件的层级（相对于监听的文件夹，直接在文件夹下为 1，再下一层为 2；如果监听的是文件则为 0）
    pub change_event: String,     // 本次的事件类型：创建 / 删除 / 修改 / 重命名
    pub other: String,            // 目前只用来描述重命名事件，格式为 "旧文件名 => 新文件名"
}
*/




fn main() {
    notify_fz::run("E:\\压测文件夹" , move |event|{
        println!("{:#?}",event);
    });

    notify_fz::run_prevent();  // 阻塞线程
}