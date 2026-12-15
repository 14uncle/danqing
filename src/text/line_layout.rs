//! @author 十四叔
//! @date 2026/07/18

//! 多行文本排版:按字符宽度贪心换行,并遵守行首/行尾禁则(避头尾追出,push-out)。
//!
//! 本模块为纯逻辑,不依赖 GPU 或平台 API。
//! 调用方提供字符宽度测量回调(通常来自 `TextBatch` 或 `Font`)。

/// 一行文本在原文本中的字符区间与像素宽度。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Line {
    /// 起始字符索引(含)。
    pub start: usize,
    /// 结束字符索引(不含)。
    pub end: usize,
    /// 该行像素宽度。
    pub width: f32,
}

impl Line {
    /// 空行。
    pub const fn empty() -> Self {
        Self {
            start: 0,
            end: 0,
            width: 0.0,
        }
    }

    /// 字符数量。
    pub const fn len(&self) -> usize {
        self.end - self.start
    }

    /// 是否为空行。
    pub const fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

/// 行首禁则：这些字符（收尾标点 / 闭括号 / 收引号 / 省略号与破折号）不可出现在行首。
///
/// `…`/`—` 同时（因禁行首）天然防止成对 `……`/`——` 被拆到两行。
fn cannot_start_line(ch: char) -> bool {
    matches!(
        ch,
        '，' | '。'
            | '、'
            | '；'
            | '：'
            | '？'
            | '！'
            | '）'
            | '］'
            | '｝'
            | '」'
            | '』'
            | '】'
            | '》'
            | '〉'
            | '”'
            | '’'
            | '…'
            | '—'
            | '·'
            | ','
            | '.'
            | ';'
            | ':'
            | '?'
            | '!'
            | ')'
            | ']'
            | '}'
    )
}

/// 行尾禁则：这些字符（开头括号 / 开引号）不可出现在行尾。
fn cannot_end_line(ch: char) -> bool {
    matches!(
        ch,
        '（' | '［' | '｛' | '「' | '『' | '【' | '《' | '〈' | '“' | '‘' | '(' | '[' | '{'
    )
}

/// 选断点（行首/行尾禁则，SPEC-line-break-kinsoku）：下一字符将超宽时，返回旧行
/// 应保留的字符数 `keep`（`1..=line.len()`），`line[keep..]` 连同 `next` 追出到
/// 新行。
///
/// 从贪心断点 `k = line.len()`（旧行全留、新行仅 `next`）向下搜最大合法 `k`：
/// 新行首字符不得属禁行首，旧行末字符不得属禁行尾，且新行宽（`line[k..]` +
/// `next_width`）不得超 `max_width`。`k` 最小为 1（旧行至少留一字）；更小 `k`
/// 只会把更多字符追出、新行更宽，故一旦超预算或整行找不到合法断点即回退贪心
/// `line.len()`（保证进展、不空行、行宽不越界优先于禁则；超宽单字照旧独占）。
fn kinsoku_break_index<T>(
    line: &[T],
    next: char,
    next_width: f32,
    char_at: impl Fn(&T) -> char,
    width_at: impl Fn(&T) -> f32,
    max_width: f32,
) -> usize {
    let n = line.len();
    for k in (1..=n).rev() {
        let pushed_width: f32 = next_width + line[k..].iter().map(&width_at).sum::<f32>();
        if pushed_width > max_width {
            return n;
        }
        let first_new = if k < n { char_at(&line[k]) } else { next };
        let last_old = char_at(&line[k - 1]);
        if !cannot_start_line(first_new) && !cannot_end_line(last_old) {
            return k;
        }
    }
    n
}

/// 对文本进行换行,返回每行的字符区间与宽度。
///
/// - 遇到 `\n` 强制换行。
/// - 当前行累积宽度超过 `max_width` 时按字符换行。
/// - 串行边界遵守行首/行尾禁则（[`kinsoku_break_index`]）：收尾标点不起行、
///   开括号/开引号不收行，必要时把行尾若干字符追出到新行；无可选断点回退贪心。
/// - 单个字符宽度即超过 `max_width` 时,该字符独占一行(避免死循环)。
/// - `max_width <= 0.0` 时不换行,仅按 `\n` 分段（不做禁则）。
pub fn break_lines(text: &str, max_width: f32, measure: &mut dyn FnMut(char) -> f32) -> Vec<Line> {
    if text.is_empty() {
        return vec![Line::empty()];
    }

    let mut lines = Vec::new();
    let mut line_start = 0usize;
    let mut line_width = 0.0f32;
    // 当前行缓冲（字符 + 宽度）：禁则追出时回溯挪字，宽度复用已测值不重测。
    let mut line_buf: Vec<(char, f32)> = Vec::new();
    let wrap = max_width > 0.0;

    for (char_idx, ch) in text.chars().enumerate() {
        if ch == '\n' {
            lines.push(Line {
                start: line_start,
                end: char_idx,
                width: line_width,
            });
            line_buf.clear();
            line_start = char_idx + 1;
            line_width = 0.0;
            continue;
        }

        let char_width = measure(ch);

        if wrap && !line_buf.is_empty() && line_width + char_width > max_width {
            // 当前行已满；按禁则选断点，把追出部分挪到新行。
            let keep = kinsoku_break_index(
                &line_buf,
                ch,
                char_width,
                |(c, _)| *c,
                |(_, w)| *w,
                max_width,
            );
            let keep_width: f32 = line_buf[..keep].iter().map(|(_, w)| *w).sum();
            lines.push(Line {
                start: line_start,
                end: line_start + keep,
                width: keep_width,
            });
            let mut carried: Vec<(char, f32)> = line_buf.split_off(keep);
            line_start += keep;
            carried.push((ch, char_width));
            line_width = carried.iter().map(|(_, w)| *w).sum();
            line_buf = carried;
        } else {
            // 继续当前行(即使单个字符超宽,也先让它占一行)。
            line_buf.push((ch, char_width));
            line_width += char_width;
        }
    }

    // 最后一行。三种情形需要落一行:
    // - 仍有未结束的内容(行已开启但循环未关闭)
    // - 空文本(必须有一行占位)
    // - 文本以 '\n' 结尾(光标需要落在换行后的新行,故追加空行占位)
    let has_unfinished = !line_buf.is_empty();
    let ends_with_newline = text.ends_with('\n');
    if has_unfinished || lines.is_empty() || ends_with_newline {
        // 占位空行(start == end, width = 0)用于文本以 '\n' 结尾或全空场景;
        // 否则取循环结束时的累计 end/width。
        let (end, width) = if has_unfinished {
            (text.chars().count(), line_width)
        } else {
            (line_start, 0.0)
        };
        lines.push(Line {
            start: line_start,
            end,
            width,
        });
    }

    lines
}

/// 多样式排版的一行:样式段按行内顺序排列。
#[derive(Debug, Clone, PartialEq)]
pub struct RunLine {
    /// 行内样式段(按输入 run 边界与行边界切分,相邻段样式可相同)。
    pub spans: Vec<RunSpan>,
    /// 行像素宽。
    pub width: f32,
}

/// 多样式行内样式段:全局字符区间 + 样式 id + 段像素宽。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RunSpan {
    /// 全局起始字符索引(含,跨 run 累计)。
    pub start: usize,
    /// 全局结束字符索引(不含)。
    pub end: usize,
    /// 样式 id(语义由调用方定义)。
    pub style: usize,
    /// 段像素宽。
    pub width: f32,
}

