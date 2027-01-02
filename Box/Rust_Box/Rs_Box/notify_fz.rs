//! 文件/文件夹变化监听（基于 notify-debouncer-full）。
//!
//! 用法：
//! ```ignore
//! notify_fz::run("E:\\某个文件夹", move |event| {
//!     println!("{event:?}");
//! }).unwrap();
//! ```
//!
//! 说明：
//! - `run` 不阻塞当前线程：内部启动监听线程，监听器注册完成后返回；
//!   事件通过 `fun` 回调，回调在监听线程中执行。
//! - `run` 返回 `Result<(), String>`，成功返回 `Ok(())`，失败返回中文原因。
//! - `run_prevent` 用来阻塞当前线程，防止程序在 `run` 返回后立即结束；
//!   在 Slint 程序中不需要调用它（`ui.run()` 本身会保持程序运行）。
//! - 传入文件路径时只上报这个文件的事件：`hear_path` 为文件路径，
//!   `path_xd` 为文件名，`ranking` 为 0。
//! - 传入文件夹路径时递归监听所有子文件/子文件夹，`ranking` 为相对监听
//!   文件夹的层级（直接子项为 1）。
//! - 回调里操作 Slint UI 时，请使用 `ui_weak.upgrade_in_event_loop(...)`
//!   或 `slint::invoke_from_event_loop(...)` 回到 UI 线程，不要直接操作 UI。
//! - 回调里不要做耗时操作，否则会阻塞后续事件的派发。
//! - 事件类型：创建 / 删除 / 修改 / 重命名。
//!   移出监听目录按“删除”上报，移入监听目录按“创建”上报。
//! - 文件夹监听时会忽略编辑器生成的备份文件（文件名以 `~` 结尾，如 `a.txt~`）。
//! - 重命名事件的 `other` 格式为 `旧文件名 => 新文件名`。

use std::path::{Component, Path, PathBuf};
use std::sync::mpsc;
use std::time::Duration;

use notify_debouncer_full::{
    new_debouncer,
    notify::{
        event::{ModifyKind, RenameMode},
        Error as NotifyError, ErrorKind as NotifyErrorKind, EventKind, RecursiveMode,
    },
    DebounceEventResult, DebouncedEvent,
};

/// 防抖窗口。编辑器的“写临时文件再改名替换”会在短时间内产生一串事件，
/// 在这里合并完再回调。
const DEBOUNCE_WINDOW: Duration = Duration::from_millis(500);

/// 一次文件变化事件。
#[allow(non_camel_case_types)]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct event {
    /// 该文件名
    pub name: String,
    /// 本次监听的文件夹或文件的路径（规范化后的绝对路径）
    pub hear_path: String,
    /// 该文件的绝对路径
    pub path: String,
    /// 相对于监听的文件夹的路径；如果只是监听这个文件则只显示文件名
    pub path_xd: String,
    /// 该文件的层级（相对于监听的文件夹，直接在文件夹下为 1，
    /// 再下一层为 2；如果监听的是文件则为 0）
    pub ranking: i32,
    /// 本次的事件类型：创建 / 删除 / 修改 / 重命名
    pub change_event: String,
    /// 目前只用来描述重命名事件，格式为 "旧文件名 => 新文件名"
    pub other: String,
}

/// 监听上下文，描述本次监听的是文件还是文件夹。
#[derive(Debug, Clone)]
struct WatchContext {
    /// 用户传入的监听路径（规范化后的绝对路径）。
    hear_path: PathBuf,
    /// 实际交给 notify 监听的根路径：
    /// 文件夹模式为文件夹本身，文件模式为其父文件夹（再按文件名过滤）。
    watch_root: PathBuf,
    /// 是否监听单个文件。
    file_mode: bool,
    /// 文件模式下要监听的目标文件绝对路径。
    target_file: Option<PathBuf>,
}

