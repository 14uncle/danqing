//! @author 十四叔
//! @date 2026/12/07
//!
//! 自更新 feed 契约: v1 JSON 解析/校验、来源优先级、按 feed URL 的缓存与提示模型。
//!
//! 安全边界 (替代原 D2「远端 JSON 永不作定位符」): feed 内容只允许提供
//! 版本号 / 发布页 / 资产 URL + 大小 + SHA-256。资产 URL 受来源策略约束:
//! 默认轨道必须命中仓库前缀, 显式测试覆盖才允许 `file://`/本地路径;
//! 摘要强制校验在下载后执行 (见 `transfer`/`package`)。

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use super::{CACHE_TTL_SECS, agent_config, is_newer, now_secs, parse_version};

/// feed 当前只有 v1。
pub const FEED_SCHEMA: u32 = 1;
/// 更新包大小上限: 200 MiB。
pub const MAX_ASSET_SIZE: u64 = 200 * 1024 * 1024;

/// 更新包资产 (feed 内声明, 下载后必须校验)。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FeedAsset {
    /// 资产下载地址。
    pub url: String,
    /// 字节数 (必须与下载结果一致)。
    pub size: u64,
    /// 小写/大写十六进制 SHA-256 (64 位)。
    pub sha256: String,
}

/// 更新 feed v1。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UpdateFeed {
    /// 契约版本, 必须为 [`FEED_SCHEMA`]。
    pub schema: u32,
    /// 新版本号 (`x.y.z` / `vx.y.z`)。
    pub version: String,
    /// 可选发布页; 只允许 http(s), 非法值按无处理。
    #[serde(default)]
    pub page_url: Option<String>,
    /// 更新包。
    pub asset: FeedAsset,
}

/// feed 检查失败原因 (静态文案, 永不含远端原文)。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FeedError {
    /// 网络/本地读取失败。
    Network,
    /// JSON 解析失败 (含缺字段/类型不符)。
    InvalidJson,
    /// `schema` 不是 1。
    UnsupportedSchema,
    /// 版本号不是严格三段数字。
    InvalidVersion,
    /// 资产 URL 不满足来源策略。
    InvalidAssetUrl,
    /// 资产大小越界。
    InvalidAssetSize,
    /// SHA-256 不是 64 位十六进制。
    InvalidSha256,
    /// 更新源本身不满足协议 (非 https / 本地未显式允许)。
    UnsupportedSource,
}

impl FeedError {
    /// 可读静态原因 (UI/日志共用)。
    pub fn line(self) -> &'static str {
        match self {
            Self::Network => "检查失败：网络不可达",
            Self::InvalidJson => "检查失败：更新源格式不可读",
            Self::UnsupportedSchema => "检查失败：更新源版本不支持",
            Self::InvalidVersion => "检查失败：更新源版本号非法",
            Self::InvalidAssetUrl => "检查失败：更新包地址不可信",
            Self::InvalidAssetSize => "检查失败：更新包大小越界",
            Self::InvalidSha256 => "检查失败：更新包摘要非法",
            Self::UnsupportedSource => "检查失败：更新源协议不支持",
        }
    }
}

/// 检查 feed 用的产品身份与来源策略。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FeedSpec {
    /// 更新源 URL (`https` 或显式覆盖下的 `file://`/本地路径)。
    pub feed_url: String,
    /// 当前二进制版本。
    pub current_version: String,
    /// 请求 User-Agent。
    pub user_agent: String,
    /// 资产 URL 必须以此前缀开头 (默认轨道钉仓库路径); `None` = 只校验 `https`。
    pub asset_prefix: Option<String>,
    /// 是否允许 `file://`/本地路径 (仅显式测试覆盖)。
    pub allow_local: bool,
}

/// 更新源解析结果 (优先级: 环境变量 > 设置 > 编译默认)。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FeedSource {
    /// `WEILU_UPDATE_FEED` 显式覆盖: 允许本地/内网源。
    EnvOverride(String),
    /// 设置页「更新源」: 只允许 https。
    Settings(String),
    /// 编译期默认源。
    Default(String),
}