/// 当前行缓冲的一段（`break_runs` 追出重排用）。
struct RunPiece {
    /// 全局字符序号。
    gi: usize,
    /// 字符。
    ch: char,
    /// 样式 id。
    style: usize,
    /// 段像素宽。
    width: f32,
}

/// 把一行缓冲按样式合并切段：相邻同样式并入同一段，返回 [`RunSpan`] 序列。
fn line_spans(buf: &[RunPiece]) -> Vec<RunSpan> {
    let mut spans: Vec<RunSpan> = Vec::new();
    for p in buf {
        match spans.last_mut() {
            Some(s) if s.style == p.style && s.end == p.gi => {
                s.end = p.gi + 1;
                s.width += p.width;
            }
            _ => spans.push(RunSpan {
                start: p.gi,
                end: p.gi + 1,
                style: p.style,
                width: p.width,
            }),
        }
    }
    spans
}

/// 对多样式文本换行,返回每行的样式段与宽度。
///
/// - `runs` 为 (样式 id, 文本) 序列;文本内 `\n` 强制换行(计入全局字符序号,不占宽)。
/// - 换行规则与 [`break_lines`] 一致:贪心按宽度换行、行首/行尾禁则追出
///   ([`kinsoku_break_index`])、单字符超宽独占、`max_width <= 0.0` 不换行仅按 `\n`
///   分段;尾行落行口径同款。
/// - 样式段在样式切换与行边界处切开;相邻同样式 runs 并入同一段;追出时样式段
///   随字符一起挪到新行按新行边界重切。
pub fn break_runs(
    runs: &[(usize, &str)],
    max_width: f32,
    measure: &mut dyn FnMut(char, usize) -> f32,
) -> Vec<RunLine> {
    if runs.is_empty() {
        return vec![RunLine {
            spans: Vec::new(),
            width: 0.0,
        }];
    }
    let wrap = max_width > 0.0;
    let mut lines: Vec<RunLine> = Vec::new();
    // 当前行缓冲（序、字符、样式、宽度）：追出时按新行边界重切样式段。
    let mut buf: Vec<RunPiece> = Vec::new();
    let mut line_width = 0.0f32;
    let mut gi = 0usize;
    let mut ends_with_newline = false;

    for &(style, text) in runs {
        for ch in text.chars() {
            if ch == '\n' {
                lines.push(RunLine {
                    spans: line_spans(&buf),
                    width: line_width,
                });
                buf.clear();
                line_width = 0.0;
                gi += 1;
                ends_with_newline = true;
                continue;
            }
            ends_with_newline = false;
            let w = measure(ch, style);
            if wrap && !buf.is_empty() && line_width + w > max_width {
                // 行满断行:按禁则选断点,追出部分连同样式一起挪到新行。
                let keep = kinsoku_break_index(&buf, ch, w, |p| p.ch, |p| p.width, max_width);
                let keep_width: f32 = buf[..keep].iter().map(|p| p.width).sum();
                lines.push(RunLine {
                    spans: line_spans(&buf[..keep]),
                    width: keep_width,
                });
                let mut carried: Vec<RunPiece> = buf.split_off(keep);
                line_width = carried.iter().map(|p| p.width).sum::<f32>() + w;
                carried.push(RunPiece {
                    gi,
                    ch,
                    style,
                    width: w,
                });
                buf = carried;
            } else {
                buf.push(RunPiece {
                    gi,
                    ch,
                    style,
                    width: w,
                });
                line_width += w;
            }
            gi += 1;
        }
    }
    // 尾行落行口径与 break_lines 一致:未完内容 / 空输入占位 / 以 '\n' 结尾占位。
    if !buf.is_empty() || lines.is_empty() || ends_with_newline {
        lines.push(RunLine {
            spans: line_spans(&buf),
            width: line_width,
        });
    }
    lines
}

