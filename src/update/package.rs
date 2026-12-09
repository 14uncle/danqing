//! @author 十四叔
//! @date 2026/12/07
//!
//! 更新包 (便携 zip) 校验与解压: 条目白名单、路径穿越/符号链接/重名拒绝、
//! 解压大小与压缩比上限。先校验成计划, 再解压到独立 stage; 目标应用目录零触碰。

use std::collections::{HashMap, HashSet};
use std::fs::{self, File};
use std::io::{self, Read};
use std::path::Path;

use zip::ZipArchive;

/// 解压后总大小上限。
pub const MAX_TOTAL_UNCOMPRESSED: u64 = 500 * 1024 * 1024;
/// 单条目解压后大小上限。
pub const MAX_ENTRY_UNCOMPRESSED: u64 = 200 * 1024 * 1024;
/// 压缩比上限 (仅对超过 `ratio_min_size` 的条目生效)。
pub const MAX_RATIO: u64 = 100;
/// 压缩比检查的最小条目大小。
pub const RATIO_MIN_SIZE: u64 = 10 * 1024 * 1024;

/// 包校验失败原因 (静态文案)。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PackageError {
    /// zip 打不开。
    Open,
    /// 条目读取失败。
    Read,
    /// 路径穿越/绝对路径/符号链接/重名。
    UnsafeEntry,
    /// 条目不在白名单。
    DisallowedEntry,
    /// 缺少主程序或主程序为空。
    EmptyExe,
    /// 解压大小或压缩比越界。
    TooLarge,
    /// 本地写盘失败。
    Io,
}

impl PackageError {
    /// 可读静态原因 (UI/日志共用)。
    pub fn line(self) -> &'static str {
        match self {
            Self::Open => "更新包无法打开",
            Self::Read => "更新包读取失败",
            Self::UnsafeEntry => "更新包包含不安全条目",
            Self::DisallowedEntry => "更新包包含白名单外条目",
            Self::EmptyExe => "更新包缺少主程序",
            Self::TooLarge => "更新包解压大小越界",
            Self::Io => "更新包解压写入失败",
        }
    }
}

/// 校验上限 (默认值见模块常量)。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PackageLimits {
    /// 解压后总大小上限。
    pub max_total: u64,
    /// 单条目解压后大小上限。
    pub max_entry: u64,
    /// 压缩比上限。
    pub max_ratio: u64,
    /// 压缩比检查的最小条目大小。
    pub ratio_min_size: u64,
}

impl Default for PackageLimits {
    fn default() -> Self {
        Self {
            max_total: MAX_TOTAL_UNCOMPRESSED,
            max_entry: MAX_ENTRY_UNCOMPRESSED,
            max_ratio: MAX_RATIO,
            ratio_min_size: RATIO_MIN_SIZE,
        }
    }
}

/// 解压计划中的一个条目。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PackageEntry {
    /// 归一化相对路径 (以 `/` 分隔)。
    pub name: String,
    /// 是否目录条目。
    pub is_dir: bool,
    /// 解压后字节数。
    pub size: u64,
}

/// 解压计划。
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct PackagePlan {
    /// 条目清单。
    pub entries: Vec<PackageEntry>,
}

impl PackagePlan {
    /// 计划中是否含指定主程序。
    pub fn has_exe(&self, exe_name: &str) -> bool {
        self.entries
            .iter()
            .any(|entry| !entry.is_dir && entry.name.eq_ignore_ascii_case(exe_name))
    }
}

/// 用默认上限校验 zip, 返回解压计划。
pub fn inspect_package(zip_path: &Path, exe_name: &str) -> Result<PackagePlan, PackageError> {
    inspect_package_with_limits(zip_path, exe_name, PackageLimits::default())
}

