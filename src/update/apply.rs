//! @author 十四叔
//! @date 2026/12/07
//!
//! 应用目录替换与回滚原语: 可写探测、备份、逐文件"临时写 + rename"、失败还原。
//! 只覆盖包内文件, 不删除包外文件; 主程序最后替换, 失败时旧版本仍可启动。

use std::fs;
use std::path::{Path, PathBuf};
use std::thread;
use std::time::Duration;

/// 单文件替换重试次数 (容忍杀软短暂占用)。
const REPLACE_RETRIES: usize = 3;
/// 重试间隔。
const RETRY_DELAY: Duration = Duration::from_millis(300);

/// 替换失败原因 (静态文案)。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ApplyError {
    /// 应用目录不可写。
    NotWritable,
    /// 暂存区含不安全路径。
    UnsafePath,
    /// 备份失败。
    BackupFailed,
    /// 替换失败 (已尝试回滚)。
    ReplaceFailed,
    /// 回滚失败 (需要人工恢复)。
    RollbackFailed,
    /// 本地文件操作失败。
    Io,
}

impl ApplyError {
    /// 可读静态原因 (UI/日志共用)。
    pub fn line(self) -> &'static str {
        match self {
            Self::NotWritable => "更新失败：应用目录不可写",
            Self::UnsafePath => "更新失败：暂存区包含不安全路径",
            Self::BackupFailed => "更新失败：备份旧文件失败",
            Self::ReplaceFailed => "更新失败：替换文件失败（已回滚）",
            Self::RollbackFailed => "更新失败：回滚失败，请手动重新安装",
            Self::Io => "更新失败：本地文件操作失败",
        }
    }
}

/// 一次替换的结果。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ApplyOutcome {
    /// 替换的文件数。
    pub files: usize,
}

/// 探测目录可写 (创建并删除探针文件)。
pub fn probe_writable(dir: &Path) -> Result<(), ApplyError> {
    let probe = dir.join(format!(".danqing-update-probe-{}", std::process::id()));
    fs::write(&probe, b"probe").map_err(|_| ApplyError::NotWritable)?;
    fs::remove_file(&probe).map_err(|_| ApplyError::NotWritable)
}

/// 收集暂存区内的文件相对路径 (`/` 分隔, 排序)。
///
/// 符号链接一律拒绝; 目录不进入清单 (替换时按文件逐级建父目录)。
pub fn collect_stage_files(stage: &Path) -> Result<Vec<String>, ApplyError> {
    let mut files = Vec::new();
    walk_stage(stage, stage, &mut files)?;
    files.sort();
    Ok(files)
}

/// 备份目标目录中将被覆盖的文件到 `backup` (保留相对路径)。
///
/// 目标中不存在的文件不创建空备份; 回滚时据此删除新文件。
pub fn backup_files(target: &Path, files: &[String], backup: &Path) -> Result<(), ApplyError> {
    for relative in files {
        let source = target.join(safe_relative(relative)?);
        if !source.exists() {
            continue;
        }
        if !source.is_file() {
            return Err(ApplyError::BackupFailed);
        }
        let dest = backup.join(safe_relative(relative)?);
        if let Some(parent) = dest.parent() {
            fs::create_dir_all(parent).map_err(|_| ApplyError::BackupFailed)?;
        }
        fs::copy(&source, &dest).map_err(|_| ApplyError::BackupFailed)?;
    }
    Ok(())
}

/// 把暂存区文件替换到目标目录 (主程序最后写; 失败交由调用方回滚)。
pub fn replace_files(
    stage: &Path,
    target: &Path,
    files: &[String],
    exe_name: &str,
) -> Result<(), ApplyError> {
    replace_files_with(stage, target, files, exe_name, None)
}

/// 从备份还原: 备份里有的文件写回, 备份里没有的新文件删除。主程序最后写。
pub fn restore_files(backup: &Path, target: &Path, files: &[String]) -> Result<(), ApplyError> {
    for relative in ordered(files, exe_name_of(files)) {
        let source = backup.join(safe_relative(&relative)?);
        let dest = target.join(safe_relative(&relative)?);
        if source.is_file() {
            replace_one(&source, &dest, None)?;
        } else {
            fs::remove_file(&dest).ok();
        }
    }
    Ok(())
}

/// 完整替换流程: 可写探测 → 收集 → 备份 → 替换 (失败自动回滚)。
///
/// 备份目录固定在 `stage` 的同级 `backup/`。
pub fn apply_from_stage(
    stage: &Path,
    target: &Path,
    exe_name: &str,
) -> Result<ApplyOutcome, ApplyError> {
    probe_writable(target)?;
    let files = collect_stage_files(stage)?;
    let backup = backup_dir(stage)?;
    if backup.exists() {
        fs::remove_dir_all(&backup).map_err(|_| ApplyError::BackupFailed)?;
    }
    backup_files(target, &files, &backup)?;
    match replace_files_with(stage, target, &files, exe_name, None) {
        Ok(()) => Ok(ApplyOutcome { files: files.len() }),
        Err(error) => match restore_files(&backup, target, &files) {
            Ok(()) => Err(error),
            Err(_) => Err(ApplyError::RollbackFailed),
        },
    }
}

