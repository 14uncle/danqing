//! @author 十四叔
//! @date 2026/12/05
//! Markdown 组件：GFM 子集解析 → 排版 → 逐段绘制。
//!
//! 样式颜色一律走 `Theme` token（正文/次级/危险/accent/surface/分割线），
//! 不自定义颜色。单字体现实：粗体/标题走「双绘 faux-bold」，斜体仅保留
//! 样式槽位（现役字体无斜体字形）；代码块轻底色 + 三类 token 着色
//! （关键字 accent / 字符串 danger / 注释次级），链接 accent + 下划线。

use std::any::Any;

use crate::markdown::{
    BlockKind, Metrics, RenderDoc, TextStyle, TokenClass, parse_markdown, render_markdown,
};
use crate::render::{RectBatch, TextBatch};
use crate::widget::Widget;
use crate::{Color, Constraints, LightTheme, Rect, Size, Theme};

/// 内容绑定闭包：从类型擦除的应用状态产出 markdown 文本。
type ContentBinding = Box<dyn Fn(&dyn Any) -> String>;

/// markdown 显示组件。
///
/// 内容可静态 ([`Markdown::new`]) 或绑定状态 ([`Markdown::bind`])；
/// 解析排版在 `layout` 按宽度缓存，`paint` 逐块逐行逐段绘制。
pub struct Markdown {
    content: String,
    binding: Option<ContentBinding>,
    base_px: u16,
    text_color: Color,
    secondary_color: Color,
    accent_color: Color,
    danger_color: Color,
    divider_color: Color,
    code_bg: Color,
    code_radius: f32,
    /// 排版缓存：(排版宽度, 产物)；内容或宽度变化时重排。
    cached: Option<(f32, RenderDoc)>,
}

impl Markdown {
    /// 创建静态 markdown 组件，默认浅色主题正文样式。
    pub fn new(content: impl Into<String>) -> Self {
        Self::themed(&LightTheme, content)
    }

    /// 按主题创建：颜色/字号取 `Theme` token。
    pub fn themed(theme: &impl Theme, content: impl Into<String>) -> Self {
        Self {
            content: content.into(),
            binding: None,
            base_px: theme.font_size_body(),
            text_color: theme.text_primary(),
            secondary_color: theme.text_secondary(),
            accent_color: theme.accent(),
            danger_color: theme.danger(),
            divider_color: theme.divider(),
            code_bg: theme.surface_variant(),
            code_radius: theme.radius_sm(),
            cached: None,
        }
    }

    /// 设置基准字号（标题等按倍率折算）。
    pub fn font_size(mut self, size: u16) -> Self {
        self.base_px = size;
        self.cached = None;
        self
    }

    /// 绑定内容：每帧从应用状态读取 markdown 文本。
    pub fn bind<S: 'static>(mut self, f: impl Fn(&S) -> String + 'static) -> Self {
        self.binding = Some(Box::new(move |state: &dyn Any| {
            let state = state
                .downcast_ref::<S>()
                .expect("Markdown 绑定的状态类型不匹配");
            f(state)
        }));
        self
    }

    /// 样式 → 字号（px）：字号倍率 × 基准字号，取整到 u16。
    fn px_of(&self, style: TextStyle) -> u16 {
        let px = (style.size * f32::from(self.base_px)).round().max(1.0);
        px as u16
    }

    /// 段颜色映射（Theme token）：代码 token 按类别着色，链接/行内码 accent。
    /// `in_code` = 代码块内（块内普通文本走正文色，行内码才 accent）。
    fn color_of(&self, style: TextStyle, in_code: bool) -> Color {
        match style.class {
            TokenClass::Comment => self.secondary_color,
            TokenClass::String => self.danger_color,
            TokenClass::Keyword => self.accent_color,
            TokenClass::Plain => {
                if style.link || (style.mono && !in_code) {
                    self.accent_color
                } else {
                    self.text_color
                }
            }
        }
    }
}

impl Widget for Markdown {
    fn sync(&mut self, state: &dyn Any) {
        if let Some(binding) = &self.binding {
            let next = binding(state);
            if next != self.content {
                self.content = next;
                self.cached = None;
            }
        }
    }

