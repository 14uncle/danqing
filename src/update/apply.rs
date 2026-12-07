//! @author 十四叔
//! @date 2026/12/07
//!
//! 应用目录替换与回滚原语: 可写探测、备份、逐文件"临时写 + rename"、失败还原。
//! 只覆盖包内文件, 不删除包外文件; 主程序最后替换, 失败时旧版本仍可启动。

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::thread;
use std::time::Duration;

use serde::{Deserialize, Serialize};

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
    /// helper 参数缺失/非法。
    InvalidArgs,
    /// 等待主进程退出超时。
    WaitTimeout,
    /// 暂存区缺少主程序。
    MissingExe,
    /// 拉起新/旧主程序失败。
    LaunchFailed,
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
            Self::InvalidArgs => "更新失败：helper 参数非法",
            Self::WaitTimeout => "更新失败：等待主程序退出超时",
            Self::MissingExe => "更新失败：暂存区缺少主程序",
            Self::LaunchFailed => "更新失败：拉起主程序失败",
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

// ---------------------------------------------------------------------------
// helper 进程协议: 主进程退出后替换文件并重启。
// ---------------------------------------------------------------------------

/// helper 隐藏参数。
pub const HELPER_FLAG: &str = "--apply-update";
/// 等待主进程退出的默认上限。
pub const HELPER_WAIT: Duration = Duration::from_secs(30);

/// helper 启动参数 (不含程序名)。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HelperArgs {
    /// 已校验并解压的暂存区。
    pub stage: PathBuf,
    /// 应用目录。
    pub target: PathBuf,
    /// 等待退出的主进程 PID。
    pub wait_pid: u32,
    /// 重启的目标主程序 (必须在 `target` 内)。
    pub relaunch: PathBuf,
}

/// 是否 helper 调用 (`args` 不含程序名)。
pub fn is_helper_invocation(args: &[String]) -> bool {
    args.first().is_some_and(|arg| arg.as_str() == HELPER_FLAG)
}

/// 解析 helper 参数; 缺项/未知项一律拒绝。
pub fn parse_helper_args(args: &[String]) -> Result<HelperArgs, ApplyError> {
    let mut flag = false;
    let mut stage = None;
    let mut target = None;
    let mut wait_pid = None;
    let mut relaunch = None;
    let mut iter = args.iter();
    while let Some(arg) = iter.next() {
        match arg.as_str() {
            HELPER_FLAG => flag = true,
            "--stage" => stage = Some(PathBuf::from(next_arg(&mut iter)?)),
            "--target" => target = Some(PathBuf::from(next_arg(&mut iter)?)),
            "--wait-pid" => {
                let parsed: u32 = next_arg(&mut iter)?
                    .parse()
                    .map_err(|_| ApplyError::InvalidArgs)?;
                if parsed == 0 {
                    return Err(ApplyError::InvalidArgs);
                }
                wait_pid = Some(parsed);
            }
            "--relaunch" => relaunch = Some(PathBuf::from(next_arg(&mut iter)?)),
            _ => return Err(ApplyError::InvalidArgs),
        }
    }
    if !flag {
        return Err(ApplyError::InvalidArgs);
    }
    Ok(HelperArgs {
        stage: stage.ok_or(ApplyError::InvalidArgs)?,
        target: target.ok_or(ApplyError::InvalidArgs)?,
        wait_pid: wait_pid.ok_or(ApplyError::InvalidArgs)?,
        relaunch: relaunch.ok_or(ApplyError::InvalidArgs)?,
    })
}

fn next_arg<'a>(iter: &mut std::slice::Iter<'a, String>) -> Result<&'a str, ApplyError> {
    iter.next()
        .map(String::as_str)
        .ok_or(ApplyError::InvalidArgs)
}

/// helper 结果文件内容 (静态原因, 无包内容/用户数据)。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ApplyResult {
    /// 是否成功。
    pub ok: bool,
    /// 目标版本 (取自 stage 的父目录名)。
    pub version: String,
    /// 失败静态原因。
    pub reason: Option<String>,
    /// 应用目录。
    pub target: String,
}

impl ApplyResult {
    fn failure(args: &HelperArgs, error: ApplyError) -> Self {
        Self {
            ok: false,
            version: version_of(&args.stage),
            reason: Some(error.line().to_string()),
            target: args.target.display().to_string(),
        }
    }
}

/// 结果文件: `<data-dir>/updates/last-result.json` (stage 的上两级)。
pub fn result_path(stage: &Path) -> Result<PathBuf, ApplyError> {
    let version_dir = stage.parent().ok_or(ApplyError::Io)?;
    let updates_dir = version_dir.parent().ok_or(ApplyError::Io)?;
    Ok(updates_dir.join("last-result.json"))
}

