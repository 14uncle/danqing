//! @author 十四叔
//! @date 2026/12/17
//! Markdown 源码分块：把超长单条消息切成可独立交给 `Markdown` 渲染的块
//! （SPEC-message-chunking-2026-12-17）。
//!
//! 纯逻辑零 UI：只做行扫描与字符预算打包，不碰 `TextBatch`、不解析字形。
//! 切分优先级（见 SPEC §0.4）：顶层块边界（空行）→ 超长围栏代码块按行补
//! 围栏拆（各段共享完整原代码 `full_code`）→ 超长表格拆行重复表头 → 超长
//! 列表按项拆 → 段落/行/字符边界硬切。不丢字符、不劈 UTF-8 码点。

use std::ops::Range;
use std::sync::Arc;

use super::parse::{
    Fence, has_unescaped_pipe, is_block_interrupt, is_rule, leading_spaces, list_marker,
    quote_line, table_start,
};

/// 一个可独立交给 `Markdown` 渲染的源码块。
#[derive(Debug, Clone, PartialEq)]
pub struct MarkdownChunk {
    /// 发给 `Markdown` 的源码（拆分围栏代码块/表格时已补围栏/表头）。
    pub text: String,
    /// 若本块是某个被拆围栏代码块的一段：该代码块完整原文（复制用）。
    /// 共享 `Arc` 避免 O(段数 × 代码长) 内存。
    pub full_code: Option<Arc<str>>,
    /// 本块在原始源码中的起始字节（未加工的顶层块/行拆块满足
    /// `text == source[src_start..next]`；流式追加时据此只重切尾块）。
    pub src_start: usize,
    /// 本块是否起于顶层块边界（外层贪心打包产物）。流式追加只允许尾块
    /// 增量重切落在此类块上——中途/行内硬拆块重切会把后缀当新文档解析。
    pub unit_start: bool,
}

/// 把 markdown 源码按字符预算切成若干可独立渲染的块。
///
/// 预算内（含空串、`max_chars == 0`、`chars <= max_chars`）返回恰好 1 块
/// 且 `text == source`；超预算按块边界/围栏/表格/列表/行/字符优先级切。
/// 不丢字符、不劈 UTF-8 码点（补围栏/表头的加工块除外）。
pub fn split_markdown_chunks(source: &str, max_chars: usize) -> Vec<MarkdownChunk> {
    if max_chars == 0 || source.chars().count() <= max_chars {
        return vec![MarkdownChunk {
            text: source.to_string(),
            full_code: None,
            src_start: 0,
            unit_start: true,
        }];
    }
    let lines = Lines::new(source);
    let units = scan_units(&lines);
    if units.is_empty() {
        return vec![MarkdownChunk {
            text: source.to_string(),
            full_code: None,
            src_start: 0,
            unit_start: true,
        }];
    }
    let mut out = Vec::new();
    let mut a = 0usize;
    while a < units.len() {
        let base = if a == 0 {
            source[..units[0].start_byte].chars().count()
        } else {
            0
        };
        let first_span = unit_span_chars(source, &units, a);
        if base + first_span > max_chars {
            // 单个单元自身超预算：按类型拆；前后空白预算内并入首/末块，
            // 装不下则独立拆成空白块（每块 ≤ 预算、不丢字符、src_start 准确）。
            let mut pieces = split_oversized(source, &lines, &units[a], max_chars);
            let span_end = if a + 1 < units.len() {
                units[a + 1].start_byte
            } else {
                source.len()
            };
            let lead = if a == 0 {
                &source[..units[a].start_byte]
            } else {
                ""
            };
            if !lead.is_empty() {
                let fits = pieces
                    .first()
                    .is_some_and(|p| lead.chars().count() + p.text.chars().count() <= max_chars);
                if fits {
                    let first = pieces.first_mut().expect("fits 蕴含非空");
                    first.text = format!("{lead}{}", first.text);
                    first.src_start = 0;
                } else {
                    out.extend(split_raw(source, 0, units[a].start_byte, max_chars));
                }
            }
            let trail = &source[units[a].end_byte..span_end];
            if !trail.is_empty() {
                let fits = pieces
                    .last()
                    .is_some_and(|p| p.text.chars().count() + trail.chars().count() <= max_chars);
                if fits {
                    pieces
                        .last_mut()
                        .expect("fits 蕴含非空")
                        .text
                        .push_str(trail);
                } else {
                    out.extend(pieces);
                    out.extend(split_raw(source, units[a].end_byte, span_end, max_chars));
                    a += 1;
                    continue;
                }
            }
            out.extend(pieces);
            a += 1;
            continue;
        }
        let mut cur_chars = base + first_span;
        let mut b = a + 1;
        while b < units.len() {
            let sc = unit_span_chars(source, &units, b);
            if cur_chars + sc > max_chars {
                break;
            }
            cur_chars += sc;
            b += 1;
        }
        let start_byte = if a == 0 { 0 } else { units[a].start_byte };
        let end_byte = if b < units.len() {
            units[b].start_byte
        } else {
            source.len()
        };
        out.push(MarkdownChunk {
            text: source[start_byte..end_byte].to_string(),
            full_code: None,
            src_start: start_byte,
            unit_start: true,
        });
        a = b;
    }
    out
}

