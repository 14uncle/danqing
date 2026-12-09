//! @author 十四叔
//! @date 2026/12/07
//!
//! 更新包下载与摘要校验: 进度回调 / 可取消 / 大小上限 / 临时文件原子改名。
//! 网络轨只允许 https (含重定向), 根证书走系统证书库; 本地轨只在显式覆盖时允许。

use std::fs::{self, File};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use sha2::{Digest, Sha256};

use super::feed::{MAX_ASSET_SIZE, is_local_url, local_path};

/// 下载总时长上限。
pub const MAX_DOWNLOAD_SECS: u64 = 300;
/// 连接超时。
pub const CONNECT_TIMEOUT_SECS: u64 = 10;
/// 最多跟随重定向上限。
pub const MAX_REDIRECTS: u32 = 5;

/// 下载/摘要失败原因 (静态文案)。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TransferError {
    /// 来源协议不支持。
    UnsupportedUrl,
    /// 网络/读取失败。
    Network,
    /// 超过大小上限或与声明不符。
    TooLarge,
    /// 实际字节数与 feed 声明不一致。
    SizeMismatch,
    /// 用户取消。
    Cancelled,
    /// 本地写盘失败。
    Io,
    /// SHA-256 与 feed 声明不一致。
    DigestMismatch,
}

impl TransferError {
    /// 可读静态原因 (UI/日志共用)。
    pub fn line(self) -> &'static str {
        match self {
            Self::UnsupportedUrl => "下载失败：更新包地址不支持",
            Self::Network => "下载失败：网络不可达",
            Self::TooLarge => "下载失败：更新包超出大小上限",
            Self::SizeMismatch => "下载失败：更新包大小与声明不符",
            Self::Cancelled => "下载已取消",
            Self::Io => "下载失败：写入本地失败",
            Self::DigestMismatch => "更新包校验失败：摘要不符",
        }
    }
}

/// 一次下载请求。
pub struct DownloadRequest<'a> {
    /// 资产 URL。
    pub url: &'a str,
    /// feed 声明字节数。
    pub expected_size: u64,
    /// 目标文件 (`.part` 临时文件落在同目录)。
    pub dest: &'a Path,
    /// 请求 User-Agent。
    pub user_agent: &'a str,
    /// 是否允许本地源 (仅显式测试覆盖)。
    pub allow_local: bool,
}

/// 下载资产到 `dest`; 失败/取消时清理 `.part`, 不触碰 `dest`。
///
/// `progress(done, total)` 单调调用; `cancel` 每读一块检查一次。
pub fn download(
    request: &DownloadRequest<'_>,
    progress: &dyn Fn(u64, u64),
    cancel: &AtomicBool,
) -> Result<(), TransferError> {
    if cancel.load(Ordering::Relaxed) {
        return Err(TransferError::Cancelled);
    }
    if request.expected_size == 0 || request.expected_size > MAX_ASSET_SIZE {
        return Err(TransferError::TooLarge);
    }
    let part = part_path(request.dest);
    if let Some(parent) = request.dest.parent() {
        fs::create_dir_all(parent).map_err(|_| TransferError::Io)?;
    }
    let result = fetch_to(request, &part, progress, cancel);
    if let Err(error) = result {
        let _ = fs::remove_file(&part);
        return Err(error);
    }
    fs::remove_file(request.dest).ok();
    fs::rename(&part, request.dest).map_err(|_| {
        let _ = fs::remove_file(&part);
        TransferError::Io
    })
}

fn fetch_to(
    request: &DownloadRequest<'_>,
    part: &Path,
    progress: &dyn Fn(u64, u64),
    cancel: &AtomicBool,
) -> Result<(), TransferError> {
    let mut out = File::create(part).map_err(|_| TransferError::Io)?;
    if is_local_url(request.url) {
        if !request.allow_local {
            return Err(TransferError::UnsupportedUrl);
        }
        let path = local_path(request.url).ok_or(TransferError::UnsupportedUrl)?;
        let mut source = File::open(path).map_err(|_| TransferError::Network)?;
        let len = source.metadata().map_err(|_| TransferError::Network)?.len();
        if len != request.expected_size {
            return Err(TransferError::SizeMismatch);
        }
        copy_exact(
            &mut source,
            &mut out,
            request.expected_size,
            progress,
            cancel,
            TransferError::Network,
        )?;
    } else {
        if !request.url.starts_with("https://") {
            return Err(TransferError::UnsupportedUrl);
        }
        let mut response = transfer_agent()
            .get(request.url)
            .header("User-Agent", request.user_agent)
            .call()
            .map_err(|_| TransferError::Network)?;
        if let Some(len) = response.body().content_length()
            && len != request.expected_size
        {
            return Err(TransferError::SizeMismatch);
        }
        let mut reader = response.body_mut().as_reader();
        copy_exact(
            &mut reader,
            &mut out,
            request.expected_size,
            progress,
            cancel,
            TransferError::Network,
        )?;
    }
    out.flush().map_err(|_| TransferError::Io)?;
    Ok(())
}

