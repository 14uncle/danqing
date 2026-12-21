//! @author 十四叔
//! @date 2026/12/05
//! GFM 子集解析器：文本 → `Document`（块级 + 行内 AST）。纯逻辑零 UI。
//!
//! 支持：ATX 标题 / 段落 / 粗体斜体 / 行内代码 / 链接 / 有序无序列表（可嵌套）/
//! 引用块 / 围栏代码块 / GFM 表格 / 分割线 / 硬换行。
//! 不支持：HTML 内嵌、图片、LaTeX、脚注、任务列表勾选框、缩进代码块、
//! Setext 标题（`---` 一律按分割线）。
//!
//! 容错口径（流式半截输入安全，任意截断点不 panic）：
//! - 半截围栏（无闭合）→ 围栏起始行起全部按段落原文；
//! - 半截表格（缺分隔行/分隔行列数不符）→ 整段按段落原文；
//! - 表格行列数不齐 → 短行补空、长行截断；
//! - 嵌套深度设上限（`MAX_DEPTH`），超深病态输入按段落原文摊平。

/// 嵌套块（引用/列表）最大递归深度，防病态输入爆栈。
const MAX_DEPTH: usize = 24;

/// markdown 文档 AST：块级节点序列。
#[derive(Debug, Clone, PartialEq)]
pub struct Document {
    pub blocks: Vec<Block>,
}

/// 块级节点。
#[derive(Debug, Clone, PartialEq)]
pub enum Block {
    /// ATX 标题（1–6 级），内联内容。
    Heading { level: u8, inlines: Vec<Inline> },
    /// 段落，内联内容（软换行以 `\n` 存于 `Text`）。
    Paragraph(Vec<Inline>),
    /// 列表；`ordered` 有序标记，`start` 起始序号（仅有序有意义）。
    List {
        ordered: bool,
        start: u64,
        items: Vec<ListItem>,
    },
    /// 引用块：内容为子块序列。
    Quote(Vec<Block>),
    /// 围栏代码块：`lang` 语言标注（可空），`code` 为原文（不含围栏行）。
    CodeBlock { lang: String, code: String },
    /// GFM 表格：`header` 列、`aligns` 对齐、`rows` 行（已补齐/截断到列宽）。
    Table {
        header: Vec<String>,
        aligns: Vec<Align>,
        rows: Vec<Vec<String>>,
    },
    /// 分割线。
    Rule,
}

/// 列表项：内容为子块序列（段落 + 可嵌套列表）。
#[derive(Debug, Clone, PartialEq)]
pub struct ListItem {
    pub blocks: Vec<Block>,
}

/// 行内节点。
#[derive(Debug, Clone, PartialEq)]
pub enum Inline {
    /// 纯文本；软换行以 `\n` 内嵌。
    Text(String),
    /// 粗体（可嵌套行内）。
    Strong(Vec<Inline>),
    /// 斜体（可嵌套行内）。
    Emphasis(Vec<Inline>),
    /// 行内代码（原文，不解析行内）。
    Code(String),
    /// 链接：`label` 行内文本、`href` 目标。
    Link { label: Vec<Inline>, href: String },
    /// 硬换行（行尾两空格）。
    HardBreak,
}

/// 表格列对齐（GFM `:---` / `:--:` / `---:` / `---`）。
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Align {
    None,
    Left,
    Center,
    Right,
}

/// 解析 markdown 文本为 `Document`。
pub fn parse_markdown(input: &str) -> Document {
    let lines: Vec<&str> = input.lines().collect();
    Document {
        blocks: parse_blocks(&lines, 0),
    }
}

/// Markdown 源码 → 渲染纯文本（无 markdown 定界符；不依赖排版宽度/字形）。
///
/// 语义对齐 `Markdown::rendered_text`：粗斜/行内码/链接剥定界符取渲染文本；
/// 有序列表保留原编号 `N.`，无序列表省略圆点标记；代码块取原文行；表格逐行
/// 拼接单元格（单元格内行内标记同样剥掉；格间以单空格分隔——比
/// `rendered_text` 的紧邻拼接更可读）；分割线不产文本。
pub fn markdown_to_text(source: &str) -> String {
    let doc = parse_markdown(source);
    let mut lines = Vec::new();
    blocks_to_text(&doc.blocks, &mut lines);
    lines.join("\n")
}