/// 行表：`lines[i]` 为去换行行文，`starts[i]` 为该行字节起点，
/// `starts[n]` 为源码字节长（哨兵）。
struct Lines<'a> {
    lines: Vec<&'a str>,
    starts: Vec<usize>,
}

impl<'a> Lines<'a> {
    fn new(source: &'a str) -> Self {
        let mut starts = Vec::new();
        let mut pos = 0usize;
        for seg in source.split_inclusive('\n') {
            starts.push(pos);
            pos += seg.len();
        }
        starts.push(source.len());
        Self {
            lines: source.lines().collect(),
            starts,
        }
    }

    fn len(&self) -> usize {
        self.lines.len()
    }

    /// 第 `i` 行（含换行）的字节终点。
    fn line_end(&self, i: usize) -> usize {
        self.starts
            .get(i + 1)
            .copied()
            .unwrap_or(*self.starts.last().unwrap_or(&0))
    }
}

/// 顶层块单元种类（决定超预算时的拆法）。
enum UnitKind {
    /// 已闭合围栏代码块（行范围 `open_line..=close_line`）。
    Fence {
        fence: Fence,
        open_line: usize,
        code_start: usize,
        code_end: usize,
    },
    /// 表格（表头占 `start_line`、`start_line + 1` 两行，数据行 `rows`）。
    Table { rows: Range<usize> },
    /// 列表（顶层同缩进同类项起始行号）。
    List { item_lines: Vec<usize> },
    /// 段落/引用/标题/分割线/未闭合围栏等：按行/字符拆。
    Raw,
}

struct Unit {
    start_line: usize,
    start_byte: usize,
    end_byte: usize,
    kind: UnitKind,
}

/// 单元到下一单元起点（含块间空行）的切片字符数。
fn unit_span_chars(source: &str, units: &[Unit], k: usize) -> usize {
    let end = if k + 1 < units.len() {
        units[k + 1].start_byte
    } else {
        source.len()
    };
    source[units[k].start_byte..end].chars().count()
}

/// 扫描顶层块单元（镜像 `parse_blocks` 的块起止识别，只记录行/字节范围）。
fn scan_units(lines: &Lines<'_>) -> Vec<Unit> {
    let texts = &lines.lines;
    let n = texts.len();
    let mut units = Vec::new();
    let mut i = 0usize;
    while i < n {
        if texts[i].trim().is_empty() {
            i += 1;
            continue;
        }
        let start = i;
        let kind;
        // 分派顺序与 parse_blocks 一致：标题 → 围栏 → 分割线 → 表格 → 引用 → 列表 → 段落。
        if super::parse::atx_heading(texts[i]).is_some() {
            i += 1;
            kind = UnitKind::Raw;
        } else if let Some(fence) = Fence::open(texts[i]) {
            let open_line = i;
            i += 1;
            let mut closed = None;
            while i < n {
                if fence.closes(texts[i]) {
                    closed = Some(i);
                    i += 1;
                    break;
                }
                i += 1;
            }
            if let Some(close_line) = closed {
                kind = UnitKind::Fence {
                    fence,
                    open_line,
                    code_start: open_line + 1,
                    code_end: close_line,
                };
            } else {
                // 未闭合围栏：解析器整段按段落原文容错，这里吞到文末按行拆。
                kind = UnitKind::Raw;
                i = n;
            }
        } else if is_rule(texts[i]) {
            i += 1;
            kind = UnitKind::Raw;
        } else if table_start(texts, i).is_some() {
            i += 2;
            while i < n {
                let line = texts[i];
                if line.trim().is_empty() || !has_unescaped_pipe(line) || is_block_interrupt(line) {
                    break;
                }
                i += 1;
            }
            kind = UnitKind::Table { rows: start + 2..i };
        } else if quote_line(texts[i]).is_some() {
            while i < n && quote_line(texts[i]).is_some() {
                i += 1;
            }
            kind = UnitKind::Raw;
        } else if let Some(marker) = list_marker(texts[i]) {
            let indent = marker.indent;
            let ordered = marker.ordered;
            let mut item_lines = vec![i];
            i += 1;
            while i < n {
                if texts[i].trim().is_empty() {
                    let mut j = i;
                    while j < n && texts[j].trim().is_empty() {
                        j += 1;
                    }
                    let continues = j < n
                        && list_marker(texts[j])
                            .is_some_and(|m| m.indent == indent && m.ordered == ordered);
                    if continues {
                        i = j;
                        continue;
                    }
                    break;
                }
                if let Some(m) = list_marker(texts[i]) {
                    if m.indent == indent && m.ordered == ordered {
                        item_lines.push(i);
                        i += 1;
                        continue;
                    }
                    if m.indent >= indent + 2 {
                        i += 1;
                        continue;
                    }
                    break;
                }
                if leading_spaces(texts[i]) >= indent + 2 {
                    i += 1;
                    continue;
                }
                break;
            }
            kind = UnitKind::List { item_lines };
        } else {
            i += 1;
            while i < n
                && !texts[i].trim().is_empty()
                && !is_block_interrupt(texts[i])
                && table_start(texts, i).is_none()
            {
                i += 1;
            }
            kind = UnitKind::Raw;
        }
        let end_line = i.max(start + 1);
        units.push(Unit {
            start_line: start,
            start_byte: lines.starts[start],
            end_byte: lines.line_end(end_line - 1),
            kind,
        });
    }
    units
}