fn copy_exact<R: Read, W: Write>(
    reader: &mut R,
    writer: &mut W,
    expected: u64,
    progress: &dyn Fn(u64, u64),
    cancel: &AtomicBool,
    read_error: TransferError,
) -> Result<(), TransferError> {
    let mut buffer = [0u8; 64 * 1024];
    let mut total = 0u64;
    progress(0, expected);
    loop {
        if cancel.load(Ordering::Relaxed) {
            return Err(TransferError::Cancelled);
        }
        let read = reader.read(&mut buffer).map_err(|_| read_error)?;
        if read == 0 {
            break;
        }
        total += read as u64;
        if total > expected || total > MAX_ASSET_SIZE {
            return Err(TransferError::TooLarge);
        }
        writer
            .write_all(&buffer[..read])
            .map_err(|_| TransferError::Io)?;
        progress(total, expected);
    }
    if total != expected {
        return Err(TransferError::SizeMismatch);
    }
    Ok(())
}

fn transfer_config() -> ureq::config::Config {
    ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(MAX_DOWNLOAD_SECS)))
        .timeout_connect(Some(Duration::from_secs(CONNECT_TIMEOUT_SECS)))
        .max_redirects(MAX_REDIRECTS)
        .max_redirects_will_error(true)
        .https_only(true)
        .tls_config(
            ureq::tls::TlsConfig::builder()
                .root_certs(ureq::tls::RootCerts::PlatformVerifier)
                .build(),
        )
        .build()
}

fn transfer_agent() -> ureq::Agent {
    ureq::Agent::new_with_config(transfer_config())
}

fn part_path(dest: &Path) -> PathBuf {
    let mut name = dest.as_os_str().to_os_string();
    name.push(".part");
    PathBuf::from(name)
}

/// 计算文件 SHA-256 (小写十六进制)。
pub fn sha256_file(path: &Path) -> Result<String, TransferError> {
    let mut file = File::open(path).map_err(|_| TransferError::Io)?;
    let mut hasher = Sha256::new();
    let mut buffer = [0u8; 64 * 1024];
    loop {
        let read = file.read(&mut buffer).map_err(|_| TransferError::Io)?;
        if read == 0 {
            break;
        }
        hasher.update(&buffer[..read]);
    }
    Ok(format!("{:x}", hasher.finalize()))
}

