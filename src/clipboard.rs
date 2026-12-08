//! @author 十四叔
//! @date 2026/09/10
//!
//! 剪贴板原语: 抽象 trait + 真实系统源。
//!
//! 读侧下沉自 danqing-clipboard `monitor.rs` (2026-09-10, 簇E/E4):
//! 监听器 (隐私判定/落库/轮询循环) 是产品业务, 本模块只提供读取原语。
//! **写侧** (2026-10-10, 簇E/E3 补完): HTML 写 + 写后读回校验重试,
//! 下沉自 danqing-luoban `clipboard.rs` —— 产品自填过的双路写/校验/归一收编于此。
//! 2026-12-08 补纯文本写 (`set_text` + `copy_text_verified`，围炉写回目标用)。
//! 平台代码驻地豁免见 CLAUDE.md (剪贴板域无法归入窗口域)。

/// 剪贴板图片 (RGBA 原始字节)。
#[derive(Clone)]
pub struct ClipImage {
    pub width: usize,
    pub height: usize,
    pub rgba: Vec<u8>,
}

/// 剪贴板读取抽象: 真实实现走 arboard + Win32 序列号; 测试用假源。
pub trait ClipSource {
    /// 剪贴板序列号, 变化即内容变了。
    fn sequence(&mut self) -> u32;
    /// 读纯文本; 剪贴板非文本或读失败返回 None。
    fn text(&mut self) -> Option<String>;
    /// 读 HTML 富文本; 非 HTML 或读失败返回 None。
    fn html(&mut self) -> Option<String> {
        None
    }
    /// 读原始 Windows CF_HTML（含 Version/SourceURL 头部与 fragment）。
    ///
    /// 与 [`ClipSource::html`] 的 fragment 视图不同，本方法保留完整头部；
    /// 非 Windows、无格式、编码或平台读取失败返回 None。
    fn raw_html(&mut self) -> Option<String> {
        None
    }
    /// 按已注册格式名读取 Windows 剪贴板原始字节，调用方用 `max_bytes` 限制分配。
    ///
    /// 格式存在且大小不超过上限时返回完整字节（空格式返回空 Vec）；无格式、
    /// 名称含 NUL、平台读取失败、超过上限或超过 Rust slice 安全上限均返回 None。
    /// 本方法不解释负载，也不写剪贴板；非 Windows 与只读假源默认返回 None。
    fn raw_format(&mut self, _format_name: &str, _max_bytes: usize) -> Option<Vec<u8>> {
        None
    }
    /// 读文件路径列表 (CF_HDROP); 非文件剪贴板或读失败返回 None。
    fn files(&mut self) -> Option<Vec<String>> {
        None
    }
    /// 读剪贴板图片 (RGBA); 非图片或读失败返回 None。
    fn image(&mut self) -> Option<ClipImage> {
        None
    }
    /// 写 HTML 富文本 (同时写纯文本备选)。默认**不支持** —— 只读源无需实现。
    ///
    /// 双路写是 arboard 单次调用的能力 (CF_HTML + 纯文本备选), 不是两次独立写。
    fn set_html(&mut self, _html: &str, _alt_text: &str) -> Result<(), ClipWriteError> {
        Err(ClipWriteError::Unsupported)
    }
    /// 写纯文本 (CF_UNICODETEXT)。默认**不支持** —— 只读源无需实现。
    fn set_text(&mut self, _text: &str) -> Result<(), ClipWriteError> {
        Err(ClipWriteError::Unsupported)
    }
}

/// 剪贴板写入 / 写后校验的失败态。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ClipWriteError {
    /// 该源不支持写入 (trait 默认实现)。
    Unsupported,
    /// 后端写入失败 (arboard 等)。
    Backend(String),
    /// 写后读回校验失败 (读空 / 内容不符), 重试耗尽。
    Verify {
        /// 已尝试次数。
        attempts: u32,
        /// 末次失败原因 (给人看)。
        detail: String,
    },
}

