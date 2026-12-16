//! @author 十四叔
//! @date 2026/07/17

//! 字体加载:内嵌 OFL 中文等宽字体(Sarasa Mono SC 子集)优先,系统字体兜底。
//!
//! 本模块为纯逻辑(CPU),不接触 GPU;字形栅格化由 fontdue 完成。
//!
//! 为何内嵌优先:系统 CJK 字体经 fontdue 展开后常驻内存极高
//! (实测 Microsoft YaHei ~160 MB),内嵌 GB2312 子集仅 ~2 MB,
//! 且加载耗时低一个数量级 (~30 ms vs ~220 ms)。等宽日志场景对齐/可辨皆优。

/// 内嵌等效字节(Sarasa Mono SC / 思源等宽 GB2312 子集, OFL, 位于 `assets/fonts/ofl-mono.ttf`)。
const EMBEDDED_MONO_BYTES: &[u8] = include_bytes!("../../assets/fonts/ofl-mono.ttf");

/// 内嵌等宽粗体字节(Sarasa Mono SC Bold GB2312 子集, OFL, 位于
/// `assets/fonts/ofl-mono-bold.ttf`)。
const EMBEDDED_MONO_BOLD_BYTES: &[u8] = include_bytes!("../../assets/fonts/ofl-mono-bold.ttf");

/// 内嵌正文比例字节(Sarasa Gothic SC SemiBold GB2312 子集, OFL, 位于
/// `assets/fonts/ofl-reading.ttf`)。
const EMBEDDED_READING_BYTES: &[u8] = include_bytes!("../../assets/fonts/ofl-reading.ttf");

/// 内嵌正文轻脸字节(Sarasa Gothic SC Regular GB2312 子集, OFL, 位于
/// `assets/fonts/ofl-reading-regular.ttf`)。
const EMBEDDED_READING_REGULAR_BYTES: &[u8] =
    include_bytes!("../../assets/fonts/ofl-reading-regular.ttf");

/// 内嵌正文粗体字节(Sarasa Gothic SC Bold GB2312 子集, OFL, 位于
/// `assets/fonts/ofl-reading-bold.ttf`)。
const EMBEDDED_READING_BOLD_BYTES: &[u8] =
    include_bytes!("../../assets/fonts/ofl-reading-bold.ttf");

/// 内嵌正文斜体字节(Sarasa Gothic SC SemiBold Italic 子集, OFL, 位于
/// `assets/fonts/ofl-reading-italic.ttf`)。
const EMBEDDED_READING_ITALIC_BYTES: &[u8] =
    include_bytes!("../../assets/fonts/ofl-reading-italic.ttf");

/// 内嵌正文粗斜体字节(Sarasa Gothic SC Bold Italic 子集, OFL, 位于
/// `assets/fonts/ofl-reading-bold-italic.ttf`)。
const EMBEDDED_READING_BOLD_ITALIC_BYTES: &[u8] =
    include_bytes!("../../assets/fonts/ofl-reading-bold-italic.ttf");

/// 中文系统字体候选(按优先级,覆盖 Windows/macOS/Linux)。
const SYSTEM_CJK_CANDIDATES: &[&str] = &[
    "Microsoft YaHei",
    "PingFang SC",
    "SimHei",
    "SimSun",
    "Hiragino Sans GB",
    "Noto Sans CJK SC",
    "Source Han Sans SC",
    "WenQuanYi Micro Hei",
];

/// 系统符号回退字体候选(SPEC-glyph-fallback-2026-12-16; 按优先级,覆盖
/// Windows/macOS/Linux)。**只收单色轮廓符号字体**——彩色 COLR emoji 字库
/// (Segoe UI Emoji / Apple Color Emoji / Noto Color Emoji) fontdue 只吃轮廓,
/// 不进候选; 主族缺字时逐字回退用, 懒加载(不读缺字的产品零开销)。
const SYSTEM_FALLBACK_CANDIDATES: &[&str] = &[
    "Segoe UI Symbol",
    "Apple Symbols",
    "Noto Sans Symbols2",
    "Noto Sans Symbols",
    "Noto Emoji",
];

/// 字体加载错误。
#[derive(Debug, thiserror::Error)]
pub enum FontError {
    /// 字体数据解析失败。
    #[error("字体解析失败: {0}")]
    Parse(String),
}

/// 字体字族: 等宽(代码/日志及其真粗体)与比例(正文阅读三档字重 + 真斜体两脸)内嵌脸分流。
///
/// 默认恒 [`FontFamily::Mono`] —— 日志产品行为零变化; 正文阅读面
/// 显式选 [`FontFamily::Reading`] (SPEC-reading-font-2026-12-14);
/// 粗体/标题走各族真 Bold 脸 [`FontFamily::ReadingBold`] / [`FontFamily::MonoBold`]
/// (SPEC-reading-bold-2026-12-15 / SPEC-mono-bold-2026-12-15);
/// 次要信息轻脸 [`FontFamily::ReadingRegular`] (SPEC-ui-type-hierarchy-2026-12-15);
/// 正文真斜体 [`FontFamily::ReadingItalic`] / [`FontFamily::ReadingBoldItalic`]
/// (SPEC-reading-italic-2026-12-16)。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum FontFamily {
    /// 等宽(Sarasa Mono SC SemiBold 子集): 代码块/日志对齐与可辨。
    Mono,
    /// 等宽粗体(Sarasa Mono SC Bold 子集): Mono 文档标题/加粗的真 Bold 脸,
    /// 替换 faux-bold 错位双绘(SPEC-mono-bold-2026-12-15)。
    MonoBold,
    /// 比例(Sarasa Gothic SC SemiBold 子集): 长文阅读正文。
    Reading,
    /// 比例轻脸(Sarasa Gothic SC Regular 子集): UI 次要信息(占位符/禁用/辅助
    /// 说明)字重分层最低档(SPEC-ui-type-hierarchy-2026-12-15)。
    ReadingRegular,
    /// 比例粗体(Sarasa Gothic SC Bold 子集): Markdown 标题/加粗的真 Bold 脸,
    /// 替换 faux-bold 错位双绘(SPEC-reading-bold-2026-12-15)。
    ReadingBold,
    /// 比例斜体(Sarasa Gothic SC SemiBold Italic 子集): Markdown `*斜体*`
    /// 真斜体脸, 配正文 SemiBold(SPEC-reading-italic-2026-12-16)。
    ReadingItalic,
    /// 比例粗斜体(Sarasa Gothic SC Bold Italic 子集): Markdown `***粗斜***`
    /// 真粗斜体脸, 配正文粗体(SPEC-reading-italic-2026-12-16)。
    ReadingBoldItalic,
}

impl FontFamily {
    /// 正文阅读行高倍率下限(1.6×字号; CSS line-height 口径)。
    pub const READING_LINE_HEIGHT_MUL: f32 = 1.6;