impl WatchContext {
    /// 判断某个事件路径是否与本次监听有关。
    fn relevant(&self, path: &Path) -> bool {
        if self.is_ignored(path) {
            return false;
        }
        match &self.target_file {
            Some(target) => same_path(path, target),
            None => true,
        }
    }

    /// 文件夹模式下忽略编辑器生成的备份文件（如 `a.txt~`）。
    /// 单文件模式下不启用，避免把用户明确监听的目标文件过滤掉。
    fn is_ignored(&self, path: &Path) -> bool {
        !self.file_mode && is_backup_file(path)
    }

    /// 构建要回调给用户的事件。
    fn make_event(&self, path: &Path, change_event: &str, other: String) -> event {
        let name = file_name(path);

        let (path_xd, ranking) = if self.file_mode {
            // 监听单个文件时：path_xd 只显示文件名，层级固定为 0。
            (name.clone(), 0)
        } else {
            match path.strip_prefix(&self.watch_root) {
                Ok(relative) => {
                    let ranking = relative
                        .components()
                        .filter(|component| matches!(component, Component::Normal(_)))
                        .count() as i32;
                    (relative.to_string_lossy().into_owned(), ranking)
                }
                // 理论上不会走到这里（事件路径都基于同一个 watch_root）；
                // 兜底时只返回文件名。
                Err(_) => (name.clone(), 1),
            }
        };

        event {
            name,
            hear_path: self.hear_path.to_string_lossy().into_owned(),
            path: path.to_string_lossy().into_owned(),
            path_xd,
            ranking,
            change_event: change_event.to_string(),
            other,
        }
    }
}

/// 开始监听路径，事件通过 `fun` 回调。
///
/// - `path`：文件或文件夹路径。文件夹会递归监听；文件只监听该文件。
/// - `fun`：每产生一个事件就调用一次，运行在后台监听线程。
///
/// 本函数不阻塞当前线程，监听器注册完成后返回；只要进程存活监听就一直有效。
/// 成功返回 `Ok(())`；路径不存在、创建监听器失败、监听失败等返回 `Err(中文原因)`。
///
/// 本函数返回后主线程如果马上结束（例如简单的测试程序），监听线程会随进程一起结束，
/// 可以在 `run` 之后调用 [`run_prevent`] 阻塞主线程。
///
/// # 示例
/// ```ignore
/// notify_fz::run("E:\\某个文件夹", move |event| {
///     println!(
///         "{} {} {} {} {}",
///         event.change_event, event.path_xd, event.ranking, event.path, event.other
///     );
/// }).unwrap();
/// ```
pub fn run<F>(path: &str, fun: F) -> Result<(), String>
where
    F: FnMut(event) + Send + 'static,
{
    start(path, fun)
}

/// 阻塞当前线程，防止程序在 `run` 返回后立即结束。
///
/// 不占用 CPU，永远不会返回；一般配合 [`run`] 在测试或简单示例程序中使用：
///
/// ```ignore
/// notify_fz::run("E:\\某个文件夹", move |event| {
///     println!("{event:?}");
/// }).unwrap();
/// notify_fz::run_prevent();
/// ```
///
/// 在 Slint 程序中不需要调用它（`ui.run()` 本身就会保持程序运行）。
pub fn run_prevent() -> ! {
    loop {
        std::thread::park();
    }
}