#[cfg(test)]
mod tests {
    use super::*;
    /// 固定宽度字体测量器:每个字符宽 10.0,换行符不会被调用。
    fn fixed_width(ch: char) -> f32 {
        let _ = ch;
        10.0
    }

    /// 固定宽度多样式测量器:每个字符宽 10.0(无视样式)。
    fn fixed_width_runs(ch: char, style: usize) -> f32 {
        let _ = (ch, style);
        10.0
    }

    #[test]
    fn runs_mixed_styles_span_slicing() {
        // 两样式一段落:40px 行宽 → 每行 4 字符;span 按样式与行边界切。
        let runs = [(0usize, "abcd"), (1, "efgh")];
        let lines = break_runs(&runs, 40.0, &mut fixed_width_runs);
        assert_eq!(lines.len(), 2);
        assert_eq!(
            lines[0].spans,
            vec![RunSpan {
                start: 0,
                end: 4,
                style: 0,
                width: 40.0
            }]
        );
        assert_eq!(
            lines[1].spans,
            vec![RunSpan {
                start: 4,
                end: 8,
                style: 1,
                width: 40.0
            }]
        );
    }

    #[test]
    fn runs_same_line_keeps_style_boundary() {
        let runs = [(0usize, "abc"), (1, "def")];
        let lines = break_runs(&runs, 100.0, &mut fixed_width_runs);
        assert_eq!(lines.len(), 1);
        assert_eq!(
            lines[0].spans,
            vec![
                RunSpan {
                    start: 0,
                    end: 3,
                    style: 0,
                    width: 30.0
                },
                RunSpan {
                    start: 3,
                    end: 6,
                    style: 1,
                    width: 30.0
                },
            ]
        );
        assert_eq!(lines[0].width, 60.0);
    }

