//! @author 十四叔
//! @date 2026/12/07
//! markdown → HTML 片段：复制富文本用（围炉条 17）。
//!
//! 覆盖 GFM 子集的块级/行内转写：标题/段落/列表/引用/围栏代码/表格/分割线，
//! 粗斜/行内码/链接。只转写不带 CSS；输出可直接进剪贴板 HTML flavor。

use crate::markdown::parse::{Block, Document, Inline, parse_inlines, parse_markdown};

/// markdown 文本 → HTML 片段（顶层无包裹；段落自带 `<p>`）。
pub fn markdown_to_html(md: &str) -> String {
    let doc: Document = parse_markdown(md);
    let mut out = String::new();
    blocks_to_html(&doc.blocks, &mut out);
    out
}

/// HTML 实体转义（文本/属性共用）。
fn escape(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

fn inlines_to_html(inlines: &[Inline], out: &mut String) {
    for node in inlines {
        match node {
            Inline::Text(t) => out.push_str(&escape(t)),
            Inline::Strong(inner) => {
                out.push_str("<strong>");
                inlines_to_html(inner, out);
                out.push_str("</strong>");
            }
            Inline::Emphasis(inner) => {
                out.push_str("<em>");
                inlines_to_html(inner, out);
                out.push_str("</em>");
            }
            Inline::Code(t) => {
                out.push_str("<code>");
                out.push_str(&escape(t));
                out.push_str("</code>");
            }
            Inline::Link { label, href } => {
                out.push_str("<a href=\"");
                out.push_str(&escape(href));
                out.push_str("\">");
                inlines_to_html(label, out);
                out.push_str("</a>");
            }
            Inline::HardBreak => out.push_str("<br>"),
        }
    }
}

fn blocks_to_html(blocks: &[Block], out: &mut String) {
    for block in blocks {
        match block {
            Block::Heading { level, inlines } => {
                out.push_str("<h");
                out.push_str(&level.to_string());
                out.push('>');
                inlines_to_html(inlines, out);
                out.push_str("</h");
                out.push_str(&level.to_string());
                out.push('>');
            }
            Block::Paragraph(inlines) => {
                out.push_str("<p>");
                inlines_to_html(inlines, out);
                out.push_str("</p>");
            }
            Block::Rule => out.push_str("<hr>"),
            Block::Quote(inner) => {
                out.push_str("<blockquote>");
                blocks_to_html(inner, out);
                out.push_str("</blockquote>");
            }
            Block::CodeBlock { lang, code } => {
                out.push_str("<pre><code");
                if !lang.is_empty() {
                    out.push_str(" class=\"language-");
                    out.push_str(&escape(lang));
                    out.push('"');
                }
                out.push('>');
                out.push_str(&escape(code));
                out.push_str("</code></pre>");
            }
            Block::Table {
                header,
                aligns: _,
                rows,
            } => {
                out.push_str("<table><thead><tr>");
                for cell in header {
                    out.push_str("<th>");
                    inlines_to_html(&parse_inlines(cell), out);
                    out.push_str("</th>");
                }
                out.push_str("</tr></thead><tbody>");
                for row in rows {
                    out.push_str("<tr>");
                    for cell in row {
                        out.push_str("<td>");
                        inlines_to_html(&parse_inlines(cell), out);
                        out.push_str("</td>");
                    }
                    out.push_str("</tr>");
                }
                out.push_str("</tbody></table>");
            }
            Block::List {
                ordered,
                start,
                items,
            } => {
                if *ordered {
                    out.push_str("<ol");
                    if *start != 1 {
                        out.push_str(" start=\"");
                        out.push_str(&start.to_string());
                        out.push('"');
                    }
                    out.push('>');
                } else {
                    out.push_str("<ul>");
                }
                for item in items {
                    out.push_str("<li>");
                    blocks_to_html(&item.blocks, out);
                    out.push_str("</li>");
                }
                out.push_str(if *ordered { "</ol>" } else { "</ul>" });
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::markdown_to_html;

    #[test]
    fn inline_styles_escape_and_entity_safe() {
        assert_eq!(
            markdown_to_html("**粗**和`码`"),
            "<p><strong>粗</strong>和<code>码</code></p>"
        );
        assert_eq!(
            markdown_to_html("a < b & \"c\""),
            "<p>a &lt; b &amp; &quot;c&quot;</p>"
        );
    }

    #[test]
    fn lists_code_and_table_render_structural_html() {
        assert_eq!(
            markdown_to_html("- 甲\n- 乙"),
            "<ul><li><p>甲</p></li><li><p>乙</p></li></ul>"
        );
        let html = markdown_to_html("```rust\nlet x = 1 < 2;\n```");
        assert_eq!(
            html,
            "<pre><code class=\"language-rust\">let x = 1 &lt; 2;</code></pre>"
        );
        assert_eq!(
            markdown_to_html("| 甲 |\n| --- |\n| 乙 |"),
            "<table><thead><tr><th>甲</th></tr></thead><tbody><tr><td>乙</td></tr></tbody></table>"
        );
    }

    #[test]
    fn table_cells_keep_inline_semantics() {
        // review（2026-12-08）：单元格走 parse_inlines 与 render 侧同语义——
        // 曾可被「简化」成裸转义，`**粗**` 静默上屏。
        assert_eq!(
            markdown_to_html("| **粗** |\n| --- |\n| *乙* |"),
            "<table><thead><tr><th><strong>粗</strong></th></tr></thead><tbody><tr><td><em>乙</em></td></tr></tbody></table>"
        );
    }

    #[test]
    fn heading_quote_and_rule() {
        assert_eq!(markdown_to_html("## 标"), "<h2>标</h2>");
        assert_eq!(
            markdown_to_html("> 引"),
            "<blockquote><p>引</p></blockquote>"
        );
        assert_eq!(markdown_to_html("---"), "<hr>");
    }
}
