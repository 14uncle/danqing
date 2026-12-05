//! @author 十四叔
//! @date 2026/12/05
//! 代码块三类 token 通用着色分词（关键字/字符串/注释）。
//!
//! 不按语言维护语法表：一份通用关键字表 + 通用定界符规则（`//`、`/* */`
//! 注释、`"` 字符串），词边界判定 ASCII 字母数字/下划线。任意截断输入
//! （未闭合字符串/块注释）按当前类别延伸到结尾，不 panic。

/// token 类别。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TokenClass {
    /// 普通代码文本。
    Plain,
    /// 注释（`//` 行注释、`/* */` 块注释）。
    Comment,
    /// 字符串（双引号，含转义；单引号不作定界符）。
    String,
    /// 关键字（通用表命中且词边界完整）。
    Keyword,
}

/// 分词段：全局字符区间 + 类别（连续覆盖全文，相邻同类已合并）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TokenSpan {
    /// 起始字符索引（含）。
    pub start: usize,
    /// 结束字符索引（不含）。
    pub end: usize,
    /// 类别。
    pub class: TokenClass,
}

/// 通用关键字表（一份表服务 C/Rust/JS 等常见片段，不按语言分表）。
const KEYWORDS: &[&str] = &[
    "fn", "let", "const", "var", "if", "else", "for", "while", "return", "struct", "impl", "enum",
    "match", "loop", "use", "pub", "static", "void", "int", "char", "bool", "class", "function",
    "true", "false", "self", "import", "def", "try", "throw",
];

/// 对代码文本分词。
pub fn highlight(code: &str) -> Vec<TokenSpan> {
    let chars: Vec<char> = code.chars().collect();
    let mut spans: Vec<TokenSpan> = Vec::new();
    let mut plain_start = 0usize;
    let mut i = 0usize;

    /// 收尾一段 [plain_start, i) 的 Plain，然后开新区间。
    macro_rules! cut_plain {
        ($end:expr, $class:expr) => {{
            if $end > plain_start {
                spans.push(TokenSpan {
                    start: plain_start,
                    end: $end,
                    class: TokenClass::Plain,
                });
            }
            spans.push(TokenSpan {
                start: $end,
                end: $end,
                class: $class,
            });
        }};
    }

    while i < chars.len() {
        // 行注释：`//` 到行尾（不含 \n）。
        if chars[i] == '/' && chars.get(i + 1) == Some(&'/') {
            cut_plain!(i, TokenClass::Comment);
            i += 2;
            while i < chars.len() && chars[i] != '\n' {
                i += 1;
            }
            finish_span(&mut spans, i);
            plain_start = i;
            continue;
        }
        // 块注释：`/*` 到 `*/` 或结尾（半截延伸到结尾）。
        if chars[i] == '/' && chars.get(i + 1) == Some(&'*') {
            cut_plain!(i, TokenClass::Comment);
            i += 2;
            while i < chars.len() {
                if chars[i] == '*' && chars.get(i + 1) == Some(&'/') {
                    i += 2;
                    break;
                }
                i += 1;
            }
            finish_span(&mut spans, i);
            plain_start = i;
            continue;
        }
        // 字符串：双引号（转义感知）到配对引号或结尾（半截延伸到结尾）。
        if chars[i] == '"' {
            cut_plain!(i, TokenClass::String);
            i += 1;
            while i < chars.len() {
                match chars[i] {
                    '\\' => i = (i + 2).min(chars.len()),
                    '"' => {
                        i += 1;
                        break;
                    }
                    _ => i += 1,
                }
            }
            finish_span(&mut spans, i);
            plain_start = i;
            continue;
        }
        // 关键字：词首边界 + 通用表命中。
        if chars[i].is_ascii_alphabetic() || chars[i] == '_' {
            let word_start = i;
            while i < chars.len() && (chars[i].is_ascii_alphanumeric() || chars[i] == '_') {
                i += 1;
            }
            let word: String = chars[word_start..i].iter().collect();
            if KEYWORDS.contains(&word.as_str()) {
                cut_plain!(word_start, TokenClass::Keyword);
                finish_span(&mut spans, i);
                plain_start = i;
            }
            continue;
        }
        i += 1;
    }
    if chars.len() > plain_start {
        spans.push(TokenSpan {
            start: plain_start,
            end: chars.len(),
            class: TokenClass::Plain,
        });
    }
    // 相邻同类合并（关键字紧邻等场景）。
    let mut merged: Vec<TokenSpan> = Vec::new();
    for span in spans {
        if span.end == span.start {
            continue;
        }
        match merged.last_mut() {
            Some(last) if last.class == span.class && last.end == span.start => {
                last.end = span.end;
            }
            _ => merged.push(span),
        }
    }
    merged
}

