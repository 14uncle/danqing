//! @author 十四叔
//! @date 2026/12/05
//! markdown 排版引擎：AST → 样式段行块（纯逻辑零 GPU）。
//!
//! 产物自持文本（`RenderSpan.text`），调用方（widget）拿样式表映射 `Theme`
//! 颜色后逐段绘制。排版度量（字号/行高/间距）按 `Metrics` 与字号倍率折算，
//! 不含任何颜色值。列表续行以空文本占位段对齐悬挂缩进。

use crate::markdown::highlight::{TokenClass, highlight};
use crate::markdown::parse::{Block, Document, Inline};
use crate::text::line_layout::{break_runs_words, is_word_char};
use crate::text::{RunLine, break_runs};

/// 文本样式槽位：语义描述（字号倍率/粗斜/等宽/链接/代码 token 类），
/// 颜色由调用方经 `Theme` 解析。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TextStyle {
    /// 字号倍率（1.0 = 正文）。
    pub size: f32,
    /// 粗体。
    pub bold: bool,
    /// 斜体。
    pub italic: bool,
    /// 等宽。
    pub mono: bool,
    /// 链接 id（0 = 非链接；n = [`RenderDoc::link_urls`] 第 n-1 条，2026-12-08
    /// 报修 4 二段：点击链接要开对 URL，href 必须从排版期贯通到命中）。
    pub link_id: u16,
    /// 代码 token 类别（代码块着色；普通文本恒 [`TokenClass::Plain`]）。
    pub class: TokenClass,
}

impl TextStyle {
    /// 正文。
    pub const BODY: TextStyle = TextStyle {
        size: 1.0,
        bold: false,
        italic: false,
        mono: false,
        link_id: 0,
        class: TokenClass::Plain,
    };

    /// 是否链接样式。
    pub fn is_link(&self) -> bool {
        self.link_id != 0
    }
}

/// 块语义（背景/装饰绘制用）。
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum BlockKind {
    /// 标题（1–6 级）。
    Heading(u8),
    /// 段落。
    Paragraph,
    /// 引用块内文。
    Quote,
    /// 列表项（首行带标记，续行悬挂对齐）。
    ListItem,
    /// 分割线（无行内容）。
    Rule,
    /// 代码块。
    Code,
    /// 表格行。
    Table,
}

/// 排版度量：基准字号与行高（px），块间距按行高倍率折算。
#[derive(Debug, Clone, Copy)]
pub struct Metrics {
    /// 正文字号（px）。
    pub text_size: f32,
    /// 正文行高（px）。
    pub line_height: f32,
}

/// 排版产物：一份文档的块序列 + 样式表 + 链接表。
#[derive(Debug, Clone, PartialEq)]
pub struct RenderDoc {
    /// 样式表（span 的 `style` 为下标）。
    pub styles: Vec<TextStyle>,
    /// 链接 URL 表（[`TextStyle::link_id`] 减一即本表下标；按出现次序登记）。
    pub link_urls: Vec<String>,
    /// 块序列。
    pub blocks: Vec<RenderBlock>,
}

/// 一个可视块。
#[derive(Debug, Clone, PartialEq)]
pub struct RenderBlock {
    /// 块语义。
    pub kind: BlockKind,
    /// 左缩进（px）。
    pub indent: f32,
    /// 块前间距（px）。
    pub gap_before: f32,
    /// 行高（px）。
    pub line_height: f32,
    /// 行序列。
    pub lines: Vec<RenderLine>,
    /// 表格列分隔线相对块左缘的 x 偏移（仅 Table 块非空；列槽累计界）。
    pub table_cols: Vec<f32>,
    /// 表格各行首行下标（仅 Table 块非空）：组件按行画分隔线（行内可多行折行）。
    pub table_rows: Vec<u32>,
    /// 表格每行上/下内边距（px；仅 Table 块非空，其它块 0）：行内折行紧、
    /// 行间留白松（SPEC-table-wrap-spacing，2026-12-22）。
    pub table_row_pad: f32,
    /// 代码块原文（仅 Code 块非空）：折行只动 lines，复制取这份**未折行**
    /// 原文（从 lines 拼回会被 wrap 点劈出假换行，2026-12-08 review 抓获）。
    pub code_text: String,
    /// 代码块语言标签（仅 Code 块非空；空串 = 无标签，组件显示「代码」）。
    pub code_lang: String,
    /// 首行之前的额外高度（代码块标题栏 + 上内边距；其它块 0）。
    pub extra_before: f32,
    /// 末行之后的额外高度（代码块下内边距；其它块 0）。
    pub extra_after: f32,
}

/// 一行样式段。
#[derive(Debug, Clone, PartialEq)]
pub struct RenderLine {
    /// 行内样式段（自左向右拼接）。
    pub spans: Vec<RenderSpan>,
    /// 行像素宽。
    pub width: f32,
}

impl RenderBlock {
    /// 构造（表格列线 / 代码原文默认空；对应块用 `with_table_cols` /
    /// `with_code_text` 覆盖）——各构造点不再重复空字段样板。
    fn new(
        kind: BlockKind,
        indent: f32,
        gap_before: f32,
        line_height: f32,
        lines: Vec<RenderLine>,
    ) -> Self {
        Self {
            kind,
            indent,
            gap_before,
            line_height,
            lines,
            table_cols: Vec::new(),
            table_rows: Vec::new(),
            table_row_pad: 0.0,
            code_text: String::new(),
            code_lang: String::new(),
            extra_before: 0.0,
            extra_after: 0.0,
        }
    }

    /// 表格列分隔线偏移（仅 Table 块用）。
    fn with_table_cols(mut self, table_cols: Vec<f32>) -> Self {
        self.table_cols = table_cols;
        self
    }

    /// 表格各行首行下标（仅 Table 块用）。
    fn with_table_rows(mut self, table_rows: Vec<u32>) -> Self {
        self.table_rows = table_rows;
        self
    }

    /// 表格每行上下内边距（仅 Table 块用）。
    fn with_table_row_pad(mut self, table_row_pad: f32) -> Self {
        self.table_row_pad = table_row_pad;
        self
    }

    /// 第 `idx` 条行盒顶（相对块行区顶，不含 `extra_before`；调用方保证
    /// `idx < self.lines.len()`）。
    ///
    /// 非表格块按统一 `line_height` 线性排布；表格块每行 = 上内边距 +
    /// 若干等高行盒 + 下内边距（SPEC-table-wrap-spacing）。
    pub fn line_top(&self, idx: usize) -> f32 {
        if self.table_rows.is_empty() {
            return idx as f32 * self.line_height;
        }
        let row = self.table_row_of(idx);
        idx as f32 * self.line_height + row as f32 * (self.table_row_pad * 2.0) + self.table_row_pad
    }

    /// 表格第 `row` 行行盒顶（该行上内边距之前；非表格块按线性行距退化）。
    pub fn row_top(&self, row: usize) -> f32 {
        if self.table_rows.is_empty() {
            return row as f32 * self.line_height;
        }
        let start = self
            .table_rows
            .get(row)
            .copied()
            .unwrap_or(self.lines.len() as u32);
        start as f32 * self.line_height + row as f32 * (self.table_row_pad * 2.0)
    }

    /// 行区总高（各行行盒 + 表格每行上下内边距；不含 `extra_before/after`）。
    pub fn lines_height(&self) -> f32 {
        self.lines.len() as f32 * self.line_height
            + self.table_rows.len() as f32 * (self.table_row_pad * 2.0)
    }

    /// 第 `idx` 条行盒所属表格行（`table_rows` 为升序行首下标）。
    fn table_row_of(&self, idx: usize) -> usize {
        self.table_rows
            .partition_point(|&start| start as usize <= idx)
            .saturating_sub(1)
    }

    /// 代码块未折行原文（仅 Code 块用）。
    fn with_code_text(mut self, code_text: String) -> Self {
        self.code_text = code_text;
        self
    }

    /// 代码块语言标签（仅 Code 块用）。
    fn with_code_lang(mut self, code_lang: String) -> Self {
        self.code_lang = code_lang;
        self
    }

    /// 首行前 / 末行后的额外高度（代码块标题栏与上下内边距用）。
    fn with_extra(mut self, before: f32, after: f32) -> Self {
        self.extra_before = before;
        self.extra_after = after;
        self
    }
}

/// 样式段：自持文本 + 样式表下标 + 像素宽。
#[derive(Debug, Clone, PartialEq)]
pub struct RenderSpan {
    /// 文本（空串 = 纯占位 padding，如列表续行对齐）。
    pub text: String,
    /// 样式表下标。
    pub style: usize,
    /// 像素宽。
    pub width: f32,
    /// 矢量圆点标记位（无序列表标记：无文本，组件画圆点）。
    pub bullet: bool,
}