/// 写结果文件 (原子写)。
pub fn write_result(path: &Path, result: &ApplyResult) -> Result<(), ApplyError> {
    let json = serde_json::to_vec_pretty(result).map_err(|_| ApplyError::Io)?;
    crate::persist::atomic_save(path, &json).map_err(|_| ApplyError::Io)
}

/// 读结果文件 (缺失/损坏 → None)。
pub fn read_result(path: &Path) -> Option<ApplyResult> {
    let text = fs::read_to_string(path).ok()?;
    serde_json::from_str(&text).ok()
}

/// helper 主流程: 等主进程退出 → 替换 → 重启 → 写结果。
pub fn run_helper(args: &HelperArgs) -> Result<ApplyOutcome, ApplyError> {
    run_helper_inner(args, HELPER_WAIT, &|exe| relaunch(exe, &args.target))
}

fn run_helper_inner(
    args: &HelperArgs,
    wait_timeout: Duration,
    relaunch_fn: &dyn Fn(&Path) -> Result<(), ApplyError>,
) -> Result<ApplyOutcome, ApplyError> {
    let result_file = result_path(&args.stage)?;
    if !args.relaunch.starts_with(&args.target) {
        return Err(ApplyError::InvalidArgs);
    }
    if !wait_for_pid(args.wait_pid, wait_timeout) {
        let _ = write_result(
            &result_file,
            &ApplyResult::failure(args, ApplyError::WaitTimeout),
        );
        return Err(ApplyError::WaitTimeout);
    }
    let exe_name = args
        .relaunch
        .file_name()
        .and_then(|name| name.to_str())
        .ok_or(ApplyError::InvalidArgs)?;
    if !args.stage.join(exe_name).is_file() {
        let error = ApplyError::MissingExe;
        let _ = write_result(&result_file, &ApplyResult::failure(args, error));
        let _ = relaunch_fn(&args.relaunch);
        return Err(error);
    }
    match apply_from_stage(&args.stage, &args.target, exe_name) {
        Ok(outcome) => {
            // 结果先落盘再重启：新进程启动时同步读 last-result.json，不能竞态。
            let result = ApplyResult {
                ok: true,
                version: version_of(&args.stage),
                reason: None,
                target: args.target.display().to_string(),
            };
            let _ = write_result(&result_file, &result);
            if let Err(error) = relaunch_fn(&args.relaunch) {
                let _ = write_result(&result_file, &ApplyResult::failure(args, error));
                return Err(error);
            }
            Ok(outcome)
        }
        Err(error) => {
            let _ = write_result(&result_file, &ApplyResult::failure(args, error));
            let _ = relaunch_fn(&args.relaunch);
            Err(error)
        }
    }
}

/// 拉起主程序 (工作目录 = 应用目录)。
pub fn relaunch(exe: &Path, working_dir: &Path) -> Result<(), ApplyError> {
    if !exe.is_file() {
        return Err(ApplyError::LaunchFailed);
    }
    Command::new(exe)
        .current_dir(working_dir)
        .spawn()
        .map_err(|_| ApplyError::LaunchFailed)?;
    Ok(())
}

#[cfg(windows)]
fn wait_for_pid(pid: u32, timeout: Duration) -> bool {
    use windows_sys::Win32::Foundation::{
        CloseHandle, ERROR_INVALID_PARAMETER, GetLastError, WAIT_OBJECT_0,
    };
    use windows_sys::Win32::System::Threading::{
        OpenProcess, PROCESS_SYNCHRONIZE, WaitForSingleObject,
    };

    // 进程可能刚退出, OpenProcess 短暂失败: 重试几次。
    // 只有「参数无效」(进程不存在) 才判已退出; 访问拒绝等一律按未退出，
    // 让 helper 超时中止，避免对仍在运行的 exe 做替换后拉起第二实例。
    let mut handle = std::ptr::null_mut();
    let mut last_error = 0;
    for _ in 0..5 {
        handle = unsafe { OpenProcess(PROCESS_SYNCHRONIZE, 0, pid) };
        if !handle.is_null() {
            break;
        }
        last_error = unsafe { GetLastError() };
        thread::sleep(Duration::from_millis(200));
    }
    if handle.is_null() {
        return last_error == ERROR_INVALID_PARAMETER;
    }
    let millis = timeout.as_millis().min(u128::from(u32::MAX)) as u32;
    let event = unsafe { WaitForSingleObject(handle, millis) };
    unsafe { CloseHandle(handle) };
    event == WAIT_OBJECT_0
}

#[cfg(not(windows))]
fn wait_for_pid(_pid: u32, _timeout: Duration) -> bool {
    false
}

