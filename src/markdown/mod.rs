//! @author 十四叔
//! @date 2026/12/05
//! markdown 渲染组件（GFM 子集）：解析 → AST → 块级/行内渲染。
//!
//! 分层：`parse` 纯逻辑解析（零 UI）；渲染层（MD-2 起）消费 AST 走框架文本
//! 肌肉。元素集与容错口径见 `parse` 模块头。

mod highlight;
mod html;
mod parse;
mod render;
mod split;

pub use highlight::{TokenClass, TokenSpan, highlight};
pub use html::markdown_to_html;
pub use parse::{Align, Block, Document, Inline, ListItem, markdown_to_text, parse_markdown};
pub use render::{
    BlockKind, CODE_HEADER_H, CODE_PAD_Y, CODE_TEXT_PAD_X, Metrics, RenderBlock, RenderDoc,
    RenderLine, RenderSpan, TextStyle, render_markdown, render_markdown_capped,
};
pub use split::{MarkdownChunk, split_markdown_chunks};