/// 标题字号倍率（h1–h6）。
const HEADING_SIZES: [f32; 6] = [1.9, 1.55, 1.32, 1.18, 1.08, 1.0];
/// 块间距倍率（× 行高）：标题/段落/分割线/列表项。
const GAP_HEADING: f32 = 1.0;
const GAP_PARAGRAPH: f32 = 0.5;
const GAP_RULE: f32 = 0.75;
const GAP_LIST_ITEM: f32 = 0.25;
/// 引用内文缩进倍率（× 正文字号）。
const QUOTE_INDENT: f32 = 1.5;
/// 代码块文本左内边距（px）：换行预算两侧同收，组件绘制时右移同值——
/// 背景块内左右各留 8px 呼吸（2026-12-07 条 8）。
pub const CODE_TEXT_PAD_X: f32 = 8.0;
/// 代码块标题栏高度（语言标签 + 复制钮；元宝形制，2026-12-08 条 5）。
pub const CODE_HEADER_H: f32 = 30.0;
/// 代码块上下内边距（标题栏与正文之间、正文与底缘之间）。
pub const CODE_PAD_Y: f32 = 8.0;
/// 顶层列表整体缩进倍率（× 正文字号；列表不再与段落左缘齐平）。
const LIST_INDENT: f32 = 1.0;
/// 列表嵌套缩进倍率（× 正文字号）。
const ITEM_INDENT: f32 = 2.0;

/// 排版 `Document`：块级布局 + 行内样式段切分 + 贪心换行。
///
/// `measure(ch, style)` 按语义样式测字符宽；`max_width` 为可用总宽（px）。
pub fn render_markdown(
    doc: &Document,
    metrics: Metrics,
    max_width: f32,
    measure: &mut dyn FnMut(char, TextStyle) -> f32,
) -> RenderDoc {
    render_markdown_capped(doc, metrics, max_width, max_width, measure)
}

/// 正文/表格分宽排版：正文（段落、标题、列表、代码）按 `text_width` 换行，
/// **表格按 `max_width` 铺满面板**（2026-12-08 用户报修 2：56em 正文档上限
/// 把表格也一并钳住，宽窗下表格不随面板变宽）。
///
/// `text_width` 会被再钳到 `max_width` 以内；`render_markdown` 等价于两者相等。
pub fn render_markdown_capped(
    doc: &Document,
    metrics: Metrics,
    max_width: f32,
    text_width: f32,
    measure: &mut dyn FnMut(char, TextStyle) -> f32,
) -> RenderDoc {
    let mut ctx = Ctx {
        styles: Vec::new(),
        link_urls: Vec::new(),
        measure,
    };
    let mut blocks = Vec::new();
    render_blocks(
        &doc.blocks,
        0.0,
        0,
        metrics,
        Widths {
            text: text_width.min(max_width),
            table: max_width,
        },
        &mut ctx,
        &mut blocks,
    );
    RenderDoc {
        styles: ctx.styles,
        link_urls: ctx.link_urls,
        blocks,
    }
}

/// 排版上下文：样式表 interning + 链接表 + 测量回调。
struct Ctx<'a> {
    styles: Vec<TextStyle>,
    /// 链接 URL 表（与 `RenderDoc::link_urls` 同源）。
    link_urls: Vec<String>,
    measure: &'a mut dyn FnMut(char, TextStyle) -> f32,
}

impl Ctx<'_> {
    /// 样式表登记（相同样式复用下标）。
    fn style(&mut self, style: TextStyle) -> usize {
        if let Some(i) = self.styles.iter().position(|s| *s == style) {
            return i;
        }
        self.styles.push(style);
        self.styles.len() - 1
    }

    /// 链接登记：同 URL 复用 id（id = 表下标 + 1，0 保留给非链接）。
    /// 链接 href → 1-based id（`0` = 链接表已满，按普通文字处理）。
    ///
    /// review Nit：旧实现在唯一链接 > `u16::MAX` 时把新链接统统映射到
    /// `u16::MAX`——点开的是**别人的** URL。宁可不开链也不指错。
    fn intern_link(&mut self, href: &str) -> u16 {
        if let Some(i) = self.link_urls.iter().position(|u| u == href) {
            return (i + 1) as u16;
        }
        if self.link_urls.len() >= u16::MAX as usize {
            return 0;
        }
        self.link_urls.push(href.to_string());
        self.link_urls.len() as u16
    }

    /// 文本像素宽。
    fn width_of(&mut self, text: &str, style: TextStyle) -> f32 {
        text.chars().map(|ch| (self.measure)(ch, style)).sum()
    }
}

/// 排版宽度的两档预算：正文/代码 vs 表格。
#[derive(Clone, Copy)]
struct Widths {
    /// 正文 / 标题 / 列表 / 代码的换行预算。
    text: f32,
    /// 表格宽度（铺满面板）。
    table: f32,
}

/// 递归排版块序列；`indent` 为继承缩进（引用/嵌套列表）。
///
/// `widths.text` 是正文/代码的换行预算；`widths.table` 只给表格（铺满面板）。
fn render_blocks(
    blocks: &[Block],
    indent: f32,
    list_level: usize,
    metrics: Metrics,
    widths: Widths,
    ctx: &mut Ctx,
    out: &mut Vec<RenderBlock>,
) {
    for block in blocks {
        match block {
            Block::Heading { level, inlines } => {
                let size = HEADING_SIZES[(*level as usize - 1).min(5)];
                let base = TextStyle {
                    size,
                    bold: true,
                    italic: false,
                    mono: false,
                    link_id: 0,
                    class: TokenClass::Plain,
                };
                let idx = ctx.style(base);
                let lines = wrap(inlines, base, idx, indent, widths.text, ctx);
                out.push(RenderBlock::new(
                    BlockKind::Heading(*level),
                    indent,
                    GAP_HEADING * metrics.line_height,
                    metrics.line_height * size,
                    lines,
                ));
            }
            Block::Paragraph(inlines) => {
                let idx = ctx.style(TextStyle::BODY);
                let lines = wrap(inlines, TextStyle::BODY, idx, indent, widths.text, ctx);
                out.push(RenderBlock::new(
                    BlockKind::Paragraph,
                    indent,
                    GAP_PARAGRAPH * metrics.line_height,
                    metrics.line_height,
                    lines,
                ));
            }
            Block::Rule => {
                out.push(RenderBlock::new(
                    BlockKind::Rule,
                    indent,
                    GAP_RULE * metrics.line_height,
                    metrics.line_height,
                    Vec::new(),
                ));
            }
            Block::Quote(inner) => {
                render_blocks(
                    inner,
                    indent + QUOTE_INDENT * metrics.text_size,
                    list_level,
                    metrics,
                    widths,
                    ctx,
                    out,
                );
            }
            Block::List {
                ordered,
                start,
                items,
            } => {
                // 顶层列表整体右移一档（嵌套层已由 ITEM_INDENT 累积，不再叠加）。
                let item_indent = indent
                    + if list_level == 0 {
                        LIST_INDENT * metrics.text_size
                    } else {
                        0.0
                    };
                for (n, item) in items.iter().enumerate() {
                    let marker = if *ordered {
                        format!("{}.", start + n as u64)
                    } else {
                        String::new()
                    };
                    let body = ctx.style(TextStyle::BODY);
                    // 标记列宽以有序为准（2026-12-12 用户定）：无序圆点列与有序
                    // `N.` 同列宽，两种列表正文左缘对齐（旧 1× 字号列偏窄
                    // 0.3× 字号，混排左缘参差）；圆点仍绘在 `N.` 字形区中点
                    // （观感与改前一致，见 markdown.rs 圆点绘制），加宽只作用于
                    // 悬挂列。`N.` 后的 0.3× 字号标点间隙沿 2026-12-07 条 15。
                    let marker_text = if *ordered { marker.as_str() } else { "1." };
                    let marker_w =
                        ctx.width_of(marker_text, TextStyle::BODY) + metrics.text_size * 0.3;
                    // 按 item.blocks 顺序流式产出：段落成行块（首块带标记、
                    // 其余悬挂 padding），嵌套块就地加深缩进递归——保视觉序
                    // （[Para, List, Para] 不得倒成段落全前置）。
                    let mut first = true;
                    for part in &item.blocks {
                        if let Block::Paragraph(inlines) = part {
                            let sub = wrap(
                                inlines,
                                TextStyle::BODY,
                                body,
                                item_indent,
                                widths.text - marker_w,
                                ctx,
                            );
                            let head = if first { marker.clone() } else { String::new() };
                            let lines = sub
                                .into_iter()
                                .enumerate()
                                .map(|(li, line)| {
                                    // 无序标记不再有字形文本（head 为空），
                                    // 标记位以「是否项首块」判定。
                                    let is_marker = li == 0 && first;
                                    let bullet = is_marker && !ordered;
                                    let prefix = if bullet {
                                        String::new()
                                    } else if li == 0 {
                                        head.clone()
                                    } else {
                                        String::new()
                                    };
                                    let mut spans = vec![RenderSpan {
                                        text: prefix,
                                        style: body,
                                        width: marker_w,
                                        bullet,
                                    }];
                                    spans.extend(line.spans);
                                    RenderLine {
                                        spans,
                                        width: line.width + marker_w,
                                    }
                                })
                                .collect();
                            out.push(RenderBlock::new(
                                BlockKind::ListItem,
                                item_indent,
                                GAP_LIST_ITEM * metrics.line_height,
                                metrics.line_height,
                                lines,
                            ));
                            first = false;
                        } else {
                            render_blocks(
                                std::slice::from_ref(part),
                                item_indent + ITEM_INDENT * metrics.text_size,
                                list_level + 1,
                                metrics,
                                widths,
                                ctx,
                                out,
                            );
                        }
                    }
                    if first {
                        // 空项：单行只带标记。
                        out.push(RenderBlock::new(
                            BlockKind::ListItem,
                            item_indent,
                            GAP_LIST_ITEM * metrics.line_height,
                            metrics.line_height,
                            vec![RenderLine {
                                spans: vec![RenderSpan {
                                    text: if *ordered {
                                        marker.clone()
                                    } else {
                                        String::new()
                                    },
                                    style: body,
                                    width: marker_w,
                                    bullet: !ordered,
                                }],
                                width: marker_w,
                            }],
                        ));
                    }
                }
            }
            Block::CodeBlock { lang, code } => {
                // 三类 token 着色分词；`\n` 切行交给 break_runs。
                let offsets = char_offsets(code);
                let mut runs: Vec<(usize, String)> = Vec::new();
                for tok in highlight(code) {
                    let text = slice_chars(code, &offsets, tok.start, tok.end).to_string();
                    if text.is_empty() {
                        continue;
                    }
                    let style = TextStyle {
                        mono: true,
                        class: tok.class,
                        ..TextStyle::BODY
                    };
                    let idx = ctx.style(style);
                    match runs.last_mut() {
                        Some((s, t)) if *s == idx => t.push_str(&text),
                        _ => runs.push((idx, text)),
                    }
                }
                let lines = wrap_runs(&runs, indent, widths.text - 2.0 * CODE_TEXT_PAD_X, ctx);
                out.push(
                    RenderBlock::new(
                        BlockKind::Code,
                        indent,
                        GAP_PARAGRAPH * metrics.line_height,
                        metrics.line_height,
                        lines,
                    )
                    .with_code_text(code.clone())
                    .with_code_lang(lang.clone())
                    // 标题栏 + 上下内边距（2026-12-08 条 5）。
                    .with_extra(CODE_HEADER_H + CODE_PAD_Y, CODE_PAD_Y),
                );
            }
            Block::Table {
                header,
                aligns: _,
                rows,
            } => {
                out.push(render_table(
                    header,
                    rows,
                    indent,
                    metrics,
                    widths.table,
                    ctx,
                ));
            }
        }
    }
}