/// 用指定上限校验 zip, 返回解压计划。
pub fn inspect_package_with_limits(
    zip_path: &Path,
    exe_name: &str,
    limits: PackageLimits,
) -> Result<PackagePlan, PackageError> {
    let file = File::open(zip_path).map_err(|_| PackageError::Open)?;
    let mut archive = ZipArchive::new(file).map_err(|_| PackageError::Read)?;
    let mut entries = Vec::new();
    let mut seen = HashSet::new();
    let mut total = 0u64;
    let mut has_exe = false;

    for index in 0..archive.len() {
        let entry = archive.by_index(index).map_err(|_| PackageError::Read)?;
        let raw = entry.name();
        let is_dir = entry.is_dir() || raw.ends_with('/') || raw.ends_with('\\');
        let name = normalize_entry_name(raw)?;

        if let Some(mode) = entry.unix_mode()
            && mode & 0o170000 == 0o120000
        {
            return Err(PackageError::UnsafeEntry);
        }
        if !is_allowed(&name, is_dir, exe_name) {
            return Err(PackageError::DisallowedEntry);
        }
        if !seen.insert(name.to_ascii_lowercase()) {
            return Err(PackageError::UnsafeEntry);
        }
        if is_dir {
            entries.push(PackageEntry {
                name,
                is_dir: true,
                size: 0,
            });
            continue;
        }

        let size = entry.size();
        let compressed = entry.compressed_size();
        if size > limits.max_entry {
            return Err(PackageError::TooLarge);
        }
        total = total.saturating_add(size);
        if total > limits.max_total {
            return Err(PackageError::TooLarge);
        }
        if size > limits.ratio_min_size && size / compressed.max(1) > limits.max_ratio {
            return Err(PackageError::TooLarge);
        }
        if name.eq_ignore_ascii_case(exe_name) {
            if size == 0 {
                return Err(PackageError::EmptyExe);
            }
            has_exe = true;
        }
        entries.push(PackageEntry {
            name,
            is_dir: false,
            size,
        });
    }

    if !has_exe {
        return Err(PackageError::EmptyExe);
    }
    Ok(PackagePlan { entries })
}

/// 按计划把 zip 解压到 `stage` (调用方负责提供干净/独立目录)。
pub fn extract_package(
    zip_path: &Path,
    plan: &PackagePlan,
    stage: &Path,
) -> Result<(), PackageError> {
    fs::create_dir_all(stage).map_err(|_| PackageError::Io)?;
    let file = File::open(zip_path).map_err(|_| PackageError::Open)?;
    let mut archive = ZipArchive::new(file).map_err(|_| PackageError::Read)?;
    let planned_by_name: HashMap<(&str, bool), &PackageEntry> = plan
        .entries
        .iter()
        .map(|entry| ((entry.name.as_str(), entry.is_dir), entry))
        .collect();

    for index in 0..archive.len() {
        let mut entry = archive.by_index(index).map_err(|_| PackageError::Read)?;
        let raw = entry.name();
        let is_dir = entry.is_dir() || raw.ends_with('/') || raw.ends_with('\\');
        let name = normalize_entry_name(raw)?;
        let planned = planned_by_name
            .get(&(name.as_str(), is_dir))
            .copied()
            .ok_or(PackageError::DisallowedEntry)?;
        let target = stage.join(&planned.name);
        if !target.starts_with(stage) {
            return Err(PackageError::UnsafeEntry);
        }
        if planned.is_dir {
            fs::create_dir_all(&target).map_err(|_| PackageError::Io)?;
            continue;
        }
        if let Some(parent) = target.parent() {
            fs::create_dir_all(parent).map_err(|_| PackageError::Io)?;
        }
        let mut out = File::create(&target).map_err(|_| PackageError::Io)?;
        // 不信任 zip 中央目录声明的 size：多读 1 字节即可发现谎报并中止。
        let written = io::copy(
            &mut entry.by_ref().take(planned.size.saturating_add(1)),
            &mut out,
        )
        .map_err(|_| PackageError::Io)?;
        if written != planned.size {
            return Err(PackageError::Read);
        }
    }
    Ok(())
}

/// 校验并解压到 `stage` (调用方负责提供干净/独立目录)。
pub fn unpack_to(
    zip_path: &Path,
    stage: &Path,
    exe_name: &str,
) -> Result<PackagePlan, PackageError> {
    let plan = inspect_package(zip_path, exe_name)?;
    extract_package(zip_path, &plan, stage)?;
    Ok(plan)
}

/// 归一化条目名: 反斜杠转 `/`, 去 `./`, 拒绝绝对路径/盘符/`..`/空名。
fn normalize_entry_name(raw: &str) -> Result<String, PackageError> {
    let unified = raw.replace('\\', "/");
    if unified.contains(':') || unified.starts_with('/') {
        return Err(PackageError::UnsafeEntry);
    }
    let mut parts = Vec::new();
    for part in unified.split('/') {
        if part.is_empty() || part == "." {
            continue;
        }
        if part == ".." {
            return Err(PackageError::UnsafeEntry);
        }
        parts.push(part);
    }
    if parts.is_empty() {
        return Err(PackageError::UnsafeEntry);
    }
    Ok(parts.join("/"))
}

/// 白名单: 主程序 / 根下 DLL、README.md、LICENSE* / `assets/` 子树。
fn is_allowed(name: &str, is_dir: bool, exe_name: &str) -> bool {
    if is_dir {
        return name == "assets" || name.starts_with("assets/");
    }
    if name.eq_ignore_ascii_case(exe_name) {
        return true;
    }
    let lower = name.to_ascii_lowercase();
    if lower.starts_with("assets/") {
        return true;
    }
    if lower.contains('/') {
        return false;
    }
    lower == "readme.md" || is_license_file(&lower) || lower.ends_with(".dll")
}