fn blocks_to_text(blocks: &[Block], out: &mut Vec<String>) {
    for block in blocks {
        match block {
            Block::Heading { inlines, .. } | Block::Paragraph(inlines) => {
                push_inline_lines(inlines, out, None);
            }
            Block::Rule => {}
            Block::Quote(inner) => blocks_to_text(inner, out),
            Block::List {
                ordered,
                start,
                items,
            } => {
                for (n, item) in items.iter().enumerate() {
                    let marker = ordered.then(|| format!("{}.", start + n as u64));
                    let mut first = true;
                    for part in &item.blocks {
                        if let Block::Paragraph(inlines) = part {
                            let prefix = if first { marker.as_deref() } else { None };
                            push_inline_lines(inlines, out, prefix);
                            first = false;
                        } else {
                            blocks_to_text(std::slice::from_ref(part), out);
                        }
                    }
                    if first {
                        out.push(marker.unwrap_or_default());
                    }
                }
            }
            Block::CodeBlock { code, .. } => {
                out.extend(code.lines().map(str::to_string));
            }
            Block::Table { header, rows, .. } => {
                let cell_text = |cell: &String| {
                    let mut text = String::new();
                    inlines_text(&parse_inlines(cell), &mut text);
                    text
                };
                let join_row =
                    |cells: &[String]| cells.iter().map(cell_text).collect::<Vec<_>>().join(" ");
                out.push(join_row(header));
                for row in rows {
                    out.push(join_row(row));
                }
            }
        }
    }
}

fn push_inline_lines(inlines: &[Inline], out: &mut Vec<String>, prefix: Option<&str>) {
    let mut text = String::new();
    inlines_text(inlines, &mut text);
    for (i, line) in text.split('\n').enumerate() {
        if i == 0 {
            if let Some(p) = prefix {
                out.push(format!("{p}{line}"));
                continue;
            }
        }
        out.push(line.to_string());
    }
}

fn inlines_text(inlines: &[Inline], out: &mut String) {
    for node in inlines {
        match node {
            Inline::Text(s) => out.push_str(s),
            Inline::Strong(children) | Inline::Emphasis(children) => inlines_text(children, out),
            Inline::Code(c) => out.push_str(c),
            Inline::Link { label, .. } => inlines_text(label, out),
            Inline::HardBreak => out.push('\n'),
        }
    }
}

/// 块级分派：逐行识别块起点，引用/列表递归解析（`depth` 防病态嵌套爆栈）。
fn parse_blocks(lines: &[&str], depth: usize) -> Vec<Block> {
    if depth >= MAX_DEPTH {
        return vec![flat_paragraph(lines)];
    }
    let mut blocks = Vec::new();
    let mut i = 0;
    while i < lines.len() {
        if lines[i].trim().is_empty() {
            i += 1;
            continue;
        }
        // ATX 标题
        if let Some((level, content)) = atx_heading(lines[i]) {
            blocks.push(Block::Heading {
                level,
                inlines: parse_inlines(&content),
            });
            i += 1;
            continue;
        }
        // 围栏代码块（半截围栏按段落原文容错）
        if let Some(fence) = Fence::open(lines[i]) {
            let start = i;
            i += 1;
            let mut code: Vec<&str> = Vec::new();
            let mut closed = false;
            while i < lines.len() {
                if fence.closes(lines[i]) {
                    closed = true;
                    i += 1;
                    break;
                }
                code.push(lines[i]);
                i += 1;
            }
            if closed {
                blocks.push(Block::CodeBlock {
                    lang: fence.lang,
                    code: code.join("\n"),
                });
            } else {
                blocks.push(flat_paragraph(&lines[start..]));
            }
            continue;
        }
        // 分割线（Setext 标题不做，`---` 一律 Rule）
        if is_rule(lines[i]) {
            blocks.push(Block::Rule);
            i += 1;
            continue;
        }
        // GFM 表格（表头 + 分隔行齐才成表；半截表格整段落）
        if let Some((header, aligns)) = table_start(lines, i) {
            let width = header.len();
            i += 2;
            let mut rows = Vec::new();
            while i < lines.len() {
                let line = lines[i];
                if line.trim().is_empty() || !has_unescaped_pipe(line) || is_block_interrupt(line) {
                    break;
                }
                let mut cells = split_row(line);
                cells.resize(width, String::new());
                cells.truncate(width);
                rows.push(cells);
                i += 1;
            }
            blocks.push(Block::Table {
                header,
                aligns,
                rows,
            });
            continue;
        }
        // 引用块：整段收集后剥一层递归
        if quote_line(lines[i]).is_some() {
            let start = i;
            while i < lines.len() && quote_line(lines[i]).is_some() {
                i += 1;
            }
            let inner: Vec<String> = lines[start..i]
                .iter()
                .map(|l| quote_line(l).unwrap_or(l).to_string())
                .collect();
            let refs: Vec<&str> = inner.iter().map(String::as_str).collect();
            blocks.push(Block::Quote(parse_blocks(&refs, depth + 1)));
            continue;
        }
        // 列表（嵌套与续行收进项内容后递归）
        if let Some(marker) = list_marker(lines[i]) {
            i = parse_list(lines, i, &marker, depth, &mut blocks);
            continue;
        }
        // 段落：收集到空行或块起点（表格表头行亦可打断段落，导语紧贴表格）
        let start = i;
        i += 1;
        while i < lines.len()
            && !lines[i].trim().is_empty()
            && !is_block_interrupt(lines[i])
            && table_start(lines, i).is_none()
        {
            i += 1;
        }
        blocks.push(paragraph_from(&lines[start..i]));
    }
    blocks
}