    /// 行高倍率下限: [`FontFamily::Reading`] / [`FontFamily::ReadingRegular`] /
    /// [`FontFamily::ReadingBold`] / [`FontFamily::ReadingItalic`] /
    /// [`FontFamily::ReadingBoldItalic`] 需要松行距提升长文可读性;
    /// [`FontFamily::Mono`] / [`FontFamily::MonoBold`] 无下限,
    /// 取字体自然行高(等宽口径不变)。
    pub fn line_height_min_mul(self) -> Option<f32> {
        match self {
            FontFamily::Mono | FontFamily::MonoBold => None,
            FontFamily::Reading
            | FontFamily::ReadingRegular
            | FontFamily::ReadingBold
            | FontFamily::ReadingItalic
            | FontFamily::ReadingBoldItalic => Some(Self::READING_LINE_HEIGHT_MUL),
        }
    }
}

/// 已加载的字体(fontdue 句柄 + 来源描述)。
pub struct Font {
    inner: fontdue::Font,
    source: String,
}

impl Font {
    /// 从字节数据解析字体。
    pub fn from_bytes(bytes: &[u8], source: impl Into<String>) -> Result<Self, FontError> {
        let inner = fontdue::Font::from_bytes(bytes, fontdue::FontSettings::default())
            .map_err(|e| FontError::Parse(e.to_string()))?;
        Ok(Self {
            inner,
            source: source.into(),
        })
    }

    /// 解析内嵌等宽字节 (私有, 供 `load` 与 `embedded_mono` 共享)。
    fn try_embedded_mono() -> Result<Self, FontError> {
        Self::from_bytes(EMBEDDED_MONO_BYTES, "embedded Sarasa Mono SC subset (OFL)")
    }

    /// 加载内嵌中文等宽字体(Sarasa Mono SC GB2312 子集, OFL)。
    ///
    /// 等宽网格 + 规整笔画, 日志/代码对齐与可辨皆优; 系统字体不可用时的兜底。
    pub fn embedded_mono() -> Self {
        Self::try_embedded_mono().expect("内嵌等宽字体必须可解析")
    }

    /// 解析内嵌等宽粗体字节 (私有, 供 `embedded_mono_bold` 与回退路径共享)。
    fn try_embedded_mono_bold() -> Result<Self, FontError> {
        Self::from_bytes(
            EMBEDDED_MONO_BOLD_BYTES,
            "embedded Sarasa Mono SC Bold subset (OFL)",
        )
    }

    /// 加载内嵌中文等宽粗体(Sarasa Mono SC Bold GB2312 子集, OFL)。
    ///
    /// 等宽粗体字形面,Mono 文档标题/加粗用;替换 faux-bold 错位双绘。
    /// 前进宽与 [`Self::embedded_mono`] 逐值相同(固定字距对齐不破)。
    pub fn embedded_mono_bold() -> Self {
        Self::try_embedded_mono_bold().expect("内嵌等宽粗体必须可解析")
    }

    /// 解析内嵌正文比例字节 (私有, 供 `embedded_reading` 与回退路径共享)。
    fn try_embedded_reading() -> Result<Self, FontError> {
        Self::from_bytes(
            EMBEDDED_READING_BYTES,
            "embedded Sarasa Gothic SC SemiBold subset (OFL)",
        )
    }

    /// 加载内嵌中文正文字体(Sarasa Gothic SC SemiBold GB2312 子集, OFL)。
    ///
    /// 比例字形面,长文阅读用;代码/日志仍用 [`Self::embedded_mono`]。
    pub fn embedded_reading() -> Self {
        Self::try_embedded_reading().expect("内嵌正文字体必须可解析")
    }

    /// 解析内嵌正文轻脸字节 (私有, 供 `embedded_reading_regular` 与回退路径共享)。
    fn try_embedded_reading_regular() -> Result<Self, FontError> {
        Self::from_bytes(
            EMBEDDED_READING_REGULAR_BYTES,
            "embedded Sarasa Gothic SC Regular subset (OFL)",
        )
    }

    /// 加载内嵌中文正文轻脸(Sarasa Gothic SC Regular GB2312 子集, OFL)。
    ///
    /// 比例轻字重面,UI 次要信息分层用;占位符/禁用/辅助说明「轻而不虚」。
    pub fn embedded_reading_regular() -> Self {
        Self::try_embedded_reading_regular().expect("内嵌正文轻脸必须可解析")
    }

    /// 解析内嵌正文粗体字节 (私有, 供 `embedded_reading_bold` 与回退路径共享)。
    fn try_embedded_reading_bold() -> Result<Self, FontError> {
        Self::from_bytes(
            EMBEDDED_READING_BOLD_BYTES,
            "embedded Sarasa Gothic SC Bold subset (OFL)",
        )
    }

    /// 加载内嵌中文正文粗体(Sarasa Gothic SC Bold GB2312 子集, OFL)。
    ///
    /// 比例粗体字形面,正文标题/加粗用;替换 faux-bold 错位双绘。
    pub fn embedded_reading_bold() -> Self {
        Self::try_embedded_reading_bold().expect("内嵌正文粗体必须可解析")
    }

    /// 解析内嵌正文斜体字节 (私有, 供 `embedded_reading_italic` 与回退路径共享)。
    fn try_embedded_reading_italic() -> Result<Self, FontError> {
        Self::from_bytes(
            EMBEDDED_READING_ITALIC_BYTES,
            "embedded Sarasa Gothic SC SemiBold Italic subset (OFL)",
        )
    }

    /// 加载内嵌中文正文斜体(Sarasa Gothic SC SemiBold Italic 子集, OFL)。
    ///
    /// 比例斜体字形面,Markdown `*斜体*` 真斜体用;advance 与直立逐值相同。
    pub fn embedded_reading_italic() -> Self {
        Self::try_embedded_reading_italic().expect("内嵌正文斜体必须可解析")
    }

    /// 解析内嵌正文粗斜体字节 (私有, 供 `embedded_reading_bold_italic` 与回退路径共享)。
    fn try_embedded_reading_bold_italic() -> Result<Self, FontError> {
        Self::from_bytes(
            EMBEDDED_READING_BOLD_ITALIC_BYTES,
            "embedded Sarasa Gothic SC Bold Italic subset (OFL)",
        )
    }

    /// 加载内嵌中文正文粗斜体(Sarasa Gothic SC Bold Italic 子集, OFL)。
    ///
    /// 比例粗斜体字形面,Markdown `***粗斜***` 用。
    pub fn embedded_reading_bold_italic() -> Self {
        Self::try_embedded_reading_bold_italic().expect("内嵌正文粗斜体必须可解析")
    }

    /// 尝试从系统加载中文字体;成功返回 Some。
    fn system_cjk() -> Option<Self> {
        let sys_start = std::time::Instant::now();
        let source = font_kit::source::SystemSource::new();
        log::debug!("SystemSource::new 耗时: {:?}", sys_start.elapsed());
        for family in SYSTEM_CJK_CANDIDATES {
            let fam_start = std::time::Instant::now();
            let Ok(family_handle) = source.select_family_by_name(family) else {
                continue;
            };
            let Some(handle) = family_handle.fonts().first() else {
                continue;
            };
            let Ok(kit_font) = handle.load() else {
                continue;
            };
            let Some(data) = kit_font.copy_font_data() else {
                continue;
            };
            let Ok(font) = Self::from_bytes(&data, format!("system {family}")) else {
                continue;
            };
            // 必须具备中文覆盖
            if font.inner.lookup_glyph_index('你') != 0 {
                log::info!(
                    "系统字体加载成功: {family}, 总耗时 {:?}",
                    fam_start.elapsed()
                );
                return Some(font);
            }
            log::debug!("系统字体 {family} 缺少中文字形,跳过");
        }
        log::info!("未找到可用系统 CJK 字体,耗时 {:?}", sys_start.elapsed());
        None
    }

