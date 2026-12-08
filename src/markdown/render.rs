//! @author 十四叔
//! @date 2026/12/05
//! markdown 排版引擎：AST → 样式段行块（纯逻辑零 GPU）。
//!
//! 产物自持文本（`RenderSpan.text`），调用方（widget）拿样式表映射 `Theme`
//! 颜色后逐段绘制。排版度量（字号/行高/间距）按 `Metrics` 与字号倍率折算，
//! 不含任何颜色值。列表续行以空文本占位段对齐悬挂缩进。

use crate::markdown::highlight::{TokenClass, highlight};
use crate::markdown::parse::{Block, Document, Inline};
use crate::text::break_runs;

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
    /// 链接（调用方着色用）。
    pub link: bool,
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
        link: false,
        class: TokenClass::Plain,
    };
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

/// 排版产物：一份文档的块序列 + 样式表。
#[derive(Debug, Clone, PartialEq)]
pub struct RenderDoc {
    /// 样式表（span 的 `style` 为下标）。
    pub styles: Vec<TextStyle>,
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
    /// 表格列分隔线相对块左缘的 x 偏移（仅 Table 块非空；组件画竖线用）。
    pub table_cols: Vec<f32>,
    /// 代码块原文（仅 Code 块非空）：折行只动 lines，复制取这份**未折行**
    /// 原文（从 lines 拼回会被 wrap 点劈出假换行，2026-12-08 review 抓获）。
    pub code_text: String,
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
            code_text: String::new(),
        }
    }

    /// 表格列分隔线偏移（仅 Table 块用）。
    fn with_table_cols(mut self, table_cols: Vec<f32>) -> Self {
        self.table_cols = table_cols;
        self
    }

    /// 代码块未折行原文（仅 Code 块用）。
    fn with_code_text(mut self, code_text: String) -> Self {
        self.code_text = code_text;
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
    let mut ctx = Ctx {
        styles: Vec::new(),
        measure,
    };
    let mut blocks = Vec::new();
    render_blocks(
        &doc.blocks,
        0.0,
        0,
        metrics,
        max_width,
        &mut ctx,
        &mut blocks,
    );
    RenderDoc {
        styles: ctx.styles,
        blocks,
    }
}

/// 排版上下文：样式表 interning + 测量回调。
struct Ctx<'a> {
    styles: Vec<TextStyle>,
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

    /// 文本像素宽。
    fn width_of(&mut self, text: &str, style: TextStyle) -> f32 {
        text.chars().map(|ch| (self.measure)(ch, style)).sum()
    }
}

/// 递归排版块序列；`indent` 为继承缩进（引用/嵌套列表）。
fn render_blocks(
    blocks: &[Block],
    indent: f32,
    list_level: usize,
    metrics: Metrics,
    max_width: f32,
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
                    link: false,
                    class: TokenClass::Plain,
                };
                let idx = ctx.style(base);
                let lines = wrap(inlines, base, idx, indent, max_width, ctx);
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
                let lines = wrap(inlines, TextStyle::BODY, idx, indent, max_width, ctx);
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
                    max_width,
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
                    // 无序标记是矢量圆点（不含字形），advance 只留 1× 字号——
                    // 原来按 "● " 字宽算 2× 字号，圆点与正文之间的空隙过大
                    // （2026-12-07 用户实拍）。
                    // 有序标记同理：`N.` 后不再带空格字符（CJK 字体空格全宽
                    // ≈1×字号），改固定 0.3×字号标点间隙（2026-12-07 条 15）。
                    let marker_w = if *ordered {
                        ctx.width_of(&marker, TextStyle::BODY) + metrics.text_size * 0.3
                    } else {
                        metrics.text_size
                    };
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
                                max_width - marker_w,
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
                                max_width,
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
            Block::CodeBlock { lang: _, code } => {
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
                let lines = wrap_runs(&runs, indent, max_width - 2.0 * CODE_TEXT_PAD_X, ctx);
                out.push(
                    RenderBlock::new(
                        BlockKind::Code,
                        indent,
                        GAP_PARAGRAPH * metrics.line_height,
                        metrics.line_height,
                        lines,
                    )
                    .with_code_text(code.clone()),
                );
            }
            Block::Table {
                header,
                aligns: _,
                rows,
            } => {
                out.push(render_table(header, rows, indent, metrics, max_width, ctx));
            }
        }
    }
}

