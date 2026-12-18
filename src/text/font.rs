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

/// 内嵌等宽轻脸字节(Sarasa Mono SC Regular GB2312 子集, OFL, 位于
/// `assets/fonts/ofl-mono-regular.ttf`)。
const EMBEDDED_MONO_REGULAR_BYTES: &[u8] =
    include_bytes!("../../assets/fonts/ofl-mono-regular.ttf");

/// 内嵌等宽粗体字节(Sarasa Mono SC Bold GB2312 子集, OFL, 位于
/// `assets/fonts/ofl-mono-bold.ttf`)。
const EMBEDDED_MONO_BOLD_BYTES: &[u8] = include_bytes!("../../assets/fonts/ofl-mono-bold.ttf");

/// 内嵌等宽斜体字节(Sarasa Mono SC SemiBold Italic GB2312 子集, OFL, 位于
/// `assets/fonts/ofl-mono-italic.ttf`)。
const EMBEDDED_MONO_ITALIC_BYTES: &[u8] = include_bytes!("../../assets/fonts/ofl-mono-italic.ttf");

/// 内嵌等宽粗斜体字节(Sarasa Mono SC Bold Italic GB2312 子集, OFL, 位于
/// `assets/fonts/ofl-mono-bold-italic.ttf`)。
const EMBEDDED_MONO_BOLD_ITALIC_BYTES: &[u8] =
    include_bytes!("../../assets/fonts/ofl-mono-bold-italic.ttf");

/// 内嵌等宽轻斜体字节(Sarasa Mono SC Regular Italic GB2312 子集, OFL, 位于
/// `assets/fonts/ofl-mono-regular-italic.ttf`)。
const EMBEDDED_MONO_REGULAR_ITALIC_BYTES: &[u8] =
    include_bytes!("../../assets/fonts/ofl-mono-regular-italic.ttf");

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

/// 字体字族: 等宽(代码/日志及其轻/粗/真斜体三档)与比例(正文阅读三档字重 + 真斜体两脸)内嵌脸分流。
///
/// 默认恒 [`FontFamily::Mono`] —— 日志产品行为零变化; 正文阅读面
/// 显式选 [`FontFamily::Reading`] (SPEC-reading-font-2026-12-14);
/// 粗体/标题走各族真 Bold 脸 [`FontFamily::ReadingBold`] / [`FontFamily::MonoBold`]
/// (SPEC-reading-bold-2026-12-15 / SPEC-mono-bold-2026-12-15);
/// 次要信息轻脸 [`FontFamily::ReadingRegular`] (SPEC-ui-type-hierarchy-2026-12-15);
/// 正文真斜体 [`FontFamily::ReadingItalic`] / [`FontFamily::ReadingBoldItalic`]
/// (SPEC-reading-italic-2026-12-16);
/// 等宽轻脸 [`FontFamily::MonoRegular`] (SPEC-mono-regular-2026-12-16);
/// 等宽真斜体 [`FontFamily::MonoItalic`] (SPEC-mono-italic-2026-12-16);
/// 等宽粗斜体 [`FontFamily::MonoBoldItalic`] / 等宽轻斜体
/// [`FontFamily::MonoRegularItalic`] (SPEC-mono-italic-completion-2026-12-18)。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum FontFamily {
    /// 等宽(Sarasa Mono SC SemiBold 子集): 代码块/日志对齐与可辨。
    Mono,
    /// 等宽轻脸(Sarasa Mono SC Regular 子集): 等宽三档字重最低档(400),
    /// 供产品显式选用(SPEC-mono-regular-2026-12-16)。
    MonoRegular,
    /// 等宽粗体(Sarasa Mono SC Bold 子集): Mono 文档标题/加粗的真 Bold 脸,
    /// 替换 faux-bold 错位双绘(SPEC-mono-bold-2026-12-15)。
    MonoBold,
    /// 等宽斜体(Sarasa Mono SC SemiBold Italic 子集): Mono 文档 Markdown
    /// `*斜体*` 真斜体脸, 配等宽 SemiBold; 代码/行内码由路由强制直立
    /// (SPEC-mono-italic-2026-12-16)。
    MonoItalic,
    /// 等宽粗斜体(Sarasa Mono SC Bold Italic 子集): Mono 文档 Markdown
    /// `***粗斜***` 真粗斜体脸, 配等宽 Bold; 代码/行内码由路由强制直立
    /// (SPEC-mono-italic-completion-2026-12-18)。
    MonoBoldItalic,
    /// 等宽轻斜体(Sarasa Mono SC Regular Italic 子集): 配等宽轻脸
    /// MonoRegular(400), 供显式选用(SPEC-mono-italic-completion-2026-12-18)。
    MonoRegularItalic,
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

/// 字体基族（内部轴；SPEC-font-axis-2026-12-16）：等宽 / 比例。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum FontBase {
    /// 等宽族（Sarasa Mono SC 系）。
    Mono,
    /// 比例族（Sarasa Gothic SC 系）。
    Reading,
}

/// 字重档（内部轴；SPEC-font-axis-2026-12-16）：Regular 400 / SemiBold 600 / Bold 700。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum FontWeight {
    /// 400（正文轻脸）。
    Regular,
    /// 600（常规正文/UI 基脸）。
    SemiBold,
    /// 700（真粗体）。
    Bold,
}

/// 字族的结构化轴（内部表示；SPEC-font-axis-2026-12-16）：把 9 个
/// [`FontFamily`] 变体拆为 基族 × 字重 × 斜体 三维；新增内嵌脸只需在
/// [`FontFamily`] 加一变体 + [`EMBEDDED_FACES`] 表加一行。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) struct FontAxis {
    /// 基族（等宽 / 比例）。
    pub base: FontBase,
    /// 字重档。
    pub weight: FontWeight,
    /// 斜体。
    pub italic: bool,
}