/// 当前开口段的结束位置推进（`cut_plain!` 已把开口段 start 记下）。
fn finish_span(spans: &mut [TokenSpan], end: usize) {
    if let Some(last) = spans.last_mut() {
        last.end = end;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 分词结果还原为 (片段文本, 类别) 列表，断言可读。
    fn segments(code: &str) -> Vec<(String, TokenClass)> {
        highlight(code)
            .into_iter()
            .map(|s| {
                (
                    code.chars().skip(s.start).take(s.end - s.start).collect(),
                    s.class,
                )
            })
            .collect()
    }

    #[test]
    fn highlights_comment_string_keyword() {
        let segs = segments(r#"fn f() { /* 块 */ let s = "串"; }"#);
        assert_eq!(
            segs,
            vec![
                ("fn".to_string(), TokenClass::Keyword),
                (" f() { ".to_string(), TokenClass::Plain),
                ("/* 块 */".to_string(), TokenClass::Comment),
                (" ".to_string(), TokenClass::Plain),
                ("let".to_string(), TokenClass::Keyword),
                (" s = ".to_string(), TokenClass::Plain),
                ("\"串\"".to_string(), TokenClass::String),
                ("; }".to_string(), TokenClass::Plain),
            ]
        );
    }

    #[test]
    fn text_sample_is_all_plain() {
        assert_eq!(
            segments("你好 world 123"),
            vec![("你好 world 123".to_string(), TokenClass::Plain)]
        );
    }

    #[test]
    fn keyword_requires_word_boundary() {
        // `iffy` 不是关键字（词边界），`fn` 是；同类相邻段合并。
        let segs = segments("iffy fn");
        assert_eq!(
            segs,
            vec![
                ("iffy ".to_string(), TokenClass::Plain),
                ("fn".to_string(), TokenClass::Keyword),
            ]
        );
    }

    #[test]
    fn line_comment_stops_at_newline() {
        let segs = segments("code // 注释\nnext");
        assert_eq!(
            segs,
            vec![
                ("code ".to_string(), TokenClass::Plain),
                ("// 注释".to_string(), TokenClass::Comment),
                ("\nnext".to_string(), TokenClass::Plain),
            ]
        );
    }

    #[test]
    fn trailing_backslash_escape_stays_in_bounds() {
        // 字符串中途遇结尾孤 `\`（流式截断）：span 区间不得越出字符数（公开 API 契约）。
        let code = "\"半截 \\";
        let n = code.chars().count();
        let spans = highlight(code);
        for s in &spans {
            assert!(s.end <= n, "span 越界：{:?} > {n}", s.end);
        }
        assert_eq!(spans.last().unwrap().class, TokenClass::String);
    }

    #[test]
    fn unterminated_tokens_extend_to_end_without_panic() {
        // 半截注释/字符串（流式截断）：类别延伸到结尾。
        assert_eq!(
            segments("半截 /* 块").last().unwrap().1,
            TokenClass::Comment
        );
        assert_eq!(
            segments("半截 // 行").last().unwrap().1,
            TokenClass::Comment
        );
        assert_eq!(segments("半截 \"串").last().unwrap().1, TokenClass::String);
        // 转义引号不提前闭合。
        assert_eq!(
            segments(r#""a\"b" 后"#).last().unwrap(),
            &(" 后".to_string(), TokenClass::Plain)
        );
    }
}