/// 解析列表：同缩进同类型（有序/无序）标记归同一列表，更深缩进归当前项内容。
/// 返回下一个未消费行号。
fn parse_list(
    lines: &[&str],
    start: usize,
    first: &ListMarker,
    depth: usize,
    blocks: &mut Vec<Block>,
) -> usize {
    let indent = first.indent;
    let kind = first.ordered;
    let mut items: Vec<Vec<String>> = Vec::new();
    let mut i = start;
    while i < lines.len() {
        // 空行：后随同缩进同类型标记则列表继续（宽松列表），否则结束
        if lines[i].trim().is_empty() {
            let mut j = i;
            while j < lines.len() && lines[j].trim().is_empty() {
                j += 1;
            }
            let continues = j < lines.len()
                && list_marker(lines[j]).is_some_and(|m| m.indent == indent && m.ordered == kind);
            if continues {
                i = j;
                continue;
            }
            break;
        }
        if let Some(m) = list_marker(lines[i]) {
            if m.indent == indent && m.ordered == kind {
                items.push(vec![lines[i][m.content_col..].to_string()]);
                i += 1;
                continue;
            }
            if m.indent >= indent + 2 {
                if let Some(cur) = items.last_mut() {
                    cur.push(dedent(lines[i], indent + 2));
                    i += 1;
                    continue;
                }
            }
            break;
        }
        // 续行（缩进 ≥ indent+2 归当前项）
        if leading_spaces(lines[i]) >= indent + 2 {
            if let Some(cur) = items.last_mut() {
                cur.push(dedent(lines[i], indent + 2));
                i += 1;
                continue;
            }
        }
        break;
    }
    let parsed = items
        .into_iter()
        .map(|content| {
            let refs: Vec<&str> = content.iter().map(String::as_str).collect();
            ListItem {
                blocks: parse_blocks(&refs, depth + 1),
            }
        })
        .collect();
    blocks.push(Block::List {
        ordered: kind,
        start: first.start,
        items: parsed,
    });
    i
}

/// 嵌套超限摊平：不解析，整段按一个段落原文。
fn flat_paragraph(lines: &[&str]) -> Block {
    Block::Paragraph(vec![Inline::Text(lines.join("\n"))])
}

/// 段落拼装：行间软换行并入 `\n`，行尾两空格为硬换行；相邻 `Text` 合并。
fn paragraph_from(lines: &[&str]) -> Block {
    let mut inlines: Vec<Inline> = Vec::new();
    for (n, raw) in lines.iter().enumerate() {
        if n > 0 {
            if lines[n - 1].ends_with("  ") {
                inlines.push(Inline::HardBreak);
            } else {
                match inlines.last_mut() {
                    Some(Inline::Text(t)) => t.push('\n'),
                    _ => inlines.push(Inline::Text("\n".to_string())),
                }
            }
        }
        let content = if raw.ends_with("  ") {
            raw.trim_end()
        } else {
            *raw
        };
        append_inlines(&mut inlines, parse_inlines(content));
    }
    Block::Paragraph(inlines)
}

/// 追加行内序列，相邻 `Text` 合并为一段；空 `Text` 直接丢弃。
fn append_inlines(acc: &mut Vec<Inline>, part: Vec<Inline>) {
    for node in part {
        if matches!(&node, Inline::Text(s) if s.is_empty()) {
            continue;
        }
        match (acc.last_mut(), node) {
            (Some(Inline::Text(t)), Inline::Text(s)) => t.push_str(&s),
            (_, other) => acc.push(other),
        }
    }
}

// ---------- 块级识别 ----------

/// ATX 标题：`#{1,6}` + 空格；尾部 ` #` 闭合序列可剪。
pub(super) fn atx_heading(line: &str) -> Option<(u8, String)> {
    let t = line.trim_start();
    let hashes = t.bytes().take_while(|b| *b == b'#').count();
    if hashes == 0 || hashes > 6 {
        return None;
    }
    let rest = &t[hashes..];
    if !rest.is_empty() && !rest.starts_with(' ') {
        return None;
    }
    let mut content = rest.trim().to_string();
    if content.ends_with('#') {
        let stripped = content.trim_end_matches('#');
        if stripped.is_empty() {
            content.clear();
        } else if stripped.ends_with(' ') {
            content = stripped.trim_end().to_string();
        }
    }
    Some((hashes as u8, content))
}