impl FeedSource {
    /// 解析出的 URL。
    pub fn url(&self) -> &str {
        match self {
            Self::EnvOverride(url) | Self::Settings(url) | Self::Default(url) => url,
        }
    }

    /// 是否为显式测试覆盖 (允许本地源)。
    pub fn is_override(&self) -> bool {
        matches!(self, Self::EnvOverride(_))
    }
}

/// 来源优先级纯函数: 空串按未设置处理。
pub fn resolve_feed_source(
    env_override: Option<&str>,
    configured: Option<&str>,
    default: &str,
) -> FeedSource {
    fn non_empty(value: Option<&str>) -> Option<&str> {
        value.map(str::trim).filter(|s| !s.is_empty())
    }
    if let Some(url) = non_empty(env_override) {
        FeedSource::EnvOverride(url.to_string())
    } else if let Some(url) = non_empty(configured) {
        FeedSource::Settings(url.to_string())
    } else {
        FeedSource::Default(default.to_string())
    }
}

/// 检查结论。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum FeedState {
    /// 已是最新。
    UpToDate,
    /// 有新版 (已通过契约校验)。
    Available(UpdateFeed),
}

/// 检查缓存 (按 feed URL 分文件)。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FeedCache {
    /// 上次检查成功时刻 (wall-clock 秒)。
    pub checked_at_secs: u64,
    /// 写入缓存的二进制版本。
    pub checked_version: String,
    /// 检查所用的 feed URL。
    pub feed_url: String,
    /// 检查结论 (含资产信息, 供用户确认后直接下载)。
    pub state: FeedState,
}

impl FeedCache {
    /// 是否仍在 24h TTL 内; 时钟回拨按新鲜处理。
    pub fn is_fresh(&self, now_secs: u64) -> bool {
        now_secs.saturating_sub(self.checked_at_secs) < CACHE_TTL_SECS
    }
}

/// UI 版本行提示 (有新版时才有)。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FeedHint {
    /// 状态文案, 版本号归一化为 vX.Y.Z。
    pub status: String,
    /// 归一化版本号 vX.Y.Z。
    pub version: String,
    /// 可选发布页。
    pub page_url: Option<String>,
    /// 待下载资产。
    pub asset: FeedAsset,
    /// 动作按钮文案。
    pub action: &'static str,
}

/// 自更新动作文案。
pub fn feed_action_text() -> &'static str {
    "下载并安装"
}

/// 指定 feed 的缓存文件路径: `%APPDATA%/danqing/update-feed-<fnv>.json`。
pub fn feed_cache_path(spec: &FeedSpec) -> Option<PathBuf> {
    let slug = format!("{:016x}", fnv1a(spec.feed_url.as_bytes()));
    crate::persist::config_dir("danqing").map(|p| p.join(format!("update-feed-{slug}.json")))
}

/// 读缓存: 缺失/损坏一律 None。
pub fn feed_load_cache_from(path: &Path) -> Option<FeedCache> {
    let text = std::fs::read_to_string(path).ok()?;
    serde_json::from_str(&text).ok()
}

/// 写缓存 (原子写)。
pub fn feed_save_cache_to(path: &Path, cache: &FeedCache) -> std::io::Result<()> {
    let json = serde_json::to_string(cache).map_err(std::io::Error::other)?;
    crate::persist::atomic_save(path, json.as_bytes())
}

/// 读指定 feed 的缓存。
pub fn feed_load_cache(spec: &FeedSpec) -> Option<FeedCache> {
    feed_cache_path(spec).and_then(|p| feed_load_cache_from(&p))
}