/// 单元格左右内边距（表格行不再贴边，元宝形制）。
const TABLE_PAD_X: f32 = 10.0;
/// 表格紧预算（需要压缩）时的水平内边距下限：把宽度让给内容（SPEC-table-col-token-floor）。
const TABLE_PAD_MIN_X: f32 = 6.0;
/// 单元格内折行行盒倍率：与正文行距一致（1.0×行高，W50 反馈）。
const TABLE_LINE_MUL: f32 = 1.0;
/// 表格每行上/下内边距倍率：行间松（1.0 + 0.375×2 = 1.75，单行行高与旧口径一致）。
const TABLE_ROW_PAD_MUL: f32 = 0.375;
/// 短列保底阈值倍率（× 字号）：自然宽不超过它的列在压缩时保持自然宽
/// （SPEC-table-column-widths：约 5 个汉字宽）。
const TABLE_COL_LOCK_MUL: f32 = 5.0;
/// 词块列宽保底倍率（× 字号）：长列下限取列内最长无空白词块宽（封顶此倍率），
/// 让日期 `2026-12-19` 这类词块拿到整块宽度、落在空格处断行（SPEC-table-col-token-floor）。
const TABLE_COL_TOKEN_FLOOR_MUL: f32 = 6.0;

/// 表格列宽分配（内容宽，不含左右内边距；正常分支总量 = `avail`，空列/极端
/// 窄窗（`avail < cols`）因 `.max(1.0)` 兜底可能略超）。
///
/// `natural` 为各列自然宽，`header` 为表头行自然宽，`tokens` 为各列最长无空白
/// 词块宽，`avail = budget - gaps`。富余（`Σnatural ≤ avail`）按自然宽比例铺满
/// （空列 natural=0 保持 0，槽宽仍有左右 padding，沿用旧行为）；压缩时分档保底：
/// 1. `Σsoft ≤ avail`：短列（`natural ≤ 下限`）保自然宽，余量按缺口 `natural - soft` 分；
/// 2. `Σhard < avail < Σsoft`：表头宽保底，余量按 `soft - hard` 比例分；
/// 3. `Σhard ≥ avail`：按表头宽等比缩放（极端窄窗，行宽不溢出优先；`avail < cols`
///    时 `.max(1.0)` 可能令总量略超 `avail`，与旧实现同局限）。
///
/// 其中 `T = text_size × TABLE_COL_LOCK_MUL`、`token_cap = text_size ×
/// TABLE_COL_TOKEN_FLOOR_MUL`、`hard = max(header, 1)`、
/// `soft = max(hard, min(natural, max(T, min(tokens[i], token_cap))))`。
fn allocate_table_cols(
    natural: &[f32],
    header: &[f32],
    tokens: &[f32],
    avail: f32,
    text_size: f32,
) -> Vec<f32> {
    let cols = natural.len();
    debug_assert_eq!(cols, header.len(), "natural 与 header 列数必须一致");
    debug_assert_eq!(cols, tokens.len(), "natural 与 tokens 列数必须一致");
    let sum: f32 = natural.iter().sum();
    if sum <= avail {
        if sum <= 0.0 {
            return natural.to_vec();
        }
        let extra = avail - sum;
        return natural.iter().map(|w| w + extra * (w / sum)).collect();
    }
    let threshold = text_size * TABLE_COL_LOCK_MUL;
    let token_cap = text_size * TABLE_COL_TOKEN_FLOOR_MUL;
    let hard: Vec<f32> = header.iter().map(|h| h.max(1.0)).collect();
    let soft: Vec<f32> = (0..cols)
        .map(|i| {
            let target = threshold.max(tokens[i].min(token_cap));
            hard[i].max(natural[i].min(target))
        })
        .collect();
    let sum_soft: f32 = soft.iter().sum();
    let sum_hard: f32 = hard.iter().sum();
    if sum_soft <= avail {
        let rem = avail - sum_soft;
        let deficits: Vec<f32> = (0..cols).map(|i| (natural[i] - soft[i]).max(0.0)).collect();
        let total: f32 = deficits.iter().sum();
        if total > 0.0 {
            (0..cols)
                .map(|i| soft[i] + rem * (deficits[i] / total))
                .collect()
        } else {
            // 防御：有限输入下 sum > sum_soft 必存在正缺口（仅 NaN/舍入兜底）。
            soft
        }
    } else if sum_hard < avail {
        let rem = avail - sum_hard;
        let needs: Vec<f32> = (0..cols).map(|i| (soft[i] - hard[i]).max(0.0)).collect();
        let total: f32 = needs.iter().sum();
        if total > 0.0 {
            (0..cols)
                .map(|i| hard[i] + rem * (needs[i] / total))
                .collect()
        } else {
            // 防御：有限输入下 sum_soft > sum_hard 必存在正 soft-hard。
            hard
        }
    } else {
        hard.iter()
            .map(|h| (h * (avail / sum_hard)).max(1.0))
            .collect()
    }
}