    #[test]
    fn runs_wrap_splits_span_mid_run() {
        let runs = [(0usize, "abcdef")];
        let lines = break_runs(&runs, 30.0, &mut fixed_width_runs);
        assert_eq!(lines.len(), 2);
        assert_eq!(
            lines[0].spans,
            vec![RunSpan {
                start: 0,
                end: 3,
                style: 0,
                width: 30.0
            }]
        );
        assert_eq!(
            lines[1].spans,
            vec![RunSpan {
                start: 3,
                end: 6,
                style: 0,
                width: 30.0
            }]
        );
    }

    #[test]
    fn runs_per_style_measure_widths() {
        // style 0 宽 10、style 1 宽 20 → 断点与行宽按样式累计。
        let mut measure = |ch: char, style: usize| {
            let _ = ch;
            if style == 0 { 10.0 } else { 20.0 }
        };
        let runs = [(0usize, "aa"), (1, "bb")];
        let lines = break_runs(&runs, 50.0, &mut measure);
        // a(10)+a(10)+b(20)=40,再 b(20)=60 超 50 → 断行。
        assert_eq!(lines.len(), 2);
        assert_eq!(
            lines[0].spans,
            vec![
                RunSpan {
                    start: 0,
                    end: 2,
                    style: 0,
                    width: 20.0
                },
                RunSpan {
                    start: 2,
                    end: 3,
                    style: 1,
                    width: 20.0
                },
            ]
        );
        assert_eq!(lines[0].width, 40.0);
        assert_eq!(
            lines[1].spans,
            vec![RunSpan {
                start: 3,
                end: 4,
                style: 1,
                width: 20.0
            }]
        );
    }

    #[test]
    fn runs_newline_and_placeholder_lines() {
        let runs = [(0usize, "ab\ncd")];
        let lines = break_runs(&runs, 100.0, &mut fixed_width_runs);
        assert_eq!(lines.len(), 2);
        assert_eq!(
            lines[0].spans,
            vec![RunSpan {
                start: 0,
                end: 2,
                style: 0,
                width: 20.0
            }]
        );
        assert_eq!(
            lines[1].spans,
            vec![RunSpan {
                start: 3,
                end: 5,
                style: 0,
                width: 20.0
            }]
        );
        // 空输入落一行占位;结尾换行追加占位空行(与 break_lines 同口径)。
        assert_eq!(break_runs(&[], 100.0, &mut fixed_width_runs).len(), 1);
        let lines = break_runs(&[(0usize, "a\n")], 100.0, &mut fixed_width_runs);
        assert_eq!(lines.len(), 2);
        assert!(lines[1].spans.is_empty());
    }