impl FontFamily {
    /// 正文阅读行高倍率下限(1.6×字号; CSS line-height 口径)。
    pub const READING_LINE_HEIGHT_MUL: f32 = 1.6;

    /// 全部变体（枚举声明序；结构锁测试/表序校验用——新增变体须同步这里）。
    pub(crate) const ALL: [FontFamily; 11] = [
        FontFamily::Mono,
        FontFamily::MonoRegular,
        FontFamily::MonoBold,
        FontFamily::MonoItalic,
        FontFamily::MonoBoldItalic,
        FontFamily::MonoRegularItalic,
        FontFamily::Reading,
        FontFamily::ReadingRegular,
        FontFamily::ReadingBold,
        FontFamily::ReadingItalic,
        FontFamily::ReadingBoldItalic,
    ];

    /// 变体 → 结构化轴（唯一声明 11 变体三维映射；SPEC-font-axis-2026-12-16）。
    pub(crate) fn axis(self) -> FontAxis {
        match self {
            FontFamily::Mono => FontAxis {
                base: FontBase::Mono,
                weight: FontWeight::SemiBold,
                italic: false,
            },
            FontFamily::MonoRegular => FontAxis {
                base: FontBase::Mono,
                weight: FontWeight::Regular,
                italic: false,
            },
            FontFamily::MonoBold => FontAxis {
                base: FontBase::Mono,
                weight: FontWeight::Bold,
                italic: false,
            },
            FontFamily::MonoItalic => FontAxis {
                base: FontBase::Mono,
                weight: FontWeight::SemiBold,
                italic: true,
            },
            FontFamily::MonoBoldItalic => FontAxis {
                base: FontBase::Mono,
                weight: FontWeight::Bold,
                italic: true,
            },
            FontFamily::MonoRegularItalic => FontAxis {
                base: FontBase::Mono,
                weight: FontWeight::Regular,
                italic: true,
            },
            FontFamily::Reading => FontAxis {
                base: FontBase::Reading,
                weight: FontWeight::SemiBold,
                italic: false,
            },
            FontFamily::ReadingRegular => FontAxis {
                base: FontBase::Reading,
                weight: FontWeight::Regular,
                italic: false,
            },
            FontFamily::ReadingBold => FontAxis {
                base: FontBase::Reading,
                weight: FontWeight::Bold,
                italic: false,
            },
            FontFamily::ReadingItalic => FontAxis {
                base: FontBase::Reading,
                weight: FontWeight::SemiBold,
                italic: true,
            },
            FontFamily::ReadingBoldItalic => FontAxis {
                base: FontBase::Reading,
                weight: FontWeight::Bold,
                italic: true,
            },
        }
    }

    /// 由轴反查字族（遍历 [`Self::ALL`] 按 `axis()` 匹配；查无此脸返回 None）。
    pub(crate) fn from_axis(
        base: FontBase,
        weight: FontWeight,
        italic: bool,
    ) -> Option<FontFamily> {
        Self::ALL.into_iter().find(|family| {
            let axis = family.axis();
            axis.base == base && axis.weight == weight && axis.italic == italic
        })
    }

    /// 保留基族与字重切换斜体态（SPEC-widget-italic）。
    ///
    /// 目标斜体/直立脸存在时返回对应变体；不存在时保留原族（只丢斜，
    /// 不降字重、不跨基族）。例如 `MonoBold → MonoBoldItalic`，而
    /// `ReadingRegular.with_italic(true)` 仍为 `ReadingRegular`。
    pub fn with_italic(self, italic: bool) -> FontFamily {
        let axis = self.axis();
        Self::from_axis(axis.base, axis.weight, italic).unwrap_or(self)
    }

    /// 行高倍率下限（由基族决定；SPEC-font-axis-2026-12-16）：Reading 基族恒 1.6×
    /// 松行距提升长文可读性；Mono 基族无下限，取字体自然行高。
    pub fn line_height_min_mul(self) -> Option<f32> {
        match self.axis().base {
            FontBase::Mono => None,
            FontBase::Reading => Some(Self::READING_LINE_HEIGHT_MUL),
        }
    }

    /// 内嵌面表下标（枚举判别值 = 表序 = `faces` 数组槽位）。
    fn index(self) -> usize {
        self as usize
    }
}

/// 内嵌字体脸元数据（SPEC-font-axis-2026-12-16）：一张内嵌脸的族 / 字节 /
/// 来源描述 / 解析失败降级目标，单表声明。表序 = [`FontFamily`] 声明序
/// （槽位按 `family as usize` 索引）；轴不在此表重复存——单一真源是
/// [`FontFamily::axis`]。
struct EmbeddedFace {
    family: FontFamily,
    bytes: &'static [u8],
    source: &'static str,
    /// 解析失败降级目标；`None` = 无内嵌降级（`get` 兜底 Mono）。
    degrade: Option<FontFamily>,
}