/// 备份目录: `<stage 的父目录>/backup`。
pub fn backup_dir(stage: &Path) -> Result<PathBuf, ApplyError> {
    stage
        .parent()
        .map(|parent| parent.join("backup"))
        .ok_or(ApplyError::Io)
}

fn replace_files_with(
    stage: &Path,
    target: &Path,
    files: &[String],
    exe_name: &str,
    fail_after: Option<usize>,
) -> Result<(), ApplyError> {
    for (index, relative) in ordered(files, exe_name).into_iter().enumerate() {
        if fail_after == Some(index) {
            return Err(ApplyError::ReplaceFailed);
        }
        let source = stage.join(safe_relative(&relative)?);
        if !source.is_file() {
            return Err(ApplyError::Io);
        }
        let dest = target.join(safe_relative(&relative)?);
        if let Some(parent) = dest.parent() {
            fs::create_dir_all(parent).map_err(|_| ApplyError::Io)?;
        }
        replace_one(&source, &dest, Some(ApplyError::ReplaceFailed))?;
    }
    Ok(())
}

fn replace_one(source: &Path, dest: &Path, error: Option<ApplyError>) -> Result<(), ApplyError> {
    let error_kind = error.unwrap_or(ApplyError::Io);
    let parent = dest.parent().ok_or(ApplyError::Io)?;
    let file_name = dest
        .file_name()
        .and_then(|name| name.to_str())
        .ok_or(ApplyError::Io)?;
    let temp = parent.join(format!(".{file_name}.tmp-{}", std::process::id()));
    let mut last_error = None;
    for _ in 0..REPLACE_RETRIES {
        let attempt = (|| -> std::io::Result<()> {
            fs::copy(source, &temp)?;
            fs::remove_file(dest).ok();
            fs::rename(&temp, dest)?;
            Ok(())
        })();
        match attempt {
            Ok(()) => return Ok(()),
            Err(err) => {
                last_error = Some(err);
                let _ = fs::remove_file(&temp);
                thread::sleep(RETRY_DELAY);
            }
        }
    }
    log::warn!("替换文件失败: {} ({last_error:?})", dest.display());
    Err(error_kind)
}

fn walk_stage(dir: &Path, base: &Path, out: &mut Vec<String>) -> Result<(), ApplyError> {
    let entries = fs::read_dir(dir).map_err(|_| ApplyError::Io)?;
    for entry in entries {
        let entry = entry.map_err(|_| ApplyError::Io)?;
        let file_type = entry.file_type().map_err(|_| ApplyError::Io)?;
        if file_type.is_symlink() {
            return Err(ApplyError::UnsafePath);
        }
        if file_type.is_dir() {
            walk_stage(&entry.path(), base, out)?;
            continue;
        }
        if !file_type.is_file() {
            return Err(ApplyError::UnsafePath);
        }
        let path = entry.path();
        let relative = path
            .strip_prefix(base)
            .map_err(|_| ApplyError::UnsafePath)?;
        let relative = relative.to_string_lossy().replace('\\', "/");
        safe_relative(&relative)?;
        out.push(relative);
    }
    Ok(())
}

fn safe_relative(relative: &str) -> Result<PathBuf, ApplyError> {
    if relative.contains(':') || relative.starts_with('/') || relative.starts_with('\\') {
        return Err(ApplyError::UnsafePath);
    }
    let mut path = PathBuf::new();
    for part in relative.split(['/', '\\']) {
        if part.is_empty() || part == "." {
            continue;
        }
        if part == ".." {
            return Err(ApplyError::UnsafePath);
        }
        path.push(part);
    }
    if path.as_os_str().is_empty() {
        return Err(ApplyError::UnsafePath);
    }
    Ok(path)
}

fn ordered(files: &[String], exe_name: &str) -> Vec<String> {
    let mut ordered = files.to_vec();
    ordered.sort_by_key(|relative| relative.eq_ignore_ascii_case(exe_name));
    ordered
}