impl std::fmt::Display for ClipWriteError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ClipWriteError::Unsupported => write!(f, "该剪贴板源不支持写入"),
            ClipWriteError::Backend(e) => write!(f, "写入剪贴板失败: {e}"),
            ClipWriteError::Verify { attempts, detail } => {
                write!(f, "复制失败 (已试 {attempts} 次): {detail}")
            }
        }
    }
}

impl std::error::Error for ClipWriteError {}

/// 写后读回比对前的归一: 行尾统一 LF ([`crate::to_lf`]) + 首尾空白裁剪。
///
/// 两边行尾口径常不同 (Windows 源多返 CRLF), 不归一就会假报「校验不符」。
pub fn normalize_clip_text(s: &str) -> String {
    crate::to_lf(s).trim().to_string()
}

/// 写 HTML 并读回校验, 不符则重试 (`attempts` 至少 1 次)。
///
/// 三种失败 —— 写失败 / 读回为空 / 内容不符 (归一比较) —— 都重试; 耗尽返回
/// [`ClipWriteError`], **绝不静默**: 复制失败却没有反馈, 用户会以为成功了。
pub fn copy_html_verified(
    src: &mut impl ClipSource,
    html: &str,
    alt_text: &str,
    attempts: u32,
) -> Result<(), ClipWriteError> {
    let attempts = attempts.max(1);
    let mut detail = String::from("未知错误");
    for _ in 0..attempts {
        if let Err(e) = src.set_html(html, alt_text) {
            // 只读源 (不支持写入) 重试多少次都一样 —— 立即返回并保住 `Unsupported` 语义,
            // 不给调用方一个「试了 N 次仍校验失败」的假象 (它无法据此分辨「写不了」)。
            if matches!(e, ClipWriteError::Unsupported) {
                return Err(e);
            }
            detail = e.to_string();
            continue;
        }
        match src.html() {
            Some(back) if normalize_clip_text(&back) == normalize_clip_text(html) => return Ok(()),
            Some(_) => detail = "自读回校验不符".to_string(),
            None => detail = "写后读空".to_string(),
        }
    }
    Err(ClipWriteError::Verify { attempts, detail })
}

/// 写纯文本并读回校验, 不符则重试 (`attempts` 至少 1 次)。
///
/// 与 [`copy_html_verified`] 同口径: 写失败 / 读回为空 / 内容不符都重试;
/// 耗尽返回 [`ClipWriteError`], **绝不静默**。读回走 `text()`,
/// 与 HTML 写的 `html()` 读回分开, 避免两种格式互相冒充。
pub fn copy_text_verified(
    src: &mut (impl ClipSource + ?Sized),
    text: &str,
    attempts: u32,
) -> Result<(), ClipWriteError> {
    let attempts = attempts.max(1);
    let mut detail = String::from("未知错误");
    for _ in 0..attempts {
        if let Err(e) = src.set_text(text) {
            // 只读源重试无意义 —— 立即返回, 保住 `Unsupported` 语义。
            if matches!(e, ClipWriteError::Unsupported) {
                return Err(e);
            }
            detail = e.to_string();
            continue;
        }
        match src.text() {
            Some(back) if normalize_clip_text(&back) == normalize_clip_text(text) => return Ok(()),
            Some(_) => detail = "自读回校验不符".to_string(),
            None => detail = "写后读空".to_string(),
        }
    }
    Err(ClipWriteError::Verify { attempts, detail })
}

/// DIB 来源的 RGBA 常带全 0 alpha (通道未定义), ALPHA_BLENDING 下整图隐形。
/// 全 0 则视为不透明通道缺失 → 全部置 255; 存在非零 alpha 则尊重原通道。
pub fn ensure_opaque_alpha(rgba: &mut [u8]) {
    if !rgba.is_empty() && rgba.chunks_exact(4).all(|px| px[3] == 0) {
        for px in rgba.chunks_exact_mut(4) {
            px[3] = 255;
        }
    }
}

/// 真实剪贴板源 (arboard 读文本, Win32 读序列号/文件列表)。
pub struct SystemClipSource {
    clipboard: arboard::Clipboard,
}

impl SystemClipSource {
    /// 失败返回 arboard 错误 (框架不引 anyhow 进生产依赖)。
    pub fn new() -> Result<Self, arboard::Error> {
        Ok(Self {
            clipboard: arboard::Clipboard::new()?,
        })
    }
}

