//! @author 十四叔
//! @date 2026/12/05
//! markdown 排版引擎：AST → 样式段行块（纯逻辑零 GPU）。
//!
//! 产物自持文本（`RenderSpan.text`），调用方（widget）拿样式表映射 `Theme`
//! 颜色后逐段绘制。排版度量（字号/行高/间距）按 `Metrics` 与字号倍率折算，
//! 不含任何颜色值。列表续行以空文本占位段对齐悬挂缩进。

use crate::markdown::parse::{Block, Document, Inline};
use crate::text::break_runs;

/// 文本样式槽位：语义描述（字号倍率/粗斜/等宽/链接），颜色由调用方经 `Theme` 解析。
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
}

impl TextStyle {
    /// 正文。
    pub const BODY: TextStyle = TextStyle {
        size: 1.0,
        bold: false,
        italic: false,
        mono: false,
        link: false,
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
}

/// 一行样式段。
#[derive(Debug, Clone, PartialEq)]
pub struct RenderLine {
    /// 行内样式段（自左向右拼接）。
    pub spans: Vec<RenderSpan>,
    /// 行像素宽。
    pub width: f32,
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
}

/// 标题字号倍率（h1–h6）。
const HEADING_SIZES: [f32; 6] = [1.9, 1.55, 1.32, 1.18, 1.08, 1.0];
/// 列表项悬挂标记（无序）；现役字体缺 `•` 字形（见记忆），用 `●`。
const BULLET: &str = "● ";
/// 块间距倍率（× 行高）：标题/段落/分割线/列表项。
const GAP_HEADING: f32 = 1.0;
const GAP_PARAGRAPH: f32 = 0.5;
const GAP_RULE: f32 = 0.75;
const GAP_LIST_ITEM: f32 = 0.25;
/// 引用内文缩进倍率（× 正文字号）。
const QUOTE_INDENT: f32 = 1.5;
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
    render_blocks(&doc.blocks, 0.0, metrics, max_width, &mut ctx, &mut blocks);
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
                };
                let idx = ctx.style(base);
                let lines = wrap(inlines, base, idx, indent, max_width, ctx);
                out.push(RenderBlock {
                    kind: BlockKind::Heading(*level),
                    indent,
                    gap_before: GAP_HEADING * metrics.line_height,
                    line_height: metrics.line_height * size,
                    lines,
                });
            }
            Block::Paragraph(inlines) => {
                let idx = ctx.style(TextStyle::BODY);
                let lines = wrap(inlines, TextStyle::BODY, idx, indent, max_width, ctx);
                out.push(RenderBlock {
                    kind: BlockKind::Paragraph,
                    indent,
                    gap_before: GAP_PARAGRAPH * metrics.line_height,
                    line_height: metrics.line_height,
                    lines,
                });
            }
            Block::Rule => {
                out.push(RenderBlock {
                    kind: BlockKind::Rule,
                    indent,
                    gap_before: GAP_RULE * metrics.line_height,
                    line_height: metrics.line_height,
                    lines: Vec::new(),
                });
            }
            Block::Quote(inner) => {
                render_blocks(
                    inner,
                    indent + QUOTE_INDENT * metrics.text_size,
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
                for (n, item) in items.iter().enumerate() {
                    let marker = if *ordered {
                        format!("{}. ", start + n as u64)
                    } else {
                        BULLET.to_string()
                    };
                    let body = ctx.style(TextStyle::BODY);
                    let marker_w = ctx.width_of(&marker, TextStyle::BODY);
                    let mut lines: Vec<RenderLine> = Vec::new();
                    for part in &item.blocks {
                        if let Block::Paragraph(inlines) = part {
                            let sub = wrap(
                                inlines,
                                TextStyle::BODY,
                                body,
                                indent,
                                max_width - marker_w,
                                ctx,
                            );
                            for (li, line) in sub.into_iter().enumerate() {
                                if li == 0 && lines.is_empty() {
                                    let mut spans = vec![RenderSpan {
                                        text: marker.clone(),
                                        style: body,
                                        width: marker_w,
                                    }];
                                    spans.extend(line.spans);
                                    lines.push(RenderLine {
                                        spans,
                                        width: line.width + marker_w,
                                    });
                                } else {
                                    let mut spans = vec![RenderSpan {
                                        text: String::new(),
                                        style: body,
                                        width: marker_w,
                                    }];
                                    spans.extend(line.spans);
                                    lines.push(RenderLine {
                                        spans,
                                        width: line.width + marker_w,
                                    });
                                }
                            }
                        }
                    }
                    if lines.is_empty() {
                        lines.push(RenderLine {
                            spans: vec![RenderSpan {
                                text: marker.clone(),
                                style: body,
                                width: marker_w,
                            }],
                            width: marker_w,
                        });
                    }
                    out.push(RenderBlock {
                        kind: BlockKind::ListItem,
                        indent,
                        gap_before: GAP_LIST_ITEM * metrics.line_height,
                        line_height: metrics.line_height,
                        lines,
                    });
                    // 嵌套块（嵌套列表/引用等）加深缩进递归。
                    for part in &item.blocks {
                        if !matches!(part, Block::Paragraph(_)) {
                            render_blocks(
                                std::slice::from_ref(part),
                                indent + ITEM_INDENT * metrics.text_size,
                                metrics,
                                max_width,
                                ctx,
                                out,
                            );
                        }
                    }
                }
            }
            Block::CodeBlock { lang: _, code } => {
                // MD-3 补底色/着色；本期先等宽行排布。
                let mono = TextStyle {
                    mono: true,
                    ..TextStyle::BODY
                };
                let idx = ctx.style(mono);
                let mut lines = Vec::new();
                for raw in code.split('\n') {
                    let runs = vec![(idx, raw.to_string())];
                    lines.extend(wrap_runs(&runs, mono, indent, max_width, ctx));
                }
                out.push(RenderBlock {
                    kind: BlockKind::Code,
                    indent,
                    gap_before: GAP_PARAGRAPH * metrics.line_height,
                    line_height: metrics.line_height,
                    lines,
                });
            }
            Block::Table {
                header: _,
                aligns: _,
                rows: _,
            } => {
                // MD-3 补网格；本期空占位（不 panic、不出内容）。
                out.push(RenderBlock {
                    kind: BlockKind::Table,
                    indent,
                    gap_before: GAP_PARAGRAPH * metrics.line_height,
                    line_height: metrics.line_height,
                    lines: Vec::new(),
                });
            }
        }
    }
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
    wrap_runs(&runs, base, indent, max_width, ctx)
}