/// 表格块排版：单元格行内解析 → 列宽自适应 → 单元格内折行 → 网格元数据。
///
/// 单元格过行内解析（`**粗体**`/`*斜*`/`` `码` `` 随正文语义——裸标记不再
/// 上屏，2026-12-07 条 6）；表头整格加粗为基底。列宽按内容自然宽分配：
/// 富余时按比例铺满可用宽；不足时按 [`allocate_table_cols`] 分档保底（表头/
/// 短列不压碎，长列吸收压缩）并**在单元格内折行**（2026-12-08 条 3：旧的
/// 截断补 `...` 让整表变成省略号墙）。列槽界进 `table_cols`，
/// 各表格行首行下标进 `table_rows`，行上下内边距进 `table_row_pad`；
/// 网格线（仅横向）由组件绘制。
fn render_table(
    header: &[String],
    rows: &[Vec<String>],
    indent: f32,
    metrics: Metrics,
    max_width: f32,
    ctx: &mut Ctx,
) -> RenderBlock {
    let body = TextStyle::BODY;
    let body_idx = ctx.style(body);
    let bold = TextStyle { bold: true, ..body };
    let bold_idx = ctx.style(bold);
    let cols = header.len().max(1);
    let mut cells: Vec<Vec<Vec<(usize, String)>>> = Vec::new();
    for (ri, row) in std::iter::once(header)
        .chain(rows.iter().map(Vec::as_slice))
        .enumerate()
    {
        let (base, base_idx) = if ri == 0 {
            (bold, bold_idx)
        } else {
            (body, body_idx)
        };
        cells.push(
            (0..cols)
                .map(|ci| {
                    let cell = row.get(ci).map(String::as_str).unwrap_or("");
                    cell_runs(cell, base, base_idx, ctx)
                })
                .collect(),
        );
    }
    let header_w: Vec<f32> = cells[0].iter().map(|runs| runs_width(runs, ctx)).collect();
    let mut natural = vec![0.0f32; cols];
    for row in &cells {
        for (ci, runs) in row.iter().enumerate().take(cols) {
            natural[ci] = natural[ci].max(runs_width(runs, ctx));
        }
    }
    let budget = (max_width - indent).max(0.0);
    let sum: f32 = natural.iter().sum();
    // 紧预算（需要压缩）时：水平内边距先降到 6px 把宽度让给内容，并统计列内最长
    // 词块宽供列宽保底；宽裕 / ∞ 宽 / 极窄收窄由 `budget/(cols×4)` 继续兜底。
    let tight = max_width.is_finite() && sum + TABLE_PAD_X * 2.0 * cols as f32 > budget;
    let token_w = if tight && sum > 0.0 {
        let mut tokens = vec![0.0f32; cols];
        for row in &cells {
            for (ci, runs) in row.iter().enumerate().take(cols) {
                tokens[ci] = tokens[ci].max(longest_token_width(runs, ctx));
            }
        }
        tokens
    } else {
        vec![0.0f32; cols]
    };
    let pad = if max_width.is_finite() {
        let base = if tight { TABLE_PAD_MIN_X } else { TABLE_PAD_X };
        base.min((budget / (cols as f32 * 4.0)).max(0.0))
    } else {
        TABLE_PAD_X
    };
    let gaps = pad * 2.0 * cols as f32;
    let mut col_w = vec![0.0f32; cols];
    if max_width.is_finite() && sum > 0.0 && budget > gaps {
        col_w = allocate_table_cols(
            &natural,
            &header_w,
            &token_w,
            budget - gaps,
            metrics.text_size,
        );
    } else {
        // ∞ 宽 / 极窄：按自然宽，不做无意义的放大。
        for (ci, w) in col_w.iter_mut().enumerate() {
            *w = natural[ci].max(1.0);
        }
    }
    // 列槽宽 = 内容宽 + 左右内边距；table_cols 记槽界（列线/调试用）。
    let slots: Vec<f32> = col_w.iter().map(|w| w + pad * 2.0).collect();
    let mut table_cols = Vec::new();
    let mut acc = 0.0f32;
    for (ci, slot) in slots.iter().enumerate() {
        acc += slot;
        if ci + 1 < cols {
            table_cols.push(acc);
        }
    }
    // 单元格内折行。
    let mut wrapped: Vec<Vec<Vec<RenderLine>>> = Vec::new();
    for row in &cells {
        let mut cell_lines = Vec::new();
        for ci in 0..cols {
            cell_lines.push(wrap_cell(&row[ci], col_w[ci].max(1.0), ctx));
        }
        wrapped.push(cell_lines);
    }
    let line_height = metrics.line_height * TABLE_LINE_MUL;
    let row_pad = metrics.line_height * TABLE_ROW_PAD_MUL;
    let mut lines = Vec::new();
    let mut table_rows = Vec::new();
    for row in &wrapped {
        table_rows.push(lines.len() as u32);
        let row_lines = row.iter().map(Vec::len).max().unwrap_or(1).max(1);
        for li in 0..row_lines {
            let mut spans = Vec::new();
            let mut width = 0.0f32;
            for (ci, slot) in slots.iter().enumerate() {
                let content = row[ci].get(li);
                let content_w = content.map(|l| l.width).unwrap_or(0.0);
                // 左内边距。
                spans.push(RenderSpan {
                    text: String::new(),
                    style: body_idx,
                    width: pad,
                    bullet: false,
                });
                width += pad;
                if let Some(content) = content {
                    for span in &content.spans {
                        spans.push(RenderSpan {
                            text: span.text.clone(),
                            style: span.style,
                            width: span.width,
                            bullet: false,
                        });
                    }
                }
                // 补齐到槽宽（右内边距包含在内）。
                let fill = (slot - pad - content_w).max(0.0);
                if fill > 0.0 {
                    spans.push(RenderSpan {
                        text: String::new(),
                        style: body_idx,
                        width: fill,
                        bullet: false,
                    });
                }
                width += content_w + fill;
            }
            lines.push(RenderLine { spans, width });
        }
    }
    RenderBlock::new(
        BlockKind::Table,
        indent,
        GAP_PARAGRAPH * metrics.line_height,
        line_height,
        lines,
    )
    .with_table_cols(table_cols)
    .with_table_rows(table_rows)
    .with_table_row_pad(row_pad)
}

/// 行内序列 → 排版行：摊平样式段、按可用宽换行、回填段文本。
fn wrap(
    inlines: &[Inline],
    base: TextStyle,
    base_idx: usize,
    indent: f32,
    max_width: f32,
    ctx: &mut Ctx,
) -> Vec<RenderLine> {
    let mut runs: Vec<(usize, String)> = Vec::new();
    flatten(inlines, base, base_idx, ctx, &mut runs);
    wrap_runs(&runs, indent, max_width, ctx)
}

/// 换行并把全局字符区间回填为段文本。
fn wrap_runs(
    runs: &[(usize, String)],
    indent: f32,
    max_width: f32,
    ctx: &mut Ctx,
) -> Vec<RenderLine> {
    if runs.is_empty() {
        return vec![RenderLine {
            spans: Vec::new(),
            width: 0.0,
        }];
    }
    let refs: Vec<(usize, &str)> = runs.iter().map(|(s, t)| (*s, t.as_str())).collect();
    let styles = ctx.styles.clone();
    let raw = break_runs(&refs, (max_width - indent).max(0.0), &mut |ch, s| {
        (ctx.measure)(ch, styles[s])
    });
    render_lines_from(raw, runs)
}

/// 表格单元格换行：词块优先（SPEC-table-column-widths），不拆日期/金额/数字串；
/// 映射口径与 [`wrap_runs`] 一致（仅影响表格，非表格块仍走 `wrap_runs`）。
fn wrap_cell(runs: &[(usize, String)], max_width: f32, ctx: &mut Ctx) -> Vec<RenderLine> {
    if runs.is_empty() {
        return vec![RenderLine {
            spans: Vec::new(),
            width: 0.0,
        }];
    }
    let refs: Vec<(usize, &str)> = runs.iter().map(|(s, t)| (*s, t.as_str())).collect();
    let styles = ctx.styles.clone();
    let raw = break_runs_words(&refs, max_width.max(0.0), &mut |ch, s| {
        (ctx.measure)(ch, styles[s])
    });
    render_lines_from(raw, runs)
}

/// `RunLine` → `RenderLine`：按全局字符区间切回段文本（`wrap_runs`/`wrap_cell` 共用）。
fn render_lines_from(raw: Vec<RunLine>, runs: &[(usize, String)]) -> Vec<RenderLine> {
    let concat: String = runs.iter().map(|(_, t)| t.as_str()).collect();
    let offsets = char_offsets(&concat);
    raw.into_iter()
        .map(|line| RenderLine {
            width: line.width,
            spans: line
                .spans
                .into_iter()
                .map(|sp| RenderSpan {
                    text: slice_chars(&concat, &offsets, sp.start, sp.end).to_string(),
                    style: sp.style,
                    width: sp.width,
                    bullet: false,
                })
                .collect(),
        })
        .collect()
}

/// 行内树摊平为 (样式下标, 文本) 序列；硬换行转 `\n` 段。
fn flatten(
    inlines: &[Inline],
    base: TextStyle,
    base_idx: usize,
    ctx: &mut Ctx,
    out: &mut Vec<(usize, String)>,
) {
    for node in inlines {
        match node {
            Inline::Text(t) => {
                if !t.is_empty() {
                    out.push((base_idx, t.clone()));
                }
            }
            Inline::Strong(inner) => {
                let s = TextStyle { bold: true, ..base };
                let idx = ctx.style(s);
                flatten(inner, s, idx, ctx, out);
            }
            Inline::Emphasis(inner) => {
                let s = TextStyle {
                    italic: true,
                    ..base
                };
                let idx = ctx.style(s);
                flatten(inner, s, idx, ctx, out);
            }
            Inline::Code(t) => {
                let s = TextStyle { mono: true, ..base };
                let idx = ctx.style(s);
                out.push((idx, t.clone()));
            }
            Inline::Link { label, href } => {
                // href 进链接表：命中点击要开对 URL（2026-12-08 报修 4 二段）。
                let link_id = ctx.intern_link(href);
                let s = TextStyle { link_id, ..base };
                let idx = ctx.style(s);
                flatten(label, s, idx, ctx, out);
            }
            Inline::HardBreak => {
                out.push((base_idx, "\n".to_string()));
            }
        }
    }
}