impl ClipSource for SystemClipSource {
    #[cfg(target_os = "windows")]
    fn sequence(&mut self) -> u32 {
        // SAFETY: 无参只读系统调用, 无线程安全风险。
        unsafe { windows_sys::Win32::System::DataExchange::GetClipboardSequenceNumber() }
    }

    /// 非 Windows 无剪贴板序列号概念 (本模块的 Win32 监听仅 Windows 产品使用)。
    #[cfg(not(target_os = "windows"))]
    fn sequence(&mut self) -> u32 {
        0
    }

    fn text(&mut self) -> Option<String> {
        self.clipboard.get_text().ok()
    }

    fn html(&mut self) -> Option<String> {
        self.clipboard.get().html().ok()
    }

    #[cfg(target_os = "windows")]
    fn raw_html(&mut self) -> Option<String> {
        read_raw_cf_html()
    }

    #[cfg(target_os = "windows")]
    fn raw_format(&mut self, format_name: &str, max_bytes: usize) -> Option<Vec<u8>> {
        read_raw_format(format_name, max_bytes)
    }

    fn set_html(&mut self, html: &str, alt_text: &str) -> Result<(), ClipWriteError> {
        self.clipboard
            .set_html(html, Some(alt_text))
            .map_err(|e| ClipWriteError::Backend(e.to_string()))
    }

    fn set_text(&mut self, text: &str) -> Result<(), ClipWriteError> {
        self.clipboard
            .set_text(text.to_string())
            .map_err(|e| ClipWriteError::Backend(e.to_string()))
    }

    fn image(&mut self) -> Option<ClipImage> {
        let img = self.clipboard.get().image().ok()?;
        let mut rgba = img.bytes.into_owned();
        ensure_opaque_alpha(&mut rgba);
        Some(ClipImage {
            width: img.width,
            height: img.height,
            rgba,
        })
    }

    /// Win32 读取 CF_HDROP 文件列表; 非 Windows 走 trait 默认 (返 None)。
    #[cfg(target_os = "windows")]
    fn files(&mut self) -> Option<Vec<String>> {
        use windows_sys::Win32::System::DataExchange::{
            CloseClipboard, GetClipboardData, IsClipboardFormatAvailable, OpenClipboard,
        };
        use windows_sys::Win32::System::Memory::{GlobalLock, GlobalUnlock};
        use windows_sys::Win32::System::Ole::CF_HDROP;
        use windows_sys::Win32::UI::Shell::DragQueryFileW;

        unsafe {
            // 检查剪贴板是否有 CF_HDROP 数据
            if IsClipboardFormatAvailable(CF_HDROP as u32) == 0 {
                return None;
            }

            if OpenClipboard(std::ptr::null_mut()) == 0 {
                return None;
            }
            let result = (|| -> Option<Vec<String>> {
                let h_data = GetClipboardData(CF_HDROP as u32);
                if h_data.is_null() {
                    return None;
                }
                let h_drop = GlobalLock(h_data);
                if h_drop.is_null() {
                    return None;
                }
                let mut paths = Vec::new();
                let mut i = 0u32;
                loop {
                    // DragQueryFileW(cch=0) 返回所需字符数, **不含** null 终止符,
                    // 缓冲区必须 +1, 否则写入时末位字符被 null 挤掉 (路径丢尾巴:
                    // 「.png」入库成「.pn」, 2026-08-16 查库实证)
                    let len = DragQueryFileW(h_drop, i, std::ptr::null_mut(), 0);
                    if len == 0 {
                        break;
                    }
                    let mut buf = vec![0u16; len as usize + 1];
                    let written = DragQueryFileW(h_drop, i, buf.as_mut_ptr(), buf.len() as u32);
                    if written > 0 {
                        // 去掉末尾 null
                        let end = (written as usize).min(buf.len());
                        if let Ok(s) = String::from_utf16(&buf[..end]) {
                            paths.push(s);
                        }
                    }
                    i += 1;
                }
                let _ = GlobalUnlock(h_data);
                Some(paths)
            })();
            let _ = CloseClipboard();
            result
        }
    }
}