/// 检查 feed (带 24h 缓存): 缓存命中不发网络请求; 失败不覆盖旧缓存。
pub fn check_feed_cached(spec: &FeedSpec) -> Result<FeedState, FeedError> {
    if let Some(cache) = feed_load_cache(spec) {
        let usable = cache.feed_url == spec.feed_url
            && cache.checked_version == spec.current_version
            && cache.is_fresh(now_secs());
        if usable {
            // 缓存只锁 feed URL，不锁来源策略；命中后按当前策略重新校验资产 URL，
            // 防止同一 URL 从显式覆盖轨切到默认轨时绕过前缀/本地限制。
            match &cache.state {
                FeedState::UpToDate => return Ok(cache.state),
                FeedState::Available(feed) => {
                    if validate_feed(feed.clone(), spec).is_ok() {
                        return Ok(cache.state);
                    }
                }
            }
        }
    }
    let state = check_feed(spec)?;
    let cache = FeedCache {
        checked_at_secs: now_secs(),
        checked_version: spec.current_version.clone(),
        feed_url: spec.feed_url.clone(),
        state: state.clone(),
    };
    match feed_cache_path(spec) {
        Some(path) => {
            if let Err(err) = feed_save_cache_to(&path, &cache) {
                log::warn!("更新 feed 缓存写入失败: {err}");
            }
        }
        None => log::warn!("配置目录不可得, 更新 feed 缓存不落盘"),
    }
    Ok(state)
}

/// 强制检查 feed (绕过 TTL, 仍写缓存)。
pub fn check_feed(spec: &FeedSpec) -> Result<FeedState, FeedError> {
    let text = fetch_feed_text(spec)?;
    let feed: UpdateFeed = serde_json::from_str(&text).map_err(|_| FeedError::InvalidJson)?;
    let feed = validate_feed(feed, spec)?;
    if is_newer(&spec.current_version, &feed.version) {
        Ok(FeedState::Available(feed))
    } else {
        Ok(FeedState::UpToDate)
    }
}

/// 由缓存计算版本行提示; 无缓存/已最新/版本追平 → None。
pub fn feed_hint(current_version: &str, cache: Option<&FeedCache>) -> Option<FeedHint> {
    let FeedState::Available(feed) = &cache?.state else {
        return None;
    };
    let (major, minor, patch) = parse_version(&feed.version)?;
    if !is_newer(current_version, &feed.version) {
        return None;
    }
    Some(FeedHint {
        status: format!("有新版本 v{major}.{minor}.{patch}"),
        version: format!("v{major}.{minor}.{patch}"),
        page_url: feed.page_url.clone(),
        asset: feed.asset.clone(),
        action: feed_action_text(),
    })
}

fn fetch_feed_text(spec: &FeedSpec) -> Result<String, FeedError> {
    if is_local_url(&spec.feed_url) {
        if !spec.allow_local {
            return Err(FeedError::UnsupportedSource);
        }
        let path = local_path(&spec.feed_url).ok_or(FeedError::UnsupportedSource)?;
        return std::fs::read_to_string(path).map_err(|_| FeedError::Network);
    }
    if !spec.feed_url.starts_with("https://") {
        return Err(FeedError::UnsupportedSource);
    }
    let mut response = ureq::Agent::new_with_config(agent_config())
        .get(&spec.feed_url)
        .header("User-Agent", spec.user_agent.as_str())
        .call()
        .map_err(|_| FeedError::Network)?;
    response
        .body_mut()
        .read_to_string()
        .map_err(|_| FeedError::Network)
}

fn validate_feed(mut feed: UpdateFeed, spec: &FeedSpec) -> Result<UpdateFeed, FeedError> {
    if feed.schema != FEED_SCHEMA {
        return Err(FeedError::UnsupportedSchema);
    }
    if parse_version(&feed.version).is_none() {
        return Err(FeedError::InvalidVersion);
    }
    if feed.asset.size == 0 || feed.asset.size > MAX_ASSET_SIZE {
        return Err(FeedError::InvalidAssetSize);
    }
    if !is_sha256_hex(&feed.asset.sha256) {
        return Err(FeedError::InvalidSha256);
    }
    feed.asset.sha256 = feed.asset.sha256.to_ascii_lowercase();
    validate_asset_url(
        &feed.asset.url,
        spec.asset_prefix.as_deref(),
        spec.allow_local,
    )?;
    if feed
        .page_url
        .as_deref()
        .is_some_and(|url| !is_http_url(url))
    {
        feed.page_url = None;
    }
    Ok(feed)
}