/// LICENSE / LICENSE-MIT / LICENSE-APACHE 等文档；拒绝 `license.exe` 这类可执行名。
fn is_license_file(lower: &str) -> bool {
    lower == "license"
        || lower == "license.md"
        || lower == "license.txt"
        || (lower.starts_with("license-") && !lower.contains('.'))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicU64, Ordering};

    use zip::write::SimpleFileOptions;
    use zip::{CompressionMethod, ZipWriter};

    static TEMP_SEQ: AtomicU64 = AtomicU64::new(0);

    const EXE: &str = "danqing-weilu.exe";

    fn temp_dir(tag: &str) -> PathBuf {
        let seq = TEMP_SEQ.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!(
            "danqing-update-package-{}-{tag}-{seq}",
            std::process::id()
        ));
        fs::create_dir_all(&path).expect("建临时目录");
        path
    }

    fn write_zip(path: &Path, entries: &[(&str, &[u8])]) {
        let file = File::create(path).expect("建 zip");
        let mut writer = ZipWriter::new(file);
        for (name, data) in entries {
            let options =
                SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
            writer.start_file(*name, options).expect("写条目");
            writer.write_all(data).expect("写数据");
        }
        writer.finish().expect("收尾");
    }

    fn valid_entries() -> Vec<(&'static str, &'static [u8])> {
        vec![
            (EXE, b"fake-exe"),
            ("assets/a.txt", b"asset"),
            ("README.md", b"readme"),
            ("LICENSE-MIT", b"license"),
            ("runtime.dll", b"dll"),
        ]
    }

    #[test]
    fn valid_package_inspects_and_extracts() {
        let dir = temp_dir("valid");
        let zip = dir.join("pkg.zip");
        write_zip(&zip, &valid_entries());
        let plan = inspect_package(&zip, EXE).expect("合法包");
        assert!(plan.has_exe(EXE));
        assert_eq!(plan.entries.len(), 5);

        let stage = dir.join("stage");
        extract_package(&zip, &plan, &stage).expect("解压");
        assert_eq!(fs::read(stage.join(EXE)).unwrap(), b"fake-exe");
        assert_eq!(fs::read(stage.join("assets/a.txt")).unwrap(), b"asset");
        assert_eq!(fs::read(stage.join("README.md")).unwrap(), b"readme");
        assert_eq!(fs::read(stage.join("runtime.dll")).unwrap(), b"dll");
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn missing_or_empty_exe_is_rejected() {
        let dir = temp_dir("exe");
        let zip = dir.join("missing.zip");
        write_zip(&zip, &[("assets/a.txt", b"asset")]);
        assert_eq!(inspect_package(&zip, EXE), Err(PackageError::EmptyExe));

        let zip = dir.join("empty.zip");
        write_zip(&zip, &[(EXE, b"")]);
        assert_eq!(inspect_package(&zip, EXE), Err(PackageError::EmptyExe));
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn disallowed_entries_are_rejected() {
        let dir = temp_dir("allow");
        for (tag, name) in [
            ("exe", "evil.exe"),
            ("root", "notes.txt"),
            ("sub", "other/a.txt"),
            ("dll-sub", "other/a.dll"),
            ("readme-txt", "README.txt"),
        ] {
            let zip = dir.join(format!("{tag}.zip"));
            write_zip(&zip, &[(EXE, b"fake"), (name, b"x")]);
            assert_eq!(
                inspect_package(&zip, EXE),
                Err(PackageError::DisallowedEntry),
                "{name} 应被拒绝"
            );
        }
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn license_like_executables_are_rejected() {
        let dir = temp_dir("license");
        let zip = dir.join("license.zip");
        write_zip(&zip, &[(EXE, b"fake"), ("license.exe", b"bad")]);
        assert_eq!(
            inspect_package(&zip, EXE),
            Err(PackageError::DisallowedEntry)
        );
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn traversal_absolute_and_symlink_are_rejected() {
        let dir = temp_dir("unsafe");
        for (tag, name) in [
            ("traversal", "../evil.txt"),
            ("nested", "assets/../evil.txt"),
            ("absolute", "/evil.txt"),
            ("drive", "C:/evil.txt"),
            ("backslash", "assets\\..\\evil.txt"),
        ] {
            let zip = dir.join(format!("{tag}.zip"));
            write_zip(&zip, &[(EXE, b"fake"), (name, b"x")]);
            assert_eq!(
                inspect_package(&zip, EXE),
                Err(PackageError::UnsafeEntry),
                "{name} 应被拒绝"
            );
        }

        let zip = dir.join("symlink.zip");
        let file = File::create(&zip).expect("建 zip");
        let mut writer = ZipWriter::new(file);
        let options = SimpleFileOptions::default();
        writer.start_file(EXE, options).expect("exe");
        writer.write_all(b"fake").expect("写 exe");
        writer
            .add_symlink("assets/link", "target", options)
            .expect("写符号链接");
        writer.finish().expect("收尾");
        assert_eq!(inspect_package(&zip, EXE), Err(PackageError::UnsafeEntry));
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn case_insensitive_duplicates_are_rejected() {
        let dir = temp_dir("dup");
        let zip = dir.join("dup.zip");
        write_zip(
            &zip,
            &[
                (EXE, b"fake"),
                ("assets/A.txt", b"a"),
                ("assets/a.txt", b"b"),
            ],
        );
        assert_eq!(inspect_package(&zip, EXE), Err(PackageError::UnsafeEntry));
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn limits_reject_entry_and_total_overflow() {
        let dir = temp_dir("limits");
        let zip = dir.join("big.zip");
        write_zip(&zip, &[(EXE, b"fake"), ("assets/a.bin", &[0u8; 32])]);
        let limits = PackageLimits {
            max_total: 16,
            max_entry: 16,
            ..PackageLimits::default()
        };
        assert_eq!(
            inspect_package_with_limits(&zip, EXE, limits),
            Err(PackageError::TooLarge)
        );

        let zip = dir.join("total.zip");
        write_zip(
            &zip,
            &[
                (EXE, b"fake"),
                ("assets/a.bin", &[0u8; 10]),
                ("assets/b.bin", &[0u8; 10]),
            ],
        );
        let limits = PackageLimits {
            max_total: 15,
            max_entry: 100,
            ..PackageLimits::default()
        };
        assert_eq!(
            inspect_package_with_limits(&zip, EXE, limits),
            Err(PackageError::TooLarge)
        );
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn compression_ratio_bomb_is_rejected() {
        let dir = temp_dir("ratio");
        let zip = dir.join("bomb.zip");
        let payload = vec![0u8; 16 * 1024];
        write_zip(&zip, &[(EXE, b"fake"), ("assets/zero.bin", &payload)]);
        let limits = PackageLimits {
            ratio_min_size: 1024,
            max_ratio: 2,
            ..PackageLimits::default()
        };
        assert_eq!(
            inspect_package_with_limits(&zip, EXE, limits),
            Err(PackageError::TooLarge)
        );
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn backslash_directories_and_assets_subtree_are_allowed() {
        let dir = temp_dir("backslash");
        let zip = dir.join("ok.zip");
        write_zip(&zip, &[(EXE, b"fake"), ("assets\\sub\\a.txt", b"a")]);
        let plan = inspect_package(&zip, EXE).expect("反斜杠应归一化");
        assert!(plan.entries.iter().any(|e| e.name == "assets/sub/a.txt"));
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn directory_entries_are_allowed_only_under_assets() {
        let dir = temp_dir("dirs");
        let zip = dir.join("dirs.zip");
        let file = File::create(&zip).expect("建 zip");
        let mut writer = ZipWriter::new(file);
        let options = SimpleFileOptions::default();
        writer
            .add_directory("assets/", options)
            .expect("assets 目录");
        writer
            .add_directory("assets/sub/", options)
            .expect("子目录");
        writer.start_file(EXE, options).expect("exe");
        writer.write_all(b"fake").expect("写 exe");
        writer.finish().expect("收尾");
        assert!(inspect_package(&zip, EXE).is_ok());

        let zip = dir.join("other-dir.zip");
        let file = File::create(&zip).expect("建 zip");
        let mut writer = ZipWriter::new(file);
        writer.add_directory("other/", options).expect("other 目录");
        writer.start_file(EXE, options).expect("exe");
        writer.write_all(b"fake").expect("写 exe");
        writer.finish().expect("收尾");
        assert_eq!(
            inspect_package(&zip, EXE),
            Err(PackageError::DisallowedEntry)
        );
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn unpack_to_extracts_into_stage() {
        let dir = temp_dir("unpack");
        let zip = dir.join("pkg.zip");
        write_zip(&zip, &valid_entries());
        let stage = dir.join("stage");
        let plan = unpack_to(&zip, &stage, EXE).expect("解包");
        assert!(plan.has_exe(EXE));
        assert!(stage.join(EXE).exists());
        assert!(stage.join("assets/a.txt").exists());
        let _ = fs::remove_dir_all(dir);
    }
}