/// 字符索引 → 字节偏移表（长度 = 字符数 + 1）。
fn char_offsets(s: &str) -> Vec<usize> {
    let mut v: Vec<usize> = s.char_indices().map(|(i, _)| i).collect();
    v.push(s.len());
    v
}

/// 单元格文本 → 行内样式段（表格单元格复用段落行内语义）。
fn cell_runs(cell: &str, base: TextStyle, base_idx: usize, ctx: &mut Ctx) -> Vec<(usize, String)> {
    let inlines = crate::markdown::parse::parse_inlines(cell);
    let mut runs = Vec::new();
    flatten(&inlines, base, base_idx, ctx, &mut runs);
    runs
}

/// 列内最长词块宽（与 [`break_runs_words`] 同一词块口径：`is_word_char` 连续
/// 成块、跨样式按各字符样式宽累加；CJK/空白/标点逐字可断不累计）。
/// 无词块（纯中文/空）返回 0。
fn longest_token_width(runs: &[(usize, String)], ctx: &mut Ctx) -> f32 {
    let mut best = 0.0f32;
    let mut cur = 0.0f32;
    for (s, text) in runs {
        let style = ctx.styles[*s];
        for ch in text.chars() {
            if is_word_char(ch) {
                cur += (ctx.measure)(ch, style);
            } else {
                best = best.max(cur);
                cur = 0.0;
            }
        }
    }
    best.max(cur)
}

/// runs 渲染总宽。
fn runs_width(runs: &[(usize, String)], ctx: &mut Ctx) -> f32 {
    runs.iter()
        .map(|(s, t)| {
            let st = ctx.styles[*s];
            ctx.width_of(t, st)
        })
        .sum()
}