fn validate_asset_url(
    url: &str,
    required_prefix: Option<&str>,
    allow_local: bool,
) -> Result<(), FeedError> {
    if is_local_url(url) {
        return if allow_local {
            Ok(())
        } else {
            Err(FeedError::UnsupportedSource)
        };
    }
    if !url.starts_with("https://") {
        return Err(FeedError::InvalidAssetUrl);
    }
    if let Some(prefix) = required_prefix
        && !url.starts_with(prefix)
    {
        return Err(FeedError::InvalidAssetUrl);
    }
    Ok(())
}

fn is_sha256_hex(value: &str) -> bool {
    value.len() == 64 && value.bytes().all(|byte| byte.is_ascii_hexdigit())
}

fn is_http_url(url: &str) -> bool {
    url.starts_with("https://") || url.starts_with("http://")
}

/// 本地源判定: 只接受 `file://` 与盘符绝对路径。
///
/// 明确拒绝 UNC (`\\host\share` / `//host/share`) 与 `file://host/share`：
/// 否则远端 feed 可把资产 URL 指到 SMB，造成出站 SMB / NetNTLM 泄露面。
pub(crate) fn is_local_url(url: &str) -> bool {
    url.starts_with("file://") || is_drive_path(url)
}

pub(crate) fn local_path(url: &str) -> Option<PathBuf> {
    if let Some(rest) = url.strip_prefix("file://") {
        let rest = rest.strip_prefix('/').unwrap_or(rest);
        return is_drive_path(rest).then(|| PathBuf::from(rest));
    }
    is_drive_path(url).then(|| PathBuf::from(url))
}

fn is_drive_path(path: &str) -> bool {
    let bytes = path.as_bytes();
    bytes.len() >= 3
        && bytes[0].is_ascii_alphabetic()
        && bytes[1] == b':'
        && (bytes[2] == b'\\' || bytes[2] == b'/')
}

