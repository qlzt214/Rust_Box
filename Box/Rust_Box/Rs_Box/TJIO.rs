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
//! - 所有 `path` 参数接受任何实现了 `AsRef<Path>` 的类型，例如 `&str`、`String`、
//!   `&Path`、`PathBuf`、`OsStr`、`OsString`。
//! - JSON 无法解析，或解析后的结构与目标类型 `T` 不一致时，返回
//!   `Err("格式不符合")`。
//! - 文件不存在或无法读取时，返回 `Err("读取文件失败")`。
//! - Rust 是静态类型语言，无法在运行时选择不同的返回类型；调用处的类型标注
//!   决定 `T`，JSON 的实际结构在运行时由 serde 校验。
//! - `get_file` / `write_file` 用于普通文本文件；`write_json` 接收任何可序列化
//!   数据（例如任意嵌套的 `HashMap`），先序列化为 JSON 再写入，并可通过 `tab`
//!   指定每一级缩进使用的空格数。

use serde::Serialize;
use serde::de::DeserializeOwned;
use std::io::Write;
use std::path::Path;

/// 判断 `path` 指定的文件或文件夹是否存在。
///
/// 存在（无论是文件还是文件夹）时返回 `true`，否则返回 `false`。
/// 路径不存在、无权限访问等无法获取元数据的情况都返回 `false`。
///
/// # 示例
///
/// ```ignore
/// if TJIO::path_tf("config.json") {
///     println!("路径存在");
/// }
/// ```
pub fn path_tf(path: impl AsRef<Path>) -> bool {
    path.as_ref().exists()
}

/// 检查 `path` 指定的文件或文件夹是否存在，并返回具体错误信息。
///
/// 存在（无论是文件还是文件夹）时返回 `Ok(())`，否则返回 `Err(...)`：
/// - `"路径不存在"`：路径不存在；
/// - `"权限不足"`：没有权限访问该路径（或其上级目录）；
/// - `"其它错误"`：无法获取元数据的其它错误。
///
/// 与 [`path_tf`] 的判断结果一致：`path_tf(path)` 为 `true` 时，本函数返回
/// `Ok(())`；为 `false` 时返回 `Err(...)`，但本函数能告诉你是哪种失败原因。
///
/// # 示例
///
/// ```ignore
/// match TJIO::path_result("config.json") {
///     Ok(()) => println!("路径存在"),
///     Err(e) => eprintln!("检查失败：{e}"),
/// }
/// ```
pub fn path_result(path: impl AsRef<Path>) -> Result<(), String> {
    match std::fs::metadata(path.as_ref()) {
        Ok(_) => Ok(()),
        Err(err) => Err(match err.kind() {
            std::io::ErrorKind::NotFound => "路径不存在",
            std::io::ErrorKind::PermissionDenied => "权限不足",
            _ => "其它错误",
        }
        .to_string()),
    }
}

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
pub fn get_json<T>(path: impl AsRef<Path>) -> Result<T, &'static str>
where
    T: DeserializeOwned,
{
    let text = std::fs::read_to_string(path.as_ref()).map_err(|_| "读取文件失败")?;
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
pub fn get_file(path: impl AsRef<Path>) -> Result<String, String> {
    match std::fs::read_to_string(path.as_ref()) {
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
pub fn write_file(new: bool, data: String, path: impl AsRef<Path>) -> Result<String, String> {
    write_raw_file(new, &data, path.as_ref())?;
    Ok("写入成功".to_string())
}

/// 把 `data` 序列化为 JSON 后写入 `path` 指定的文件。
///
/// `data` 可以是任何实现了 `serde::Serialize` 的类型，包括各种嵌套的
/// `HashMap`（例如 `HashMap<String, HashMap<i32, String>>`）以及结构体。
/// 如需保留原变量，可以传入引用，例如
/// `TJIO::write_json(true, &data, 4, path)`。
///
/// `tab` 是每一级缩进使用的空格数。例如 `tab = 4` 时，每个子层级缩进 4 个空格；
/// `tab = 0` 时只换行、不缩进。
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
/// TJIO::write_json(true, data, 4, "config.json")?;
/// ```
pub fn write_json<T>(
    new: bool,
    data: T,
    tab: u32,
    path: impl AsRef<Path>,
) -> Result<String, String>
where
    T: Serialize,
{
    let path = path.as_ref();

    // new == false 时优先保证“路径不存在”这个错误约定。
    if !new && !path.exists() {
        return Err("路径不存在".to_string());
    }

    let indent = vec![b' '; tab as usize];
    let mut buf = Vec::new();
    {
        let formatter = serde_json::ser::PrettyFormatter::with_indent(&indent);
        let mut serializer = serde_json::Serializer::with_formatter(&mut buf, formatter);
        data.serialize(&mut serializer)
            .map_err(|_| "格式不符合".to_string())?;
    }

    let text = String::from_utf8(buf).map_err(|_| "格式不符合".to_string())?;
    write_file(new, text, path)
}

/// 真正的写文件逻辑，供 `write_file` 和 `write_json` 共用。
fn write_raw_file(new: bool, data: &str, path: &Path) -> Result<(), String> {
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