/// 全部内嵌脸的单一元数据表（SPEC-font-axis-2026-12-16）。新增内嵌脸 =
/// 枚举加一变体 + 本表加一行（`FontFamily::ALL`/结构锁测试拦住漏项）。
const EMBEDDED_FACES: &[EmbeddedFace] = &[
    EmbeddedFace {
        family: FontFamily::Mono,
        bytes: EMBEDDED_MONO_BYTES,
        source: "embedded Sarasa Mono SC subset (OFL)",
        degrade: None,
    },
    EmbeddedFace {
        family: FontFamily::MonoRegular,
        bytes: EMBEDDED_MONO_REGULAR_BYTES,
        source: "embedded Sarasa Mono SC Regular subset (OFL)",
        degrade: Some(FontFamily::Mono),
    },
    EmbeddedFace {
        family: FontFamily::MonoBold,
        bytes: EMBEDDED_MONO_BOLD_BYTES,
        source: "embedded Sarasa Mono SC Bold subset (OFL)",
        degrade: Some(FontFamily::Mono),
    },
    EmbeddedFace {
        family: FontFamily::MonoItalic,
        bytes: EMBEDDED_MONO_ITALIC_BYTES,
        source: "embedded Sarasa Mono SC SemiBold Italic subset (OFL)",
        degrade: Some(FontFamily::Mono),
    },
    EmbeddedFace {
        family: FontFamily::MonoBoldItalic,
        bytes: EMBEDDED_MONO_BOLD_ITALIC_BYTES,
        source: "embedded Sarasa Mono SC Bold Italic subset (OFL)",
        degrade: Some(FontFamily::MonoBold),
    },
    EmbeddedFace {
        family: FontFamily::MonoRegularItalic,
        bytes: EMBEDDED_MONO_REGULAR_ITALIC_BYTES,
        source: "embedded Sarasa Mono SC Regular Italic subset (OFL)",
        degrade: Some(FontFamily::MonoRegular),
    },
    EmbeddedFace {
        family: FontFamily::Reading,
        bytes: EMBEDDED_READING_BYTES,
        source: "embedded Sarasa Gothic SC SemiBold subset (OFL)",
        degrade: None,
    },
    EmbeddedFace {
        family: FontFamily::ReadingRegular,
        bytes: EMBEDDED_READING_REGULAR_BYTES,
        source: "embedded Sarasa Gothic SC Regular subset (OFL)",
        degrade: Some(FontFamily::Reading),
    },
    EmbeddedFace {
        family: FontFamily::ReadingBold,
        bytes: EMBEDDED_READING_BOLD_BYTES,
        source: "embedded Sarasa Gothic SC Bold subset (OFL)",
        degrade: Some(FontFamily::Reading),
    },
    EmbeddedFace {
        family: FontFamily::ReadingItalic,
        bytes: EMBEDDED_READING_ITALIC_BYTES,
        source: "embedded Sarasa Gothic SC SemiBold Italic subset (OFL)",
        degrade: Some(FontFamily::Reading),
    },
    EmbeddedFace {
        family: FontFamily::ReadingBoldItalic,
        bytes: EMBEDDED_READING_BOLD_ITALIC_BYTES,
        source: "embedded Sarasa Gothic SC Bold Italic subset (OFL)",
        degrade: Some(FontFamily::ReadingBold),
    },
];