/// 表格块排版：单元格行内解析 → 列宽自适应/截断 → 网格元数据。
///
/// 单元格过行内解析（`**粗体**`/`*斜*`/`` `码` `` 随正文语义——裸标记不再
/// 上屏，2026-12-07 条 6）；表头整格加粗为基底。列宽按渲染后宽度自适应，
/// 放不下逐段截断补 `...`，列间沟槽 2 空格；列分隔线偏移进 `table_cols`，
/// 网格线由组件绘制。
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
    let gutter = ctx.width_of("  ", body);
    let cols = header.len();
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
    let mut col_w = vec![0.0f32; cols];
    for row in &cells {
        for (ci, runs) in row.iter().enumerate().take(cols) {
            col_w[ci] = col_w[ci].max(runs_width(runs, ctx));
        }
    }
    let budget = (max_width - indent).max(0.0);
    let total: f32 = col_w.iter().sum::<f32>() + gutter * cols.saturating_sub(1) as f32;
    if total > budget && cols > 0 {
        let per = ((budget - gutter * cols.saturating_sub(1) as f32) / cols as f32).max(0.0);
        for w in &mut col_w {
            *w = (*w).min(per);
        }
    }
    // 列分隔线相对偏移：列内容右缘 + 半沟槽。
    let mut table_cols = Vec::new();
    let mut acc = 0.0f32;
    for (ci, w) in col_w.iter().enumerate() {
        acc += w;
        if ci + 1 < cols {
            table_cols.push(acc + gutter * 0.5);
            acc += gutter;
        }
    }
    let mut lines = Vec::new();
    for row in &mut cells {
        let mut spans = Vec::new();
        let mut width = 0.0f32;
        for (ci, &max_w) in col_w.iter().enumerate() {
            let mut fallback = Vec::new();
            let runs = row.get_mut(ci).unwrap_or(&mut fallback);
            let w = truncate_runs(runs, max_w, ctx);
            for (style, text) in runs.iter() {
                let st = ctx.styles[*style];
                let run_w = ctx.width_of(text, st);
                spans.push(RenderSpan {
                    text: text.clone(),
                    style: *style,
                    width: run_w,
                    bullet: false,
                });
            }
            width += w;
            if ci + 1 < cols {
                let pad = max_w - w + gutter;
                spans.push(RenderSpan {
                    text: String::new(),
                    style: body_idx,
                    width: pad,
                    bullet: false,
                });
                width += pad;
            }
        }
        lines.push(RenderLine { spans, width });
    }
    RenderBlock::new(
        BlockKind::Table,
        indent,
        GAP_PARAGRAPH * metrics.line_height,
        metrics.line_height,
        lines,
    )
    .with_table_cols(table_cols)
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
    let concat: String = runs.iter().map(|(_, t)| t.as_str()).collect();
    let refs: Vec<(usize, &str)> = runs.iter().map(|(s, t)| (*s, t.as_str())).collect();
    let styles = ctx.styles.clone();
    let raw = break_runs(&refs, (max_width - indent).max(0.0), &mut |ch, s| {
        (ctx.measure)(ch, styles[s])
    });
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
            Inline::Link { label, href: _ } => {
                let s = TextStyle { link: true, ..base };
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

/// runs 渲染总宽。
fn runs_width(runs: &[(usize, String)], ctx: &mut Ctx) -> f32 {
    runs.iter()
        .map(|(s, t)| {
            let st = ctx.styles[*s];
            ctx.width_of(t, st)
        })
        .sum()
}

/// 单元格 runs 截断到 `max_w`：放不下的段逐字符裁剪并补 `...`（ASCII 省略号，
/// 字形安全），其后各段丢弃。返回截断后总宽。
fn truncate_runs(runs: &mut Vec<(usize, String)>, max_w: f32, ctx: &mut Ctx) -> f32 {
    if max_w <= 0.0 {
        runs.clear();
        return 0.0;
    }
    let mut acc = 0.0f32;
    for i in 0..runs.len() {
        let (style, text) = runs[i].clone();
        let st = ctx.styles[style];
        let w = ctx.width_of(&text, st);
        if acc + w <= max_w {
            acc += w;
            continue;
        }
        // 本段放不下：裁剪补 `...` 后截尾。**尾宽必 ≤ 剩余预算**（2026-12-08
        // review 抓获的实锤 bug）：旧写法在省略号都放不下时仍塞整串 `...`，
        // 尾段超宽 → 调用方垫段算出负宽、列线穿字。极端窄列逐点收 `.`。
        let remain = max_w - acc;
        let ell_w = ctx.width_of("...", st);
        let mut tail = String::new();
        if ell_w <= remain {
            let mut cut = String::new();
            for ch in text.chars() {
                let mut next = cut.clone();
                next.push(ch);
                if ctx.width_of(&next, st) + ell_w > remain {
                    break;
                }
                cut = next;
            }
            tail = format!("{cut}...");
        } else {
            for _ in 0..3 {
                let mut next = tail.clone();
                next.push('.');
                if ctx.width_of(&next, st) > remain {
                    break;
                }
                tail = next;
            }
        }
        let tail_w = ctx.width_of(&tail, st);
        runs.truncate(i);
        if !tail.is_empty() {
            runs.push((style, tail));
        }
        return acc + tail_w;
    }
    acc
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
        assert_eq!(marker.width, 10.0, "圆点 advance = 1× 字号");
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
        assert_eq!(first[0].width, 10.0, "圆点 advance = 1× 字号");
        assert_eq!(first[1].text, "甲");
        // 次项：软换行断行，续行带同宽 padding 占位段（非 bullet）。
        assert_eq!(items[1].lines.len(), 2);
        let cont = &items[1].lines[1].spans;
        assert!(cont[0].text.is_empty() && !cont[0].bullet);
        assert_eq!(cont[0].width, 10.0);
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
        // 可用 50 = 列表缩进 10 + 圆点 advance 10 + 正文 30 → 每行 3 字，
        // 8 字折 3 行；续行悬挂对齐。
        let doc = parse_markdown("- 甲甲甲甲甲甲甲甲");
        let out = render_markdown(&doc, metrics(), 50.0, &mut fixed);
        let item = &out.blocks[0];
        assert_eq!(item.lines.len(), 3);
        assert_eq!(item.lines[0].spans.len(), 2);
        assert_eq!(item.lines[0].spans[1].text, "甲甲甲");
        assert_eq!(item.lines[1].spans[0].text, "");
        assert_eq!(item.lines[1].spans[1].text, "甲甲甲");
        assert_eq!(item.lines[2].spans[1].text, "甲甲");
        // 行宽 = 标记 10 + 正文 30（块缩进由绘制侧施加，不计入行宽）。
        assert_eq!(item.lines[0].width, 40.0);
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
    fn table_grid_alignment() {
        let doc = parse_markdown("| 甲 | 乙 |\n| --- | --- |\n| 长长长长长长 | 2 |");
        let out = render_markdown(&doc, metrics(), 400.0, &mut fixed);
        let table = out
            .blocks
            .iter()
            .find(|b| b.kind == BlockKind::Table)
            .unwrap();
        assert_eq!(table.lines.len(), 2);
        // 列边界对齐：两行第 1 列终点（含间距）一致。
        let boundary = |line: &RenderLine| line.spans[0].width + line.spans[1].width;
        assert_eq!(boundary(&table.lines[0]), boundary(&table.lines[1]));
        // 表头行加粗。
        assert!(style_of(&out, &table.lines[0].spans[0]).bold);
    }

    #[test]
    fn table_cells_truncate_with_ellipsis() {
        // 预算 104：自然宽 110 超出 → 列宽压到 42/10，长单元格截断补 "..."。
        let doc = parse_markdown("| 头 | 头 |\n| --- | --- |\n| 甲甲甲甲甲甲甲甲 | 乙 |");
        let out = render_markdown(&doc, metrics(), 104.0, &mut fixed);
        let table = out
            .blocks
            .iter()
            .find(|b| b.kind == BlockKind::Table)
            .unwrap();
        let cell = &table.lines[1].spans[0];
        assert_eq!(cell.text, "甲...");
        assert!((cell.width - 40.0).abs() < 0.01);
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
        let texts: Vec<&str> = row.spans.iter().map(|s| s.text.as_str()).collect();
        assert_eq!(texts, vec!["粗", "和", "码"]);
        assert!(style_of(&out, &row.spans[0]).bold);
        assert!(style_of(&out, &row.spans[2]).mono);
    }

    #[test]
    fn table_columns_carry_separator_offsets() {
        // 列分隔线偏移 = 列内容右缘 + 半沟槽（组件画竖线的唯一口径）。
        let doc = parse_markdown("| 甲 | 乙 |\n| --- | --- |\n| 1 | 2 |");
        let out = render_markdown(&doc, metrics(), 400.0, &mut fixed);
        let table = out
            .blocks
            .iter()
            .find(|b| b.kind == BlockKind::Table)
            .unwrap();
        // 列宽 10/10，沟槽 20：分隔线在 10 + 10 = 20。
        assert_eq!(table.table_cols, vec![20.0]);
    }

    #[test]
    fn truncated_cells_never_overflow_column_budget() {
        // 2026-12-08 review 抓获：多段单元格在「省略号都放不下」的窄列里截断，
        // 旧写法产出超宽尾段 → 垫段负宽、列线穿字。固定字宽 10：列预算 5
        // （max_width 30 = 5×2 + 沟槽 20），省略号宽 30 远超列预算。
        let doc = parse_markdown("| 头 | 头 |\n| --- | --- |\n| **甲甲甲**乙乙 | 乙 |");
        let out = render_markdown(&doc, metrics(), 30.0, &mut fixed);
        let table = out
            .blocks
            .iter()
            .find(|b| b.kind == BlockKind::Table)
            .unwrap();
        for line in &table.lines {
            for span in &line.spans {
                assert!(span.width >= 0.0, "span 宽不得为负：{:?}", span);
            }
            assert!(line.width <= 30.0, "行宽不得溢出排版预算：{}", line.width);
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