/// 围栏代码块的开启行（`split` 分块器复用同一识别）。
pub(super) struct Fence {
    pub(super) marker: char,
    pub(super) len: usize,
    pub(super) lang: String,
}

impl Fence {
    pub(super) fn open(line: &str) -> Option<Fence> {
        let t = line.trim_start();
        let marker = t.chars().next()?;
        if marker != '`' && marker != '~' {
            return None;
        }
        let len = t.chars().take_while(|c| *c == marker).count();
        if len < 3 {
            return None;
        }
        let rest = t[len..].trim();
        if marker == '`' && rest.contains('`') {
            return None;
        }
        let lang = rest.split_whitespace().next().unwrap_or("").to_string();
        Some(Fence { marker, len, lang })
    }

    pub(super) fn closes(&self, line: &str) -> bool {
        let t = line.trim();
        !t.is_empty() && t.chars().all(|c| c == self.marker) && t.chars().count() >= self.len
    }
}

/// 分割线：同一符号 ≥3 个（可夹空格）；与列表/标题的边界在分派顺序里保证。
pub(super) fn is_rule(line: &str) -> bool {
    let t = line.trim();
    let mut chars = t.chars();
    let Some(c @ ('-' | '*' | '_')) = chars.next() else {
        return false;
    };
    let mut count = 1;
    for ch in chars {
        match ch {
            ch if ch == c => count += 1,
            ' ' => {}
            _ => return false,
        }
    }
    count >= 3
}

/// 引用行剥一层 `>` 标记后的内文（非引用行返回 `None`）。
pub(super) fn quote_line(line: &str) -> Option<&str> {
    let rest = line.trim_start().strip_prefix('>')?;
    Some(rest.strip_prefix(' ').unwrap_or(rest))
}

/// 列表标记行识别（无序 `-`/`*`/`+`、有序数字 + `.`/`)`）。
///
/// 流式友好口径（对 GFM 的刻意放宽）：标记后**允许行尾**（空内容项），
/// 让 `-`/`N.` 等半截标记行自起始即为列表项——否则段落尾行补出空格后
/// 会并进上一个列表块，破坏「已成型块稳定」。
pub(super) struct ListMarker {
    pub(super) indent: usize,
    pub(super) ordered: bool,
    pub(super) start: u64,
    pub(super) content_col: usize,
}

pub(super) fn list_marker(line: &str) -> Option<ListMarker> {
    let indent = leading_spaces(line);
    let t = line.trim_start();
    let bytes = t.as_bytes();
    if matches!(bytes.first(), Some(b'-' | b'*' | b'+')) && bytes.get(1).is_none_or(|b| *b == b' ')
    {
        return Some(ListMarker {
            indent,
            ordered: false,
            start: 0,
            content_col: (indent + 2).min(line.len()),
        });
    }
    let digits = bytes.iter().take_while(|b| b.is_ascii_digit()).count();
    if digits == 0 || digits > 9 {
        return None;
    }
    if !matches!(bytes.get(digits), Some(b'.' | b')'))
        || !matches!(bytes.get(digits + 1), None | Some(b' '))
    {
        return None;
    }
    let start = t[..digits].parse().unwrap_or(1);
    Some(ListMarker {
        indent,
        ordered: true,
        start,
        content_col: (indent + digits + 2).min(line.len()),
    })
}

/// 表格起点：当前行有表头样子、下一行是列数相符的分隔行。
pub(super) fn table_start(lines: &[&str], i: usize) -> Option<(Vec<String>, Vec<Align>)> {
    if i + 1 >= lines.len() || !has_unescaped_pipe(lines[i]) {
        return None;
    }
    let header = split_row(lines[i]);
    let aligns = delim_row(lines[i + 1])?;
    if aligns.len() != header.len() {
        return None;
    }
    Some((header, aligns))
}

/// 分隔行（`:--` / `:-:` / `--:` / `---`），列数不符返回 `None`。
fn delim_row(line: &str) -> Option<Vec<Align>> {
    if !has_unescaped_pipe(line) {
        return None;
    }
    let cells = split_row(line);
    let mut aligns = Vec::new();
    for cell in &cells {
        let t = cell.trim();
        let left = t.starts_with(':');
        let right = t.ends_with(':');
        let dashes = t.trim_matches(':');
        if dashes.is_empty() || !dashes.bytes().all(|b| b == b'-') {
            return None;
        }
        aligns.push(match (left, right) {
            (false, false) => Align::None,
            (true, false) => Align::Left,
            (true, true) => Align::Center,
            (false, true) => Align::Right,
        });
    }
    Some(aligns)
}