/// 校验文件 SHA-256 与 feed 声明一致 (忽略大小写)。
pub fn verify_sha256(path: &Path, expected: &str) -> Result<(), TransferError> {
    let actual = sha256_file(path)?;
    if actual.eq_ignore_ascii_case(expected) {
        Ok(())
    } else {
        Err(TransferError::DigestMismatch)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;
    use std::sync::atomic::AtomicU64;

    static TEMP_SEQ: AtomicU64 = AtomicU64::new(0);

    fn temp_dir(tag: &str) -> PathBuf {
        let seq = TEMP_SEQ.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!(
            "danqing-update-transfer-{}-{tag}-{seq}",
            std::process::id()
        ));
        fs::create_dir_all(&path).expect("建临时目录");
        path
    }

    fn request<'a>(url: &'a str, expected: u64, dest: &'a Path) -> DownloadRequest<'a> {
        DownloadRequest {
            url,
            expected_size: expected,
            dest,
            user_agent: "danqing-test",
            allow_local: true,
        }
    }

    #[test]
    fn local_download_reports_monotonic_progress_and_renames() {
        let dir = temp_dir("ok");
        let source = dir.join("source.bin");
        let dest = dir.join("nested/pkg.zip");
        let bytes: Vec<u8> = (0..1024u32).map(|n| (n % 251) as u8).collect();
        fs::write(&source, &bytes).expect("写源文件");

        let progress = Mutex::new(Vec::new());
        download(
            &request(source.to_str().unwrap(), bytes.len() as u64, &dest),
            &|done, total| progress.lock().unwrap().push((done, total)),
            &AtomicBool::new(false),
        )
        .expect("下载成功");

        assert_eq!(fs::read(&dest).expect("读目标"), bytes);
        assert!(!part_path(&dest).exists());
        let progress = progress.into_inner().unwrap();
        assert_eq!(progress.first(), Some(&(0, bytes.len() as u64)));
        assert_eq!(
            progress.last(),
            Some(&(bytes.len() as u64, bytes.len() as u64))
        );
        assert!(progress.windows(2).all(|pair| pair[0].0 <= pair[1].0));
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn size_mismatch_leaves_no_part_or_dest() {
        let dir = temp_dir("size");
        let source = dir.join("source.bin");
        let dest = dir.join("pkg.zip");
        fs::write(&source, b"short").expect("写源文件");

        let error = download(
            &request(source.to_str().unwrap(), 100, &dest),
            &|_, _| {},
            &AtomicBool::new(false),
        )
        .expect_err("大小不符应失败");
        assert_eq!(error, TransferError::SizeMismatch);
        assert!(!dest.exists());
        assert!(!part_path(&dest).exists());
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn cancel_before_start_writes_nothing() {
        let dir = temp_dir("cancel");
        let source = dir.join("source.bin");
        let dest = dir.join("pkg.zip");
        fs::write(&source, b"payload").expect("写源文件");

        let error = download(
            &request(source.to_str().unwrap(), 7, &dest),
            &|_, _| {},
            &AtomicBool::new(true),
        )
        .expect_err("取消应失败");
        assert_eq!(error, TransferError::Cancelled);
        assert!(!dest.exists());
        assert!(!part_path(&dest).exists());
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn rejects_unsupported_sources_and_oversized_requests() {
        let dir = temp_dir("policy");
        let dest = dir.join("pkg.zip");

        assert_eq!(
            download(
                &request("http://example.com/pkg.zip", 10, &dest),
                &|_, _| {},
                &AtomicBool::new(false)
            ),
            Err(TransferError::UnsupportedUrl)
        );
        let mut local = request("C:/tmp/pkg.zip", 10, &dest);
        local.allow_local = false;
        assert_eq!(
            download(&local, &|_, _| {}, &AtomicBool::new(false)),
            Err(TransferError::UnsupportedUrl)
        );
        assert_eq!(
            download(
                &request("C:/tmp/pkg.zip", MAX_ASSET_SIZE + 1, &dest),
                &|_, _| {},
                &AtomicBool::new(false)
            ),
            Err(TransferError::TooLarge)
        );
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn missing_local_source_is_network_error() {
        let dir = temp_dir("missing");
        let dest = dir.join("pkg.zip");
        let missing = dir.join("missing.bin");
        assert_eq!(
            download(
                &request(missing.to_str().unwrap(), 10, &dest),
                &|_, _| {},
                &AtomicBool::new(false)
            ),
            Err(TransferError::Network)
        );
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn sha256_matches_known_vector_and_rejects_tamper() {
        let dir = temp_dir("digest");
        let path = dir.join("abc.txt");
        fs::write(&path, b"abc").expect("写文件");
        let expected = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";
        assert_eq!(sha256_file(&path).unwrap(), expected);
        verify_sha256(&path, expected).expect("摘要应匹配");
        verify_sha256(&path, &expected.to_ascii_uppercase()).expect("大小写不敏感");
        assert_eq!(
            verify_sha256(&path, &"0".repeat(64)),
            Err(TransferError::DigestMismatch)
        );
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn transfer_agent_pins_https_and_redirect_policy() {
        let config = transfer_config();
        assert!(config.https_only(), "下载轨必须拒绝 http（含重定向）");
        assert_eq!(config.max_redirects(), MAX_REDIRECTS);
        assert!(config.max_redirects_will_error());
        assert!(matches!(
            config.tls_config().root_certs(),
            ureq::tls::RootCerts::PlatformVerifier
        ));
    }

    #[test]
    fn file_url_is_accepted_when_local_allowed() {
        let dir = temp_dir("fileurl");
        let source = dir.join("source.bin");
        let dest = dir.join("pkg.zip");
        fs::write(&source, b"hello").expect("写源文件");
        let url = format!("file:///{}", source.to_str().unwrap().replace('\\', "/"));
        download(
            &request(&url, 5, &dest),
            &|_, _| {},
            &AtomicBool::new(false),
        )
        .expect("file:// 应可下载");
        assert_eq!(fs::read(dest).unwrap(), b"hello");
        let _ = fs::remove_dir_all(dir);
    }
}