fn fnv1a(bytes: &[u8]) -> u64 {
    let mut hash = 0xcbf2_9ce4_8422_2325u64;
    for byte in bytes {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    hash
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU64, Ordering};

    static TEMP_SEQ: AtomicU64 = AtomicU64::new(0);

    const EXE_SHA: &str = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";

    fn temp_file(tag: &str, contents: &str) -> PathBuf {
        let seq = TEMP_SEQ.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!(
            "danqing-update-feed-{}-{tag}-{seq}.json",
            std::process::id()
        ));
        std::fs::write(&path, contents).expect("写临时 feed");
        path
    }

    fn spec(feed_url: &str) -> FeedSpec {
        FeedSpec {
            feed_url: feed_url.to_string(),
            current_version: "0.1.0".to_string(),
            user_agent: "danqing-test".to_string(),
            asset_prefix: None,
            allow_local: true,
        }
    }

    fn feed_json(version: &str, asset_url: &str, sha256: &str) -> String {
        format!(
            r#"{{"schema":1,"version":"{version}","page_url":"https://example.com/releases","asset":{{"url":"{asset_url}","size":100,"sha256":"{sha256}"}}}}"#
        )
    }

    #[test]
    fn parse_valid_feed_reports_available() {
        let path = temp_file("valid", &feed_json("0.2.0", "C:/tmp/pkg.zip", EXE_SHA));
        let state = check_feed(&spec(path.to_str().unwrap())).expect("合法 feed");
        let FeedState::Available(feed) = state else {
            panic!("应判定有新版本");
        };
        assert_eq!(feed.version, "0.2.0");
        assert_eq!(
            feed.page_url.as_deref(),
            Some("https://example.com/releases")
        );
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn equal_or_older_version_reports_up_to_date() {
        for version in ["0.1.0", "0.0.9"] {
            let path = temp_file("same", &feed_json(version, "C:/tmp/pkg.zip", EXE_SHA));
            assert_eq!(
                check_feed(&spec(path.to_str().unwrap())).expect("合法 feed"),
                FeedState::UpToDate
            );
            let _ = std::fs::remove_file(path);
        }
    }

    #[test]
    fn rejects_unsupported_schema() {
        let json =
            feed_json("0.2.0", "C:/tmp/pkg.zip", EXE_SHA).replace("\"schema\":1", "\"schema\":2");
        let path = temp_file("schema", &json);
        assert_eq!(
            check_feed(&spec(path.to_str().unwrap())),
            Err(FeedError::UnsupportedSchema)
        );
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn rejects_malformed_feed_json() {
        let path = temp_file("missing", r#"{"schema":1,"version":"0.2.0"}"#);
        assert_eq!(
            check_feed(&spec(path.to_str().unwrap())),
            Err(FeedError::InvalidJson)
        );
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn rejects_invalid_version() {
        let path = temp_file(
            "version",
            &feed_json("0.2.0-beta", "C:/tmp/pkg.zip", EXE_SHA),
        );
        assert_eq!(
            check_feed(&spec(path.to_str().unwrap())),
            Err(FeedError::InvalidVersion)
        );
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn rejects_invalid_sha256_and_normalizes_case() {
        let bad = "deadbeef";
        let path = temp_file("sha-bad", &feed_json("0.2.0", "C:/tmp/pkg.zip", bad));
        assert_eq!(
            check_feed(&spec(path.to_str().unwrap())),
            Err(FeedError::InvalidSha256)
        );
        let _ = std::fs::remove_file(path);

        let upper = EXE_SHA.to_ascii_uppercase();
        let path = temp_file("sha-upper", &feed_json("0.2.0", "C:/tmp/pkg.zip", &upper));
        let FeedState::Available(feed) =
            check_feed(&spec(path.to_str().unwrap())).expect("合法 feed")
        else {
            panic!("应判定有新版本");
        };
        assert_eq!(feed.asset.sha256, EXE_SHA);
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn rejects_asset_size_out_of_range() {
        let zero =
            feed_json("0.2.0", "C:/tmp/pkg.zip", EXE_SHA).replace("\"size\":100", "\"size\":0");
        let path = temp_file("size-zero", &zero);
        assert_eq!(
            check_feed(&spec(path.to_str().unwrap())),
            Err(FeedError::InvalidAssetSize)
        );
        let _ = std::fs::remove_file(path);

        let huge = feed_json("0.2.0", "C:/tmp/pkg.zip", EXE_SHA)
            .replace("\"size\":100", &format!("\"size\":{}", MAX_ASSET_SIZE + 1));
        let path = temp_file("size-huge", &huge);
        assert_eq!(
            check_feed(&spec(path.to_str().unwrap())),
            Err(FeedError::InvalidAssetSize)
        );
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn asset_url_must_match_scheme_and_prefix() {
        let mut local = spec("C:/tmp/feed.json");
        local.allow_local = false;
        assert_eq!(
            validate_asset_url("C:/tmp/pkg.zip", None, local.allow_local),
            Err(FeedError::UnsupportedSource)
        );
        assert_eq!(
            validate_asset_url("http://example.com/pkg.zip", None, false),
            Err(FeedError::InvalidAssetUrl)
        );
        assert_eq!(
            validate_asset_url(
                "https://github.com/14uncle/danqing-weilu/releases/download/v0.2.0/pkg.zip",
                Some("https://github.com/14uncle/danqing-weilu/releases/download/"),
                false
            ),
            Ok(())
        );
        assert_eq!(
            validate_asset_url(
                "https://evil.example/pkg.zip",
                Some("https://github.com/14uncle/danqing-weilu/releases/download/"),
                false
            ),
            Err(FeedError::InvalidAssetUrl)
        );
    }

    #[test]
    fn invalid_page_url_is_dropped_not_fatal() {
        let json = feed_json("0.2.0", "C:/tmp/pkg.zip", EXE_SHA)
            .replace("https://example.com/releases", "javascript:alert(1)");
        let path = temp_file("page", &json);
        let FeedState::Available(feed) =
            check_feed(&spec(path.to_str().unwrap())).expect("合法 feed")
        else {
            panic!("应判定有新版本");
        };
        assert_eq!(feed.page_url, None);
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn unc_and_file_host_sources_are_rejected() {
        assert!(!is_local_url("\\\\server\\share\\feed.json"));
        assert!(!is_local_url("//server/share/feed.json"));
        assert_eq!(local_path("file://server/share/feed.json"), None);
        assert_eq!(
            validate_asset_url("\\\\server\\share\\pkg.zip", None, true),
            Err(FeedError::InvalidAssetUrl)
        );
    }

    #[test]
    fn feed_url_must_be_https_unless_local_allowed() {
        let mut offline = spec("http://example.com/feed.json");
        offline.allow_local = false;
        assert_eq!(check_feed(&offline), Err(FeedError::UnsupportedSource));
    }

    #[test]
    fn source_precedence_is_env_then_setting_then_default() {
        assert_eq!(
            resolve_feed_source(
                Some("https://env.example/f.json"),
                Some("https://set.example/f.json"),
                "https://default/f.json"
            ),
            FeedSource::EnvOverride("https://env.example/f.json".to_string())
        );
        assert_eq!(
            resolve_feed_source(
                Some("  "),
                Some("https://set.example/f.json"),
                "https://default/f.json"
            ),
            FeedSource::Settings("https://set.example/f.json".to_string())
        );
        assert_eq!(
            resolve_feed_source(None, Some(""), "https://default/f.json"),
            FeedSource::Default("https://default/f.json".to_string())
        );
        assert!(resolve_feed_source(Some("C:/tmp/f.json"), None, "x").is_override());
    }

    #[test]
    fn feed_cache_path_depends_on_feed_url() {
        let a = feed_cache_path(&spec("https://a.example/feed.json"));
        let b = feed_cache_path(&spec("https://b.example/feed.json"));
        assert!(a.is_some());
        assert_ne!(a, b);
    }

    #[test]
    fn cache_roundtrip_and_freshness() {
        let path = std::env::temp_dir().join(format!(
            "danqing-update-feed-cache-{}.json",
            std::process::id()
        ));
        let cache = FeedCache {
            checked_at_secs: 1_000,
            checked_version: "0.1.0".to_string(),
            feed_url: "https://example.com/feed.json".to_string(),
            state: FeedState::UpToDate,
        };
        feed_save_cache_to(&path, &cache).expect("写缓存");
        assert_eq!(feed_load_cache_from(&path), Some(cache.clone()));
        assert!(cache.is_fresh(1_000 + CACHE_TTL_SECS - 1));
        assert!(!cache.is_fresh(1_000 + CACHE_TTL_SECS));
        assert!(cache.is_fresh(500));
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn hint_only_when_remote_is_newer() {
        let feed = UpdateFeed {
            schema: 1,
            version: "v0.2.1".to_string(),
            page_url: Some("https://example.com/releases".to_string()),
            asset: FeedAsset {
                url: "https://example.com/pkg.zip".to_string(),
                size: 100,
                sha256: EXE_SHA.to_string(),
            },
        };
        let cache = FeedCache {
            checked_at_secs: 1,
            checked_version: "0.2.0".to_string(),
            feed_url: "https://example.com/feed.json".to_string(),
            state: FeedState::Available(feed),
        };
        let hint = feed_hint("0.2.0", Some(&cache)).expect("应有提示");
        assert_eq!(hint.status, "有新版本 v0.2.1");
        assert_eq!(hint.version, "v0.2.1");
        assert_eq!(hint.action, "下载并安装");
        assert!(feed_hint("0.2.1", Some(&cache)).is_none());
        assert!(feed_hint("0.3.0", Some(&cache)).is_none());
        assert!(feed_hint("0.2.0", None).is_none());
    }

    #[test]
    fn local_file_url_path_is_supported() {
        let path = temp_file("fileurl", &feed_json("0.2.0", "C:/tmp/pkg.zip", EXE_SHA));
        let url = format!("file:///{}", path.to_str().unwrap().replace('\\', "/"));
        let state = check_feed(&spec(&url)).expect("file:// 应可读");
        assert!(matches!(state, FeedState::Available(_)));
        let _ = std::fs::remove_file(path);
    }
}