/// 从清单里推断主程序名: 以 `.exe` 结尾的根级文件。
fn exe_name_of(files: &[String]) -> &str {
    files
        .iter()
        .find(|relative| !relative.contains('/') && relative.to_ascii_lowercase().ends_with(".exe"))
        .map(String::as_str)
        .unwrap_or("")
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU64, Ordering};

    static TEMP_SEQ: AtomicU64 = AtomicU64::new(0);

    const EXE: &str = "danqing-weilu.exe";

    fn temp_dir(tag: &str) -> PathBuf {
        let seq = TEMP_SEQ.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!(
            "danqing-update-apply-{}-{tag}-{seq}",
            std::process::id()
        ));
        fs::create_dir_all(&path).expect("建临时目录");
        path
    }

    fn write(path: &Path, bytes: &[u8]) {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).expect("建父目录");
        }
        fs::write(path, bytes).expect("写文件");
    }

    fn read(path: &Path) -> Vec<u8> {
        fs::read(path).expect("读文件")
    }

    #[test]
    fn probe_reports_writable_and_rejects_file_path() {
        let dir = temp_dir("probe");
        probe_writable(&dir).expect("目录应可写");
        let file = dir.join("not-a-dir");
        write(&file, b"x");
        assert_eq!(probe_writable(&file), Err(ApplyError::NotWritable));
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn stage_files_are_collected_relative_and_sorted() {
        let dir = temp_dir("collect");
        let stage = dir.join("stage");
        write(&stage.join("assets/b.txt"), b"b");
        write(&stage.join("assets/a/b.txt"), b"ab");
        write(&stage.join(EXE), b"exe");
        fs::create_dir_all(stage.join("empty")).expect("空目录");
        let files = collect_stage_files(&stage).expect("收集");
        assert_eq!(
            files,
            vec![
                "assets/a/b.txt".to_string(),
                "assets/b.txt".to_string(),
                EXE.to_string()
            ]
        );
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn backup_only_copies_existing_files() {
        let dir = temp_dir("backup");
        let target = dir.join("target");
        let backup = dir.join("backup");
        write(&target.join("assets/a.txt"), b"old-a");
        write(&target.join("stays.txt"), b"stay");
        let files = vec!["assets/a.txt".to_string(), "new.txt".to_string()];
        backup_files(&target, &files, &backup).expect("备份");
        assert_eq!(read(&backup.join("assets/a.txt")), b"old-a");
        assert!(!backup.join("new.txt").exists());
        assert!(!backup.join("stays.txt").exists());
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn replace_updates_package_files_and_preserves_others() {
        let dir = temp_dir("replace");
        let stage = dir.join("stage");
        let target = dir.join("target");
        write(&stage.join(EXE), b"new-exe");
        write(&stage.join("assets/a.txt"), b"new-a");
        write(&stage.join("new.txt"), b"new");
        write(&target.join(EXE), b"old-exe");
        write(&target.join("assets/a.txt"), b"old-a");
        write(&target.join("user-note.txt"), b"user");
        let files = collect_stage_files(&stage).expect("收集");
        replace_files(&stage, &target, &files, EXE).expect("替换");
        assert_eq!(read(&target.join(EXE)), b"new-exe");
        assert_eq!(read(&target.join("assets/a.txt")), b"new-a");
        assert_eq!(read(&target.join("new.txt")), b"new");
        assert_eq!(read(&target.join("user-note.txt")), b"user");
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn restore_brings_back_backup_and_removes_new_files() {
        let dir = temp_dir("restore");
        let target = dir.join("target");
        let backup = dir.join("backup");
        write(&target.join("a.txt"), b"new-a");
        write(&target.join("new.txt"), b"new");
        write(&backup.join("a.txt"), b"old-a");
        let files = vec!["a.txt".to_string(), "new.txt".to_string()];
        restore_files(&backup, &target, &files).expect("回滚");
        assert_eq!(read(&target.join("a.txt")), b"old-a");
        assert!(!target.join("new.txt").exists());
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn partial_replace_failure_can_be_rolled_back() {
        let dir = temp_dir("rollback");
        let stage = dir.join("stage");
        let target = dir.join("target");
        write(&stage.join(EXE), b"new-exe");
        write(&stage.join("assets/a.txt"), b"new-a");
        write(&target.join(EXE), b"old-exe");
        write(&target.join("assets/a.txt"), b"old-a");
        let files = collect_stage_files(&stage).expect("收集");
        let backup = dir.join("backup");
        backup_files(&target, &files, &backup).expect("备份");
        let error =
            replace_files_with(&stage, &target, &files, EXE, Some(1)).expect_err("应模拟失败");
        assert_eq!(error, ApplyError::ReplaceFailed);
        restore_files(&backup, &target, &files).expect("回滚");
        assert_eq!(read(&target.join(EXE)), b"old-exe");
        assert_eq!(read(&target.join("assets/a.txt")), b"old-a");
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn apply_from_stage_replaces_and_keeps_user_files() {
        let dir = temp_dir("apply");
        let stage = dir.join("updates/0.2.0/stage");
        let target = dir.join("app");
        write(&stage.join(EXE), b"new-exe");
        write(&stage.join("assets/logo.png"), b"logo");
        write(&target.join(EXE), b"old-exe");
        write(&target.join("user.txt"), b"user");
        let outcome = apply_from_stage(&stage, &target, EXE).expect("替换");
        assert_eq!(outcome.files, 2);
        assert_eq!(read(&target.join(EXE)), b"new-exe");
        assert_eq!(read(&target.join("assets/logo.png")), b"logo");
        assert_eq!(read(&target.join("user.txt")), b"user");
        assert_eq!(read(&backup_dir(&stage).unwrap().join(EXE)), b"old-exe");
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn unsafe_relative_paths_are_rejected() {
        for bad in [
            "../evil.txt",
            "a/../../evil.txt",
            "C:/evil.txt",
            "/evil.txt",
            "",
        ] {
            assert_eq!(safe_relative(bad), Err(ApplyError::UnsafePath), "{bad}");
        }
        assert!(safe_relative("assets/a.txt").is_ok());
    }
}