/// 按全局字符区间切片（`offsets` 来自 [`char_offsets`]）。
fn slice_chars<'a>(s: &'a str, offsets: &[usize], start: usize, end: usize) -> &'a str {
    if start >= end || start >= offsets.len() - 1 {
        return "";
    }
    let end = end.min(offsets.len() - 1);
    &s[offsets[start]..offsets[end]]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::markdown::parse_markdown;

    /// 固定宽度测量器：每字符 10px（无视样式）。
    fn fixed(ch: char, style: TextStyle) -> f32 {
        let _ = (ch, style);
        10.0
    }

    fn metrics() -> Metrics {
        Metrics {
            text_size: 10.0,
            line_height: 16.0,
        }
    }

    fn style_of(doc: &RenderDoc, span: &RenderSpan) -> TextStyle {
        doc.styles[span.style]
    }

    #[test]
    fn mixed_inline_styles_and_hardbreak() {
        let doc = parse_markdown("**粗**和`码`");
        let out = render_markdown(&doc, metrics(), 400.0, &mut fixed);
        assert_eq!(out.blocks.len(), 1);
        let line = &out.blocks[0].lines[0];
        let texts: Vec<&str> = line.spans.iter().map(|s| s.text.as_str()).collect();
        assert_eq!(texts, vec!["粗", "和", "码"]);
        assert!(style_of(&out, &line.spans[0]).bold);
        assert!(style_of(&out, &line.spans[2]).mono);
        assert_eq!(style_of(&out, &line.spans[1]), TextStyle::BODY);
        // 硬换行（行尾两空格）断行。
        let doc = parse_markdown("甲  \n乙");
        let out = render_markdown(&doc, metrics(), 400.0, &mut fixed);
        assert_eq!(out.blocks[0].lines.len(), 2);
    }

    #[test]
    fn heading_sizes_rule_and_gaps() {
        let doc = parse_markdown("# 一\n\n段\n\n---");
        let out = render_markdown(&doc, metrics(), 400.0, &mut fixed);
        assert_eq!(out.blocks.len(), 3);
        let (heading, paragraph, rule) = (&out.blocks[0], &out.blocks[1], &out.blocks[2]);
        assert_eq!(heading.kind, BlockKind::Heading(1));
        assert_eq!(paragraph.kind, BlockKind::Paragraph);
        assert_eq!(rule.kind, BlockKind::Rule);
        assert!(rule.lines.is_empty());
        let h_style = style_of(&out, &heading.lines[0].spans[0]);
        assert!(h_style.bold);
        assert!((h_style.size - 1.9).abs() < 0.01);
        assert!((heading.line_height - 30.4).abs() < 0.01);
        assert_eq!(heading.gap_before, 16.0);
        assert_eq!(paragraph.gap_before, 8.0);
        assert_eq!(rule.gap_before, 12.0);
    }

    #[test]
    fn unordered_marker_is_vector_bullet_span() {
        // 无序标记 = 矢量圆点位（无文本，宽度沿悬挂列）；有序保持文本标记。
        let doc = parse_markdown("- 甲");
        let out = render_markdown(&doc, metrics(), 400.0, &mut fixed);
        let marker = &out.blocks[0].lines[0].spans[0];
        assert!(marker.bullet, "无序标记应为矢量圆点位");
        assert!(marker.text.is_empty(), "矢量标记不带文本");
        // 列宽以有序为准（2026-12-12）：与 `N.` 同宽，两种列表正文左缘对齐。
        assert_eq!(marker.width, 23.0, "圆点 advance = 有序 `N.` 标准列宽");
        let doc = parse_markdown("1. 甲");
        let out = render_markdown(&doc, metrics(), 400.0, &mut fixed);
        let marker = &out.blocks[0].lines[0].spans[0];
        assert!(!marker.bullet, "有序标记不是矢量位");
        // 有序标记不带尾随空格（CJK 空格全宽），间隙 = 0.3× 字号收进 advance。
        assert_eq!(marker.text, "1.");
        assert_eq!(marker.width, 23.0, "advance = 2 字符 20 + 间隙 3");
    }

    #[test]
    fn list_markers_nesting_wrap_and_padding() {
        let doc = parse_markdown("- 甲\n- 乙\n  乙续\n  - 乙内");
        let out = render_markdown(&doc, metrics(), 400.0, &mut fixed);
        let items: Vec<&RenderBlock> = out
            .blocks
            .iter()
            .filter(|b| b.kind == BlockKind::ListItem)
            .collect();
        assert_eq!(items.len(), 3);
        // 首项：矢量圆点标记位 + 正文。
        let first = &items[0].lines[0].spans;
        assert!(first[0].bullet, "无序标记应为矢量圆点位");
        assert!(first[0].text.is_empty(), "矢量标记不带文本");
        assert_eq!(first[0].width, 23.0, "圆点 advance = 有序 `N.` 标准列宽");
        assert_eq!(first[1].text, "甲");
        // 次项：软换行断行，续行带同宽 padding 占位段（非 bullet）。
        assert_eq!(items[1].lines.len(), 2);
        let cont = &items[1].lines[1].spans;
        assert!(cont[0].text.is_empty() && !cont[0].bullet);
        assert_eq!(cont[0].width, 23.0);
        assert_eq!(cont[1].text, "乙续");
        // 嵌套项：顶层列表 1× 字号 + 嵌套 2× 字号。
        assert_eq!(items[2].indent, 30.0);
    }

    #[test]
    fn top_level_list_is_indented_from_paragraph_margin() {
        // 2026-12-07 用户反馈：无序列表圆点与段落左缘齐平没有缩进。
        let doc = parse_markdown("段落\n\n- 项");
        let out = render_markdown(&doc, metrics(), 400.0, &mut fixed);
        let para = out
            .blocks
            .iter()
            .find(|b| b.kind == BlockKind::Paragraph)
            .unwrap();
        let item = out
            .blocks
            .iter()
            .find(|b| b.kind == BlockKind::ListItem)
            .unwrap();
        assert_eq!(para.indent, 0.0);
        assert_eq!(
            item.indent,
            LIST_INDENT * metrics().text_size,
            "顶层列表应整体右移一档"
        );
    }

    #[test]
    fn ordered_markers_and_quote_indent() {
        let doc = parse_markdown("3. 三\n\n> 引用");
        let out = render_markdown(&doc, metrics(), 400.0, &mut fixed);
        let item = out
            .blocks
            .iter()
            .find(|b| b.kind == BlockKind::ListItem)
            .unwrap();
        assert_eq!(item.lines[0].spans[0].text, "3.");
        assert_eq!(item.lines[0].spans[0].width, 23.0);
        let quote = out
            .blocks
            .iter()
            .find(|b| b.kind == BlockKind::Paragraph)
            .unwrap();
        assert_eq!(quote.indent, 15.0);
    }

    #[test]
    fn wrap_budget_subtracts_indent_and_marker() {
        // 可用 63 = 列表缩进 10 + 圆点列 23（以有序为准）+ 正文 30 → 每行 3 字，
        // 8 字折 3 行；续行悬挂对齐。
        let doc = parse_markdown("- 甲甲甲甲甲甲甲甲");
        let out = render_markdown(&doc, metrics(), 63.0, &mut fixed);
        let item = &out.blocks[0];
        assert_eq!(item.lines.len(), 3);
        assert_eq!(item.lines[0].spans.len(), 2);
        assert_eq!(item.lines[0].spans[1].text, "甲甲甲");
        assert_eq!(item.lines[1].spans[0].text, "");
        assert_eq!(item.lines[1].spans[1].text, "甲甲甲");
        assert_eq!(item.lines[2].spans[1].text, "甲甲");
        // 行宽 = 标记 23 + 正文 30（块缩进由绘制侧施加，不计入行宽）。
        assert_eq!(item.lines[0].width, 53.0);
    }

    #[test]
    fn list_item_content_keeps_block_order() {
        // 项内容 [Para, List, Para]：嵌套列表后回到项续文，渲染行序 = 视觉序。
        let doc = parse_markdown("- 甲\n  - 乙\n  丙");
        let out = render_markdown(&doc, metrics(), 400.0, &mut fixed);
        let texts: Vec<String> = out
            .blocks
            .iter()
            .flat_map(|b| b.lines.iter())
            .map(|l| l.spans.iter().map(|s| s.text.as_str()).collect())
            .collect();
        assert_eq!(
            texts,
            vec!["甲".to_string(), "乙".to_string(), "丙".to_string()]
        );
        // 行序 = 视觉序：甲/乙 行带圆点位（乙为嵌套项），丙为悬挂续行（padding）。
        assert!(out.blocks[0].lines[0].spans[0].bullet);
        assert!(out.blocks[1].lines[0].spans[0].bullet);
        assert!(
            !out.blocks[2].lines[0].spans[0].bullet,
            "悬挂续行是 padding 非标记"
        );
    }

    #[test]
    fn code_block_token_spans_across_lines() {
        let doc = parse_markdown("```\nfn f() {}\n// 注\n```");
        let out = render_markdown(&doc, metrics(), 400.0, &mut fixed);
        let code = out
            .blocks
            .iter()
            .find(|b| b.kind == BlockKind::Code)
            .unwrap();
        assert_eq!(code.lines.len(), 2);
        // 行 0：关键字 + 普通；行 1：整段注释。
        assert_eq!(code.lines[0].spans.len(), 2);
        assert_eq!(
            style_of(&out, &code.lines[0].spans[0]).class,
            TokenClass::Keyword
        );
        assert!(style_of(&out, &code.lines[0].spans[0]).mono);
        assert_eq!(code.lines[0].spans[1].text, " f() {}");
        assert_eq!(code.lines[1].spans.len(), 1);
        assert_eq!(
            style_of(&out, &code.lines[1].spans[0]).class,
            TokenClass::Comment
        );
    }

    #[test]
    fn code_block_records_lang_and_header_extra() {
        // 2026-12-08 条 5：代码块带语言标签，容器为标题栏 + 上下内边距留高。
        let doc = parse_markdown("```rust\nfn f() {}\n```");
        let out = render_markdown(&doc, metrics(), 400.0, &mut fixed);
        let code = out
            .blocks
            .iter()
            .find(|b| b.kind == BlockKind::Code)
            .unwrap();
        assert_eq!(code.code_lang, "rust");
        assert!(code.extra_before >= CODE_HEADER_H, "首行让出标题栏");
        assert!(code.extra_after > 0.0, "底部内边距");
    }

    #[test]
    fn table_grid_alignment() {
        let doc = parse_markdown("| 甲 | 乙 |\n| --- | --- |\n| 长长长长长长 | 2 |");
        let out = render_markdown(&doc, metrics(), 400.0, &mut fixed);
        let table = out
            .blocks
            .iter()
            .find(|b| b.kind == BlockKind::Table)
            .unwrap();
        assert_eq!(table.lines.len(), 2);
        // 两行列槽等宽（行宽一致 = 列边界对齐）。
        assert!((table.lines[0].width - table.lines[1].width).abs() < 0.01);
        // 表头行加粗（首段为左内边距占位，第二段才是内容）。
        assert!(style_of(&out, &table.lines[0].spans[1]).bold);
        // 每个表格行都记录首行下标。
        assert_eq!(table.table_rows, vec![0, 1]);
    }

    #[test]
    fn table_single_line_rows_keep_pitch_and_height() {
        // SPEC-table-wrap-spacing + W50：单行行高 = 1.0 + 0.375×2 = 1.75（与旧 1.75× 精确一致）。
        let doc = parse_markdown("| 甲 | 乙 |\n| --- | --- |\n| 1 | 2 |");
        let out = render_markdown(&doc, metrics(), 400.0, &mut fixed);
        let table = out
            .blocks
            .iter()
            .find(|b| b.kind == BlockKind::Table)
            .unwrap();
        let lh = metrics().line_height;
        assert!((table.table_row_pad - lh * 0.375).abs() < 0.01);
        assert!((table.line_height - lh).abs() < 0.01);
        assert!((table.lines_height() - 2.0 * lh * 1.75).abs() < 0.01);
        assert!((table.line_top(0) - lh * 0.375).abs() < 0.01);
        assert!((table.line_top(1) - table.line_top(0) - lh * 1.75).abs() < 0.01);
        assert!((table.row_top(1) - lh * 1.75).abs() < 0.01);
    }

    #[test]
    fn table_wrapped_lines_tighten_inside_rows() {
        // 行内折行 = 1.0×行高（同正文）；行间（含行上下内边距）= 1.75×行高。
        let doc = parse_markdown("| 头 | 头 |\n| --- | --- |\n| 甲甲甲甲甲甲甲甲 | 乙 |");
        let out = render_markdown(&doc, metrics(), 104.0, &mut fixed);
        let table = out
            .blocks
            .iter()
            .find(|b| b.kind == BlockKind::Table)
            .unwrap();
        assert_eq!(table.lines.len(), 3, "表头 1 行 + 正文折 2 行");
        assert_eq!(table.table_rows, vec![0, 1]);
        let lh = metrics().line_height;
        // 块行区高 = 3×1.0 + 2 行×0.75 = 4.5×lh。
        assert!((table.lines_height() - 4.5 * lh).abs() < 0.01);
        assert!((table.line_top(2) - table.line_top(1) - lh * 1.0).abs() < 0.01);
        assert!((table.line_top(1) - table.line_top(0) - lh * 1.75).abs() < 0.01);
        assert!((table.row_top(1) - lh * 1.75).abs() < 0.01);
    }

    #[test]
    fn non_table_blocks_keep_uniform_line_pitch() {
        let doc = parse_markdown("第一行  \n第二行");
        let out = render_markdown(&doc, metrics(), 400.0, &mut fixed);
        let block = &out.blocks[0];
        assert_eq!(block.lines.len(), 2);
        assert_eq!(block.table_row_pad, 0.0);
        assert_eq!(block.line_top(0), 0.0);
        assert!((block.line_top(1) - block.line_height).abs() < 0.01);
        assert!((block.lines_height() - 2.0 * block.line_height).abs() < 0.01);
    }

    #[test]
    fn allocate_table_cols_fill_when_spacious() {
        let w = allocate_table_cols(&[100.0, 200.0], &[20.0, 20.0], &[0.0, 0.0], 600.0, 10.0);
        assert!((w[0] - 200.0).abs() < 0.01, "富余按自然宽比例铺满：{w:?}");
        assert!((w[1] - 400.0).abs() < 0.01, "富余按自然宽比例铺满：{w:?}");
    }

    #[test]
    fn allocate_table_cols_protects_short_columns() {
        // 7 列示例（fixed 10px/字符，T = 10×5 = 50）：短列 数量20/实付50/状态40 保自然宽。
        let natural = [160.0, 100.0, 300.0, 20.0, 50.0, 40.0, 400.0];
        let header = [20.0; 7];
        let w = allocate_table_cols(&natural, &header, &[0.0; 7], 460.0, 10.0);
        let total: f32 = w.iter().sum();
        assert!((total - 460.0).abs() < 0.01, "Σ列宽 = avail：{w:?}");
        assert!((w[3] - 20.0).abs() < 0.01, "数量短列保自然宽：{w:?}");
        assert!((w[4] - 50.0).abs() < 0.01, "实付短列保自然宽：{w:?}");
        assert!((w[5] - 40.0).abs() < 0.01, "状态短列保自然宽：{w:?}");
        for i in [0usize, 1, 2, 6] {
            assert!(w[i] >= 50.0 - 0.01, "长列不低于阈值 T：{w:?}");
            assert!(w[i] >= header[i] - 0.01, "列不低于表头宽：{w:?}");
        }
        assert!(w[6] > w[0] && w[0] > 50.0, "长列按缺口分余量：{w:?}");
    }

    #[test]
    fn allocate_table_cols_two_tier_fallback() {
        // Σsoft(310) > avail(200) > Σhard(140)：表头保底，余量按 soft-hard 比例。
        let natural = [160.0, 100.0, 300.0, 20.0, 50.0, 40.0, 400.0];
        let header = [20.0; 7];
        let soft = [50.0, 50.0, 50.0, 20.0, 50.0, 40.0, 50.0];
        let w = allocate_table_cols(&natural, &header, &[0.0; 7], 200.0, 10.0);
        let total: f32 = w.iter().sum();
        assert!((total - 200.0).abs() < 0.01, "Σ列宽 = avail：{w:?}");
        for (i, wi) in w.iter().enumerate() {
            assert!(*wi >= header[i] - 0.01, "列 {i} 不低于表头宽：{w:?}");
            assert!(*wi <= soft[i] + 0.01, "两档兜底不超过 soft：{w:?}");
        }
        assert!((w[3] - 20.0).abs() < 0.01, "无缺口列保持表头宽：{w:?}");
    }

    #[test]
    fn allocate_table_cols_extreme_narrow_scales_hard() {
        // 非均匀表头 Σhard(120) > avail(60)：按 hard 等比缩放得 [5,10,15,5,10,5,10]，
        // 与「等分 avail/cols」区分（后者全为 8.57）。
        let natural = [160.0, 100.0, 300.0, 20.0, 50.0, 40.0, 400.0];
        let header = [10.0, 20.0, 30.0, 10.0, 20.0, 10.0, 20.0];
        let w = allocate_table_cols(&natural, &header, &[0.0; 7], 60.0, 10.0);
        let expect = [5.0, 10.0, 15.0, 5.0, 10.0, 5.0, 10.0];
        for (i, wi) in w.iter().enumerate() {
            assert!((wi - expect[i]).abs() < 0.01, "极端分支按 hard 等比：{w:?}");
        }
        let total: f32 = w.iter().sum();
        assert!((total - 60.0).abs() < 0.01, "Σ列宽 = avail：{w:?}");
        // 极小 avail：.max(1.0) 兜底，每列 ≥1（此时总量允许略超 avail）。
        let w = allocate_table_cols(&[10.0, 10.0], &[10.0, 10.0], &[0.0, 0.0], 1.5, 10.0);
        assert!(w.iter().all(|wi| *wi >= 1.0), "列宽不得 <1：{w:?}");
    }

    #[test]
    fn allocate_table_cols_token_floor_widens_date_column() {
        // 贴近截图实测（text_size 16 → T=80、token_cap=96）：
        // 日期词块 90px > T，列下限抬到 90；短列仍保自然宽；CJK 列 token 16 不抬底。
        let natural = [139.0, 160.0, 380.0, 32.0, 60.0, 64.0, 314.0];
        let header = [32.0; 7];
        let tokens = [90.0, 16.0, 16.0, 16.0, 60.0, 16.0, 198.0];
        let w = allocate_table_cols(&natural, &header, &tokens, 563.0, 16.0);
        let total: f32 = w.iter().sum();
        assert!((total - 563.0).abs() < 0.01, "Σ列宽 = avail：{w:?}");
        assert!(w[0] >= 90.0 - 0.01, "日期列拿到词块宽 ≥90：{w:?}");
        assert!(w[1] >= 80.0 - 0.01, "CJK 店铺列保 T=80 不高抬：{w:?}");
        assert!((w[3] - 32.0).abs() < 0.01, "数量保自然宽：{w:?}");
        assert!((w[4] - 60.0).abs() < 0.01, "实付保自然宽：{w:?}");
        assert!((w[5] - 64.0).abs() < 0.01, "状态保自然宽：{w:?}");
        // token 封顶 96：来源 token 198 只抬到 96 左右，不吞掉整张表。
        assert!(w[6] >= 96.0 - 0.01 && w[6] < 120.0, "长 token 封顶：{w:?}");
    }

    /// `longest_token_width` 与 `break_runs_words` 同一词块口径：ASCII 可见
    /// 字符（含 ¥/×，开括号除外）连续成块且跨样式不重置；CJK/空白/换行不累计。
    #[test]
    fn longest_token_width_uses_word_units() {
        let mut measure = |_ch: char, _style: TextStyle| 10.0f32;
        let mut ctx = Ctx {
            styles: vec![
                TextStyle::BODY,
                TextStyle {
                    bold: true,
                    ..TextStyle::BODY
                },
            ],
            link_urls: Vec::new(),
            measure: &mut measure,
        };
        let runs = vec![
            (1usize, "2026".to_string()),
            (0usize, "-12-19 订单".to_string()),
        ];
        assert!(
            (longest_token_width(&runs, &mut ctx) - 100.0).abs() < 0.01,
            "跨样式 ASCII 词块不重置"
        );
        let runs = vec![(0usize, "2026-12-19\t8:23\nx".to_string())];
        assert!(
            (longest_token_width(&runs, &mut ctx) - 100.0).abs() < 0.01,
            "空白/换行重置词块"
        );
        let runs = vec![(0usize, "甲乙丙（丁戊） ¥401.35".to_string())];
        assert!(
            (longest_token_width(&runs, &mut ctx) - 70.0).abs() < 0.01,
            "CJK 逐字可断，只认 ¥401.35 词块"
        );
        assert_eq!(longest_token_width(&[], &mut ctx), 0.0);
        let runs = vec![(0usize, "   ".to_string())];
        assert_eq!(longest_token_width(&runs, &mut ctx), 0.0);
    }

    /// 端到端接线：两个长列都有缺口时，`render_table → longest_token_width →
    /// allocate_table_cols` 的词块保底必须改变最终列宽（token_w 置零则首列 79.1）。
    #[test]
    fn table_token_floor_wiring_changes_column_width() {
        let long_cjk = "甲".repeat(30);
        let src = format!("| 日期 | 长 |\n| --- | --- |\n| 订 2026-12-19 08:23 | {long_cjk} |");
        let doc = parse_markdown(&src);
        // fixed 10px/字符，text_size 10 → T=50、token_cap=60；max_width 174：
        // tight → pad 6、avail 150；soft=[60,50]，缺口 [120,250] → 首列 72.97（槽 84.97）。
        let out = render_markdown(&doc, metrics(), 174.0, &mut fixed);
        let table = out
            .blocks
            .iter()
            .find(|b| b.kind == BlockKind::Table)
            .unwrap();
        let slot0 = table.table_cols[0];
        assert!(
            (slot0 - 84.97).abs() < 0.1,
            "词块保底应让首列槽宽 ≈84.97（无 token_w 为 79.1）：{slot0}"
        );
    }

    /// 紧预算判定边界：`sum + 20×cols == budget` 仍用宽裕 pad 10；越界 1px 降 6。
    #[test]
    fn table_padding_shrinks_only_when_compression_needed() {
        let src = "| 甲 | 乙 |\n| --- | --- |\n| 甲甲甲甲甲 | 乙乙乙乙乙 |";
        let doc = parse_markdown(src);
        // natural=[50,50]、sum=100、20×cols=40 → 边界 budget=140。
        let exact = render_markdown(&doc, metrics(), 140.0, &mut fixed);
        let t_exact = exact
            .blocks
            .iter()
            .find(|b| b.kind == BlockKind::Table)
            .unwrap();
        assert!(
            (t_exact.table_cols[0] - 70.0).abs() < 0.01,
            "等值边界应保持 pad 10（槽 70）：{}",
            t_exact.table_cols[0]
        );
        let tight = render_markdown(&doc, metrics(), 139.0, &mut fixed);
        let t_tight = tight
            .blocks
            .iter()
            .find(|b| b.kind == BlockKind::Table)
            .unwrap();
        assert!(
            (t_tight.table_cols[0] - 69.5).abs() < 0.01,
            "紧 1px 应降 pad 6（槽 69.5）：{}",
            t_tight.table_cols[0]
        );
    }

    #[test]
    fn table_short_columns_keep_natural_width() {
        // 端到端：7 列表在 600 宽下短列不压缩，表头/状态/实付各自单行。
        let src = "| 日期 | 店铺 | 商品 | 数量 | 实付 | 状态 | 来源 |\n\
| --- | --- | --- | --- | --- | --- | --- |\n\
| 2026-12-19 08:23 | 中山宝纪脆皖鱼经营部 | 甲甲甲甲甲甲甲甲甲甲甲甲甲甲甲甲甲甲甲甲甲甲甲甲甲甲甲甲甲甲 | 1 | 40.35 | 等待收货 | aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa |";
        let doc = parse_markdown(src);
        let out = render_markdown(&doc, metrics(), 600.0, &mut fixed);
        let table = out
            .blocks
            .iter()
            .find(|b| b.kind == BlockKind::Table)
            .unwrap();
        let width = table.lines[0].width;
        assert!((width - 600.0).abs() < 0.01, "表格铺满可用宽：{width}");
        assert!(
            table.lines.iter().all(|l| l.width <= 600.0 + 0.01),
            "正文各行也不得超预算"
        );
        // 紧预算水平 pad 收到 6（槽 = 内容 + 12）：数量 32、实付 62、状态 52。
        let slot =
            |i: usize| table.table_cols[i] - if i == 0 { 0.0 } else { table.table_cols[i - 1] };
        assert!(
            (slot(3) - 32.0).abs() < 0.01,
            "数量列槽宽含 pad：{}",
            slot(3)
        );
        assert!(
            (slot(4) - 62.0).abs() < 0.01,
            "实付列槽宽含 pad：{}",
            slot(4)
        );
        assert!(
            (slot(5) - 52.0).abs() < 0.01,
            "状态列槽宽含 pad：{}",
            slot(5)
        );
        let joined = |line: &RenderLine| -> String {
            line.spans
                .iter()
                .map(|s| s.text.as_str())
                .collect::<Vec<_>>()
                .concat()
        };
        let all = table.lines.iter().map(joined).collect::<Vec<_>>();
        assert!(
            all.iter().any(|t| t == "日期店铺商品数量实付状态来源"),
            "表头应各自单行：{all:?}"
        );
        assert!(
            all.iter()
                .any(|t| t.contains("40.35") && t.contains("等待收货")),
            "实付/状态应同处一行且完整：{all:?}"
        );
    }

    #[test]
    fn table_cells_wrap_words_at_boundaries() {
        // max_width 144（pad 收紧 6 → 日期列宽 110，fixed 10px/字符）+ 前缀 "订"：
        // 逐字符贪心会把首行塞成「订 2026-12-1」，词块换行应拆成 订 / 2026-12-19 / 08:23。
        let src = "| 日期 | 值 |\n| --- | --- |\n| 订 2026-12-19 08:23 |  |";
        let doc = parse_markdown(src);
        let out = render_markdown(&doc, metrics(), 144.0, &mut fixed);
        let table = out
            .blocks
            .iter()
            .find(|b| b.kind == BlockKind::Table)
            .unwrap();
        let joined: Vec<String> = table
            .lines
            .iter()
            .map(|l| l.spans.iter().map(|s| s.text.as_str()).collect::<String>())
            .collect();
        assert_eq!(
            joined,
            vec!["日期值", "订", "2026-12-19", "08:23"],
            "日期词块应在空格处断行、断点空白不入行首/行尾：{joined:?}"
        );

        // max_width 119（日期列宽 85）："¥401.35" 整块换行，不拆数字。
        let src = "| 项 | 值 |\n| --- | --- |\n| AB ¥401.35 |  |";
        let doc = parse_markdown(src);
        let out = render_markdown(&doc, metrics(), 119.0, &mut fixed);
        let table = out
            .blocks
            .iter()
            .find(|b| b.kind == BlockKind::Table)
            .unwrap();
        let joined: Vec<String> = table
            .lines
            .iter()
            .map(|l| l.spans.iter().map(|s| s.text.as_str()).collect::<String>())
            .collect();
        assert_eq!(
            joined,
            vec!["项值", "AB", "¥401.35"],
            "金额词块应整块换行：{joined:?}"
        );
        assert!(
            table.lines.iter().all(|l| l.width <= 119.0 + 0.01),
            "行宽不得超预算"
        );
    }

    /// 端到端混合样式：词块跨粗体段折行后 `RenderSpan` 文本与样式不丢不错位。
    #[test]
    fn table_cells_wrap_mixed_style_token_keeps_style() {
        let src = "| 项 | 值 |\n| --- | --- |\n| **2026**-12-19 订单 |  |";
        let doc = parse_markdown(src);
        let out = render_markdown(&doc, metrics(), 144.0, &mut fixed);
        let table = out
            .blocks
            .iter()
            .find(|b| b.kind == BlockKind::Table)
            .unwrap();
        let joined: Vec<String> = table
            .lines
            .iter()
            .map(|l| l.spans.iter().map(|s| s.text.as_str()).collect::<String>())
            .collect();
        assert_eq!(joined, vec!["项值", "2026-12-19", "订单"]);
        let line = table
            .lines
            .iter()
            .find(|l| l.spans.iter().map(|s| s.text.as_str()).collect::<String>() == "2026-12-19")
            .expect("日期行");
        let parts: Vec<(&str, bool)> = line
            .spans
            .iter()
            .filter(|s| !s.text.is_empty())
            .map(|s| (s.text.as_str(), style_of(&out, s).bold))
            .collect();
        assert_eq!(parts, vec![("2026", true), ("-12-19", false)]);
    }

    #[test]
    fn table_cells_wrap_instead_of_truncating() {
        // 2026-12-08 条 3：列宽不够时单元格内折行，不再截断补 "..."。
        let doc = parse_markdown("| 头 | 头 |\n| --- | --- |\n| 甲甲甲甲甲甲甲甲 | 乙 |");
        let out = render_markdown(&doc, metrics(), 104.0, &mut fixed);
        let table = out
            .blocks
            .iter()
            .find(|b| b.kind == BlockKind::Table)
            .unwrap();
        assert_eq!(
            table.lines.len(),
            3,
            "长单元格占两行（表头一行 + 正文两行）"
        );
        assert!(table.lines.iter().all(|l| l.width <= 104.0 + 0.01));
        assert!(
            table
                .lines
                .iter()
                .flat_map(|l| l.spans.iter())
                .all(|s| !s.text.contains("...")),
            "不再出现省略号截断"
        );
    }

    #[test]
    fn table_cells_parse_inline_styles() {
        // 单元格行内语义与段落同源：`**粗**` 出加粗段，裸 `**` 不上屏
        // （2026-12-07 条 6：表格里 `**上场人数**` 显示成字面星号）。
        let doc = parse_markdown("| 头 |\n| --- |\n| **粗**和`码` |");
        let out = render_markdown(&doc, metrics(), 400.0, &mut fixed);
        let table = out
            .blocks
            .iter()
            .find(|b| b.kind == BlockKind::Table)
            .unwrap();
        let row = &table.lines[1];
        let texts: Vec<&str> = row
            .spans
            .iter()
            .map(|s| s.text.as_str())
            .filter(|t| !t.is_empty())
            .collect();
        assert_eq!(texts, vec!["粗", "和", "码"]);
        let content: Vec<usize> = row
            .spans
            .iter()
            .enumerate()
            .filter(|(_, s)| !s.text.is_empty())
            .map(|(i, _)| i)
            .collect();
        assert!(style_of(&out, &row.spans[content[0]]).bold);
        assert!(style_of(&out, &row.spans[content[2]]).mono);
    }

    #[test]
    fn table_columns_carry_separator_offsets() {
        // 列槽界 = 累计槽宽（组件已改横向分隔线，此元数据保留供列线/调试）。
        let doc = parse_markdown("| 甲 | 乙 |\n| --- | --- |\n| 1 | 2 |");
        let out = render_markdown(&doc, metrics(), 400.0, &mut fixed);
        let table = out
            .blocks
            .iter()
            .find(|b| b.kind == BlockKind::Table)
            .unwrap();
        // 自然宽 10/10，内边距各 10：富余按比例铺满 → 两槽各 200。
        assert_eq!(table.table_cols, vec![200.0]);
        assert!((table.lines[0].width - 400.0).abs() < 0.01);
    }

    #[test]
    fn narrow_cells_never_overflow_column_budget() {
        // 2026-12-08 条 3：极窄窗口下内边距自适应收窄、单元格逐字折行，
        // span 宽非负、行宽不溢出预算（旧截断写法曾在窄列产出负垫宽）。
        let doc = parse_markdown("| 头 | 头 |\n| --- | --- |\n| **甲甲甲**乙乙 | 乙 |");
        let out = render_markdown(&doc, metrics(), 60.0, &mut fixed);
        let table = out
            .blocks
            .iter()
            .find(|b| b.kind == BlockKind::Table)
            .unwrap();
        for line in &table.lines {
            for span in &line.spans {
                assert!(span.width >= 0.0, "span 宽不得为负：{:?}", span);
            }
            assert!(
                line.width <= 60.0 + 0.01,
                "行宽不得溢出排版预算：{}",
                line.width
            );
        }
    }

    #[test]
    fn any_truncation_point_never_panics() {
        // 流式半截输入：任意截断点 parse + render 不 panic（含零宽/极窄排版）。
        let samples = [
            "段落\n\n```rust\n半截代码",
            "|甲 | 乙 |\n| --- | --- |\n| 1 |",
            "- 甲\n  - 乙\n\n> 引\n\n**粗*斜*`码`",
            "# 标 ##\n\n甲 \n乙\n\n---",
        ];
        for s in samples {
            for end in 1..=s.chars().count() {
                let prefix: String = s.chars().take(end).collect();
                let doc = parse_markdown(&prefix);
                for width in [0.0f32, 1.0, 37.0, 400.0] {
                    render_markdown(&doc, metrics(), width, &mut fixed);
                }
            }
        }
    }
}