    #[test]
    fn runs_match_break_lines_single_style() {
        for (text, max) in [
            ("abcdef", 30.0),
            ("你好世界", 40.0),
            ("ab\ncd", 100.0),
            ("ab\n", 50.0),
            ("", 50.0),
        ] {
            let expected = break_lines(text, max, &mut |ch| {
                let _ = ch;
                10.0
            });
            let got = break_runs(&[(0usize, text)], max, &mut fixed_width_runs);
            assert_eq!(got.len(), expected.len(), "文本：{text:?}");
            for (g, e) in got.iter().zip(&expected) {
                assert_eq!(g.width, e.width, "文本：{text:?}");
            }
        }
    }

    #[test]
    fn runs_no_wrap_and_oversized_char() {
        // max_width<=0 只按 \n 分段。
        let lines = break_runs(&[(0usize, "abcdef")], 0.0, &mut fixed_width_runs);
        assert_eq!(lines.len(), 1);
        // 单字符超宽独占一行(避免死循环)。
        let mut big = |ch: char, style: usize| {
            let _ = (ch, style);
            100.0
        };
        let lines = break_runs(&[(0usize, "ab")], 50.0, &mut big);
        assert_eq!(lines.len(), 2);
        assert_eq!(
            lines[0].spans,
            vec![RunSpan {
                start: 0,
                end: 1,
                style: 0,
                width: 100.0
            }]
        );
    }

    #[test]
    fn empty_text_yields_one_empty_line() {
        let lines = break_lines("", 100.0, &mut fixed_width);
        assert_eq!(lines, vec![Line::empty()]);
    }

    #[test]
    fn explicit_newline_breaks() {
        let lines = break_lines("ab\ncd", 100.0, &mut fixed_width);
        assert_eq!(lines.len(), 2);
        assert_eq!(lines[0].start, 0);
        assert_eq!(lines[0].end, 2);
        assert_eq!(lines[0].width, 20.0);
        assert_eq!(lines[1].start, 3);
        assert_eq!(lines[1].end, 5);
        assert_eq!(lines[1].width, 20.0);
    }

    #[test]
    fn soft_wrap_at_max_width() {
        let lines = break_lines("abcdef", 30.0, &mut fixed_width);
        assert_eq!(lines.len(), 2);
        assert_eq!(lines[0].end, 3);
        assert_eq!(lines[0].width, 30.0);
        assert_eq!(lines[1].start, 3);
        assert_eq!(lines[1].end, 6);
        assert_eq!(lines[1].width, 30.0);
    }

    #[test]
    fn oversized_word_occupies_own_line() {
        let lines = break_lines("abc", 25.0, &mut fixed_width);
        // 每字符 10,ab=20 不超过 25,abc=30 超过,所以 "ab" 一行,"c" 一行。
        assert_eq!(lines.len(), 2);
        assert_eq!(lines[0].end, 2);
        assert_eq!(lines[0].width, 20.0);
        assert_eq!(lines[1].start, 2);
        assert_eq!(lines[1].end, 3);
        assert_eq!(lines[1].width, 10.0);
    }

    #[test]
    fn single_char_wider_than_max_width() {
        let mut measure = |ch: char| {
            let _ = ch;
            100.0
        };
        let lines = break_lines("ab", 50.0, &mut measure);
        assert_eq!(lines.len(), 2);
        assert_eq!(lines[0].len(), 1);
        assert_eq!(lines[1].len(), 1);
    }

    #[test]
    fn cjk_characters_wrap_individually() {
        // 模拟每个 CJK 字符宽 20.0,允许每行两个字符。
        let mut measure = |ch: char| {
            let _ = ch;
            20.0
        };
        let lines = break_lines("你好世界", 40.0, &mut measure);
        assert_eq!(lines.len(), 2);
        assert_eq!(lines[0].len(), 2);
        assert_eq!(lines[1].len(), 2);
        assert_eq!(lines[0].width, 40.0);
        assert_eq!(lines[1].width, 40.0);
    }