/// 内嵌面数量（除 Mono 外均懒加载于 `FontSet::faces` 槽位）。
const FONT_FACE_COUNT: usize = EMBEDDED_FACES.len();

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

    /// 解析指定内嵌脸（单表取字节/来源；SPEC-font-axis-2026-12-16）。
    fn embedded_face(family: FontFamily) -> Result<Self, FontError> {
        let face = &EMBEDDED_FACES[family.index()];
        Self::from_bytes(face.bytes, face.source)
    }

    /// 加载内嵌中文等宽字体(Sarasa Mono SC GB2312 子集, OFL)。
    ///
    /// 等宽网格 + 规整笔画, 日志/代码对齐与可辨皆优; 系统字体不可用时的兜底。
    pub fn embedded_mono() -> Self {
        Self::embedded_face(FontFamily::Mono).expect("内嵌等宽字体必须可解析")
    }

    /// 加载内嵌中文等宽轻脸(Sarasa Mono SC Regular GB2312 子集, OFL)。
    ///
    /// 等宽三档字重最低档(400), 供次要等宽信息显式选用;
    /// 前进宽与 [`Self::embedded_mono`] 逐值相同(固定字距对齐不破)。
    pub fn embedded_mono_regular() -> Self {
        Self::embedded_face(FontFamily::MonoRegular).expect("内嵌等宽轻脸必须可解析")
    }

    /// 加载内嵌中文等宽粗体(Sarasa Mono SC Bold GB2312 子集, OFL)。
    ///
    /// 等宽粗体字形面,Mono 文档标题/加粗用;替换 faux-bold 错位双绘。
    /// 前进宽与 [`Self::embedded_mono`] 逐值相同(固定字距对齐不破)。
    pub fn embedded_mono_bold() -> Self {
        Self::embedded_face(FontFamily::MonoBold).expect("内嵌等宽粗体必须可解析")
    }

    /// 加载内嵌中文等宽斜体(Sarasa Mono SC SemiBold Italic GB2312 子集, OFL)。
    ///
    /// 等宽斜体字形面,Mono 文档 Markdown `*斜体*` 真斜体用;前进宽与
    /// [`Self::embedded_mono`] 逐值相同(代码块/日志对齐不破)。
    pub fn embedded_mono_italic() -> Self {
        Self::embedded_face(FontFamily::MonoItalic).expect("内嵌等宽斜体必须可解析")
    }

    /// 加载内嵌中文等宽粗斜体(Sarasa Mono SC Bold Italic GB2312 子集, OFL)。
    ///
    /// 等宽粗斜体字形面,Mono 文档 Markdown `***粗斜***` 真粗斜体用;前进宽与
    /// [`Self::embedded_mono`] 逐值相同(代码块/日志对齐不破)。
    pub fn embedded_mono_bold_italic() -> Self {
        Self::embedded_face(FontFamily::MonoBoldItalic).expect("内嵌等宽粗斜体必须可解析")
    }

    /// 加载内嵌中文等宽轻斜体(Sarasa Mono SC Regular Italic GB2312 子集, OFL)。
    ///
    /// 等宽轻斜体字形面,配 [`Self::embedded_mono_regular`];前进宽与
    /// [`Self::embedded_mono`] 逐值相同(代码块/日志对齐不破)。
    pub fn embedded_mono_regular_italic() -> Self {
        Self::embedded_face(FontFamily::MonoRegularItalic).expect("内嵌等宽轻斜体必须可解析")
    }

    /// 加载内嵌中文正文字体(Sarasa Gothic SC SemiBold GB2312 子集, OFL)。
    ///
    /// 比例字形面,长文阅读用;代码/日志仍用 [`Self::embedded_mono`]。
    pub fn embedded_reading() -> Self {
        Self::embedded_face(FontFamily::Reading).expect("内嵌正文字体必须可解析")
    }

    /// 加载内嵌中文正文轻脸(Sarasa Gothic SC Regular GB2312 子集, OFL)。
    ///
    /// 比例轻字重面,UI 次要信息分层用;占位符/禁用/辅助说明「轻而不虚」。
    pub fn embedded_reading_regular() -> Self {
        Self::embedded_face(FontFamily::ReadingRegular).expect("内嵌正文轻脸必须可解析")
    }

    /// 加载内嵌中文正文粗体(Sarasa Gothic SC Bold GB2312 子集, OFL)。
    ///
    /// 比例粗体字形面,正文标题/加粗用;替换 faux-bold 错位双绘。
    pub fn embedded_reading_bold() -> Self {
        Self::embedded_face(FontFamily::ReadingBold).expect("内嵌正文粗体必须可解析")
    }

    /// 加载内嵌中文正文斜体(Sarasa Gothic SC SemiBold Italic 子集, OFL)。
    ///
    /// 比例斜体字形面,Markdown `*斜体*` 真斜体用;advance 与直立逐值相同。
    pub fn embedded_reading_italic() -> Self {
        Self::embedded_face(FontFamily::ReadingItalic).expect("内嵌正文斜体必须可解析")
    }

    /// 加载内嵌中文正文粗斜体(Sarasa Gothic SC Bold Italic 子集, OFL)。
    ///
    /// 比例粗斜体字形面,Markdown `***粗斜***` 用。
    pub fn embedded_reading_bold_italic() -> Self {
        Self::embedded_face(FontFamily::ReadingBoldItalic).expect("内嵌正文粗斜体必须可解析")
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
        match Self::embedded_face(FontFamily::Mono) {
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

/// 多字族字体集: 等宽六脸(常规/轻/粗 + 三档斜体) + 正文五脸(轻/常规/粗/真斜体两脸)。
///
/// 等宽脸沿用 [`Font::load`] 策略(内嵌优先,系统兜底);其余各脸**懒加载**
/// ——首次 `get(对应族)` 才解析
/// (2026-12-15 基线对照: eager 解析让不读正文的产品白付 +140ms 解析 + ~39MB
/// fontdue 展开)。解析失败降级并记 error,不加载系统字体(系统 CJK 展开 ~160MB,
/// 见模块文档),不 panic:正文脸降级等宽脸,各变体脸降级其基族脸。
pub struct FontSet {
    mono: Font,
    /// 懒加载内嵌脸槽位（按 `family as usize` 索引，Mono 槽位不用，恒空）；
    /// `None` = 尚未解析(懒); `Some(None)` = 已尝试但降级(缓存失败,不重试)。
    faces: [std::sync::OnceLock<Option<Font>>; FONT_FACE_COUNT],
    /// 系统符号回退脸(SPEC-glyph-fallback-2026-12-16);首次缺字才懒加载,
    /// `Some(None)` = 已尝试但系统无可用回退字体(缓存不重试)。
    fallback: std::sync::OnceLock<Option<Font>>,
}

impl FontSet {
    /// 加载等宽脸;其余各脸延迟到首次使用再解析。
    pub fn load() -> Self {
        Self {
            mono: Font::load(),
            faces: std::array::from_fn(|_| std::sync::OnceLock::new()),
            fallback: std::sync::OnceLock::new(),
        }
    }

    /// 内嵌脸解析结果归一（表驱动；SPEC-font-axis-2026-12-16）: 失败降级
    /// [`None`] 并记 error（测试注入口），由 `get` 按表 `degrade` 链回退。
    fn resolve_face(face: &EmbeddedFace) -> Option<Font> {
        match Font::embedded_face(face.family) {
            Ok(font) => Some(font),
            Err(e) => {
                log::error!(
                    "内嵌字体解析失败({e}),{:?} 降级 {:?}",
                    face.family,
                    face.degrade
                );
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

    /// 取指定字族字体（表驱动；SPEC-font-axis-2026-12-16）:
    /// 等宽脸恒返回 eager 的 `mono`;其余脸首次取用才解析,不可用时按
    /// [`EMBEDDED_FACES`] 的 `degrade` 链回退(`None` → 等宽脸兜底)。
    pub fn get(&self, family: FontFamily) -> &Font {
        if family == FontFamily::Mono {
            return &self.mono;
        }
        let idx = family.index();
        let face = &EMBEDDED_FACES[idx];
        self.faces[idx]
            .get_or_init(|| Self::resolve_face(face))
            .as_ref()
            .unwrap_or_else(|| match face.degrade {
                Some(target) => self.get(target),
                None => &self.mono,
            })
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

    /// 结构锁（SPEC-font-axis-2026-12-16）：内嵌面表恰 11 行、按枚举声明序、
    /// 覆盖 `FontFamily::ALL`；各变体轴两两不同；`from_axis` 往返一致。
    #[test]
    fn embedded_faces_table_covers_all_families_with_distinct_axes() {
        assert_eq!(EMBEDDED_FACES.len(), FONT_FACE_COUNT);
        assert_eq!(EMBEDDED_FACES.len(), FontFamily::ALL.len());
        let mut seen_axes = Vec::new();
        for (idx, face) in EMBEDDED_FACES.iter().enumerate() {
            assert_eq!(face.family, FontFamily::ALL[idx], "表序 = 枚举声明序");
            assert_eq!(face.family as usize, idx, "表下标 = 枚举判别值");
            let axis = face.family.axis();
            assert!(
                !seen_axes.contains(&axis),
                "各变体轴不得重复: {:?}",
                face.family
            );
            seen_axes.push(axis);
            assert_eq!(
                FontFamily::from_axis(axis.base, axis.weight, axis.italic),
                Some(face.family),
                "from_axis 反查应往返一致: {:?}",
                face.family
            );
        }
    }

    /// 轴映射锁（SPEC-font-axis-2026-12-16 / SPEC-mono-regular-2026-12-16 /
    /// SPEC-mono-italic-2026-12-16 / SPEC-mono-italic-completion-2026-12-18）：
    /// 11 变体三维逐一钉死。
    #[test]
    fn font_axis_maps_all_eleven_families() {
        let cases = [
            (
                FontFamily::Mono,
                FontBase::Mono,
                FontWeight::SemiBold,
                false,
            ),
            (
                FontFamily::MonoRegular,
                FontBase::Mono,
                FontWeight::Regular,
                false,
            ),
            (
                FontFamily::MonoBold,
                FontBase::Mono,
                FontWeight::Bold,
                false,
            ),
            (
                FontFamily::MonoItalic,
                FontBase::Mono,
                FontWeight::SemiBold,
                true,
            ),
            (
                FontFamily::MonoBoldItalic,
                FontBase::Mono,
                FontWeight::Bold,
                true,
            ),
            (
                FontFamily::MonoRegularItalic,
                FontBase::Mono,
                FontWeight::Regular,
                true,
            ),
            (
                FontFamily::Reading,
                FontBase::Reading,
                FontWeight::SemiBold,
                false,
            ),
            (
                FontFamily::ReadingRegular,
                FontBase::Reading,
                FontWeight::Regular,
                false,
            ),
            (
                FontFamily::ReadingBold,
                FontBase::Reading,
                FontWeight::Bold,
                false,
            ),
            (
                FontFamily::ReadingItalic,
                FontBase::Reading,
                FontWeight::SemiBold,
                true,
            ),
            (
                FontFamily::ReadingBoldItalic,
                FontBase::Reading,
                FontWeight::Bold,
                true,
            ),
        ];
        for (family, base, weight, italic) in cases {
            assert_eq!(
                family.axis(),
                FontAxis {
                    base,
                    weight,
                    italic
                },
                "轴映射错: {family:?}"
            );
        }
    }

    /// 控件斜体旋钮（SPEC-widget-italic）：保留基族/字重切换斜体轴；
    /// ReadingRegular 无对应斜脸，只能保持原族，不得降字重或跨族。
    #[test]
    fn font_family_with_italic_preserves_base_and_weight() {
        let cases = [
            (FontFamily::Mono, FontFamily::Mono, FontFamily::MonoItalic),
            (
                FontFamily::MonoRegular,
                FontFamily::MonoRegular,
                FontFamily::MonoRegularItalic,
            ),
            (
                FontFamily::MonoBold,
                FontFamily::MonoBold,
                FontFamily::MonoBoldItalic,
            ),
            (
                FontFamily::MonoItalic,
                FontFamily::Mono,
                FontFamily::MonoItalic,
            ),
            (
                FontFamily::MonoRegularItalic,
                FontFamily::MonoRegular,
                FontFamily::MonoRegularItalic,
            ),
            (
                FontFamily::MonoBoldItalic,
                FontFamily::MonoBold,
                FontFamily::MonoBoldItalic,
            ),
            (
                FontFamily::Reading,
                FontFamily::Reading,
                FontFamily::ReadingItalic,
            ),
            (
                FontFamily::ReadingRegular,
                FontFamily::ReadingRegular,
                FontFamily::ReadingRegular,
            ),
            (
                FontFamily::ReadingBold,
                FontFamily::ReadingBold,
                FontFamily::ReadingBoldItalic,
            ),
            (
                FontFamily::ReadingItalic,
                FontFamily::Reading,
                FontFamily::ReadingItalic,
            ),
            (
                FontFamily::ReadingBoldItalic,
                FontFamily::ReadingBold,
                FontFamily::ReadingBoldItalic,
            ),
        ];
        assert_eq!(cases.len(), FontFamily::ALL.len(), "必须覆盖全部字族");
        for (family, upright, italic) in cases {
            assert_eq!(family.with_italic(false), upright, "直立映射: {family:?}");
            assert_eq!(family.with_italic(true), italic, "斜体映射: {family:?}");
            assert_eq!(upright.with_italic(true).with_italic(true), italic);
            assert_eq!(italic.with_italic(false).with_italic(false), upright);
        }
    }

    /// 懒加载（SPEC-font-axis-2026-12-16 表驱动）：load 后除 Mono 外全部脸
    /// 未解析；取用其它族不误触发；首次 get(family) 才解析并缓存。
    #[test]
    fn fontset_each_lazy_face_parses_on_first_get() {
        for family in FontFamily::ALL {
            if family == FontFamily::Mono {
                continue;
            }
            let set = FontSet::load();
            for (idx, slot) in set.faces.iter().enumerate() {
                assert!(
                    slot.get().is_none(),
                    "load 后不得预解析: 槽 {idx}（被试 {family:?}）"
                );
            }
            let other = if family == FontFamily::MonoBold {
                FontFamily::Reading
            } else {
                FontFamily::MonoBold
            };
            let _ = set.get(other);
            assert!(
                set.faces[family as usize].get().is_none(),
                "get({other:?}) 不得触发 {family:?} 解析"
            );
            let first = set.get(family);
            assert!(
                matches!(set.faces[family as usize].get(), Some(Some(_))),
                "首次 get({family:?}) 必须触发解析且成功"
            );
            assert_eq!(
                first.source(),
                set.get(family).source(),
                "解析结果必须缓存，不重复解析: {family:?}"
            );
        }
    }

    /// 降级链（SPEC-font-axis-2026-12-16 表驱动）：每张内嵌脸解析失败都按
    /// `EMBEDDED_FACES` 的 degrade 目标逐级回退（不 panic、不落错族）。
    #[test]
    fn fontset_face_failure_degrades_along_table_chain() {
        let expected = [
            (FontFamily::Reading, FontFamily::Mono),
            (FontFamily::MonoRegular, FontFamily::Mono),
            (FontFamily::MonoBold, FontFamily::Mono),
            (FontFamily::MonoItalic, FontFamily::Mono),
            (FontFamily::MonoBoldItalic, FontFamily::MonoBold),
            (FontFamily::MonoRegularItalic, FontFamily::MonoRegular),
            (FontFamily::ReadingRegular, FontFamily::Reading),
            (FontFamily::ReadingBold, FontFamily::Reading),
            (FontFamily::ReadingItalic, FontFamily::Reading),
            (FontFamily::ReadingBoldItalic, FontFamily::ReadingBold),
        ];
        for (failing, degrade_to) in expected {
            let set = FontSet::load();
            assert!(
                set.faces[failing as usize].set(None).is_ok(),
                "新 set 槽位应未初始化: {failing:?}"
            );
            assert_eq!(
                set.get(failing).source(),
                set.get(degrade_to).source(),
                "{failing:?} 解析失败应降级 {degrade_to:?}"
            );
            if degrade_to != FontFamily::Mono {
                assert_ne!(
                    set.get(failing).source(),
                    set.get(FontFamily::Mono).source(),
                    "{failing:?} 失败时不得回退等宽脸"
                );
            }
        }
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
            FontFamily::MonoRegular.line_height_min_mul(),
            None,
            "等宽轻脸同等宽口径: 无行高下限（SPEC-mono-regular）"
        );
        assert_eq!(
            FontFamily::MonoBold.line_height_min_mul(),
            None,
            "等宽粗体同等宽口径: 无行高下限（SPEC-mono-bold）"
        );
        assert_eq!(
            FontFamily::MonoItalic.line_height_min_mul(),
            None,
            "等宽斜体同等宽口径: 无行高下限（SPEC-mono-italic）"
        );
        assert_eq!(
            FontFamily::MonoBoldItalic.line_height_min_mul(),
            None,
            "等宽粗斜体同等宽口径: 无行高下限（SPEC-mono-italic-completion）"
        );
        assert_eq!(
            FontFamily::MonoRegularItalic.line_height_min_mul(),
            None,
            "等宽轻斜体同等宽口径: 无行高下限（SPEC-mono-italic-completion）"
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

    #[test]
    fn embedded_mono_regular_parses_and_covers_cjk_latin_punctuation() {
        let font = Font::embedded_mono_regular();
        for ch in [
            '你', '好', 'A', 'z', '0', '9', '，', '。', '：', '—', '·', '+',
        ] {
            assert_ne!(
                font.inner.lookup_glyph_index(ch),
                0,
                "内嵌等宽轻脸必须覆盖 '{ch}'"
            );
        }
    }

    /// 等宽红线（SPEC-mono-regular）：MonoRegular 与 Mono 前进宽逐值相同
    /// （拉丁 0.5em / CJK 1em），且自身保持固定字距 —— 代码块/日志对齐不破。
    #[test]
    fn embedded_mono_regular_advance_matches_mono_for_fixed_pitch() {
        let mono = Font::embedded_mono();
        let regular = Font::embedded_mono_regular();
        for ch in ['A', 'W', 'i', '0', '你', '，'] {
            let m = mono.inner.metrics(ch, 16.0).advance_width;
            let r = regular.inner.metrics(ch, 16.0).advance_width;
            assert!(
                (m - r).abs() < 0.01,
                "MonoRegular 与 Mono 前进宽应逐值相同: '{ch}' {m} vs {r}"
            );
        }
        let rw = regular.inner.metrics('W', 16.0).advance_width;
        let ri = regular.inner.metrics('i', 16.0).advance_width;
        assert!(
            (rw - ri).abs() < 0.01,
            "MonoRegular 自身应固定字距: {rw} vs {ri}"
        );
    }

    /// 真 Regular 与 SemiBold 是两张脸：等宽配对下前进宽必须相同（上一测试），
    /// 以笔画墨量（位图 alpha 和）区分 —— Regular 更轻。
    #[test]
    fn embedded_mono_regular_is_distinct_face_from_mono() {
        let mono = Font::embedded_mono();
        let regular = Font::embedded_mono_regular();
        assert_ne!(
            mono.source(),
            regular.source(),
            "轻脸与等宽脸来源描述应不同"
        );
        let ink = |font: &Font| -> u64 {
            let (_, bitmap) = font.inner.rasterize('A', 16.0);
            bitmap.iter().map(|&a| u64::from(a)).sum()
        };
        let mono_ink = ink(&mono);
        let regular_ink = ink(&regular);
        assert!(
            regular_ink < mono_ink,
            "真 Regular 笔画应更轻: regular {regular_ink} vs semibold {mono_ink}"
        );
    }

    #[test]
    fn embedded_mono_italic_parses_and_covers_cjk_latin_punctuation() {
        let font = Font::embedded_mono_italic();
        for ch in [
            '你', '好', 'A', 'z', '0', '9', '，', '。', '：', '—', '·', '+',
        ] {
            assert_ne!(
                font.inner.lookup_glyph_index(ch),
                0,
                "内嵌等宽斜体必须覆盖 '{ch}'"
            );
        }
    }

    /// 等宽红线（SPEC-mono-italic）：MonoItalic 与 Mono 前进宽逐值相同
    /// （拉丁 0.5em / CJK 1em），且自身保持固定字距 —— 代码块/日志对齐不破。
    #[test]
    fn embedded_mono_italic_advance_matches_mono_for_fixed_pitch() {
        let mono = Font::embedded_mono();
        let italic = Font::embedded_mono_italic();
        for ch in ['A', 'W', 'i', '0', '你', '，'] {
            let m = mono.inner.metrics(ch, 16.0).advance_width;
            let it = italic.inner.metrics(ch, 16.0).advance_width;
            assert!(
                (m - it).abs() < 0.01,
                "MonoItalic 与 Mono 前进宽应逐值相同: '{ch}' {m} vs {it}"
            );
        }
        let iw = italic.inner.metrics('W', 16.0).advance_width;
        let ii = italic.inner.metrics('i', 16.0).advance_width;
        assert!(
            (iw - ii).abs() < 0.01,
            "MonoItalic 自身应固定字距: {iw} vs {ii}"
        );
    }

    /// 真斜体与直立是两张脸：来源描述不同，栅格位图不同。
    /// 观测注：斜体与直立 **advance 逐值相同**（同 hmtx），度量分不出，
    /// 身份必须靠位图/UV 对照（SPEC-mono-italic §0.3）。
    #[test]
    fn embedded_mono_italic_is_distinct_face_from_mono() {
        let mono = Font::embedded_mono();
        let italic = Font::embedded_mono_italic();
        assert_ne!(mono.source(), italic.source(), "斜体与等宽脸来源描述应不同");
        let (_, upright_bitmap) = mono.inner.rasterize('A', 16.0);
        let (_, italic_bitmap) = italic.inner.rasterize('A', 16.0);
        assert_ne!(
            upright_bitmap, italic_bitmap,
            "斜体与直立等宽 'A' 栅格位图应不同（斜切轮廓）"
        );
    }

    #[test]
    fn embedded_mono_bold_italic_parses_and_covers_cjk_latin_punctuation() {
        let font = Font::embedded_mono_bold_italic();
        for ch in [
            '你', '好', 'A', 'z', '0', '9', '，', '。', '：', '—', '·', '+',
        ] {
            assert_ne!(
                font.inner.lookup_glyph_index(ch),
                0,
                "内嵌等宽粗斜体必须覆盖 '{ch}'"
            );
        }
    }

    /// 等宽红线（SPEC-mono-italic-completion）：MonoBoldItalic 与 Mono 前进宽
    /// 逐值相同（拉丁 0.5em / CJK 1em），且自身保持固定字距。
    #[test]
    fn embedded_mono_bold_italic_advance_matches_mono_for_fixed_pitch() {
        let mono = Font::embedded_mono();
        let italic = Font::embedded_mono_bold_italic();
        for ch in ['A', 'W', 'i', '0', '你', '，'] {
            let m = mono.inner.metrics(ch, 16.0).advance_width;
            let it = italic.inner.metrics(ch, 16.0).advance_width;
            assert!(
                (m - it).abs() < 0.01,
                "MonoBoldItalic 与 Mono 前进宽应逐值相同: '{ch}' {m} vs {it}"
            );
        }
        let iw = italic.inner.metrics('W', 16.0).advance_width;
        let ii = italic.inner.metrics('i', 16.0).advance_width;
        assert!(
            (iw - ii).abs() < 0.01,
            "MonoBoldItalic 自身应固定字距: {iw} vs {ii}"
        );
    }

    /// 粗斜体与粗直立是两张脸：来源描述不同，栅格位图不同（斜切轮廓）。
    #[test]
    fn embedded_mono_bold_italic_is_distinct_face_from_mono_bold() {
        let bold = Font::embedded_mono_bold();
        let bold_italic = Font::embedded_mono_bold_italic();
        assert_ne!(
            bold.source(),
            bold_italic.source(),
            "粗斜体与等宽粗体脸来源描述应不同"
        );
        let (_, upright_bitmap) = bold.inner.rasterize('A', 16.0);
        let (_, italic_bitmap) = bold_italic.inner.rasterize('A', 16.0);
        assert_ne!(
            upright_bitmap, italic_bitmap,
            "粗斜体与粗直立 'A' 栅格位图应不同（斜切轮廓）"
        );
    }

    #[test]
    fn embedded_mono_regular_italic_parses_and_covers_cjk_latin_punctuation() {
        let font = Font::embedded_mono_regular_italic();
        for ch in [
            '你', '好', 'A', 'z', '0', '9', '，', '。', '：', '—', '·', '+',
        ] {
            assert_ne!(
                font.inner.lookup_glyph_index(ch),
                0,
                "内嵌等宽轻斜体必须覆盖 '{ch}'"
            );
        }
    }

    /// 等宽红线（SPEC-mono-italic-completion）：MonoRegularItalic 与 Mono 前进宽
    /// 逐值相同（拉丁 0.5em / CJK 1em），且自身保持固定字距。
    #[test]
    fn embedded_mono_regular_italic_advance_matches_mono_for_fixed_pitch() {
        let mono = Font::embedded_mono();
        let italic = Font::embedded_mono_regular_italic();
        for ch in ['A', 'W', 'i', '0', '你', '，'] {
            let m = mono.inner.metrics(ch, 16.0).advance_width;
            let it = italic.inner.metrics(ch, 16.0).advance_width;
            assert!(
                (m - it).abs() < 0.01,
                "MonoRegularItalic 与 Mono 前进宽应逐值相同: '{ch}' {m} vs {it}"
            );
        }
        let iw = italic.inner.metrics('W', 16.0).advance_width;
        let ii = italic.inner.metrics('i', 16.0).advance_width;
        assert!(
            (iw - ii).abs() < 0.01,
            "MonoRegularItalic 自身应固定字距: {iw} vs {ii}"
        );
    }

    /// 轻斜体与轻直立是两张脸：来源描述不同，栅格位图不同（斜切轮廓）。
    #[test]
    fn embedded_mono_regular_italic_is_distinct_face_from_mono_regular() {
        let regular = Font::embedded_mono_regular();
        let regular_italic = Font::embedded_mono_regular_italic();
        assert_ne!(
            regular.source(),
            regular_italic.source(),
            "轻斜体与等宽轻脸来源描述应不同"
        );
        let (_, upright_bitmap) = regular.inner.rasterize('A', 16.0);
        let (_, italic_bitmap) = regular_italic.inner.rasterize('A', 16.0);
        assert_ne!(
            upright_bitmap, italic_bitmap,
            "轻斜体与轻直立 'A' 栅格位图应不同（斜切轮廓）"
        );
    }

    /// 粗斜与轻斜是两张脸（防两字节常量互换/同值）：来源描述不同，笔画墨量
    /// 粗斜更重（同字重档斜体 advance 相同，只能位图/墨量/来源区分）。
    #[test]
    fn embedded_mono_bold_italic_is_distinct_face_from_regular_italic() {
        let bold_italic = Font::embedded_mono_bold_italic();
        let regular_italic = Font::embedded_mono_regular_italic();
        assert_ne!(
            bold_italic.source(),
            regular_italic.source(),
            "粗斜体与轻斜体来源描述应不同"
        );
        let ink = |font: &Font| -> u64 {
            let (_, bitmap) = font.inner.rasterize('A', 16.0);
            bitmap.iter().map(|&a| u64::from(a)).sum()
        };
        let bold_ink = ink(&bold_italic);
        let regular_ink = ink(&regular_italic);
        assert!(
            bold_ink > regular_ink,
            "粗斜体笔画应重于轻斜体: bold_italic {bold_ink} vs regular_italic {regular_ink}"
        );
    }

    /// 显式轴反查（SPEC-mono-italic-completion）：`from_axis(Mono, Regular, true)`
    /// 命中 `MonoRegularItalic`（即使 Markdown 路由不产 regular 字重）；
    /// 显式构造器 `Font::embedded_mono_regular_italic()` 可解析并覆盖中文。
    #[test]
    fn mono_regular_italic_axis_and_explicit_family() {
        assert_eq!(
            FontFamily::from_axis(FontBase::Mono, FontWeight::Regular, true),
            Some(FontFamily::MonoRegularItalic)
        );
        assert_eq!(
            FontFamily::from_axis(FontBase::Mono, FontWeight::Bold, true),
            Some(FontFamily::MonoBoldItalic)
        );
        let explicit = Font::embedded_mono_regular_italic();
        assert!(
            explicit.inner.lookup_glyph_index('你') != 0,
            "显式构造器可解析并覆盖中文"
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

    /// 符号集（SPEC-symbol-coverage-2026-12-16）：GB2312 外 24 个常用符号，
    /// 与 `tools/glyph-extras.txt` 逐字一致（`tests/assets.rs` 另锁文件同步）。
    const SYMBOL_EXTRAS: [char; 24] = [
        '•', '✓', '✗', '⚠', '▶', '◀', '▼', '▽', '↔', '⇒', '⇐', '−', '♥', '♠', '♣', '♦', '♪', '❤',
        'µ', '☎', '⚽', '☀', '☁', '･',
    ];

    /// 全部内嵌脸（名称, 字体）—— 符号覆盖/栅格两测试共用；新增内嵌脸只改这一处。
    fn all_embedded_faces() -> Vec<(&'static str, Font)> {
        vec![
            ("mono", Font::embedded_mono()),
            ("mono_regular", Font::embedded_mono_regular()),
            ("mono_bold", Font::embedded_mono_bold()),
            ("mono_italic", Font::embedded_mono_italic()),
            ("mono_bold_italic", Font::embedded_mono_bold_italic()),
            ("mono_regular_italic", Font::embedded_mono_regular_italic()),
            ("reading", Font::embedded_reading()),
            ("reading_regular", Font::embedded_reading_regular()),
            ("reading_bold", Font::embedded_reading_bold()),
            ("reading_italic", Font::embedded_reading_italic()),
            ("reading_bold_italic", Font::embedded_reading_bold_italic()),
        ]
    }

    /// 十一张内嵌脸逐张覆盖 24 符号（SPEC-symbol-coverage-2026-12-16；斜体脸并入）：
    /// 缺字会落到无轮廓 `.notdef` 渲染成空白——补子集后 cmap 必须命中。
    #[test]
    fn embedded_all_faces_cover_symbol_extras() {
        let faces = all_embedded_faces();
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

    /// 十一张内嵌脸 24 符号 @16px 栅格化位图非空且 advance > 0
    /// （SPEC-symbol-coverage-2026-12-16）：防「cmap 有但轮廓空」。
    #[test]
    fn embedded_all_faces_rasterize_symbol_extras() {
        let faces = all_embedded_faces();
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
