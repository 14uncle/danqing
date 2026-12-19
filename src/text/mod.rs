//! @author 十四叔
//! @date 2026/07/17

//! 文本层: 字体加载/字形图集 + 选区模型/编码检测/宽度适配。
//!
//! 纯逻辑(CPU)层,不接触 GPU;渲染层负责把图集上传为纹理。

mod atlas;
mod chunk;
mod crlf;
pub mod fit;
mod font;
pub mod line_layout;
pub mod selection;

pub(crate) use atlas::resize_alpha;
pub use atlas::{AtlasError, GlyphAtlas, GlyphAtlasSet, GlyphInfo};
pub use chunk::split_plain_text_chunks;
pub use crlf::{to_crlf, to_lf};
pub use font::{Font, FontError, FontFamily, FontSet};
pub(crate) use font::{FontBase, FontWeight};
pub use line_layout::{Line, RunLine, RunSpan, break_lines, break_runs};