/// 单个超预算单元按类型拆成若干块。
fn split_oversized(
    source: &str,
    lines: &Lines<'_>,
    unit: &Unit,
    max_chars: usize,
) -> Vec<MarkdownChunk> {
    match &unit.kind {
        UnitKind::Fence { fence, .. } => split_fence(source, lines, unit, fence, max_chars),
        UnitKind::Table { rows } => split_table(source, lines, unit, rows.clone(), max_chars),
        UnitKind::List { item_lines } => split_list(source, lines, unit, item_lines, max_chars),
        UnitKind::Raw => split_raw(source, unit.start_byte, unit.end_byte, max_chars),
    }
}

/// 围栏代码块：按代码行拆，各段补围栏（保留原开围栏行/语言）并共享完整原代码。
fn split_fence(
    source: &str,
    lines: &Lines<'_>,
    unit: &Unit,
    fence: &Fence,
    max_chars: usize,
) -> Vec<MarkdownChunk> {
    let UnitKind::Fence {
        open_line,
        code_start,
        code_end,
        ..
    } = &unit.kind
    else {
        return split_raw(source, unit.start_byte, unit.end_byte, max_chars);
    };
    let (open_line, code_start, code_end) = (*open_line, *code_start, *code_end);
    let open_raw = lines.lines[open_line];
    let marker = fence.marker;
    let orig_overhead = open_raw.chars().count() + 1 + 1 + fence.len;
    if orig_overhead >= max_chars {
        // 开围栏行本身就把预算占满：退化按行/字符拆，避免补围栏块爆炸。
        return split_raw(source, unit.start_byte, unit.end_byte, max_chars);
    }
    let orig_budget = max_chars - orig_overhead;
    // 只有存在超原预算的代码行（会被字符拆分）才可能产出伪行；整行都装得下
    // 时不加长围栏，避免无谓增大开销、把可整行装下的代码行拆碎。
    let needs_split = lines.lines[code_start..code_end]
        .iter()
        .any(|l| l.chars().count() > orig_budget);
    // 围栏标记冲突：被拆的超长行里最长连续标记 run ≥ 开围栏长度时，字符拆分
    // 可能产出纯标记伪行提前闭合围栏 → 围栏加长到 run+1（保留语言）；任何
    // 纯标记伪行长度 ≤ run < 新长度，闭合不了。
    let mut max_run = 0usize;
    if needs_split {
        for line in &lines.lines[code_start..code_end] {
            let mut run = 0usize;
            for ch in line.chars() {
                if ch == marker {
                    run += 1;
                    max_run = max_run.max(run);
                } else {
                    run = 0;
                }
            }
        }
    }
    let fence_len = if needs_split && max_run >= fence.len {
        max_run + 1
    } else {
        fence.len
    };
    let indent_len = open_raw.len() - open_raw.trim_start().len();
    let open_trimmed = &open_raw[indent_len..];
    let marker_run = open_trimmed.chars().take_while(|c| *c == marker).count();
    let lang_suffix = &open_trimmed[open_trimmed
        .char_indices()
        .nth(marker_run)
        .map(|(i, _)| i)
        .unwrap_or(open_trimmed.len())..];
    let open_text = format!(
        "{}{}{}",
        &open_raw[..indent_len],
        std::iter::repeat_n(marker, fence_len).collect::<String>(),
        lang_suffix
    );
    // 闭围栏不还原文行的缩进/尾随空白（`Fence::closes` 语义等价，解析侧 trim）。
    let close_text: String = std::iter::repeat_n(marker, fence_len).collect();
    let full_code: Arc<str> = Arc::from(lines.lines[code_start..code_end].join("\n"));
    let overhead = open_text.chars().count() + 1 + 1 + close_text.chars().count();
    if overhead >= max_chars {
        // 开围栏行本身就把预算占满（或加长围栏后超预算）：退化按行/字符拆，
        // 避免补围栏块爆炸 / 伪代码块。
        return split_raw(source, unit.start_byte, unit.end_byte, max_chars);
    }
    let budget = max_chars - overhead;
    // 代码行展开（超预算单行按字符切成多个伪行，接缝处退化多一个换行）。
    let mut pieces: Vec<String> = Vec::new();
    for line in &lines.lines[code_start..code_end] {
        let cnt = line.chars().count();
        if cnt > budget {
            for seg in split_by_chars(line, budget) {
                pieces.push(seg.to_string());
            }
        } else {
            pieces.push((*line).to_string());
        }
    }
    if pieces.is_empty() {
        return vec![MarkdownChunk {
            text: format!("{open_text}\n{close_text}"),
            full_code: Some(full_code),
            src_start: unit.start_byte,
            unit_start: false,
        }];
    }
    let mut out = Vec::new();
    let mut cur: Vec<&str> = Vec::new();
    let mut cur_chars = 0usize;
    let flush = |out: &mut Vec<MarkdownChunk>, cur: &mut Vec<&str>, cur_chars: &mut usize| {
        if cur.is_empty() {
            return;
        }
        let body = cur.join("\n");
        out.push(MarkdownChunk {
            text: format!("{open_text}\n{body}\n{close_text}"),
            full_code: Some(Arc::clone(&full_code)),
            src_start: unit.start_byte,
            unit_start: false,
        });
        cur.clear();
        *cur_chars = 0;
    };
    for piece in &pieces {
        let c = piece.chars().count();
        let extra = if cur.is_empty() { c } else { c + 1 };
        if !cur.is_empty() && cur_chars + extra > budget {
            flush(&mut out, &mut cur, &mut cur_chars);
        }
        cur.push(piece.as_str());
        cur_chars += if cur.len() == 1 { c } else { c + 1 };
    }
    flush(&mut out, &mut cur, &mut cur_chars);
    out
}