/// 按未转义 `|` 切行；剥外层 `|`；单元格去空白并解转义 `\|`。
fn split_row(line: &str) -> Vec<String> {
    let t = line.trim();
    let t = t.strip_prefix('|').unwrap_or(t);
    let t = if t.ends_with('|') && !t.ends_with("\\|") {
        &t[..t.len() - 1]
    } else {
        t
    };
    let mut cells = Vec::new();
    let mut cur = String::new();
    let mut escaped = false;
    for ch in t.chars() {
        if escaped {
            cur.push(ch);
            escaped = false;
        } else if ch == '\\' {
            cur.push(ch);
            escaped = true;
        } else if ch == '|' {
            cells.push(std::mem::take(&mut cur));
        } else {
            cur.push(ch);
        }
    }
    cells.push(cur);
    cells
        .into_iter()
        .map(|c| c.trim().replace("\\|", "|"))
        .collect()
}

pub(super) fn has_unescaped_pipe(line: &str) -> bool {
    let bytes = line.as_bytes();
    bytes
        .iter()
        .enumerate()
        .any(|(i, b)| *b == b'|' && (i == 0 || bytes[i - 1] != b'\\'))
}

/// 段落会被哪些行打断（标题/围栏/分割线/引用/列表；表格需看下一行分隔行，
/// 在段落收集处用 `table_start` 另判）。
pub(super) fn is_block_interrupt(line: &str) -> bool {
    atx_heading(line).is_some()
        || Fence::open(line).is_some()
        || is_rule(line)
        || quote_line(line).is_some()
        || list_marker(line).is_some()
}

pub(super) fn leading_spaces(line: &str) -> usize {
    line.len() - line.trim_start().len()
}

/// 去掉至多 `cols` 个前导空格（不足按实际）。
fn dedent(line: &str, cols: usize) -> String {
    let drop = leading_spaces(line).min(cols);
    line[drop..].to_string()
}

// ---------- 行内解析 ----------

/// 行内解析：转义 / 行内代码 / 链接 / 粗斜体；未闭合定界符按字面。
/// 行内解析（render 侧表格单元格复用：单元格文本也走同一套行内语义）。
pub(crate) fn parse_inlines(text: &str) -> Vec<Inline> {
    let mut out: Vec<Inline> = Vec::new();
    let mut buf = String::new();
    let bytes = text.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            // 转义：`\` + ASCII 标点 → 字面
            b'\\' if i + 1 < bytes.len() && is_ascii_punct(bytes[i + 1]) => {
                buf.push(bytes[i + 1] as char);
                i += 2;
            }
            // 行内代码：等长反引号 run 配对
            b'`' => {
                let run = run_len(bytes, i, b'`');
                match find_run(bytes, i + run, b'`', run) {
                    Some(close) => {
                        append_inlines(&mut out, vec![Inline::Text(std::mem::take(&mut buf))]);
                        out.push(Inline::Code(text[i + run..close].to_string()));
                        i = close + run;
                    }
                    None => {
                        buf.push_str(&text[i..i + run]);
                        i += run;
                    }
                }
            }
            // 链接：`[label](href)`
            b'[' => match find_link(text, i) {
                Some((label_end, href_end)) => {
                    append_inlines(&mut out, vec![Inline::Text(std::mem::take(&mut buf))]);
                    out.push(Inline::Link {
                        label: parse_inlines(&text[i + 1..label_end]),
                        href: text[label_end + 2..href_end].to_string(),
                    });
                    i = href_end + 1;
                }
                None => {
                    buf.push('[');
                    i += 1;
                }
            },
            // 粗体/斜体；`***x***` = 粗中嵌斜；`_` 仅词边界开合
            b'*' | b'_' => {
                let c = bytes[i];
                if c == b'_' && !prev_is_boundary(bytes, i) {
                    buf.push('_');
                    i += 1;
                    continue;
                }
                let run = run_len(bytes, i, c);
                // run≥4 一律按字面：不与自身残段配对产出空粗体吞文本。
                if run >= 4 {
                    buf.push_str(&text[i..i + run]);
                    i += run;
                    continue;
                }
                if run == 3 {
                    if let Some(close) = find_run(bytes, i + 3, c, 3) {
                        append_inlines(&mut out, vec![Inline::Text(std::mem::take(&mut buf))]);
                        out.push(Inline::Strong(vec![Inline::Emphasis(parse_inlines(
                            &text[i + 3..close],
                        ))]));
                        i = close + 3;
                        continue;
                    }
                    buf.push_str(&text[i..i + 3]);
                    i += 3;
                    continue;
                }
                // run == 1/2：em/strong；闭合搜索越过整个开 run（不配自身残段）。
                match find_run(bytes, i + run, c, run) {
                    Some(close) => {
                        append_inlines(&mut out, vec![Inline::Text(std::mem::take(&mut buf))]);
                        let inner = parse_inlines(&text[i + run..close]);
                        let node = if run == 2 {
                            Inline::Strong(inner)
                        } else {
                            Inline::Emphasis(inner)
                        };
                        out.push(node);
                        i = close + run;
                    }
                    None => {
                        buf.push_str(&text[i..i + run]);
                        i += run;
                    }
                }
            }
            _ => {
                let len = utf8_len(bytes[i]);
                buf.push_str(&text[i..i + len]);
                i += len;
            }
        }
    }
    append_inlines(&mut out, vec![Inline::Text(std::mem::take(&mut buf))]);
    out
}

