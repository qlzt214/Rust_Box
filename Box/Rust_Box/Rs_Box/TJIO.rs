//! 文本/JSON 文件读写工具。
//!
//! JSON 返回类型在调用处通过类型标注指定：
//!
//! ```ignore
//! use std::collections::HashMap;
//!
//! let r: Result<HashMap<String, HashMap<i32, String>>, &'static str> =
//!     TJIO::get_json("config.json");
//!
//! match r {
//!     Ok(data) => println!("{data:?}"),
//!     Err(e) => eprintln!("{e}"), // 格式不匹配时为 "格式不符合"
//! }
//! ```
//!
//! 说明：
//! - 相对路径相对于进程的当前工作目录，而不是 `Cargo.toml` 所在目录。
//! - JSON 无法解析，或解析后的结构与目标类型 `T` 不一致时，返回
//!   `Err("格式不符合")`。
//! - 文件不存在或无法读取时，返回 `Err("读取文件失败")`。
//! - Rust 是静态类型语言，无法在运行时选择不同的返回类型；调用处的类型标注
//!   决定 `T`，JSON 的实际结构在运行时由 serde 校验。
//! - `get_file` / `write_file` 用于普通文本文件；`write_json` 接收任何可序列化
//!   数据（例如任意嵌套的 `HashMap`），先序列化为 JSON 再写入。

use serde::Serialize;
use serde::de::DeserializeOwned;
use std::io::Write;

/// 读取 `path` 指定的 JSON 文件，并反序列化为调用处指定的类型 `T`。
///
/// # 示例
///
/// ```ignore
/// use std::collections::HashMap;
///
/// let r: Result<HashMap<String, HashMap<i32, String>>, &'static str> =
///     TJIO::get_json("config.json");
/// match r {
///     Ok(data) => println!("{data:?}"),
///     Err("格式不符合") => eprintln!("配置文件的 JSON 结构与目标 HashMap 不一致"),
///     Err(e) => eprintln!("读取失败：{e}"),
/// }
/// ```
pub fn get_json<T>(path: &str) -> Result<T, &'static str>
where
    T: DeserializeOwned,
{
    let text = std::fs::read_to_string(path).map_err(|_| "读取文件失败")?;
    serde_json::from_str::<T>(&text).map_err(|_| "格式不符合")
}

/// 读取 `path` 指定的文本文件。
///
/// 文件内容必须是 UTF-8 编码。失败时返回：
/// - `"路径不存在"`：文件不存在；
/// - `"文件损坏"`：文件不是有效的 UTF-8 文本；
/// - `"其它错误"`：无权限读取等其它错误。
///
/// # 示例
///
/// ```ignore
/// match TJIO::get_file("note.txt") {
///     Ok(text) => println!("{text}"),
///     Err(e) => eprintln!("读取失败：{e}"),
/// }
/// ```
pub fn get_file(path: &str) -> Result<String, String> {
    match std::fs::read_to_string(path) {
        Ok(text) => Ok(text),
        Err(err) => Err(match err.kind() {
            std::io::ErrorKind::NotFound => "路径不存在",
            std::io::ErrorKind::InvalidData => "文件损坏",
            _ => "其它错误",
        }
        .to_string()),
    }
}

/// 把文本 `data` 写入 `path` 指定的文件。
///
/// - `new == true`：文件不存在时创建，存在时覆盖写入。
/// - `new == false`：文件必须已经存在，否则返回 `Err("路径不存在")`；
///   文件存在时覆盖写入。
/// - 父目录必须已经存在，否则返回 `Err("路径不存在")`。
///
/// 成功时返回 `Ok("写入成功")`。
///
/// # 示例
///
/// ```ignore
/// TJIO::write_file(true, "你好".to_string(), "note.txt")?;
/// ```
pub fn write_file(new: bool, data: String, path: &str) -> Result<String, String> {
    write_raw_file(new, &data, path)?;
    Ok("写入成功".to_string())
}

/// 把 `data` 序列化为 JSON 后写入 `path` 指定的文件。
///
/// `data` 可以是任何实现了 `serde::Serialize` 的类型，包括各种嵌套的
/// `HashMap`（例如 `HashMap<String, HashMap<i32, String>>`）以及结构体。
/// 如需保留原变量，可以传入引用，例如 `TJIO::write_json(true, &data, path)`。
///
/// `new` 的含义与 [`write_file`] 相同：
/// - `new == true`：文件不存在时创建，存在时覆盖写入；
/// - `new == false`：文件必须已经存在，否则返回 `Err("路径不存在")`。
///
/// 序列化失败时返回 `Err("格式不符合")` 且不写入文件。
/// 成功时返回 `Ok("写入成功")`。
///
/// # 示例
///
/// ```ignore
/// use std::collections::HashMap;
///
/// let mut data: HashMap<String, HashMap<i32, String>> = HashMap::new();
/// let mut group = HashMap::new();
/// group.insert(1, "one".to_string());
/// data.insert("group_a".to_string(), group);
///
/// TJIO::write_json(true, data, "config.json")?;
/// ```
pub fn write_json<T>(new: bool, data: T, path: &str) -> Result<String, String>
where
    T: Serialize,
{
    // new == false 时优先保证“路径不存在”这个错误约定。
    if !new && !std::path::Path::new(path).exists() {
        return Err("路径不存在".to_string());
    }

    let text = serde_json::to_string(&data).map_err(|_| "格式不符合".to_string())?;
    write_file(new, text, path)
}

/// 真正的写文件逻辑，供 `write_file` 和 `write_json` 共用。
fn write_raw_file(new: bool, data: &str, path: &str) -> Result<(), String> {
    let mut file = std::fs::OpenOptions::new()
        .write(true)
        .truncate(true)
        .create(new)
        .open(path)
        .map_err(write_error_message)?;

    file.write_all(data.as_bytes())
        .map_err(write_error_message)?;

    Ok(())
}

fn write_error_message(err: std::io::Error) -> String {
    match err.kind() {
        std::io::ErrorKind::NotFound => "路径不存在",
        _ => "其它错误",
    }
    .to_string()
}