/// 原始 CF_HTML 字节 → 完整 UTF-8 文本；只去掉格式末尾的 NUL，不截断其他内容。
#[cfg(any(target_os = "windows", test))]
fn decode_raw_cf_html(bytes: &[u8]) -> Option<String> {
    let end = bytes
        .iter()
        .rposition(|byte| *byte != 0)
        .map_or(0, |index| index + 1);
    std::str::from_utf8(&bytes[..end]).ok().map(str::to_string)
}

/// 原始格式名必须非空且不能含 NUL，避免 Win32 以首个 NUL 截断后误读其他格式。
#[cfg(any(target_os = "windows", test))]
fn valid_raw_format_name(format_name: &str) -> bool {
    !format_name.is_empty() && !format_name.contains('\0')
}

/// GlobalSize 必须同时满足调用方上限和 Rust slice 的 isize 上限，在 GlobalLock 前拒绝。
#[cfg(any(target_os = "windows", test))]
fn raw_size_within_limit(size: usize, max_bytes: usize) -> bool {
    size <= max_bytes && size <= isize::MAX as usize
}

/// Win32 按已注册格式名读取完整字节；只读剪贴板，不解释负载。
#[cfg(target_os = "windows")]
fn read_raw_format(format_name: &str, max_bytes: usize) -> Option<Vec<u8>> {
    use windows_sys::Win32::System::DataExchange::{
        CloseClipboard, GetClipboardData, IsClipboardFormatAvailable, OpenClipboard,
        RegisterClipboardFormatW,
    };
    use windows_sys::Win32::System::Memory::{GlobalLock, GlobalSize, GlobalUnlock};

    if !valid_raw_format_name(format_name) {
        return None;
    }
    let format_name = format_name
        .encode_utf16()
        .chain(std::iter::once(0))
        .collect::<Vec<_>>();
    unsafe {
        let format = RegisterClipboardFormatW(format_name.as_ptr());
        if format == 0
            || IsClipboardFormatAvailable(format) == 0
            || OpenClipboard(std::ptr::null_mut()) == 0
        {
            return None;
        }
        let bytes = (|| {
            let memory = GetClipboardData(format);
            if memory.is_null() {
                return None;
            }
            let size = GlobalSize(memory);
            if !raw_size_within_limit(size, max_bytes) {
                return None;
            }
            if size == 0 {
                return Some(Vec::new());
            }
            let pointer = GlobalLock(memory);
            if pointer.is_null() {
                return None;
            }
            let bytes = std::slice::from_raw_parts(pointer.cast::<u8>(), size).to_vec();
            let _ = GlobalUnlock(memory);
            Some(bytes)
        })();
        let _ = CloseClipboard();
        bytes
    }
}