/// 从 `start` 的 `[` 起找 `[label](href)` 的 `]` 与 `)` 位置。
fn find_link(text: &str, start: usize) -> Option<(usize, usize)> {
    let bytes = text.as_bytes();
    let mut i = start + 1;
    while i < bytes.len() {
        match bytes[i] {
            b'\\' => i += 2,
            b']' => break,
            _ => i += 1,
        }
    }
    if i >= bytes.len() || bytes[i] != b']' {
        return None;
    }
    if bytes.get(i + 1) != Some(&b'(') {
        return None;
    }
    let mut j = i + 2;
    while j < bytes.len() && bytes[j] != b')' {
        j += 1;
    }
    if j >= bytes.len() {
        return None;
    }
    Some((i, j))
}

/// 从 `from` 起找长度恰为 `run` 的同字符 run，返回起点。
fn find_run(bytes: &[u8], from: usize, c: u8, run: usize) -> Option<usize> {
    let mut i = from;
    while i < bytes.len() {
        if bytes[i] == c {
            let len = run_len(bytes, i, c);
            if len == run {
                return Some(i);
            }
            i += len;
        } else {
            i += 1;
        }
    }
    None
}

fn run_len(bytes: &[u8], at: usize, c: u8) -> usize {
    bytes[at..].iter().take_while(|b| **b == c).count()
}

/// `_` 开合的词边界判定：前一字节非字母数字/下划线。
fn prev_is_boundary(bytes: &[u8], i: usize) -> bool {
    match i.checked_sub(1).map(|p| bytes[p]) {
        None => true,
        Some(b) => !(b.is_ascii_alphanumeric() || b == b'_'),
    }
}

fn is_ascii_punct(b: u8) -> bool {
    b.is_ascii_punctuation()
}