/// 表格：按数据行拆，每段重复表头 + 分隔行。
fn split_table(
    source: &str,
    lines: &Lines<'_>,
    unit: &Unit,
    rows: Range<usize>,
    max_chars: usize,
) -> Vec<MarkdownChunk> {
    if rows.is_empty() || unit.start_line + 1 >= lines.len() {
        return split_raw(source, unit.start_byte, unit.end_byte, max_chars);
    }
    let header = lines.lines[unit.start_line];
    let delim = lines.lines[unit.start_line + 1];
    let overhead = header.chars().count() + 1 + delim.chars().count() + 1;
    if overhead >= max_chars {
        return split_raw(source, unit.start_byte, unit.end_byte, max_chars);
    }
    let budget = max_chars - overhead;
    // 超宽单行表格：按字符拆行会产出无 `|` 的伪行截断表格 → 整表退化按行/字符拆。
    if lines.lines[rows.clone()]
        .iter()
        .any(|l| l.chars().count() > budget)
    {
        return split_raw(source, unit.start_byte, unit.end_byte, max_chars);
    }
    let row_lines: Vec<&str> = lines.lines[rows].to_vec();
    let mut out = Vec::new();
    let flush = |out: &mut Vec<MarkdownChunk>, cur: &mut Vec<&str>, cur_chars: &mut usize| {
        if cur.is_empty() {
            return;
        }
        let body = cur.join("\n");
        out.push(MarkdownChunk {
            text: format!("{header}\n{delim}\n{body}"),
            full_code: None,
            src_start: unit.start_byte,
            unit_start: false,
        });
        cur.clear();
        *cur_chars = 0;
    };
    let mut cur: Vec<&str> = Vec::new();
    let mut cur_chars = 0usize;
    for &line in &row_lines {
        let c = line.chars().count();
        let extra = if cur.is_empty() { c } else { c + 1 };
        if !cur.is_empty() && cur_chars + extra > budget {
            flush(&mut out, &mut cur, &mut cur_chars);
        }
        cur.push(line);
        cur_chars += if cur.len() == 1 { c } else { c + 1 };
    }
    flush(&mut out, &mut cur, &mut cur_chars);
    if out.is_empty() {
        return split_raw(source, unit.start_byte, unit.end_byte, max_chars);
    }
    out
}

/// 列表：按顶层项边界拆（每项保留原标记行，有序列表编号自然延续）。
fn split_list(
    source: &str,
    lines: &Lines<'_>,
    unit: &Unit,
    item_lines: &[usize],
    max_chars: usize,
) -> Vec<MarkdownChunk> {
    if item_lines.len() < 2 {
        return split_raw(source, unit.start_byte, unit.end_byte, max_chars);
    }
    let mut spans: Vec<(usize, usize)> = Vec::with_capacity(item_lines.len());
    for (k, &line) in item_lines.iter().enumerate() {
        let start = lines.starts[line];
        let end = if k + 1 < item_lines.len() {
            lines.starts[item_lines[k + 1]]
        } else {
            unit.end_byte
        };
        if source[start..end].chars().count() > max_chars {
            // 单项超预算：整单元退化为按行/字符拆。
            return split_raw(source, unit.start_byte, unit.end_byte, max_chars);
        }
        spans.push((start, end));
    }
    let mut out = Vec::new();
    let mut a = 0usize;
    while a < spans.len() {
        let start = spans[a].0;
        let mut end = spans[a].1;
        let mut chars = source[start..end].chars().count();
        let mut b = a + 1;
        while b < spans.len() {
            let c = source[spans[b].0..spans[b].1].chars().count();
            if chars + c > max_chars {
                break;
            }
            chars += c;
            end = spans[b].1;
            b += 1;
        }
        out.push(MarkdownChunk {
            text: source[start..end].to_string(),
            full_code: None,
            src_start: start,
            unit_start: false,
        });
        a = b;
    }
    out
}