/// 换行并把全局字符区间回填为段文本。
fn wrap_runs(
    runs: &[(usize, String)],
    _base: TextStyle,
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

    fn span(text: &str, width: f32) -> RenderSpan {
        RenderSpan {
            text: text.to_string(),
            style: 0,
            width,
        }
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
    fn list_markers_nesting_wrap_and_padding() {
        let doc = parse_markdown("- 甲\n- 乙\n  乙续\n  - 乙内");
        let out = render_markdown(&doc, metrics(), 400.0, &mut fixed);
        let items: Vec<&RenderBlock> = out
            .blocks
            .iter()
            .filter(|b| b.kind == BlockKind::ListItem)
            .collect();
        assert_eq!(items.len(), 3);
        // 首项：标记 + 正文。
        let texts: Vec<&str> = items[0].lines[0]
            .spans
            .iter()
            .map(|s| s.text.as_str())
            .collect();
        assert_eq!(texts, vec!["● ", "甲"]);
        assert_eq!(items[0].lines[0].spans[0].width, 20.0);
        // 次项：软换行断行，续行带同宽 padding 占位段。
        assert_eq!(items[1].lines.len(), 2);
        let cont = &items[1].lines[1].spans;
        assert_eq!(cont[0].text, "");
        assert_eq!(cont[0].width, 20.0);
        assert_eq!(cont[1].text, "乙续");
        // 嵌套项：缩进 2× 字号。
        assert_eq!(items[2].indent, 20.0);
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
        assert_eq!(item.lines[0].spans[0].text, "3. ");
        assert_eq!(item.lines[0].spans[0].width, 30.0);
        let quote = out
            .blocks
            .iter()
            .find(|b| b.kind == BlockKind::Paragraph)
            .unwrap();
        assert_eq!(quote.indent, 15.0);
    }

    #[test]
    fn wrap_budget_subtracts_indent_and_marker() {
        // 可用 50 = 标记 20 + 正文 30 → 每行 3 字，8 字折 3 行；续行悬挂对齐。
        let doc = parse_markdown("- 甲甲甲甲甲甲甲甲");
        let out = render_markdown(&doc, metrics(), 50.0, &mut fixed);
        let item = &out.blocks[0];
        assert_eq!(item.lines.len(), 3);
        assert_eq!(item.lines[0].spans.len(), 2);
        assert_eq!(item.lines[0].spans[1].text, "甲甲甲");
        assert_eq!(item.lines[1].spans[0].text, "");
        assert_eq!(item.lines[1].spans[1].text, "甲甲甲");
        assert_eq!(item.lines[2].spans[1].text, "甲甲");
        assert_eq!(item.lines[0].width, 50.0);
    }
}