/// 启动监听线程并等待监听器注册完成。
fn start<F>(path: &str, mut fun: F) -> Result<(), String>
where
    F: FnMut(event) + Send + 'static,
{
    let absolute = absolute_path(path)?;
    let metadata = std::fs::metadata(&absolute)
        .map_err(|error| format!("无法访问监听路径 {}: {error}", absolute.display()))?;

    let file_mode = metadata.is_file();
    if !file_mode && !metadata.is_dir() {
        return Err(format!(
            "监听路径既不是文件也不是文件夹: {}",
            absolute.display()
        ));
    }

    // 文件模式监听父文件夹再按文件名过滤：这样文件被改名/删除后重建时
    // 监听依然有效，而且在各平台都能拿到完整的重命名事件。
    let watch_root = if file_mode {
        absolute
            .parent()
            .ok_or_else(|| format!("文件路径没有父文件夹: {}", absolute.display()))?
            .to_path_buf()
    } else {
        absolute.clone()
    };

    let recursive_mode = if file_mode {
        RecursiveMode::NonRecursive
    } else {
        RecursiveMode::Recursive
    };

    let context = WatchContext {
        hear_path: absolute.clone(),
        watch_root: watch_root.clone(),
        file_mode,
        target_file: if file_mode { Some(absolute) } else { None },
    };

    // 监听器创建并 watch 成功后，本函数才返回。
    let (ready_tx, ready_rx) = mpsc::channel::<Result<(), String>>();

    std::thread::Builder::new()
        .name("notify_fz".to_string())
        .spawn(move || {
            let event_handler = move |result: DebounceEventResult| match result {
                Ok(events) => {
                    for debounced in &events {
                        emit_debounced(debounced, &context, &mut fun);
                    }
                }
                Err(errors) => {
                    for error in errors {
                        eprintln!("notify_fz: 监听出错: {}", describe_notify_error(&error));
                    }
                }
            };

            let mut debouncer = match new_debouncer(DEBOUNCE_WINDOW, None, event_handler) {
                Ok(debouncer) => debouncer,
                Err(error) => {
                    let reason = format!("创建监听器失败: {}", describe_notify_error(&error));
                    let _ = ready_tx.send(Err(reason));
                    return;
                }
            };

            if let Err(error) = debouncer.watch(&watch_root, recursive_mode) {
                let reason = format!(
                    "监听路径失败 {}: {}",
                    watch_root.display(),
                    describe_notify_error(&error)
                );
                let _ = ready_tx.send(Err(reason));
                return;
            }

            let _ = ready_tx.send(Ok(()));

            // debouncer 被 drop 后监听会停止，这里让线程一直挂起以保活。
            loop {
                std::thread::park();
            }
        })
        .map_err(|error| format!("启动监听线程失败: {error}"))?;

    match ready_rx.recv() {
        Ok(result) => result,
        Err(_) => Err("监听线程意外退出".to_string()),
    }
}

/// 把 notify 的防抖事件转换成用户要的 `event` 并回调。
fn emit_debounced<F>(debounced: &DebouncedEvent, context: &WatchContext, fun: &mut F)
where
    F: FnMut(event),
{
    // 事件可能丢失时的“重新扫描”标记，不是具体的文件变化，忽略。
    if debounced.need_rescan() {
        return;
    }

    match &debounced.kind {
        EventKind::Create(_) => {
            emit_plain(&debounced.paths, context, fun, "创建");
        }
        EventKind::Remove(_) => {
            emit_plain(&debounced.paths, context, fun, "删除");
        }
        EventKind::Modify(ModifyKind::Name(RenameMode::Both)) => {
            // 完整重命名事件：paths = [旧路径, 新路径]。
            if let [from, to, ..] = debounced.paths.as_slice()
                && !context.is_ignored(to)
                && (context.relevant(from) || context.relevant(to))
            {
                let other = format!("{} => {}", file_name(from), file_name(to));
                fun(context.make_event(to, "重命名", other));
            }
        }
        EventKind::Modify(ModifyKind::Name(RenameMode::From)) => {
            // 只拿到旧路径（移出监听目录，或没配对上）：按删除上报。
            emit_plain(&debounced.paths, context, fun, "删除");
        }
        EventKind::Modify(ModifyKind::Name(RenameMode::To)) => {
            // 只拿到新路径（移入监听目录，或没配对上）：按创建上报。
            emit_plain(&debounced.paths, context, fun, "创建");
        }
        EventKind::Modify(ModifyKind::Name(RenameMode::Any)) => {
            // FSEvents 只报“这个路径被改名了”，旧路径未知。
            // 新路径现在存在就按创建、不存在就按删除上报。
            for path in &debounced.paths {
                if context.relevant(path) {
                    let change_event = if path.exists() { "创建" } else { "删除" };
                    fun(context.make_event(path, change_event, String::new()));
                }
            }
        }
        EventKind::Modify(ModifyKind::Name(_)) => {}
        EventKind::Modify(ModifyKind::Metadata(_)) => {
            // 只关心数据内容变化，忽略权限/时间戳等元数据变化。
        }
        EventKind::Modify(_) => {
            // 文件夹内容变化时，系统还会给父文件夹本身报一条“修改”
            // （例如新建文件会让文件夹的修改时间变化）。这里只上报文件的修改。
            for path in &debounced.paths {
                if context.relevant(path) && !path.is_dir() {
                    fun(context.make_event(path, "修改", String::new()));
                }
            }
        }
        EventKind::Access(_) | EventKind::Other | EventKind::Any => {}
    }
}