    /// 内嵌黑体优先, 解析失败时回退系统黑体的加载策略。
    ///
    /// 内嵌子集常驻内存与加载耗时均远低于系统 CJK 字体 (见模块文档)。
    pub fn load() -> Self {
        match Self::try_embedded_mono() {
            Ok(font) => {
                log::info!("字体加载:使用 {}", font.source);
                font
            }
            Err(e) => {
                log::error!("内嵌黑体解析失败({e}),回退系统黑体");
                Self::system_cjk().expect("内嵌黑体损坏且无可用系统 CJK 字体")
            }
        }
    }

    /// 字体来源描述(诊断用)。
    pub fn source(&self) -> &str {
        &self.source
    }

    /// 指定像素字号下的建议行高(ascent - descent + line_gap)。
    pub fn line_height(&self, px: f32) -> f32 {
        self.inner
            .horizontal_line_metrics(px)
            .map(|m| m.new_line_size)
            .unwrap_or(px * 1.2)
    }

    /// 访问内部 fontdue 字体(图集栅格化用)。
    pub(crate) fn inner(&self) -> &fontdue::Font {
        &self.inner
    }

    /// 字体是否覆盖该字符(cmap 命中, 非 `.notdef`)。
    ///
    /// 逐字回退路由用(SPEC-glyph-fallback-2026-12-16): 主族覆盖优先,
    /// 缺字才查系统回退脸。
    pub(crate) fn has_glyph(&self, ch: char) -> bool {
        self.inner.lookup_glyph_index(ch) != 0
    }
}

/// 多字族字体集: 等宽脸 + 等宽粗体脸 + 正文三档(轻/常规/粗) + 正文真斜体两脸。
///
/// 等宽脸沿用 [`Font::load`] 策略(内嵌优先,系统兜底);其余各脸**懒加载**
/// ——首次 `get(对应族)` 才解析
/// (2026-12-15 基线对照: eager 解析让不读正文的产品白付 +140ms 解析 + ~39MB
/// fontdue 展开)。解析失败降级并记 error,不加载系统字体(系统 CJK 展开 ~160MB,
/// 见模块文档),不 panic:正文脸降级等宽脸,各变体脸降级其基族脸。
pub struct FontSet {
    mono: Font,
    /// 等宽粗体脸;`None` = 尚未解析(懒); `Some(None)` = 已尝试但降级(缓存失败,不重试)。
    mono_bold: std::sync::OnceLock<Option<Font>>,
    /// `None` = 尚未解析(懒); `Some(None)` = 已尝试但降级(缓存失败,不重试)。
    reading: std::sync::OnceLock<Option<Font>>,
    /// 正文轻脸;同为懒加载 + 失败降级缓存。
    reading_regular: std::sync::OnceLock<Option<Font>>,
    /// 正文粗体脸;同为懒加载 + 失败降级缓存。
    reading_bold: std::sync::OnceLock<Option<Font>>,
    /// 正文斜体脸;同为懒加载 + 失败降级缓存(降级 Reading)。
    reading_italic: std::sync::OnceLock<Option<Font>>,
    /// 正文粗斜体脸;同为懒加载 + 失败降级缓存(降级 ReadingBold)。
    reading_bold_italic: std::sync::OnceLock<Option<Font>>,
    /// 系统符号回退脸(SPEC-glyph-fallback-2026-12-16);首次缺字才懒加载,
    /// `Some(None)` = 已尝试但系统无可用回退字体(缓存不重试)。
    fallback: std::sync::OnceLock<Option<Font>>,
}

impl FontSet {
    /// 加载等宽脸;其余各脸延迟到首次使用再解析。
    pub fn load() -> Self {
        Self {
            mono: Font::load(),
            mono_bold: std::sync::OnceLock::new(),
            reading: std::sync::OnceLock::new(),
            reading_regular: std::sync::OnceLock::new(),
            reading_bold: std::sync::OnceLock::new(),
            reading_italic: std::sync::OnceLock::new(),
            reading_bold_italic: std::sync::OnceLock::new(),
            fallback: std::sync::OnceLock::new(),
        }
    }

    /// 等宽粗体脸解析结果归一: 失败降级 [`None`] 并记 error(测试注入口)。
    fn resolve_mono_bold(parsed: Result<Font, FontError>) -> Option<Font> {
        match parsed {
            Ok(font) => Some(font),
            Err(e) => {
                log::error!("内嵌等宽粗体解析失败({e}),等宽粗体降级等宽 SemiBold 脸");
                None
            }
        }
    }

    /// 正文脸解析结果归一: 失败降级 [`None`] 并记 error(测试注入口)。
    fn resolve_reading(reading: Result<Font, FontError>) -> Option<Font> {
        match reading {
            Ok(font) => Some(font),
            Err(e) => {
                log::error!("内嵌正文字体解析失败({e}),正文降级等宽字体");
                None
            }
        }
    }

    /// 正文轻脸解析结果归一: 失败降级 [`None`] 并记 error(测试注入口)。
    fn resolve_reading_regular(parsed: Result<Font, FontError>) -> Option<Font> {
        match parsed {
            Ok(font) => Some(font),
            Err(e) => {
                log::error!("内嵌正文轻脸解析失败({e}),正文轻脸降级正文 SemiBold 脸");
                None
            }
        }
    }

    /// 正文粗体脸解析结果归一: 失败降级 [`None`] 并记 error(测试注入口)。
    fn resolve_reading_bold(reading: Result<Font, FontError>) -> Option<Font> {
        match reading {
            Ok(font) => Some(font),
            Err(e) => {
                log::error!("内嵌正文粗体解析失败({e}),正文粗体降级正文 SemiBold 脸");
                None
            }
        }
    }

    /// 正文斜体脸解析结果归一: 失败降级 [`None`] 并记 error(测试注入口)。
    fn resolve_reading_italic(parsed: Result<Font, FontError>) -> Option<Font> {
        match parsed {
            Ok(font) => Some(font),
            Err(e) => {
                log::error!("内嵌正文斜体解析失败({e}),正文斜体降级正文 SemiBold 直立脸");
                None
            }
        }
    }

    /// 正文粗斜体脸解析结果归一: 失败降级 [`None`] 并记 error(测试注入口)。
    fn resolve_reading_bold_italic(parsed: Result<Font, FontError>) -> Option<Font> {
        match parsed {
            Ok(font) => Some(font),
            Err(e) => {
                log::error!("内嵌正文粗斜体解析失败({e}),正文粗斜体降级正文粗体直立脸");
                None
            }
        }
    }

