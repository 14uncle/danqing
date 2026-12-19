//! @author 十四叔
//! @date 2026/12/19
//! 纯文本按字符预算切块：把超长单条纯文本切成有界的展示块
//! （SPEC-user-bubble-chunking-2026-12-19）。
//!
//! 纯逻辑零 UI：只做行扫描与字符预算打包，不碰 `TextBatch`、不解析字形。
//! 切分优先级：窗口内最后一个换行之后（含换行，`\r\n` 不拆开；窗口开头
//! 仅有行终止符时不单独切出纯换行块）→ 无换行则在恰好 `max_chars` 个
//! 字符处按字符边界硬切（不劈 UTF-8 码点）。
//! 所有块顺序拼接恒等于原文，不丢字符、不解析 Markdown。

/// 按字符预算把纯文本切成若干块。
///
/// 预算内（空串、`max_chars == 0`、字符数 ≤ `max_chars`）返回恰好一块且
/// 等于原文；超预算时优先在窗口内最后一个 `\n` 之后切（含换行，`\r\n`
/// 不拆；窗口开头仅有行终止符时不单独切出纯换行块），窗口内无换行则在
/// 恰好 `max_chars` 个字符处按字符边界硬切（不劈 UTF-8 码点）。所有块
/// 拼接恒等于原文；`max_chars > 0` 时每块非空且字符数 ≤ `max_chars`。
pub fn split_plain_text_chunks(source: &str, max_chars: usize) -> Vec<String> {
    let mut remaining = source.chars().count();
    if max_chars == 0 || remaining <= max_chars {
        return vec![source.to_string()];
    }
    let mut out = Vec::new();
    let mut rest = source;
    while remaining > max_chars {
        let mut seen = 0usize;
        let mut end = rest.len();
        let mut newline_cut: Option<(usize, usize)> = None;
        let mut has_content = false;
        for (i, ch) in rest.char_indices() {
            seen += 1;
            if !matches!(ch, '\n' | '\r') {
                has_content = true;
            }
            if ch == '\n' && has_content {
                newline_cut = Some((i + ch.len_utf8(), seen));
            }
            if seen == max_chars {
                end = i + ch.len_utf8();
                break;
            }
        }
        let (mut cut, mut used) = newline_cut.unwrap_or((end, seen));
        // 无换行可切且硬切边界恰好落在 \r 与 \n 之间：退一格在 \r 前切，
        // 不把 \r\n 拆开（预算为 1 且原文以 \r\n 开头时无法两全）。
        if newline_cut.is_none()
            && cut > 1
            && rest[..cut].ends_with('\r')
            && rest[cut..].starts_with('\n')
        {
            cut -= 1;
            used -= 1;
        }
        out.push(rest[..cut].to_string());
        rest = &rest[cut..];
        remaining -= used;
    }
    if !rest.is_empty() {
        out.push(rest.to_string());
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn strings(v: &[&str]) -> Vec<String> {
        v.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn within_budget_empty_and_zero_budget_are_identity() {
        assert_eq!(split_plain_text_chunks("", 10), strings(&[""]));
        assert_eq!(split_plain_text_chunks("短问句", 10), strings(&["短问句"]));
        let exact = "恰好十个字的文本内容";
        assert_eq!(exact.chars().count(), 10);
        assert_eq!(split_plain_text_chunks(exact, 10), strings(&[exact]));
        assert_eq!(
            split_plain_text_chunks("任意\n文本", 0),
            strings(&["任意\n文本"])
        );
    }

    #[test]
    fn prefers_newline_boundaries_and_concatenates_to_source() {
        let source = "第一行\n第二行\n第三行";
        let chunks = split_plain_text_chunks(source, 8);
        assert_eq!(chunks, strings(&["第一行\n第二行\n", "第三行"]));
        assert_eq!(chunks.concat(), source);
    }

    #[test]
    fn overlong_line_hard_cuts_on_char_boundary_without_breaking_utf8() {
        let source = "中😀文abc\n后面";
        let chunks = split_plain_text_chunks(source, 3);
        assert_eq!(chunks, strings(&["中😀文", "abc", "\n后面"]));
        assert_eq!(chunks.concat(), source);
        for chunk in &chunks {
            assert!(
                (1..=3).contains(&chunk.chars().count()),
                "每块非空且不超过预算：{chunk:?}"
            );
        }
    }

    #[test]
    fn newline_at_window_edge_and_crlf_are_kept_together() {
        assert_eq!(
            split_plain_text_chunks("abc\ndef", 4),
            strings(&["abc\n", "def"])
        );
        let source = "第一行\r\n第二行\r\n";
        let chunks = split_plain_text_chunks(source, 7);
        assert_eq!(chunks, strings(&["第一行\r\n", "第二行\r\n"]));
        assert!(
            chunks.iter().all(|c| !c.ends_with('\r')),
            "\\r\\n 不得拆开: {chunks:?}"
        );
        // 预算边界恰好落在 \r 与 \n 之间：退一格在 \r 前切，不拆 \r\n。
        let chunks = split_plain_text_chunks("第一行\r\n第二行", 4);
        assert_eq!(chunks, strings(&["第一行", "\r\n第二", "行"]));
        assert!(
            chunks
                .iter()
                .all(|c| !c.ends_with('\r') && !c.starts_with('\n')),
            "预算 ≥ 2 时 \\r\\n 不得拆开: {chunks:?}"
        );
    }

    #[test]
    fn newline_as_first_window_char_is_not_cut_alone() {
        // 窗口开头仅行终止符时不单独切出纯换行块（避免接缝出现零内容块）。
        let source = "字字字字\n文文文文文文";
        let chunks = split_plain_text_chunks(source, 4);
        assert_eq!(chunks, strings(&["字字字字", "\n文文文", "文文文"]));
        assert_eq!(chunks.concat(), source);
        assert!(split_plain_text_chunks("\nabc", 2) == strings(&["\na", "bc"]));
        let crlf = split_plain_text_chunks("字字字字\r\n文文文文文文", 4);
        assert_eq!(crlf, strings(&["字字字字", "\r\n文文", "文文文文"]));
        assert_eq!(crlf.concat(), "字字字字\r\n文文文文文文");
    }

    #[test]
    fn newline_only_text_produces_no_empty_chunks() {
        let source = "\n\n\n\n\n\n";
        let chunks = split_plain_text_chunks(source, 2);
        assert_eq!(chunks, strings(&["\n\n", "\n\n", "\n\n"]));
        assert_eq!(chunks.concat(), source);
    }

    #[test]
    fn mixed_giant_text_stays_bounded_and_lossless() {
        let source = "第一段中文内容😀混排 english\n".repeat(40);
        let budget = 37;
        let chunks = split_plain_text_chunks(&source, budget);
        assert!(chunks.len() > 2, "前提：应切出多块");
        assert_eq!(chunks.concat(), source, "拼接必须逐字符等于原文");
        for chunk in &chunks {
            let n = chunk.chars().count();
            assert!(n > 0 && n <= budget, "块字符数 {n} 越界");
        }
        // 每行结束处能整行装下时，块尾优先停在换行后。
        let first_lines: String = chunks[0].lines().map(|l| format!("{l}\n")).collect();
        assert!(
            first_lines == chunks[0],
            "首块应在换行边界结束: {:?}",
            chunks[0]
        );
    }
}