    #[test]
    fn non_positive_max_width_does_not_wrap() {
        let lines = break_lines("abcdef", 0.0, &mut fixed_width);
        assert_eq!(lines.len(), 1);
        assert_eq!(lines[0].end, 6);
        assert_eq!(lines[0].width, 60.0);
    }

    #[test]
    fn trailing_newline_emits_placeholder_line() {
        // 文本以 '\n' 结尾时,必须追加一行占位空行,
        // 否则光标落在末尾 '\n' 之后找不到归属行,
        // 会 fallback 到最后一行(== 第一行),造成 caret 视觉跑回首行。
        let lines = break_lines("ab\n", 100.0, &mut fixed_width);
        assert_eq!(lines.len(), 2);
        assert_eq!(lines[0].start, 0);
        assert_eq!(lines[0].end, 2);
        assert_eq!(lines[0].width, 20.0);
        assert_eq!(lines[1].start, 3);
        assert_eq!(lines[1].end, 3);
        assert!(lines[1].is_empty());
        assert_eq!(lines[1].width, 0.0);
    }

    #[test]
    fn only_newline_yields_two_empty_lines() {
        let lines = break_lines("\n", 100.0, &mut fixed_width);
        assert_eq!(lines.len(), 2);
        assert!(lines[0].is_empty());
        assert!(lines[1].is_empty());
    }

    #[test]
    fn trailing_newline_after_blank_line_keeps_blank_placeholder() {
        let lines = break_lines("ab\n\n", 100.0, &mut fixed_width);
        assert_eq!(lines.len(), 3);
        assert_eq!(lines[0].end, 2);
        assert!(lines[1].is_empty());
        assert!(lines[2].is_empty());
    }

    // ---- 行首/行尾禁则（SPEC-line-break-kinsoku-2026-12-15）：追出 push-out ----

    /// 按字符索引把每行还原成字符串（断言折行结果可读）。
    fn line_texts(text: &str, lines: &[Line]) -> Vec<String> {
        let chars: Vec<char> = text.chars().collect();
        lines
            .iter()
            .map(|l| chars[l.start..l.end].iter().collect())
            .collect()
    }

    /// 行首禁则：收尾标点不得起行——`。` 随 `三` 一起追出到新行。
    #[test]
    fn kinsoku_closing_punctuation_does_not_start_line() {
        let text = "一二三。";
        let lines = break_lines(text, 30.0, &mut fixed_width);
        assert_eq!(line_texts(text, &lines), vec!["一二", "三。"]);
        assert_eq!(lines[0].width, 20.0);
        assert_eq!(lines[1].width, 20.0);
    }

    /// 行尾禁则：开括号不得收行——`（` 追出到新行行首。
    #[test]
    fn kinsoku_opening_bracket_does_not_end_line() {
        let text = "一二（三）";
        let lines = break_lines(text, 30.0, &mut fixed_width);
        assert_eq!(line_texts(text, &lines), vec!["一二", "（三）"]);
        assert_eq!(lines[0].width, 20.0);
        assert_eq!(lines[1].width, 30.0);
    }

    /// 连续禁则字符：断点逐字回溯直到合法（不得越界、不得丢字）。
    #[test]
    fn kinsoku_consecutive_closing_punctuation_backtracks() {
        let text = "一二）」三";
        let lines = break_lines(text, 30.0, &mut fixed_width);
        assert_eq!(line_texts(text, &lines), vec!["一", "二）」", "三"]);
        assert_eq!(lines.iter().map(Line::len).sum::<usize>(), 5);
        assert!(lines.iter().all(|l| l.width <= 30.0));
    }

    /// `…` 禁行首，成对省略号不被拆到两行。
    #[test]
    fn kinsoku_ellipsis_pair_stays_together() {
        let text = "一二三……";
        let lines = break_lines(text, 30.0, &mut fixed_width);
        assert_eq!(line_texts(text, &lines), vec!["一二", "三……"]);
        assert_eq!(lines[1].width, 30.0);
    }