fn version_of(stage: &Path) -> String {
    stage
        .parent()
        .and_then(|parent| parent.file_name())
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default()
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
    for attempt in 0..=REPLACE_RETRIES {
        let result = (|| -> std::io::Result<()> {
            fs::copy(source, &temp)?;
            // Windows rename 走 MoveFileEx(REPLACE_EXISTING)：不先删目标，
            // 避免「旧文件已删、新文件未到」的半写窗口。
            fs::rename(&temp, dest)?;
            Ok(())
        })();
        match result {
            Ok(()) => return Ok(()),
            Err(err) => {
                last_error = Some(err);
                let _ = fs::remove_file(&temp);
                if attempt < REPLACE_RETRIES {
                    thread::sleep(RETRY_DELAY);
                }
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

    #[test]
    fn helper_args_parse_and_reject_invalid() {
        let args: Vec<String> = [
            HELPER_FLAG,
            "--stage",
            "C:/data/updates/0.2.0/stage",
            "--target",
            "C:/app",
            "--wait-pid",
            "123",
            "--relaunch",
            "C:/app/danqing-weilu.exe",
        ]
        .iter()
        .map(|arg| arg.to_string())
        .collect();
        let parsed = parse_helper_args(&args).expect("合法参数");
        assert_eq!(parsed.wait_pid, 123);
        assert_eq!(parsed.stage, PathBuf::from("C:/data/updates/0.2.0/stage"));
        assert!(is_helper_invocation(&args));
        assert!(!is_helper_invocation(&args[1..]));

        let mut missing = args.clone();
        missing.truncate(6);
        assert_eq!(parse_helper_args(&missing), Err(ApplyError::InvalidArgs));

        let mut unknown = args.clone();
        unknown.push("--x".to_string());
        assert_eq!(parse_helper_args(&unknown), Err(ApplyError::InvalidArgs));

        let mut zero_pid = args.clone();
        zero_pid[6] = "0".to_string();
        assert_eq!(parse_helper_args(&zero_pid), Err(ApplyError::InvalidArgs));
    }

    #[test]
    fn result_file_roundtrip() {
        let dir = temp_dir("result");
        let stage = dir.join("updates/0.2.0/stage");
        fs::create_dir_all(&stage).expect("建 stage");
        let path = result_path(&stage).expect("结果路径");
        let result = ApplyResult {
            ok: false,
            version: "0.2.0".to_string(),
            reason: Some(ApplyError::NotWritable.line().to_string()),
            target: "C:/app".to_string(),
        };
        write_result(&path, &result).expect("写结果");
        assert_eq!(read_result(&path), Some(result));
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn relaunch_missing_exe_is_rejected() {
        let dir = temp_dir("launch");
        assert_eq!(
            relaunch(&dir.join("missing.exe"), &dir),
            Err(ApplyError::LaunchFailed)
        );
        let _ = fs::remove_dir_all(dir);
    }

    #[cfg(windows)]
    #[test]
    fn wait_for_pid_detects_exit_and_timeout() {
        let mut child = Command::new("cmd")
            .args(["/C", "exit"])
            .spawn()
            .expect("spawn");
        let pid = child.id();
        assert!(wait_for_pid(pid, Duration::from_secs(5)));
        let _ = child.wait();

        let mut child = Command::new("cmd")
            .args(["/C", "ping", "-n", "6", "127.0.0.1"])
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .spawn()
            .expect("spawn");
        let pid = child.id();
        assert!(!wait_for_pid(pid, Duration::from_millis(100)));
        let _ = child.kill();
        let _ = child.wait();
    }

    #[cfg(windows)]
    #[test]
    fn run_helper_replaces_and_relaunches_on_success() {
        let dir = temp_dir("helper-ok");
        let stage = dir.join("updates/0.2.0/stage");
        let target = dir.join("app");
        write(&stage.join(EXE), b"new-exe");
        write(&stage.join("assets/a.txt"), b"new-a");
        write(&target.join(EXE), b"old-exe");
        let mut child = Command::new("cmd")
            .args(["/C", "exit"])
            .spawn()
            .expect("spawn");
        let args = HelperArgs {
            stage: stage.clone(),
            target: target.clone(),
            wait_pid: child.id(),
            relaunch: target.join(EXE),
        };
        let launched = std::cell::RefCell::new(Vec::new());
        let result_file = result_path(&stage).expect("结果路径");
        let outcome = run_helper_inner(&args, Duration::from_secs(5), &|exe| {
            // 结果必须先于重启落盘，重启后的应用启动即读。
            let written = read_result(&result_file).expect("重启前结果已写");
            assert!(written.ok, "成功结果应在重启前写入");
            launched.borrow_mut().push(exe.to_path_buf());
            Ok(())
        })
        .expect("helper 成功");
        assert_eq!(outcome.files, 2);
        assert_eq!(read(&target.join(EXE)), b"new-exe");
        assert_eq!(read(&target.join("assets/a.txt")), b"new-a");
        assert_eq!(launched.into_inner(), vec![target.join(EXE)]);
        let result = read_result(&result_path(&stage).unwrap()).expect("结果");
        assert!(result.ok);
        assert_eq!(result.version, "0.2.0");
        let _ = child.wait();
        let _ = fs::remove_dir_all(dir);
    }

    #[cfg(windows)]
    #[test]
    fn run_helper_times_out_without_touching_target() {
        let dir = temp_dir("helper-timeout");
        let stage = dir.join("updates/0.2.0/stage");
        let target = dir.join("app");
        write(&stage.join(EXE), b"new-exe");
        write(&target.join(EXE), b"old-exe");
        let args = HelperArgs {
            stage: stage.clone(),
            target: target.clone(),
            wait_pid: std::process::id(),
            relaunch: target.join(EXE),
        };
        let called = std::cell::Cell::new(false);
        let error = run_helper_inner(&args, Duration::from_millis(50), &|_| {
            called.set(true);
            Ok(())
        })
        .expect_err("应超时");
        assert_eq!(error, ApplyError::WaitTimeout);
        assert!(!called.get());
        assert_eq!(read(&target.join(EXE)), b"old-exe");
        let result = read_result(&result_path(&stage).unwrap()).expect("结果");
        assert!(!result.ok);
        assert_eq!(
            result.reason.as_deref(),
            Some(ApplyError::WaitTimeout.line())
        );
        let _ = fs::remove_dir_all(dir);
    }

    #[cfg(windows)]
    #[test]
    fn run_helper_rejects_stage_without_exe() {
        let dir = temp_dir("helper-no-exe");
        let stage = dir.join("updates/0.2.0/stage");
        let target = dir.join("app");
        write(&stage.join("assets/a.txt"), b"new-a");
        write(&target.join(EXE), b"old-exe");
        let mut child = Command::new("cmd")
            .args(["/C", "exit"])
            .spawn()
            .expect("spawn");
        let args = HelperArgs {
            stage: stage.clone(),
            target: target.clone(),
            wait_pid: child.id(),
            relaunch: target.join(EXE),
        };
        let launched = std::cell::RefCell::new(Vec::new());
        let error = run_helper_inner(&args, Duration::from_secs(5), &|exe| {
            launched.borrow_mut().push(exe.to_path_buf());
            Ok(())
        })
        .expect_err("缺主程序应拒绝");
        assert_eq!(error, ApplyError::MissingExe);
        assert_eq!(read(&target.join(EXE)), b"old-exe", "目标零改动");
        assert_eq!(launched.into_inner(), vec![target.join(EXE)]);
        let result = read_result(&result_path(&stage).unwrap()).expect("结果");
        assert_eq!(
            result.reason.as_deref(),
            Some(ApplyError::MissingExe.line())
        );
        let _ = child.wait();
        let _ = fs::remove_dir_all(dir);
    }

    #[cfg(windows)]
    #[test]
    fn run_helper_relaunches_old_on_failure() {
        let dir = temp_dir("helper-fail");
        let stage = dir.join("updates/0.2.0/stage");
        let target = dir.join("not-a-dir");
        write(&stage.join(EXE), b"new-exe");
        write(&target, b"file");
        let mut child = Command::new("cmd")
            .args(["/C", "exit"])
            .spawn()
            .expect("spawn");
        let args = HelperArgs {
            stage: stage.clone(),
            target: target.clone(),
            wait_pid: child.id(),
            relaunch: target.join(EXE),
        };
        let launched = std::cell::RefCell::new(Vec::new());
        let result_file = result_path(&stage).expect("结果路径");
        let error = run_helper_inner(&args, Duration::from_secs(5), &|exe| {
            let written = read_result(&result_file).expect("重启前结果已写");
            assert!(!written.ok, "失败结果应在重启前写入");
            launched.borrow_mut().push(exe.to_path_buf());
            Ok(())
        })
        .expect_err("应失败");
        assert_eq!(error, ApplyError::NotWritable);
        assert_eq!(launched.into_inner(), vec![target.join(EXE)]);
        let result = read_result(&result_path(&stage).unwrap()).expect("结果");
        assert!(!result.ok);
        assert_eq!(
            result.reason.as_deref(),
            Some(ApplyError::NotWritable.line())
        );
        let _ = child.wait();
        let _ = fs::remove_dir_all(dir);
    }
}