    /// 系统回退脸解析（SPEC-glyph-fallback-2026-12-16）：按候选序加载首个可解析
    /// 且覆盖探测符号（`😀` 或 `✓`）的单色轮廓符号字体；全失败返回 None。
    fn resolve_fallback() -> Option<Font> {
        let start = std::time::Instant::now();
        let source = font_kit::source::SystemSource::new();
        for family in SYSTEM_FALLBACK_CANDIDATES {
            let fam_start = std::time::Instant::now();
            let Ok(family_handle) = source.select_family_by_name(family) else {
                continue;
            };
            let Some(handle) = family_handle.fonts().first() else {
                continue;
            };
            let Ok(kit_font) = handle.load() else {
                continue;
            };
            let Some(data) = kit_font.copy_font_data() else {
                continue;
            };
            let Ok(font) = Font::from_bytes(&data, format!("system fallback {family}")) else {
                continue;
            };
            if !font.has_glyph('😀') && !font.has_glyph('✓') {
                log::debug!("系统回退字体 {family} 未覆盖探测符号,跳过");
                continue;
            }
            log::info!(
                "系统回退字体加载成功: {family}, 耗时 {:?}",
                fam_start.elapsed()
            );
            return Some(font);
        }
        log::info!("未找到可用系统回退字体,耗时 {:?}", start.elapsed());
        None
    }

    /// 系统符号回退脸（懒加载；SPEC-glyph-fallback-2026-12-16）。
    ///
    /// 主族缺字时逐字回退用；**首次调用**才解析系统候选，成功/失败都缓存。
    /// 不读缺字的产品永不触发（零解析耗时、零 ~48MB 内存代价）。
    pub fn fallback(&self) -> Option<&Font> {
        self.fallback.get_or_init(Self::resolve_fallback).as_ref()
    }

    /// 测试观测：回退脸是否已触发加载尝试（含缓存失败）。
    #[cfg(test)]
    pub(crate) fn fallback_initialized(&self) -> bool {
        self.fallback.get().is_some()
    }