/// 对每个路径生成同类型的创建/删除事件。
fn emit_plain<F>(paths: &[PathBuf], context: &WatchContext, fun: &mut F, change_event: &str)
where
    F: FnMut(event),
{
    for path in paths {
        if context.relevant(path) {
            fun(context.make_event(path, change_event, String::new()));
        }
    }
}

/// 取路径的文件名部分。
fn file_name(path: &Path) -> String {
    path.file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default()
}

/// 是否是编辑器生成的备份文件（文件名以 `~` 结尾）。
fn is_backup_file(path: &Path) -> bool {
    path.file_name()
        .is_some_and(|name| name.to_string_lossy().ends_with('~'))
}

/// 把 notify 的错误种类转换成中文说明。
fn describe_notify_error(error: &NotifyError) -> String {
    let mut text = match &error.kind {
        NotifyErrorKind::PathNotFound => "路径不存在".to_string(),
        NotifyErrorKind::WatchNotFound => "没有找到对应的监听项".to_string(),
        NotifyErrorKind::InvalidConfig(_) => "监听配置无效".to_string(),
        NotifyErrorKind::MaxFilesWatch => "系统允许同时监听的文件数量已达上限".to_string(),
        NotifyErrorKind::WatchStartFailed => "启动文件变化监听失败".to_string(),
        NotifyErrorKind::Io(io_error) => format!("系统 IO 错误: {io_error}"),
        NotifyErrorKind::Generic(message) => format!("底层错误: {message}"),
        _ => "未知错误".to_string(),
    };

    if !error.paths.is_empty() {
        let paths = error
            .paths
            .iter()
            .map(|path| path.display().to_string())
            .collect::<Vec<_>>()
            .join("、");
        text = format!("{text}（路径: {paths}）");
    }

    text
}

/// 转成规范化的绝对路径（不解析符号链接，避免 Windows 下出现 `\\?\` 前缀）。
fn absolute_path(path: &str) -> Result<PathBuf, String> {
    let path = Path::new(path);
    let absolute = if path.is_absolute() {
        path.to_path_buf()
    } else {
        std::env::current_dir()
            .map_err(|error| format!("获取当前目录失败: {error}"))?
            .join(path)
    };
    Ok(normalize(&absolute))
}

/// 去掉路径中的 `.`，并处理 `..`。
fn normalize(path: &Path) -> PathBuf {
    let mut result = PathBuf::new();
    for component in path.components() {
        match component {
            Component::CurDir => {}
            Component::ParentDir => {
                result.pop();
            }
            other => result.push(other.as_os_str()),
        }
    }
    result
}

/// 比较两个路径是否指向同一个位置。
/// Windows 路径不区分大小写，这里按 ASCII 忽略大小写做兜底比较。
fn same_path(left: &Path, right: &Path) -> bool {
    if left == right {
        return true;
    }

    #[cfg(windows)]
    {
        return left
            .to_string_lossy()
            .eq_ignore_ascii_case(&right.to_string_lossy());
    }

    #[cfg(not(windows))]
    {
        false
    }
}