    fn layout(&mut self, constraints: Constraints, texts: &mut TextBatch) -> Size {
        let width = if constraints.max_width.is_finite() {
            constraints.max_width
        } else {
            // 无宽度约束：按内容不换行测宽。
            let doc = parse_markdown(&self.content);
            let metrics = Metrics {
                text_size: f32::from(self.base_px),
                line_height: texts.line_height(f32::from(self.base_px)),
            };
            let rendered = render_markdown(&doc, metrics, f32::INFINITY, &mut |ch, style| {
                texts.measure(&ch.to_string(), self.px_of(style))
            });
            let w = rendered
                .blocks
                .iter()
                .flat_map(|b| b.lines.iter().map(move |l| l.width + b.indent))
                .fold(0.0f32, f32::max);
            let h = total_height(&rendered);
            return constraints.constrain(Size::new(w, h));
        };
        // 宽度/内容变化才重排。
        if !matches!(&self.cached, Some((w, _)) if *w == width) {
            let doc = parse_markdown(&self.content);
            let metrics = Metrics {
                text_size: f32::from(self.base_px),
                line_height: texts.line_height(f32::from(self.base_px)),
            };
            let rendered = render_markdown(&doc, metrics, width, &mut |ch, style| {
                texts.measure(&ch.to_string(), self.px_of(style))
            });
            self.cached = Some((width, rendered));
        }
        let (w, rendered) = self.cached.as_ref().expect("布局缓存刚写入");
        let height = total_height(rendered);
        constraints.constrain(Size::new(*w, height))
    }

    fn paint(&self, area: Rect, rects: &mut RectBatch, texts: &mut TextBatch) {
        let Some((_, rendered)) = &self.cached else {
            return;
        };
        let mut y = area.origin.y;
        for block in &rendered.blocks {
            y += block.gap_before;
            let x0 = area.origin.x + block.indent;
            if block.lines.is_empty() {
                // 分割线：居中 1px 线。
                let thickness = 1.0;
                rects.push_rect(
                    Rect::from_xywh(
                        x0,
                        y + block.line_height * 0.5,
                        (area.size.width - block.indent).max(0.0),
                        thickness,
                    ),
                    self.divider_color,
                    0.0,
                );
                y += block.line_height * 0.5;
                continue;
            }
            let in_code = block.kind == BlockKind::Code;
            if in_code {
                // 代码块轻底色（Theme surface_variant + radius_sm）。
                rects.push_rect(
                    Rect::from_xywh(
                        x0,
                        y,
                        (area.size.width - block.indent).max(0.0),
                        block.lines.len() as f32 * block.line_height,
                    ),
                    self.code_bg,
                    self.code_radius,
                );
            }
            for line in &block.lines {
                let line_px = line
                    .spans
                    .first()
                    .map(|s| self.px_of(rendered.styles[s.style]))
                    .unwrap_or(self.base_px);
                let baseline = y + texts.ascent(f32::from(line_px));
                let mut x = x0;
                for span in &line.spans {
                    if span.text.is_empty() {
                        // 占位 padding（列表续行悬挂对齐）。
                        x += span.width;
                        continue;
                    }
                    let style = rendered.styles[span.style];
                    let px = self.px_of(style);
                    let color = self.color_of(style, in_code);
                    texts.push_text(&span.text, x, baseline, px, color);
                    if style.bold {
                        // faux-bold：同字形错位双绘（单字体现实）。
                        texts.push_text(&span.text, x + 0.5, baseline, px, color);
                    }
                    if style.link {
                        rects.push_rect(
                            Rect::from_xywh(x, baseline + 1.5, span.width, 1.0),
                            self.accent_color,
                            0.0,
                        );
                    }
                    x += span.width;
                }
                y += block.line_height;
            }
        }
    }
}

/// 块高度：块前间距 + 行占位（无行块给半行，分割线用）。
fn total_height(doc: &RenderDoc) -> f32 {
    doc.blocks
        .iter()
        .map(|b| {
            let rows = if b.lines.is_empty() {
                b.line_height * 0.5
            } else {
                b.lines.len() as f32 * b.line_height
            };
            b.gap_before + rows
        })
        .sum()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn markdown_view_layout_and_paint_smoke() {
        let mut md = Markdown::new(
            "# 标题\n\n**粗**和`码`文本换行测试一二三四五六七八九十。\n\n- 甲\n- 乙\n\n---",
        );
        let mut texts = TextBatch::new();
        let size = md.layout(Constraints::loose(Size::new(200.0, 1000.0)), &mut texts);
        assert!(size.height > 0.0);
        assert!(size.width <= 200.0);
        let mut rects = RectBatch::new();
        md.paint(
            Rect::from_xywh(0.0, 0.0, size.width, size.height),
            &mut rects,
            &mut texts,
        );
        assert!(!texts.is_empty(), "paint 应产出字形");
    }

    #[test]
    fn layout_is_stable_and_cache_hits() {
        let mut md = Markdown::new("段落重排稳定性测试。");
        let mut texts = TextBatch::new();
        let a = md.layout(Constraints::loose(Size::new(180.0, 900.0)), &mut texts);
        let b = md.layout(Constraints::loose(Size::new(180.0, 900.0)), &mut texts);
        assert_eq!(a, b);
    }
}
