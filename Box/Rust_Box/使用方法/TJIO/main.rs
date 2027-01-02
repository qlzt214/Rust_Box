#[path = "../../Rs_Box/TJIO.rs"]
#[allow(non_snake_case)]
mod TJIO;
use std::collections::HashMap;
use serde_json::Value;


/*
    说明 :
        所有方法返回的类型都是 Result 类型。
        如果这个JSON文件映射的HashMap格式不符合指定的格式，则为Err变体，内容为"格式不符合"。
        如果文件地址不存在，则返回Err，内容为 "读取文件失败。"
*/

fn main() {
    // 关于Json
        // 关于读取
            // 读取锁定的值的格式
                 let r = TJIO::get_json::
                 <HashMap<String, HashMap<String, String>>>               // 指定返回的HashMap格式
                     ("E:\\Rust\\rust_project\\Windows启动器\\project\\src\\Box\\Rust_Box\\使用方法\\TJIO\\正常的常见类型.json");  // 读取的文件
                 match r {
                     Ok(v) => { println!("{:#?}", v) }
                     Err(e) => { println!("{}", e) }
                 }

            // 读取值类型混合的模式
                let r = TJIO::get_json::
                <HashMap<String, Value>>               // 指定返回的HashMap格式，这里的值可以是任何类型，就类似动态类型语言一样
                    ("E:\\Rust\\rust_project\\Windows启动器\\project\\src\\Box\\Rust_Box\\使用方法\\TJIO\\值混合类型.json");  // 读取的文件
                match &r {
                    Ok(v) => { println!("{:#?}", v)}
                    Err(e) => { println!("{}", e) }
                };
            // 取值
                let number_port :i64 = match r {
                    Ok(v) => { v["port"].as_i64().expect("port not found") }
                    Err(e) => { 2 }
                };
                println!("{}", number_port);   // 输出 : 8080
        // 关于写入
            /*
                第一个参数是路径不存在时是否允许创建，第二个参数是HashMap，第三个参数是每级缩进的空格数，第四个参数是写入路径。
            */
            let mut json : HashMap<i32 , String> = [
                (1 , "你好".to_string()),
                (2 , "世界".to_string())
            ].into_iter().collect();
            TJIO::write_json(true , json , 4 , "E:\\Rust\\rust_project\\Windows启动器\\project\\src\\Box\\Rust_Box\\使用方法\\TJIO\\写入测试.json");

            // 混合类型
                let mut value_json : HashMap<i32 , Value> = [
                    (1 , Value::String("我是字符串".to_string())),
                    (2 , Value::Bool(true)),
                ].into_iter().collect();
                TJIO::write_json(true , value_json , 4 , "E:\\Rust\\rust_project\\Windows启动器\\project\\src\\Box\\Rust_Box\\使用方法\\TJIO\\混合类型写入测试.json");

}