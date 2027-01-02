//! 可执行文件路径相关工具。

use std::env;

/// 获取当前可执行文件所在的目录。
///
/// - 成功：返回目录路径的 `String`，例如 `C:\...\target\debug`
/// - 失败：返回可读的错误说明
pub fn get_path() -> Result<String, String> {
    let exe = env::current_exe().map_err(|e| format!("获取当前可执行文件路径失败: {e}"))?;

    let dir = exe
        .parent()
        .ok_or_else(|| format!("无法取得程序所在目录: {}", exe.display()))?;

    dir.to_str()
        .map(|s| s.to_string())
        .ok_or_else(|| format!("程序路径不是有效的 UTF-8: {}", dir.to_string_lossy()))
}