    /// 取指定字族字体;除等宽脸外首次取用才解析,不可用时按族回退:
    /// 正文脸 → 等宽脸;等宽粗体脸 → 等宽脸;正文轻脸/粗体脸 → 正文脸(再退等宽脸);
    /// 正文斜体脸 → 正文脸;正文粗斜体脸 → 正文粗体脸(再退正文脸/等宽脸)。
    pub fn get(&self, family: FontFamily) -> &Font {
        match family {
            FontFamily::Mono => &self.mono,
            FontFamily::MonoBold => self
                .mono_bold
                .get_or_init(|| Self::resolve_mono_bold(Font::try_embedded_mono_bold()))
                .as_ref()
                .unwrap_or_else(|| self.get(FontFamily::Mono)),
            FontFamily::Reading => self
                .reading
                .get_or_init(|| Self::resolve_reading(Font::try_embedded_reading()))
                .as_ref()
                .unwrap_or(&self.mono),
            FontFamily::ReadingRegular => self
                .reading_regular
                .get_or_init(|| Self::resolve_reading_regular(Font::try_embedded_reading_regular()))
                .as_ref()
                .unwrap_or_else(|| self.get(FontFamily::Reading)),
            FontFamily::ReadingBold => self
                .reading_bold
                .get_or_init(|| Self::resolve_reading_bold(Font::try_embedded_reading_bold()))
                .as_ref()
                .unwrap_or_else(|| self.get(FontFamily::Reading)),
            FontFamily::ReadingItalic => self
                .reading_italic
                .get_or_init(|| Self::resolve_reading_italic(Font::try_embedded_reading_italic()))
                .as_ref()
                .unwrap_or_else(|| self.get(FontFamily::Reading)),
            FontFamily::ReadingBoldItalic => self
                .reading_bold_italic
                .get_or_init(|| {
                    Self::resolve_reading_bold_italic(Font::try_embedded_reading_bold_italic())
                })
                .as_ref()
                .unwrap_or_else(|| self.get(FontFamily::ReadingBold)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn embedded_mono_parses_and_covers_cjk_latin_punctuation() {
        let font = Font::embedded_mono();
        for ch in [
            '你', '好', 'A', 'z', '0', '9', '，', '。', '：', '—', '·', '+',
        ] {
            assert_ne!(
                font.inner.lookup_glyph_index(ch),
                0,
                "内嵌等宽字体必须覆盖 '{ch}'"
            );
        }
    }

    #[test]
    fn embedded_mono_rasterizes_cjk_glyph() {
        let font = Font::embedded_mono();
        let (metrics, bitmap) = font.inner.rasterize('你', 16.0);
        assert!(metrics.width > 0 && metrics.height > 0);
        assert!(bitmap.iter().any(|&a| a > 0), "位图必须非空");
        assert!(metrics.advance_width > 0.0);
    }

    #[test]
    fn embedded_reading_parses_and_covers_cjk_latin_punctuation() {
        let font = Font::embedded_reading();
        for ch in [
            '你', '好', 'A', 'z', '0', '9', '，', '。', '：', '—', '·', '+',
        ] {
            assert_ne!(
                font.inner.lookup_glyph_index(ch),
                0,
                "内嵌正文字体必须覆盖 '{ch}'"
            );
        }
    }

    #[test]
    fn embedded_reading_rasterizes_cjk_glyph() {
        let font = Font::embedded_reading();
        let (metrics, bitmap) = font.inner.rasterize('你', 16.0);
        assert!(metrics.width > 0 && metrics.height > 0);
        assert!(bitmap.iter().any(|&a| a > 0), "位图必须非空");
        assert!(metrics.advance_width > 0.0);
    }

    #[test]
    fn reading_face_is_proportional_and_mono_face_is_not() {
        let mono = Font::embedded_mono();
        let reading = Font::embedded_reading();
        let mono_w = mono.inner.metrics('W', 16.0).advance_width;
        let mono_i = mono.inner.metrics('i', 16.0).advance_width;
        assert!(
            (mono_w - mono_i).abs() < 0.01,
            "等宽字体 W/i 前进宽应相等: {mono_w} vs {mono_i}"
        );

        let reading_w = reading.inner.metrics('W', 16.0).advance_width;
        let reading_i = reading.inner.metrics('i', 16.0).advance_width;
        assert!(
            (reading_w - reading_i).abs() > 0.5,
            "正文字体 W/i 前进宽应不同: {reading_w} vs {reading_i}"
        );
        assert!(
            reading.line_height(16.0) > 16.0,
            "正文字体行高应大于字号, 实际 {}",
            reading.line_height(16.0)
        );
    }

    #[test]
    fn load_strategy_yields_cjk_font() {
        // 本机有微软雅黑则走系统路径,否则回退;两条路径都必须可用
        let font = Font::load();
        assert_ne!(font.inner.lookup_glyph_index('你'), 0);
        assert!(font.line_height(16.0) > 16.0);
    }

    #[test]
    fn fontset_load_yields_mono_and_reading_faces() {
        let set = FontSet::load();
        let mono = set.get(FontFamily::Mono);
        let reading = set.get(FontFamily::Reading);
        for (name, font) in [("mono", mono), ("reading", reading)] {
            assert_ne!(
                font.inner.lookup_glyph_index('你'),
                0,
                "{name} 必须覆盖中文"
            );
        }
        // 等宽脸 W/i 同宽; 比例脸 W/i 异宽 —— 两脸真的不同
        let mono_w = mono.inner.metrics('W', 16.0).advance_width;
        let mono_i = mono.inner.metrics('i', 16.0).advance_width;
        assert!((mono_w - mono_i).abs() < 0.01, "等宽脸 W/i 应同宽");
        let rw = reading.inner.metrics('W', 16.0).advance_width;
        let ri = reading.inner.metrics('i', 16.0).advance_width;
        assert!((rw - ri).abs() > 0.5, "正文脸 W/i 应异宽: {rw} vs {ri}");
    }

    #[test]
    fn fontset_reading_failure_degrades_to_mono_without_panic() {
        let degraded = FontSet::resolve_reading(Err(FontError::Parse("坏字节".into())));
        assert!(degraded.is_none(), "解析失败必须降级 None");
        let set = FontSet {
            mono: Font::embedded_mono(),
            mono_bold: std::sync::OnceLock::new(),
            reading: std::sync::OnceLock::from(degraded),
            reading_regular: std::sync::OnceLock::new(),
            reading_bold: std::sync::OnceLock::new(),
            reading_italic: std::sync::OnceLock::new(),
            reading_bold_italic: std::sync::OnceLock::new(),
            fallback: std::sync::OnceLock::new(),
        };
        assert_eq!(
            set.get(FontFamily::Reading).source(),
            set.get(FontFamily::Mono).source(),
            "阅读脸不可用时 get(Reading) 必须回退等宽脸"
        );
    }

    /// T4 出口回归锁（2026-12-15 基线对照）：FontSet 构造**不得**解析正文脸
    /// ——eager 双脸解析曾让 showcase 付出 +140ms 解析 + ~39MB fontdue 展开。
    /// 懒加载后不碰 Reading 的产品（showcase/日志线）零增量。
    #[test]
    fn fontset_reading_face_parses_lazily_on_first_get() {
        let set = FontSet::load();
        assert!(
            set.reading.get().is_none(),
            "load 后正文脸必须未解析（懒加载）"
        );
        let _ = set.get(FontFamily::Mono);
        assert!(set.reading.get().is_none(), "get(Mono) 不得触发正文脸解析");
        let first = set.get(FontFamily::Reading);
        assert!(
            set.reading.get().is_some(),
            "首次 get(Reading) 必须触发解析"
        );
        assert!(
            matches!(set.reading.get(), Some(Some(_))),
            "内嵌正文脸应解析成功"
        );
        assert_eq!(
            first.source(),
            set.get(FontFamily::Reading).source(),
            "解析结果必须缓存，不重复解析"
        );
    }

    #[test]
    fn reading_line_height_min_mul_is_1_6_and_mono_has_no_floor() {
        assert_eq!(FontFamily::READING_LINE_HEIGHT_MUL, 1.6);
        assert_eq!(FontFamily::Reading.line_height_min_mul(), Some(1.6));
        assert_eq!(FontFamily::ReadingBold.line_height_min_mul(), Some(1.6));
        assert_eq!(
            FontFamily::ReadingRegular.line_height_min_mul(),
            Some(1.6),
            "轻脸同阅读族口径: 松行距下限（SPEC-ui-type-hierarchy）"
        );
        assert_eq!(
            FontFamily::ReadingItalic.line_height_min_mul(),
            Some(1.6),
            "斜体同阅读族口径: 松行距下限（SPEC-reading-italic）"
        );
        assert_eq!(
            FontFamily::ReadingBoldItalic.line_height_min_mul(),
            Some(1.6),
            "粗斜体同阅读族口径: 松行距下限（SPEC-reading-italic）"
        );
        assert_eq!(FontFamily::Mono.line_height_min_mul(), None);
        assert_eq!(
            FontFamily::MonoBold.line_height_min_mul(),
            None,
            "等宽粗体同等宽口径: 无行高下限（SPEC-mono-bold）"
        );
    }

    #[test]
    fn embedded_reading_bold_parses_and_covers_cjk_latin_punctuation() {
        let font = Font::embedded_reading_bold();
        for ch in [
            '你', '好', 'A', 'z', '0', '9', '，', '。', '：', '—', '·', '+',
        ] {
            assert_ne!(
                font.inner.lookup_glyph_index(ch),
                0,
                "内嵌正文粗体必须覆盖 '{ch}'"
            );
        }
    }

    /// 真 Bold 脸与 SemiBold 正文脸真的是两张脸（前进宽不同/来源描述不同）。
    #[test]
    fn embedded_reading_bold_is_distinct_face_from_reading() {
        let reading = Font::embedded_reading();
        let bold = Font::embedded_reading_bold();
        assert_ne!(
            reading.source(),
            bold.source(),
            "粗体脸与正文脸来源描述应不同"
        );
        let rw = reading.inner.metrics('A', 16.0).advance_width;
        let bw = bold.inner.metrics('A', 16.0).advance_width;
        assert!(
            (rw - bw).abs() > 0.01,
            "真 Bold 与 SemiBold 拉丁字形前进宽应有差异: {rw} vs {bw}"
        );
    }

    /// 懒加载（SPEC-reading-bold）：load 不解析粗体脸；get(Reading) 不触发粗体；
    /// 首次 get(ReadingBold) 才解析并缓存。
    #[test]
    fn fontset_reading_bold_parses_lazily_on_first_get() {
        let set = FontSet::load();
        assert!(
            set.reading_bold.get().is_none(),
            "load 后正文粗体脸必须未解析（懒加载）"
        );
        let _ = set.get(FontFamily::Mono);
        let _ = set.get(FontFamily::Reading);
        assert!(
            set.reading_bold.get().is_none(),
            "get(Mono)/get(Reading) 不得触发正文粗体解析"
        );
        let first = set.get(FontFamily::ReadingBold);
        assert!(
            matches!(set.reading_bold.get(), Some(Some(_))),
            "首次 get(ReadingBold) 必须触发解析且成功"
        );
        assert_eq!(
            first.source(),
            set.get(FontFamily::ReadingBold).source(),
            "解析结果必须缓存，不重复解析"
        );
    }

    /// 降级（SPEC-reading-bold）：粗体脸解析失败 → 降级 Reading（不是 Mono、不 panic）。
    #[test]
    fn fontset_reading_bold_failure_degrades_to_reading_without_panic() {
        let degraded = FontSet::resolve_reading_bold(Err(FontError::Parse("坏字节".into())));
        assert!(degraded.is_none(), "解析失败必须降级 None");
        let set = FontSet {
            mono: Font::embedded_mono(),
            mono_bold: std::sync::OnceLock::new(),
            reading: std::sync::OnceLock::from(Some(Font::embedded_reading())),
            reading_regular: std::sync::OnceLock::new(),
            reading_bold: std::sync::OnceLock::from(degraded),
            reading_italic: std::sync::OnceLock::new(),
            reading_bold_italic: std::sync::OnceLock::new(),
            fallback: std::sync::OnceLock::new(),
        };
        assert_eq!(
            set.get(FontFamily::ReadingBold).source(),
            set.get(FontFamily::Reading).source(),
            "粗体脸不可用时 get(ReadingBold) 必须回退正文 Reading 脸"
        );
        assert_ne!(
            set.get(FontFamily::ReadingBold).source(),
            set.get(FontFamily::Mono).source(),
            "粗体脸不可用时不得回退等宽脸"
        );
    }

    #[test]
    fn embedded_mono_bold_parses_and_covers_cjk_latin_punctuation() {
        let font = Font::embedded_mono_bold();
        for ch in [
            '你', '好', 'A', 'z', '0', '9', '，', '。', '：', '—', '·', '+',
        ] {
            assert_ne!(
                font.inner.lookup_glyph_index(ch),
                0,
                "内嵌等宽粗体必须覆盖 '{ch}'"
            );
        }
    }

    /// 等宽红线（SPEC-mono-bold）：MonoBold 与 Mono 前进宽逐值相同（拉丁 0.5em /
    /// CJK 1em），且自身保持固定字距 —— 代码块/日志对齐不破。
    #[test]
    fn embedded_mono_bold_advance_matches_mono_for_fixed_pitch() {
        let mono = Font::embedded_mono();
        let bold = Font::embedded_mono_bold();
        for ch in ['A', 'W', 'i', '0', '你', '，'] {
            let m = mono.inner.metrics(ch, 16.0).advance_width;
            let b = bold.inner.metrics(ch, 16.0).advance_width;
            assert!(
                (m - b).abs() < 0.01,
                "MonoBold 与 Mono 前进宽应逐值相同: '{ch}' {m} vs {b}"
            );
        }
        let bw = bold.inner.metrics('W', 16.0).advance_width;
        let bi = bold.inner.metrics('i', 16.0).advance_width;
        assert!(
            (bw - bi).abs() < 0.01,
            "MonoBold 自身应固定字距: {bw} vs {bi}"
        );
    }

    /// 真 Bold 与 SemiBold 是两张脸：等宽配对下前进宽必须相同（上一测试），
    /// 以笔画墨量（位图 alpha 和）区分 —— Bold 更重。
    #[test]
    fn embedded_mono_bold_is_distinct_face_from_mono() {
        let mono = Font::embedded_mono();
        let bold = Font::embedded_mono_bold();
        assert_ne!(mono.source(), bold.source(), "粗体脸与等宽脸来源描述应不同");
        let ink = |font: &Font| -> u64 {
            let (_, bitmap) = font.inner.rasterize('A', 16.0);
            bitmap.iter().map(|&a| u64::from(a)).sum()
        };
        let mono_ink = ink(&mono);
        let bold_ink = ink(&bold);
        assert!(
            bold_ink > mono_ink,
            "真 Bold 笔画应更重: bold {bold_ink} vs semibold {mono_ink}"
        );
    }

    /// 懒加载（SPEC-mono-bold）：load/其它族取用不解析等宽粗体脸；
    /// 首次 get(MonoBold) 才解析并缓存。
    #[test]
    fn fontset_mono_bold_parses_lazily_on_first_get() {
        let set = FontSet::load();
        assert!(
            set.mono_bold.get().is_none(),
            "load 后等宽粗体脸必须未解析（懒加载）"
        );
        let _ = set.get(FontFamily::Mono);
        let _ = set.get(FontFamily::Reading);
        let _ = set.get(FontFamily::ReadingBold);
        assert!(
            set.mono_bold.get().is_none(),
            "get(Mono)/get(Reading)/get(ReadingBold) 不得触发等宽粗体解析"
        );
        let first = set.get(FontFamily::MonoBold);
        assert!(
            matches!(set.mono_bold.get(), Some(Some(_))),
            "首次 get(MonoBold) 必须触发解析且成功"
        );
        assert_eq!(
            first.source(),
            set.get(FontFamily::MonoBold).source(),
            "解析结果必须缓存，不重复解析"
        );
    }

    /// 降级（SPEC-mono-bold）：等宽粗体脸解析失败 → 降级 Mono（不是 Reading、不 panic）。
    #[test]
    fn fontset_mono_bold_failure_degrades_to_mono_without_panic() {
        let degraded = FontSet::resolve_mono_bold(Err(FontError::Parse("坏字节".into())));
        assert!(degraded.is_none(), "解析失败必须降级 None");
        let set = FontSet {
            mono: Font::embedded_mono(),
            mono_bold: std::sync::OnceLock::from(degraded),
            reading: std::sync::OnceLock::from(Some(Font::embedded_reading())),
            reading_regular: std::sync::OnceLock::new(),
            reading_bold: std::sync::OnceLock::new(),
            reading_italic: std::sync::OnceLock::new(),
            reading_bold_italic: std::sync::OnceLock::new(),
            fallback: std::sync::OnceLock::new(),
        };
        assert_eq!(
            set.get(FontFamily::MonoBold).source(),
            set.get(FontFamily::Mono).source(),
            "粗体脸不可用时 get(MonoBold) 必须回退等宽 Mono 脸"
        );
        assert_ne!(
            set.get(FontFamily::MonoBold).source(),
            set.get(FontFamily::Reading).source(),
            "粗体脸不可用时不得回退正文脸"
        );
    }

    #[test]
    fn embedded_reading_regular_parses_and_covers_cjk_latin_punctuation() {
        let font = Font::embedded_reading_regular();
        for ch in [
            '你', '好', 'A', 'z', '0', '9', '，', '。', '：', '—', '·', '+',
        ] {
            assert_ne!(
                font.inner.lookup_glyph_index(ch),
                0,
                "内嵌正文轻脸必须覆盖 '{ch}'"
            );
        }
    }

    /// 真 Regular 脸与 SemiBold 正文脸真的是两张脸：比例族逐字前进宽有别
    /// （measure 按族分流的前提）。
    #[test]
    fn embedded_reading_regular_is_distinct_face_from_reading() {
        let reading = Font::embedded_reading();
        let regular = Font::embedded_reading_regular();
        assert_ne!(
            reading.source(),
            regular.source(),
            "轻脸与正文脸来源描述应不同"
        );
        let rw = reading.inner.metrics('A', 16.0).advance_width;
        let lw = regular.inner.metrics('A', 16.0).advance_width;
        assert!(
            (rw - lw).abs() > 0.01,
            "Regular 与 SemiBold 拉丁字形前进宽应有差异: {rw} vs {lw}"
        );
    }

    /// 懒加载（SPEC-ui-type-hierarchy）：load/其它族取用不解析轻脸；
    /// 首次 get(ReadingRegular) 才解析并缓存。
    #[test]
    fn fontset_reading_regular_parses_lazily_on_first_get() {
        let set = FontSet::load();
        assert!(
            set.reading_regular.get().is_none(),
            "load 后正文轻脸必须未解析（懒加载）"
        );
        let _ = set.get(FontFamily::Mono);
        let _ = set.get(FontFamily::Reading);
        let _ = set.get(FontFamily::ReadingBold);
        assert!(
            set.reading_regular.get().is_none(),
            "get(Mono)/get(Reading)/get(ReadingBold) 不得触发轻脸解析"
        );
        let first = set.get(FontFamily::ReadingRegular);
        assert!(
            matches!(set.reading_regular.get(), Some(Some(_))),
            "首次 get(ReadingRegular) 必须触发解析且成功"
        );
        assert_eq!(
            first.source(),
            set.get(FontFamily::ReadingRegular).source(),
            "解析结果必须缓存，不重复解析"
        );
    }

    /// 降级（SPEC-ui-type-hierarchy）：轻脸解析失败 → 降级 Reading（SemiBold），
    /// 不 panic。
    #[test]
    fn fontset_reading_regular_failure_degrades_to_reading_without_panic() {
        let degraded = FontSet::resolve_reading_regular(Err(FontError::Parse("坏字节".into())));
        assert!(degraded.is_none(), "解析失败必须降级 None");
        let set = FontSet {
            mono: Font::embedded_mono(),
            mono_bold: std::sync::OnceLock::new(),
            reading: std::sync::OnceLock::from(Some(Font::embedded_reading())),
            reading_regular: std::sync::OnceLock::from(degraded),
            reading_bold: std::sync::OnceLock::new(),
            reading_italic: std::sync::OnceLock::new(),
            reading_bold_italic: std::sync::OnceLock::new(),
            fallback: std::sync::OnceLock::new(),
        };
        assert_eq!(
            set.get(FontFamily::ReadingRegular).source(),
            set.get(FontFamily::Reading).source(),
            "轻脸不可用时 get(ReadingRegular) 必须回退正文 Reading 脸"
        );
        assert_ne!(
            set.get(FontFamily::ReadingRegular).source(),
            set.get(FontFamily::Mono).source(),
            "轻脸不可用时不得回退等宽脸"
        );
    }

    /// 符号集（SPEC-symbol-coverage-2026-12-16）：GB2312 外 24 个常用符号，
    /// 与 `tools/glyph-extras.txt` 逐字一致（`tests/assets.rs` 另锁文件同步）。
    const SYMBOL_EXTRAS: [char; 24] = [
        '•', '✓', '✗', '⚠', '▶', '◀', '▼', '▽', '↔', '⇒', '⇐', '−', '♥', '♠', '♣', '♦', '♪', '❤',
        'µ', '☎', '⚽', '☀', '☁', '･',
    ];

    /// 七张内嵌脸逐张覆盖 24 符号（SPEC-symbol-coverage-2026-12-16；斜体两脸并入）：
    /// 缺字会落到无轮廓 `.notdef` 渲染成空白——补子集后 cmap 必须命中。
    #[test]
    fn embedded_all_faces_cover_symbol_extras() {
        let faces = [
            ("mono", Font::embedded_mono()),
            ("mono_bold", Font::embedded_mono_bold()),
            ("reading", Font::embedded_reading()),
            ("reading_regular", Font::embedded_reading_regular()),
            ("reading_bold", Font::embedded_reading_bold()),
            ("reading_italic", Font::embedded_reading_italic()),
            ("reading_bold_italic", Font::embedded_reading_bold_italic()),
        ];
        for (name, font) in &faces {
            for &ch in &SYMBOL_EXTRAS {
                assert_ne!(
                    font.inner.lookup_glyph_index(ch),
                    0,
                    "{name} 必须覆盖符号 {ch:?} (U+{:04X})",
                    ch as u32
                );
            }
        }
    }

    /// 七张内嵌脸 24 符号 @16px 栅格化位图非空且 advance > 0
    /// （SPEC-symbol-coverage-2026-12-16）：防「cmap 有但轮廓空」。
    #[test]
    fn embedded_all_faces_rasterize_symbol_extras() {
        let faces = [
            ("mono", Font::embedded_mono()),
            ("mono_bold", Font::embedded_mono_bold()),
            ("reading", Font::embedded_reading()),
            ("reading_regular", Font::embedded_reading_regular()),
            ("reading_bold", Font::embedded_reading_bold()),
            ("reading_italic", Font::embedded_reading_italic()),
            ("reading_bold_italic", Font::embedded_reading_bold_italic()),
        ];
        for (name, font) in &faces {
            for &ch in &SYMBOL_EXTRAS {
                let (metrics, bitmap) = font.inner.rasterize(ch, 16.0);
                assert!(
                    metrics.width > 0 && metrics.height > 0,
                    "{name} 符号 {ch:?} 必须栅格出位图"
                );
                assert!(
                    bitmap.iter().any(|&a| a > 0),
                    "{name} 符号 {ch:?} 位图不得全空"
                );
                assert!(
                    metrics.advance_width > 0.0,
                    "{name} 符号 {ch:?} advance 必须 > 0"
                );
            }
        }
    }

    // ---- 真斜体（SPEC-reading-italic-2026-12-16）：ReadingItalic / ReadingBoldItalic ----

    #[test]
    fn embedded_reading_italic_parses_and_covers_cjk_latin_punctuation() {
        let font = Font::embedded_reading_italic();
        for ch in [
            '你', '好', 'A', 'z', '0', '9', '，', '。', '：', '—', '·', '+',
        ] {
            assert_ne!(
                font.inner.lookup_glyph_index(ch),
                0,
                "内嵌正文斜体必须覆盖 '{ch}'"
            );
        }
    }

    #[test]
    fn embedded_reading_bold_italic_parses_and_covers_cjk_latin_punctuation() {
        let font = Font::embedded_reading_bold_italic();
        for ch in [
            '你', '好', 'A', 'z', '0', '9', '，', '。', '：', '—', '·', '+',
        ] {
            assert_ne!(
                font.inner.lookup_glyph_index(ch),
                0,
                "内嵌正文粗斜体必须覆盖 '{ch}'"
            );
        }
    }

    /// 真斜体与直立是两张脸：来源描述不同，栅格位图不同。
    /// 观测注：斜体与直立 **advance 逐值相同**（同 hmtx），度量分不出，
    /// 身份必须靠位图/UV 对照（SPEC-reading-italic §0.4）。
    #[test]
    fn embedded_reading_italic_is_distinct_face_from_reading() {
        let reading = Font::embedded_reading();
        let italic = Font::embedded_reading_italic();
        assert_ne!(
            reading.source(),
            italic.source(),
            "斜体与正文脸来源描述应不同"
        );
        let (_, upright_bitmap) = reading.inner.rasterize('A', 16.0);
        let (_, italic_bitmap) = italic.inner.rasterize('A', 16.0);
        assert_ne!(
            upright_bitmap, italic_bitmap,
            "斜体与直立 'A' 栅格位图应不同（斜切轮廓）"
        );
    }

    /// 粗斜体与粗直立是两张脸：来源描述不同，栅格位图不同。
    #[test]
    fn embedded_reading_bold_italic_is_distinct_face_from_reading_bold() {
        let bold = Font::embedded_reading_bold();
        let bold_italic = Font::embedded_reading_bold_italic();
        assert_ne!(
            bold.source(),
            bold_italic.source(),
            "粗斜体与正文粗体脸来源描述应不同"
        );
        let (_, upright_bitmap) = bold.inner.rasterize('A', 16.0);
        let (_, italic_bitmap) = bold_italic.inner.rasterize('A', 16.0);
        assert_ne!(
            upright_bitmap, italic_bitmap,
            "粗斜体与粗直立 'A' 栅格位图应不同（斜切轮廓）"
        );
    }

    /// 懒加载（SPEC-reading-italic）：load/其它族取用不解析斜体脸；
    /// 首次 get(ReadingItalic) 才解析并缓存。
    #[test]
    fn fontset_reading_italic_parses_lazily_on_first_get() {
        let set = FontSet::load();
        assert!(
            set.reading_italic.get().is_none(),
            "load 后正文斜体脸必须未解析（懒加载）"
        );
        let _ = set.get(FontFamily::Mono);
        let _ = set.get(FontFamily::Reading);
        let _ = set.get(FontFamily::ReadingBold);
        assert!(
            set.reading_italic.get().is_none(),
            "get(Mono)/get(Reading)/get(ReadingBold) 不得触发斜体解析"
        );
        let first = set.get(FontFamily::ReadingItalic);
        assert!(
            matches!(set.reading_italic.get(), Some(Some(_))),
            "首次 get(ReadingItalic) 必须触发解析且成功"
        );
        assert_eq!(
            first.source(),
            set.get(FontFamily::ReadingItalic).source(),
            "解析结果必须缓存，不重复解析"
        );
    }

    /// 懒加载（SPEC-reading-italic）：首次 get(ReadingBoldItalic) 才解析并缓存。
    #[test]
    fn fontset_reading_bold_italic_parses_lazily_on_first_get() {
        let set = FontSet::load();
        assert!(
            set.reading_bold_italic.get().is_none(),
            "load 后正文粗斜体脸必须未解析（懒加载）"
        );
        let _ = set.get(FontFamily::Mono);
        let _ = set.get(FontFamily::Reading);
        let _ = set.get(FontFamily::ReadingItalic);
        assert!(
            set.reading_bold_italic.get().is_none(),
            "get(Mono)/get(Reading)/get(ReadingItalic) 不得触发粗斜体解析"
        );
        let first = set.get(FontFamily::ReadingBoldItalic);
        assert!(
            matches!(set.reading_bold_italic.get(), Some(Some(_))),
            "首次 get(ReadingBoldItalic) 必须触发解析且成功"
        );
        assert_eq!(
            first.source(),
            set.get(FontFamily::ReadingBoldItalic).source(),
            "解析结果必须缓存，不重复解析"
        );
    }

    /// 降级（SPEC-reading-italic）：斜体脸解析失败 → 降级 Reading（直立），不 panic。
    #[test]
    fn fontset_reading_italic_failure_degrades_to_reading_without_panic() {
        let degraded = FontSet::resolve_reading_italic(Err(FontError::Parse("坏字节".into())));
        assert!(degraded.is_none(), "解析失败必须降级 None");
        let set = FontSet {
            mono: Font::embedded_mono(),
            mono_bold: std::sync::OnceLock::new(),
            reading: std::sync::OnceLock::from(Some(Font::embedded_reading())),
            reading_regular: std::sync::OnceLock::new(),
            reading_bold: std::sync::OnceLock::new(),
            reading_italic: std::sync::OnceLock::from(degraded),
            reading_bold_italic: std::sync::OnceLock::new(),
            fallback: std::sync::OnceLock::new(),
        };
        assert_eq!(
            set.get(FontFamily::ReadingItalic).source(),
            set.get(FontFamily::Reading).source(),
            "斜体脸不可用时 get(ReadingItalic) 必须回退正文 Reading 脸"
        );
        assert_ne!(
            set.get(FontFamily::ReadingItalic).source(),
            set.get(FontFamily::Mono).source(),
            "斜体脸不可用时不得回退等宽脸"
        );
    }

    /// 降级（SPEC-reading-italic）：粗斜体脸解析失败 → 降级 ReadingBold（直立粗），
    /// 不 panic。
    #[test]
    fn fontset_reading_bold_italic_failure_degrades_to_reading_bold_without_panic() {
        let degraded = FontSet::resolve_reading_bold_italic(Err(FontError::Parse("坏字节".into())));
        assert!(degraded.is_none(), "解析失败必须降级 None");
        let set = FontSet {
            mono: Font::embedded_mono(),
            mono_bold: std::sync::OnceLock::new(),
            reading: std::sync::OnceLock::new(),
            reading_regular: std::sync::OnceLock::new(),
            reading_bold: std::sync::OnceLock::from(Some(Font::embedded_reading_bold())),
            reading_italic: std::sync::OnceLock::new(),
            reading_bold_italic: std::sync::OnceLock::from(degraded),
            fallback: std::sync::OnceLock::new(),
        };
        assert_eq!(
            set.get(FontFamily::ReadingBoldItalic).source(),
            set.get(FontFamily::ReadingBold).source(),
            "粗斜体脸不可用时 get(ReadingBoldItalic) 必须回退 ReadingBold 直立粗脸"
        );
        assert_ne!(
            set.get(FontFamily::ReadingBoldItalic).source(),
            set.get(FontFamily::Mono).source(),
            "粗斜体脸不可用时不得回退等宽脸"
        );
    }

    // ---- 系统符号字体回退（SPEC-glyph-fallback-2026-12-16）----

    /// `has_glyph` 区分主族覆盖/缺字：内嵌正文脸覆盖汉字与 24 符号，不覆盖 emoji。
    #[test]
    fn font_has_glyph_distinguishes_missing() {
        let reading = Font::embedded_reading();
        assert!(reading.has_glyph('你'), "正文脸应覆盖汉字");
        assert!(
            reading.has_glyph('✓'),
            "正文脸应覆盖 24 符号（SPEC-symbol-coverage）"
        );
        assert!(!reading.has_glyph('😀'), "正文脸不覆盖 emoji（走系统回退）");
    }

    /// 回退候选锁（SPEC-glyph-fallback）：候选必须含 Windows 单色符号字体，
    /// 且不得混入彩色 COLR emoji 字库（fontdue 只吃轮廓）。
    #[test]
    fn fallback_candidates_are_outline_symbol_fonts() {
        assert!(
            SYSTEM_FALLBACK_CANDIDATES.contains(&"Segoe UI Symbol"),
            "候选应含 Segoe UI Symbol"
        );
        for banned in ["Segoe UI Emoji", "Apple Color Emoji", "Noto Color Emoji"] {
            assert!(
                !SYSTEM_FALLBACK_CANDIDATES.contains(&banned),
                "候选不得含彩色 emoji 字库: {banned}"
            );
        }
    }

    /// 懒加载（SPEC-glyph-fallback）：load 与各 get 不碰回退脸；首次 fallback()
    /// 才触发系统加载尝试并缓存（成功/失败均只一次，不 panic）。
    #[test]
    fn fontset_fallback_loads_lazily_on_first_call() {
        let set = FontSet::load();
        assert!(
            set.fallback.get().is_none(),
            "load 后回退脸必须未初始化（懒加载）"
        );
        let _ = set.get(FontFamily::Mono);
        let _ = set.get(FontFamily::Reading);
        let _ = set.get(FontFamily::ReadingBold);
        let _ = set.get(FontFamily::ReadingItalic);
        assert!(set.fallback.get().is_none(), "get 各族不得触发回退脸加载");
        let first = set.fallback();
        assert!(
            set.fallback.get().is_some(),
            "首次 fallback() 必须触发加载尝试并缓存结果"
        );
        if let Some(font) = first {
            assert!(
                font.has_glyph('😀') || font.has_glyph('✓'),
                "回退脸必须覆盖至少一个探测符号（😀 或 ✓）"
            );
            assert_eq!(
                font.source(),
                set.fallback().expect("已缓存成功").source(),
                "回退脸解析结果必须缓存，不重复解析"
            );
        }
    }
}