fn utf8_len(b: u8) -> usize {
    match b {
        0x00..=0x7f => 1,
        0xc0..=0xdf => 2,
        0xe0..=0xef => 3,
        _ => 4,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 单段落（纯文本）快捷构造。
    fn para(text: &str) -> Block {
        Block::Paragraph(vec![Inline::Text(text.to_string())])
    }

    fn txt(s: &str) -> Inline {
        Inline::Text(s.to_string())
    }

    #[test]
    fn empty_input_yields_empty_document() {
        assert_eq!(parse_markdown(""), Document { blocks: vec![] });
        assert_eq!(parse_markdown("   \n\n  "), Document { blocks: vec![] });
    }

    #[test]
    fn headings_levels_and_closing_hashes() {
        let doc = parse_markdown("# 一级\n## 二级\n###### 六级\n## 尾巴 ##\n## 不剪##");
        assert_eq!(
            doc.blocks,
            vec![
                Block::Heading {
                    level: 1,
                    inlines: vec![txt("一级")]
                },
                Block::Heading {
                    level: 2,
                    inlines: vec![txt("二级")]
                },
                Block::Heading {
                    level: 6,
                    inlines: vec![txt("六级")]
                },
                Block::Heading {
                    level: 2,
                    inlines: vec![txt("尾巴")]
                },
                Block::Heading {
                    level: 2,
                    inlines: vec![txt("不剪##")]
                },
            ]
        );
    }

    #[test]
    fn heading_requires_space_and_caps_at_six() {
        // `#紧贴` 不是标题；七个 `#` 不是标题——都按段落。
        assert_eq!(parse_markdown("#紧贴").blocks, vec![para("#紧贴")]);
        assert_eq!(
            parse_markdown("####### 七").blocks,
            vec![para("####### 七")]
        );
    }

    #[test]
    fn paragraph_soft_breaks_join_with_newline() {
        assert_eq!(
            parse_markdown("第一行\n第二行").blocks,
            vec![para("第一行\n第二行")]
        );
    }

    #[test]
    fn strong_emphasis_code_and_link_inlines() {
        let doc = parse_markdown("**粗** *斜* `码` [站](https://x.cn)");
        assert_eq!(
            doc.blocks,
            vec![Block::Paragraph(vec![
                Inline::Strong(vec![txt("粗")]),
                txt(" "),
                Inline::Emphasis(vec![txt("斜")]),
                txt(" "),
                Inline::Code("码".into()),
                txt(" "),
                Inline::Link {
                    label: vec![txt("站")],
                    href: "https://x.cn".into()
                },
            ])]
        );
        // 下划线变体 + 粗中嵌斜。
        let doc = parse_markdown("__粗__ _斜_ **粗中*斜*外**");
        assert_eq!(
            doc.blocks,
            vec![Block::Paragraph(vec![
                Inline::Strong(vec![txt("粗")]),
                txt(" "),
                Inline::Emphasis(vec![txt("斜")]),
                txt(" "),
                Inline::Strong(vec![
                    txt("粗中"),
                    Inline::Emphasis(vec![txt("斜")]),
                    txt("外")
                ]),
            ])]
        );
    }

    #[test]
    fn intraword_underscore_is_plain_text() {
        assert_eq!(parse_markdown("a_b_c").blocks, vec![para("a_b_c")]);
    }

    #[test]
    fn unmatched_delimiters_stay_literal() {
        assert_eq!(parse_markdown("**未闭合").blocks, vec![para("**未闭合")]);
        assert_eq!(parse_markdown("`未闭合").blocks, vec![para("`未闭合")]);
    }

    #[test]
    fn backslash_escapes_punctuation() {
        assert_eq!(
            parse_markdown(r"\*不是斜体\*").blocks,
            vec![para("*不是斜体*")]
        );
    }

    #[test]
    fn hard_break_two_trailing_spaces() {
        let doc = parse_markdown("第一行  \n第二行");
        assert_eq!(
            doc.blocks,
            vec![Block::Paragraph(vec![
                txt("第一行"),
                Inline::HardBreak,
                txt("第二行")
            ])]
        );
    }

    #[test]
    fn thematic_rule_variants() {
        for src in ["---", "***", "___", "- - -", "*****"] {
            assert_eq!(parse_markdown(src).blocks, vec![Block::Rule], "输入：{src}");
        }
    }

    #[test]
    fn fenced_code_block_with_lang_and_raw_content() {
        let doc = parse_markdown("```rust\nlet a = 1; // **不解析**\n```\n");
        assert_eq!(
            doc.blocks,
            vec![Block::CodeBlock {
                lang: "rust".into(),
                code: "let a = 1; // **不解析**".into(),
            }]
        );
    }

    #[test]
    fn tilde_fence_and_unclosed_fence_fall_back_to_paragraph() {
        let doc = parse_markdown("~~~\n纯文本\n~~~");
        assert_eq!(
            doc.blocks,
            vec![Block::CodeBlock {
                lang: String::new(),
                code: "纯文本".into()
            }]
        );
        // 半截围栏：围栏行起全部按段落原文（流式截断安全）。
        let doc = parse_markdown("前文\n```rust\n半截代码");
        assert_eq!(doc.blocks, vec![para("前文"), para("```rust\n半截代码")]);
    }

    #[test]
    fn unordered_list_with_nesting_and_continuation() {
        let doc = parse_markdown("- 甲\n- 乙\n  乙续\n  - 乙内\n+ 丙");
        let nested = Block::List {
            ordered: false,
            start: 0,
            items: vec![ListItem {
                blocks: vec![para("乙内")],
            }],
        };
        assert_eq!(
            doc.blocks,
            vec![Block::List {
                ordered: false,
                start: 0,
                items: vec![
                    ListItem {
                        blocks: vec![para("甲")]
                    },
                    ListItem {
                        blocks: vec![para("乙\n乙续"), nested]
                    },
                    ListItem {
                        blocks: vec![para("丙")]
                    },
                ],
            }]
        );
    }

    #[test]
    fn ordered_list_start_number_and_paren_marker() {
        let doc = parse_markdown("3. 三\n4) 四");
        assert_eq!(
            doc.blocks,
            vec![Block::List {
                ordered: true,
                start: 3,
                items: vec![
                    ListItem {
                        blocks: vec![para("三")]
                    },
                    ListItem {
                        blocks: vec![para("四")]
                    },
                ],
            }]
        );
    }

    #[test]
    fn quote_nested_and_with_list() {
        let doc = parse_markdown("> 引用一\n> > 深引用\n> - 条目");
        let inner_list = Block::List {
            ordered: false,
            start: 0,
            items: vec![ListItem {
                blocks: vec![para("条目")],
            }],
        };
        assert_eq!(
            doc.blocks,
            vec![Block::Quote(vec![
                para("引用一"),
                Block::Quote(vec![para("深引用")]),
                inner_list,
            ])]
        );
    }

    #[test]
    fn table_with_aligns_pads_and_truncates_rows() {
        let doc = parse_markdown("| 甲 | 乙 | 丙 |\n| :-- | :-: | --: |\n| 1 | 2 | 3 |\n| 长 |");
        assert_eq!(
            doc.blocks,
            vec![Block::Table {
                header: vec!["甲".into(), "乙".into(), "丙".into()],
                aligns: vec![Align::Left, Align::Center, Align::Right],
                rows: vec![
                    vec!["1".into(), "2".into(), "3".into()],
                    vec!["长".into(), String::new(), String::new()],
                ],
            }]
        );
        // 长行截断 + `\|` 转义。
        let doc = parse_markdown("| 头 |\n| --- |\n| a | b |\n| 竖\\|线 |");
        assert_eq!(
            doc.blocks,
            vec![Block::Table {
                header: vec!["头".into()],
                aligns: vec![Align::None],
                rows: vec![vec!["a".into()], vec!["竖|线".into()]],
            }]
        );
    }

    #[test]
    fn half_table_and_stray_delimiter_are_paragraph() {
        // 缺分隔行 → 整段段落。
        assert_eq!(
            parse_markdown("| a | b |\n| c |").blocks,
            vec![para("| a | b |\n| c |")]
        );
        // 分隔行列数不符 → 整段段落。
        assert_eq!(
            parse_markdown("| a | b |\n| --- |\n| 1 | 2 |").blocks,
            vec![para("| a | b |\n| --- |\n| 1 | 2 |")]
        );
        // 游离分隔行 → 段落。
        assert_eq!(parse_markdown("| --- |").blocks, vec![para("| --- |")]);
    }

    #[test]
    fn table_interrupts_paragraph_without_blank_line() {
        // 模型常把表格紧接在导语行后（无空行，流式输出亦如此）：表头行须
        // 打断段落独立成表，不得被段落收集吞成原文。
        let doc = parse_markdown(
            "未来三天（中央气象台）：\n| 日期 | 天气 | 气温 |\n|---|---|---|\n| 12/22 周二 | 晴转多云 | 3 / -6℃ |",
        );
        assert_eq!(
            doc.blocks,
            vec![
                para("未来三天（中央气象台）："),
                Block::Table {
                    header: vec!["日期".into(), "天气".into(), "气温".into()],
                    aligns: vec![Align::None, Align::None, Align::None],
                    rows: vec![vec![
                        "12/22 周二".into(),
                        "晴转多云".into(),
                        "3 / -6℃".into(),
                    ]],
                },
            ]
        );
    }

    #[test]
    fn pathological_input_never_panics() {
        // 超深引用/列表嵌套按段落摊平，不爆栈。
        let deep_quote = "> ".repeat(200) + "底";
        parse_markdown(&deep_quote);
        let deep_list = (0..200)
            .map(|i| format!("{}- 层", " ".repeat(i * 2)))
            .collect::<Vec<_>>()
            .join("\n");
        parse_markdown(&deep_list);
        // 孤标记与病态分隔行。
        for src in [
            "#", ">", "|", "*", "`", "\\", "1.", "-", "| :-- |", "***x***", "`a`",
        ] {
            parse_markdown(src);
        }
        // 超长分隔符行。
        parse_markdown(&"---".repeat(500));
    }

    #[test]
    fn blocks_split_on_blank_lines() {
        let doc = parse_markdown("段一\n\n段二");
        assert_eq!(doc.blocks, vec![para("段一"), para("段二")]);
    }

    #[test]
    fn unmatched_long_delimiter_runs_stay_literal() {
        // 定界符 run≥4 不得与自身残段配对产出空粗体（吞掉整串星号）。
        // （孤立 `____` 是分割线属正确行为，行内才是本用例。）
        assert_eq!(parse_markdown("a **** b").blocks, vec![para("a **** b")]);
        assert_eq!(parse_markdown("a ____ b").blocks, vec![para("a ____ b")]);
    }

    #[test]
    fn incremental_feed_keeps_complete_blocks_stable() {
        // 流式逐字喂入：旧解析的已成型块（除末块外）在新解析中逐字稳定——
        // 末块可随输入生长/变形，此前块不重排。
        let full = "段一\n\n- 甲\n- 乙\n\n```\ncode\n```\n\n段二";
        let mut prev: Option<Document> = None;
        for end in 1..=full.chars().count() {
            let prefix: String = full.chars().take(end).collect();
            let doc = parse_markdown(&prefix);
            if let Some(p) = &prev {
                let n = p.blocks.len();
                if n >= 2 {
                    assert!(doc.blocks.len() >= n - 1, "截断点 {end}：块数倒退");
                    assert_eq!(&p.blocks[..n - 1], &doc.blocks[..n - 1], "截断点 {end}");
                }
            }
            prev = Some(doc);
        }
    }
}