/// 段落/引用/未闭合围栏等：按行贪心拆；超预算单行按字符边界硬切。
fn split_raw(
    source: &str,
    start_byte: usize,
    end_byte: usize,
    max_chars: usize,
) -> Vec<MarkdownChunk> {
    let raw = &source[start_byte..end_byte];
    if raw.is_empty() {
        return vec![MarkdownChunk {
            text: String::new(),
            full_code: None,
            src_start: start_byte,
            unit_start: false,
        }];
    }
    let mut out: Vec<MarkdownChunk> = Vec::new();
    let mut cur = String::new();
    let mut cur_chars = 0usize;
    for line in raw.split_inclusive('\n') {
        let cnt = line.chars().count();
        if cnt > max_chars {
            if !cur.is_empty() {
                out.push(MarkdownChunk {
                    text: std::mem::take(&mut cur),
                    full_code: None,
                    src_start: 0,
                    unit_start: false,
                });
                cur_chars = 0;
            }
            let mut parts: Vec<&str> = split_by_chars(line, max_chars);
            let last = parts.pop();
            for p in parts {
                out.push(MarkdownChunk {
                    text: p.to_string(),
                    full_code: None,
                    src_start: 0,
                    unit_start: false,
                });
            }
            if let Some(last) = last {
                cur_chars = last.chars().count();
                cur.push_str(last);
            }
            continue;
        }
        if !cur.is_empty() && cur_chars + cnt > max_chars {
            out.push(MarkdownChunk {
                text: std::mem::take(&mut cur),
                full_code: None,
                src_start: 0,
                unit_start: false,
            });
            cur_chars = 0;
        }
        cur.push_str(line);
        cur_chars += cnt;
    }
    if !cur.is_empty() {
        out.push(MarkdownChunk {
            text: cur,
            full_code: None,
            src_start: 0,
            unit_start: false,
        });
    }
    // 本路径各块文本首尾相接分尽 raw：顺序回填源码起点。
    let mut off = start_byte;
    for c in &mut out {
        c.src_start = off;
        off += c.text.len();
    }
    out
}