    /// 兜底：窄行（仅容 1 字）号首标点无可选断点时回退贪心——不 panic、不丢字、不空行。
    #[test]
    fn kinsoku_falls_back_to_greedy_when_no_valid_break() {
        let text = "一。二";
        let lines = break_lines(text, 10.0, &mut fixed_width);
        assert_eq!(line_texts(text, &lines), vec!["一", "。", "二"]);
        assert!(lines.iter().all(|l| !l.is_empty()));
        assert_eq!(lines.iter().map(Line::len).sum::<usize>(), 3);
    }

    /// ASCII 常用标点同样遵守禁则（禁行首 `,` / 禁行尾 `(`）。
    #[test]
    fn kinsoku_ascii_punctuation_push_out() {
        let text = "abc,";
        let lines = break_lines(text, 30.0, &mut fixed_width);
        assert_eq!(line_texts(text, &lines), vec!["ab", "c,"]);
        let text = "ab(c";
        let lines = break_lines(text, 30.0, &mut fixed_width);
        assert_eq!(line_texts(text, &lines), vec!["ab", "(c"]);
    }

    /// 追出会让新行超预算时回退贪心（行宽不越界优先于禁则）。
    #[test]
    fn kinsoku_push_out_that_would_overflow_falls_back_to_greedy() {
        // 'a'=2, '('=12, '。'=16, max 50：贪心行 "a((("=38；追出 '。' 会把
        // "(((" + "。" = 52 超 50 → 回退贪心：行1 "a((("、行2 "。"，行宽均 ≤50。
        let mut measure = |ch: char| match ch {
            'a' => 2.0,
            '(' => 12.0,
            '。' => 16.0,
            _ => 10.0,
        };
        let text = "a(((。";
        let lines = break_lines(text, 50.0, &mut measure);
        assert_eq!(line_texts(text, &lines), vec!["a(((", "。"]);
        assert!(lines.iter().all(|l| l.width <= 50.0));
    }

    /// break_runs 追出：样式段按新行边界重切、样式归属随字符走、相邻同样式合并。
    #[test]
    fn runs_kinsoku_push_out_reslices_spans() {
        let runs = [(0usize, "一二"), (1, "）。")];
        let lines = break_runs(&runs, 30.0, &mut fixed_width_runs);
        assert_eq!(lines.len(), 2);
        assert_eq!(
            lines[0].spans,
            vec![RunSpan {
                start: 0,
                end: 1,
                style: 0,
                width: 10.0
            }]
        );
        assert_eq!(lines[0].width, 10.0);
        assert_eq!(
            lines[1].spans,
            vec![
                RunSpan {
                    start: 1,
                    end: 2,
                    style: 0,
                    width: 10.0
                },
                RunSpan {
                    start: 2,
                    end: 4,
                    style: 1,
                    width: 20.0
                },
            ]
        );
        assert_eq!(lines[1].width, 30.0);
    }

    /// break_runs 与 break_lines 在含标点样本上逐行区间/宽度一致（禁则同源）。
    #[test]
    fn runs_kinsoku_matches_break_lines_ranges() {
        for (text, max) in [
            ("一二三。", 30.0),
            ("一二（三）", 30.0),
            ("一二）」三", 30.0),
            ("一。二", 10.0),
            ("一二三……", 30.0),
            ("abc,", 30.0),
            ("ab(c", 30.0),
        ] {
            let expected = break_lines(text, max, &mut fixed_width);
            let got = break_runs(&[(0usize, text)], max, &mut fixed_width_runs);
            assert_eq!(got.len(), expected.len(), "文本：{text:?}");
            for (g, e) in got.iter().zip(&expected) {
                assert_eq!(g.width, e.width, "宽度不一致：{text:?}");
                if let (Some(first), Some(last)) = (g.spans.first(), g.spans.last()) {
                    assert_eq!(
                        (first.start, last.end),
                        (e.start, e.end),
                        "区间不一致：{text:?}"
                    );
                } else {
                    assert!(e.is_empty(), "空行不一致：{text:?}");
                }
            }
        }
    }
}