/// Win32 读取完整 CF_HTML，保留 arboard fragment 视图会剥掉的头部。
#[cfg(target_os = "windows")]
fn read_raw_cf_html() -> Option<String> {
    let bytes = read_raw_format("HTML Format", usize::MAX)?;
    decode_raw_cf_html(&bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ensure_opaque_alpha_fixes_all_zero() {
        let mut rgba = vec![100, 150, 200, 0, 50, 60, 70, 0];
        ensure_opaque_alpha(&mut rgba);
        assert_eq!(
            rgba,
            vec![100, 150, 200, 255, 50, 60, 70, 255],
            "全 0 alpha 置 255"
        );
    }

    #[test]
    fn ensure_opaque_alpha_respects_real_alpha() {
        let mut rgba = vec![100, 150, 200, 0, 50, 60, 70, 128];
        let orig = rgba.clone();
        ensure_opaque_alpha(&mut rgba);
        assert_eq!(rgba, orig, "存在非零 alpha 则不动");
    }

    #[test]
    fn ensure_opaque_alpha_edge_cases() {
        let mut empty: Vec<u8> = vec![];
        ensure_opaque_alpha(&mut empty); // 不 panic
        let mut odd = vec![1u8, 2, 3];
        ensure_opaque_alpha(&mut odd); // 非 4 倍数长度不 panic
        assert_eq!(odd, vec![1, 2, 3]);
    }

    #[test]
    fn raw_cf_html_decode_preserves_header_and_fragment() {
        let raw = b"Version:0.9\r\nSourceURL:https://example.com\r\n<html><body>fragment</body></html>\0\0";
        assert_eq!(
            decode_raw_cf_html(raw).as_deref(),
            Some(
                "Version:0.9\r\nSourceURL:https://example.com\r\n<html><body>fragment</body></html>"
            )
        );
        assert_eq!(
            decode_raw_cf_html(b"\xff\0"),
            None,
            "非法 UTF-8 不得截断冒充"
        );
    }

    #[test]
    fn raw_format_name_rejects_empty_and_interior_nul() {
        assert!(valid_raw_format_name("HTML Format"));
        assert!(valid_raw_format_name("JAVA_DATAFLAVOR:application/example"));
        assert!(!valid_raw_format_name(""));
        assert!(!valid_raw_format_name("bad\0name"));
    }

    #[test]
    fn raw_format_size_limit_is_checked_before_allocation() {
        assert!(raw_size_within_limit(0, 0));
        assert!(raw_size_within_limit(306, 4096));
        assert!(raw_size_within_limit(4096, 4096));
        assert!(!raw_size_within_limit(4097, 4096));
        assert!(!raw_size_within_limit(1, 0));
        assert!(!raw_size_within_limit(isize::MAX as usize + 1, usize::MAX));
    }

    #[test]
    fn raw_format_defaults_to_unavailable_for_read_only_source() {
        struct TextOnly;
        impl ClipSource for TextOnly {
            fn sequence(&mut self) -> u32 {
                0
            }
            fn text(&mut self) -> Option<String> {
                Some("文本".into())
            }
        }
        assert_eq!(TextOnly.raw_format("HTML Format", 4096), None);
    }

    #[test]
    fn raw_cf_html_defaults_to_unavailable_for_read_only_source() {
        struct TextOnly;
        impl ClipSource for TextOnly {
            fn sequence(&mut self) -> u32 {
                0
            }
            fn text(&mut self) -> Option<String> {
                Some("文本".into())
            }
        }
        assert!(TextOnly.raw_html().is_none());
    }

    /// 真实系统源: 无 GUI 环境 (CI) 下 new 可能失败或读失败, 只验证不 panic。
    /// 覆盖全部读取方法: files 无 CF_HDROP 时走 IsClipboardFormatAvailable 早退,
    /// 至少锁定「不 panic、不泄漏」。
    #[test]
    #[cfg(target_os = "windows")]
    fn system_clip_source_does_not_panic() {
        if let Ok(mut src) = SystemClipSource::new() {
            let _ = src.sequence();
            let _ = src.text();
            let _ = src.html();
            let _ = src.files();
            let _ = src.image();
        }
    }

    // ── 写侧 (件2): 全走内存假源, **严禁真剪贴板** (2026-09-09 幻影粘贴教训) ──

    /// 读回行为: 原样 / 读空 / 换一个内容 (模拟平台改写)。
    enum Echo {
        Stored,
        Empty,
        Text(String),
    }

    struct FakeClip {
        stored: String,
        stored_text: String,
        /// 前 N 次 set 失败 (模拟后端瞬时故障)。
        fail_sets: u32,
        set_calls: u32,
        echo: Echo,
        text_echo: Echo,
    }

    impl FakeClip {
        fn new() -> Self {
            Self {
                stored: String::new(),
                stored_text: String::new(),
                fail_sets: 0,
                set_calls: 0,
                echo: Echo::Stored,
                text_echo: Echo::Stored,
            }
        }
    }

    impl ClipSource for FakeClip {
        fn sequence(&mut self) -> u32 {
            0
        }
        fn text(&mut self) -> Option<String> {
            match &self.text_echo {
                Echo::Stored => Some(self.stored_text.clone()),
                Echo::Empty => None,
                Echo::Text(t) => Some(t.clone()),
            }
        }
        fn html(&mut self) -> Option<String> {
            match &self.echo {
                Echo::Stored => Some(self.stored.clone()),
                Echo::Empty => None,
                Echo::Text(t) => Some(t.clone()),
            }
        }
        fn set_html(&mut self, html: &str, _alt_text: &str) -> Result<(), ClipWriteError> {
            self.set_calls += 1;
            if self.fail_sets > 0 {
                self.fail_sets -= 1;
                return Err(ClipWriteError::Backend("模拟写失败".into()));
            }
            self.stored = html.to_string();
            Ok(())
        }
        fn set_text(&mut self, text: &str) -> Result<(), ClipWriteError> {
            self.set_calls += 1;
            if self.fail_sets > 0 {
                self.fail_sets -= 1;
                return Err(ClipWriteError::Backend("模拟写失败".into()));
            }
            self.stored_text = text.to_string();
            Ok(())
        }
    }

    #[test]
    fn copy_html_verified_succeeds_first_try() {
        let mut c = FakeClip::new();
        assert!(copy_html_verified(&mut c, "<p>hi</p>", "hi", 3).is_ok());
        assert_eq!(c.set_calls, 1, "首试成功不该重试");
    }

    #[test]
    fn copy_html_verified_retries_on_set_failure_then_succeeds() {
        let mut c = FakeClip::new();
        c.fail_sets = 2;
        assert!(copy_html_verified(&mut c, "<p>hi</p>", "hi", 3).is_ok());
        assert_eq!(c.set_calls, 3, "写失败两次后第三次成");
    }

    #[test]
    fn copy_html_verified_errors_after_attempts_exhausted() {
        let mut c = FakeClip::new();
        c.fail_sets = 5;
        let err = copy_html_verified(&mut c, "<p>hi</p>", "hi", 3).unwrap_err();
        assert!(
            matches!(err, ClipWriteError::Verify { attempts: 3, .. }),
            "耗尽须报 Verify 而非静默: {err:?}"
        );
        // 末次失败原因必须传到调用方 (文案是给人看的唯一反馈通道)
        assert!(err.to_string().contains("已试 3 次"), "{err}");
        assert_eq!(c.set_calls, 3);
    }

    #[test]
    fn copy_html_verified_errors_when_readback_empty() {
        let mut c = FakeClip::new();
        c.echo = Echo::Empty;
        let err = copy_html_verified(&mut c, "<p>hi</p>", "hi", 2).unwrap_err();
        assert!(
            matches!(err, ClipWriteError::Verify { attempts: 2, .. }),
            "{err:?}"
        );
        // 「写后读空」与「内容不符」是两种病因, 文案不许混 (luoban 原测试同断言)
        assert!(err.to_string().contains("写后读空"), "{err}");
    }

    #[test]
    fn copy_html_verified_attempts_zero_still_writes_once() {
        // 契约: attempts 下限 1 (「至少写一次」)。删掉 `.max(1)` 会让 attempts=0
        // 变成「一次都不写就报失败」, 且文案是「未知错误」—— 红队 2026-10-10 实测该变异
        // 不被任何测试拦住, 故补此锁。
        let mut c = FakeClip::new();
        assert!(copy_html_verified(&mut c, "<p>hi</p>", "hi", 0).is_ok());
        assert_eq!(c.set_calls, 1, "attempts=0 也必须真写一次");
    }

    #[test]
    fn copy_html_verified_errors_on_readback_mismatch() {
        let mut c = FakeClip::new();
        c.echo = Echo::Text("<p>别的</p>".into());
        let err = copy_html_verified(&mut c, "<p>hi</p>", "hi", 2).unwrap_err();
        assert!(err.to_string().contains("校验不符"), "{err}");
    }

    #[test]
    fn copy_html_verified_normalizes_line_endings_on_readback() {
        // 平台把写进去的 LF 回读成 CRLF —— 归一后应判相等, 不误报失败。
        let mut c = FakeClip::new();
        c.echo = Echo::Text("<p>a\r\nb</p>".into());
        assert!(copy_html_verified(&mut c, "<p>a\nb</p>", "a\nb", 1).is_ok());
    }

    #[test]
    fn default_set_html_is_unsupported() {
        struct ReadOnly;
        impl ClipSource for ReadOnly {
            fn sequence(&mut self) -> u32 {
                0
            }
            fn text(&mut self) -> Option<String> {
                None
            }
        }
        let mut s = ReadOnly;
        assert_eq!(
            s.set_html("<p>x</p>", "x"),
            Err(ClipWriteError::Unsupported)
        );
        // 不支持写入 = 重试无意义: 立即原样返回 Unsupported, 不伪装成「校验失败」
        assert_eq!(
            copy_html_verified(&mut s, "<p>x</p>", "x", 2),
            Err(ClipWriteError::Unsupported)
        );
    }

    #[test]
    fn normalize_clip_text_unifies_and_trims() {
        assert_eq!(normalize_clip_text("  a\r\nb  "), "a\nb");
        assert_eq!(normalize_clip_text("a\rb"), "a\nb");
        assert_eq!(normalize_clip_text(""), "");
    }

    // ── 纯文本写 + 读回校验 (2026-12-08 围炉写回目标用) ──

    #[test]
    fn default_set_text_is_unsupported() {
        struct ReadOnly;
        impl ClipSource for ReadOnly {
            fn sequence(&mut self) -> u32 {
                0
            }
            fn text(&mut self) -> Option<String> {
                None
            }
        }
        let mut s = ReadOnly;
        assert_eq!(s.set_text("x"), Err(ClipWriteError::Unsupported));
        // 不支持写入 = 重试无意义: 立即原样返回 Unsupported
        assert_eq!(
            copy_text_verified(&mut s, "x", 2),
            Err(ClipWriteError::Unsupported)
        );
    }

    #[test]
    fn copy_text_verified_succeeds_first_try() {
        let mut c = FakeClip::new();
        assert!(copy_text_verified(&mut c, "复盘 a\nb", 3).is_ok());
        assert_eq!(c.set_calls, 1, "首试成功不该重试");
        assert_eq!(c.stored_text, "复盘 a\nb");
    }

    #[test]
    fn copy_text_verified_retries_on_set_failure_then_succeeds() {
        let mut c = FakeClip::new();
        c.fail_sets = 2;
        assert!(copy_text_verified(&mut c, "hi", 3).is_ok());
        assert_eq!(c.set_calls, 3, "写失败两次后第三次成");
    }

    #[test]
    fn copy_text_verified_errors_after_attempts_exhausted() {
        let mut c = FakeClip::new();
        c.fail_sets = 5;
        let err = copy_text_verified(&mut c, "hi", 3).unwrap_err();
        assert!(
            matches!(err, ClipWriteError::Verify { attempts: 3, .. }),
            "耗尽须报 Verify 而非静默: {err:?}"
        );
        assert!(err.to_string().contains("已试 3 次"), "{err}");
        assert_eq!(c.set_calls, 3);
    }

    #[test]
    fn copy_text_verified_errors_when_readback_empty() {
        let mut c = FakeClip::new();
        c.text_echo = Echo::Empty;
        let err = copy_text_verified(&mut c, "hi", 2).unwrap_err();
        assert!(
            matches!(err, ClipWriteError::Verify { attempts: 2, .. }),
            "{err:?}"
        );
        assert!(err.to_string().contains("写后读空"), "{err}");
    }

    #[test]
    fn copy_text_verified_attempts_zero_still_writes_once() {
        let mut c = FakeClip::new();
        assert!(copy_text_verified(&mut c, "hi", 0).is_ok());
        assert_eq!(c.set_calls, 1, "attempts=0 也必须真写一次");
    }

    #[test]
    fn copy_text_verified_errors_on_readback_mismatch() {
        let mut c = FakeClip::new();
        c.text_echo = Echo::Text("别的".into());
        let err = copy_text_verified(&mut c, "hi", 2).unwrap_err();
        assert!(err.to_string().contains("校验不符"), "{err}");
    }

    #[test]
    fn copy_text_verified_normalizes_line_endings_on_readback() {
        // 平台把写进去的 LF 回读成 CRLF —— 归一后应判相等, 不误报失败。
        let mut c = FakeClip::new();
        c.text_echo = Echo::Text("a\r\nb".into());
        assert!(copy_text_verified(&mut c, "a\nb", 1).is_ok());
    }
}