/// 按字符数切字符串（不劈 UTF-8 码点；`budget == 0` 时原样一块）。
fn split_by_chars(s: &str, budget: usize) -> Vec<&str> {
    let mut out = Vec::new();
    if budget == 0 {
        out.push(s);
        return out;
    }
    let mut start = 0usize;
    let mut count = 0usize;
    for (idx, _) in s.char_indices() {
        if count == budget {
            out.push(&s[start..idx]);
            start = idx;
            count = 0;
        }
        count += 1;
    }
    if start < s.len() {
        out.push(&s[start..]);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::markdown::{Block, Inline, parse_markdown};

    #[test]
    fn short_source_and_zero_budget_return_single_chunk_unchanged() {
        for (source, budget) in [
            ("", 10usize),
            ("短文本", 10),
            ("恰好十字节内容", 7),
            ("超预算但零预算", 0),
        ] {
            let chars = source.chars().count();
            let fits = budget > 0 && chars <= budget;
            let chunks = split_markdown_chunks(source, budget);
            assert_eq!(chunks.len(), 1, "{source:?} / {budget}");
            assert_eq!(chunks[0].text, source);
            assert!(chunks[0].full_code.is_none());
            if fits {
                assert!(chars <= budget);
            }
        }
        // 无换行长串也在预算内时原样单块。
        let s = "甲乙丙丁戊己庚辛壬癸";
        let chunks = split_markdown_chunks(s, 10);
        assert_eq!(chunks.len(), 1);
        assert_eq!(chunks[0].text, s);
    }

    #[test]
    fn splits_on_top_level_block_boundaries_preserving_blocks() {
        let source = "第一段文字。\n\n第二段文字。\n\n第三段文字。\n\n第四段文字。\n\n第五段文字。";
        let chunks = split_markdown_chunks(source, 20);
        assert!(chunks.len() >= 3, "应切成多块: {}", chunks.len());
        assert!(chunks.iter().all(|c| c.text.chars().count() <= 20));
        let mut flat = Vec::new();
        for c in &chunks {
            flat.extend(parse_markdown(&c.text).blocks);
        }
        assert_eq!(
            flat,
            parse_markdown(source).blocks,
            "顶层块边界切分后块序列应与全文一致"
        );
    }

    #[test]
    fn blank_line_inside_fence_is_not_a_toplevel_boundary() {
        let fence = "```\nline1\n\nline2\n```";
        let source = format!("短段落\n\n{fence}");
        let max = fence.chars().count() + 3;
        let chunks = split_markdown_chunks(&source, max);
        assert_eq!(chunks.len(), 2, "围栏应整块成段，不被内部空行切开");
        let blocks = parse_markdown(&chunks[1].text).blocks;
        assert_eq!(blocks.len(), 1, "第二块应仍是单个代码块: {blocks:?}");
        match &blocks[0] {
            Block::CodeBlock { code, .. } => assert_eq!(code, "line1\n\nline2"),
            other => panic!("应为代码块: {other:?}"),
        }
    }

    #[test]
    fn oversized_fence_splits_with_reopened_fences_and_full_code() {
        let code_lines: Vec<String> = (0..6).map(|i| format!("let v{i} = {i};")).collect();
        let code = code_lines.join("\n");
        let source = format!("前言一行\n\n```rust\n{code}\n```");
        let chunks = split_markdown_chunks(&source, 60);
        let code_chunks: Vec<&MarkdownChunk> = chunks
            .iter()
            .filter(|c| {
                parse_markdown(&c.text)
                    .blocks
                    .iter()
                    .any(|b| matches!(b, Block::CodeBlock { .. }))
            })
            .collect();
        assert!(code_chunks.len() > 1, "超长围栏应拆多段");
        let mut parts = Vec::new();
        for c in &code_chunks {
            assert!(
                c.full_code.as_deref() == Some(code.as_str()),
                "每段都应带完整原代码"
            );
            let blocks = parse_markdown(&c.text).blocks;
            match blocks.as_slice() {
                [Block::CodeBlock { lang, code: body }] => {
                    assert_eq!(lang, "rust", "语言标注保留");
                    assert!(
                        body.lines().all(|l| l.starts_with("let ")),
                        "应是补好围栏的代码块"
                    );
                    parts.push(body.clone());
                }
                other => panic!("每段都应是单个代码块: {other:?}"),
            }
        }
        assert_eq!(parts.join("\n"), code, "各段代码拼回应等于原代码");
    }

    /// 导语行紧贴表格（无空行）：顶层单元切分须在表头行前断开，表被拆行时
    /// 每段仍补表头，不得把数据行切成无表头的原文段落。
    #[test]
    fn paragraph_then_table_splits_keep_table_header() {
        let source =
            "导语\n| 名称 | 数值 |\n|---|---|\n| 行0 | 值0 |\n| 行1 | 值1 |\n| 行2 | 值2 |";
        let chunks = split_markdown_chunks(source, 45);
        assert!(chunks.len() > 1, "应切成多块: {}", chunks.len());
        assert!(
            matches!(
                parse_markdown(&chunks[0].text).blocks.as_slice(),
                [Block::Paragraph(inlines)]
                    if matches!(inlines.as_slice(), [Inline::Text(t)] if t == "导语")
            ),
            "首块应只是导语段落: {:?}",
            parse_markdown(&chunks[0].text).blocks
        );
        let mut all_rows = Vec::new();
        for c in &chunks[1..] {
            match parse_markdown(&c.text).blocks.as_slice() {
                [Block::Table { header, rows, .. }] => {
                    assert_eq!(
                        header,
                        &vec!["名称".to_string(), "数值".to_string()],
                        "拆段每块都应重复表头: {:?}",
                        c.text
                    );
                    all_rows.extend(rows.clone());
                }
                other => panic!("导语后的表格拆段应为完整表格: {other:?} / {:?}", c.text),
            }
        }
        let expected: Vec<Vec<String>> = (0..3)
            .map(|i| vec![format!("行{i}"), format!("值{i}")])
            .collect();
        assert_eq!(all_rows, expected, "表格数据行不丢");
    }

    #[test]
    fn oversized_table_splits_rows_and_repeats_header() {
        let rows: Vec<String> = (0..8).map(|i| format!("| 行{i} | 值{i} |")).collect();
        let source = format!("| 名称 | 数值 |\n|---|---|\n{}", rows.join("\n"));
        let chunks = split_markdown_chunks(&source, 45);
        assert!(chunks.len() > 1, "超长表格应拆多段");
        let mut all_rows = Vec::new();
        for c in &chunks {
            match parse_markdown(&c.text).blocks.as_slice() {
                [Block::Table { header, rows, .. }] => {
                    assert_eq!(header, &vec!["名称".to_string(), "数值".to_string()]);
                    assert!(!rows.is_empty(), "每段都保留数据行");
                    all_rows.extend(rows.clone());
                }
                other => panic!("每段都应是完整表格: {other:?}"),
            }
        }
        let expected: Vec<Vec<String>> = (0..8)
            .map(|i| vec![format!("行{i}"), format!("值{i}")])
            .collect();
        assert_eq!(all_rows, expected, "行顺序与单元格不丢");
    }

    #[test]
    fn oversized_list_splits_between_items_keeping_numbers() {
        let items: Vec<String> = (1..=6).map(|i| format!("{i}. 条目内容{i}")).collect();
        let source = items.join("\n");
        let chunks = split_markdown_chunks(&source, 26);
        assert!(chunks.len() > 1, "超长列表应拆多段");
        let mut starts = Vec::new();
        let mut labels = Vec::new();
        for c in &chunks {
            match parse_markdown(&c.text).blocks.as_slice() {
                [
                    Block::List {
                        ordered,
                        start,
                        items,
                    },
                ] => {
                    assert!(*ordered);
                    starts.push(*start);
                    labels.extend(items.iter().map(|it| format!("{it:?}")));
                }
                other => panic!("每段应是列表: {other:?}"),
            }
        }
        assert_eq!(starts, vec![1, 3, 5], "各项保留原编号（有序续号不重置）");
        assert_eq!(labels.len(), 6);
        let full: Vec<String> = parse_markdown(&source)
            .blocks
            .iter()
            .filter_map(|b| match b {
                Block::List { items, .. } => {
                    Some(items.iter().map(|it| format!("{it:?}")).collect::<Vec<_>>())
                }
                _ => None,
            })
            .flatten()
            .collect();
        assert_eq!(labels, full, "项内容顺序不变");
    }

    #[test]
    fn single_long_line_splits_on_char_boundaries_without_breaking_utf8() {
        let source = "甲乙丙丁戊己庚辛壬癸".repeat(12); // 120 个汉字，无换行
        let chunks = split_markdown_chunks(&source, 50);
        assert!(chunks.len() >= 3);
        let joined: String = chunks.iter().map(|c| c.text.as_str()).collect();
        assert_eq!(joined, source, "不丢字符、不劈码点");
        assert!(chunks.iter().all(|c| c.text.chars().count() <= 50));
    }

    #[test]
    fn whitespace_only_and_short_multiline_fit() {
        let ws = "   \n\n  ";
        let chunks = split_markdown_chunks(ws, 3);
        assert_eq!(chunks.len(), 1);
        assert_eq!(chunks[0].text, ws);
    }

    /// 评审收口：超长单元前后空白也受预算约束——装不下时独立拆成空白块，
    /// 每块 ≤ 预算、拼接等于原文。
    #[test]
    fn oversized_whitespace_run_stays_within_budget() {
        let source = format!("{}\n{}", "甲".repeat(10), "\n".repeat(5000));
        let chunks = split_markdown_chunks(&source, 2000);
        assert!(
            chunks.iter().all(|c| c.text.chars().count() <= 2000),
            "含空白在内每块不得超预算: {:?}",
            chunks
                .iter()
                .map(|c| c.text.chars().count())
                .collect::<Vec<_>>()
        );
        let joined: String = chunks.iter().map(|c| c.text.as_str()).collect();
        assert_eq!(joined, source, "空白拆块不得丢字符");
    }

    /// 评审收口：超长**前导**空白同样受预算约束（与尾随空白对称），且未加工
    /// 拆块 `src_start` 准确（`text == source[src_start..next]`）。
    #[test]
    fn oversized_leading_whitespace_and_src_start_within_budget() {
        let source = format!("{}{}", "\n".repeat(5000), "甲".repeat(10));
        let chunks = split_markdown_chunks(&source, 2000);
        assert!(chunks.len() > 1);
        assert!(
            chunks.iter().all(|c| c.text.chars().count() <= 2000),
            "含前导空白在内每块不得超预算: {:?}",
            chunks
                .iter()
                .map(|c| c.text.chars().count())
                .collect::<Vec<_>>()
        );
        let joined: String = chunks.iter().map(|c| c.text.as_str()).collect();
        assert_eq!(joined, source, "前导空白拆块不得丢字符");
        for (i, c) in chunks.iter().enumerate() {
            let end = chunks
                .get(i + 1)
                .map(|n| n.src_start)
                .unwrap_or(source.len());
            assert_eq!(
                c.text,
                &source[c.src_start..end],
                "未加工块 text 应等于 source[src_start..next]: 块 {i}"
            );
        }
    }

    /// 评审收口：代码行含围栏标记且字符拆分可能产出纯标记伪行时，自动加长
    /// 围栏——每段仍解析为单个 CodeBlock（不提前闭合/不产出伪段落）。
    #[test]
    fn code_line_with_fence_marker_run_uses_longer_fence() {
        let code = format!("{}\nlet a = 1;", "x".repeat(30) + "```");
        let source = format!("```js\n{code}\n```");
        let chunks = split_markdown_chunks(&source, 25);
        assert!(chunks.len() > 1);
        assert!(
            chunks.iter().all(|c| c.text.chars().count() <= 25),
            "加长围栏后每块仍不得超预算: {:?}",
            chunks
                .iter()
                .map(|c| c.text.chars().count())
                .collect::<Vec<_>>()
        );
        let mut saw_marker_body = false;
        for c in &chunks {
            assert_eq!(
                c.full_code.as_deref(),
                Some(code.as_str()),
                "完整原代码不丢"
            );
            match parse_markdown(&c.text).blocks.as_slice() {
                [Block::CodeBlock { lang, code: body }] => {
                    assert_eq!(lang, "js", "语言标注保留");
                    if body.contains("```") {
                        saw_marker_body = true;
                    }
                }
                other => panic!("围栏标记冲突不得破坏代码块解析: {other:?}"),
            }
        }
        assert!(
            saw_marker_body,
            "含围栏标记的拆分段应留在加长围栏内作代码内容"
        );
    }

    /// 评审收口：超宽单行表格按字符拆行会产出断表伪行 → 整表退化按行/字符拆，
    /// 任何解析出的表格行必须是原文整行。
    #[test]
    fn oversized_table_row_falls_back_to_raw_split() {
        let long_row = format!("| {} | b |", "长".repeat(60));
        let source = format!("| A | B |\n|---|---|\n{long_row}\n| 1 | 2 |");
        let chunks = split_markdown_chunks(&source, 40);
        let joined: String = chunks.iter().map(|c| c.text.as_str()).collect();
        assert_eq!(joined, source, "退化按行拆不丢字符");
        assert!(chunks.iter().all(|c| c.text.chars().count() <= 40));
        for c in &chunks {
            if let [Block::Table { rows, .. }, ..] = parse_markdown(&c.text).blocks.as_slice() {
                for r in rows {
                    assert!(
                        r == &vec!["长".repeat(60), "b".to_string()]
                            || r == &vec!["1".to_string(), "2".to_string()],
                        "表格行必须是原文整行，不得截断: {r:?}"
                    );
                }
            }
        }
    }

    /// 评审收口：数据行超**预算**（表头+分隔开销挤占）但未超 `max_chars` 时
    /// 同样整表退化为按行/字符拆（锁预算口径而非 max_chars 口径）。
    #[test]
    fn table_row_over_budget_but_within_max_chars_falls_back_to_raw_split() {
        let row = format!("| {} | b |", "长".repeat(15));
        // 表头 9 + 分隔 9 + 两换行 = 开销 20 → 预算 20；本行 23 超预算未超 40。
        assert!(row.chars().count() > 20 && row.chars().count() <= 40);
        let source = format!("| A | B |\n|---|---|\n{row}\n| 1 | 2 |");
        let chunks = split_markdown_chunks(&source, 40);
        let joined: String = chunks.iter().map(|c| c.text.as_str()).collect();
        assert_eq!(joined, source, "退化按行拆不丢字符");
        assert!(
            chunks.iter().all(|c| c.text.chars().count() <= 40),
            "退化拆块不得超预算: {:?}",
            chunks
                .iter()
                .map(|c| c.text.chars().count())
                .collect::<Vec<_>>()
        );
        for c in &chunks {
            if let [Block::Table { rows, .. }, ..] = parse_markdown(&c.text).blocks.as_slice() {
                for r in rows {
                    assert!(
                        r == &vec!["长".repeat(15), "b".to_string()]
                            || r == &vec!["1".to_string(), "2".to_string()],
                        "表格行必须是原文整行，不得截断: {r:?}"
                    );
                }
            }
        }
    }

    /// 评审收口：整行装得下时不因代码体含围栏标记而无谓加长围栏（不增大
    /// 开销、不把可整行装下的代码行拆碎）。
    #[test]
    fn fitting_code_line_with_fence_marker_keeps_original_fence() {
        let line = "let s = \"```\";";
        let source = format!("```js\n{line}\n{line}\n```");
        let chunks = split_markdown_chunks(&source, 25);
        assert_eq!(chunks.len(), 2, "两行各成一块即可: {}", chunks.len());
        for c in &chunks {
            assert!(c.text.chars().count() <= 25);
            assert!(
                c.text.starts_with("```js\n"),
                "整行可装下时围栏不得加长: {:?}",
                c.text
            );
            assert!(
                matches!(
                    parse_markdown(&c.text).blocks.as_slice(),
                    [Block::CodeBlock { lang, .. }] if lang == "js"
                ),
                "每块仍解析为单个 CodeBlock: {:?}",
                c.text
            );
        }
    }

    #[test]
    fn oversized_units_keep_surrounding_whitespace() {
        // 首个超长单元带前导空行。
        let lead = format!("\n\n{}", "甲".repeat(5000));
        let chunks = split_markdown_chunks(&lead, 2000);
        let joined: String = chunks.iter().map(|c| c.text.as_str()).collect();
        assert_eq!(joined, lead, "前导空白不得丢");
        // 中间超长单元前后都有分隔空行。
        let mid = format!("p1\n\n{甲}\n\np2", 甲 = "甲".repeat(5000));
        let chunks = split_markdown_chunks(&mid, 2000);
        let joined: String = chunks.iter().map(|c| c.text.as_str()).collect();
        assert_eq!(joined, mid, "块间分隔空行不得丢");
        // 围栏补围栏改写的块：尾部空白并入最后一段（前提：末片预算有余量，
        // budget 60 下成立；装不下时独立空白块，仍不丢字符）。
        let fenced = format!("```\n{}\n```\n\n尾段", "let x = 1;\n".repeat(400));
        let chunks = split_markdown_chunks(&fenced, 60);
        assert!(chunks.len() > 2);
        assert!(
            chunks[chunks.len() - 2].text.ends_with("```\n"),
            "尾段前的空行应挂在最后一段补围栏块后"
        );
        assert_eq!(chunks.last().unwrap().text, "尾段");
    }

    #[test]
    fn fence_overhead_over_budget_falls_back_to_raw_split() {
        // 开围栏行自身超预算（长 info string）：不得退化成 1 字符一段的爆炸。
        let source = format!(
            "```rust {}\n{}\n```",
            "x".repeat(200),
            "let a = 1;\n".repeat(50)
        );
        let chunks = split_markdown_chunks(&source, 60);
        assert!(chunks.len() < 200, "块数不得爆炸: {}", chunks.len());
        let joined: String = chunks.iter().map(|c| c.text.as_str()).collect();
        assert_eq!(joined, source, "退化路径不丢字符");
        // 极小预算（小于普通围栏行开销）。
        let small = "```\nlet a = 1;\n```";
        let chunks = split_markdown_chunks(small, 5);
        let joined: String = chunks.iter().map(|c| c.text.as_str()).collect();
        assert_eq!(joined, small);
    }

    #[test]
    fn markdown_to_text_strips_markers_without_layout() {
        let source = "# 标题\n\n**粗**和`码`及[链](http://x)\n\n- 甲\n- 乙\n\n1. 一\n2. 二\n\n```\nlet x = 1;\n```\n\n| **A** | `B` |\n|---|---|\n| [1](http://x) | 2 |";
        let text = super::super::markdown_to_text(source);
        assert!(text.contains("标题"));
        assert!(text.contains("粗和码及链"));
        assert!(text.contains("甲\n乙"));
        assert!(text.contains("1.一\n2.二"));
        assert!(text.contains("let x = 1;"));
        assert!(text.contains("A B"), "表头单元格内标记应剥掉: {text}");
        assert!(text.contains("1 2"), "表体单元格内标记应剥掉: {text}");
        for marker in ["**", "`", "# ", "](", "```"] {
            assert!(
                !text.contains(marker),
                "不得残留 markdown 定界符 {marker:?}: {text}"
            );
        }
    }
}
