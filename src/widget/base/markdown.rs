//! @author 十四叔
//! @date 2026/12/05
//! Markdown 组件：GFM 子集解析 → 排版 → 逐段绘制。
//!
//! 样式颜色一律走 `Theme` token（正文/次级/危险/accent/surface/分割线/选区），
//! 不自定义颜色。单字体现实：粗体/标题走「双绘 faux-bold」，斜体仅保留
//! 样式槽位（现役字体无斜体字形）；代码块轻底色 + 三类 token 着色
//! （关键字 accent / 字符串 danger / 注释次级），链接 accent + 下划线。
//!
//! 选中复制沿 `text::selection` 肌肉：鼠标拖选 → `TextSelection`（行, 字节
//! 偏移），`selected_text()` 取**渲染文本**（粗体取 `粗` 而非 `**粗**`）；
//! 物理复制到系统剪贴板由产品侧接 `clipboard` 肌肉。

use std::any::Any;

use crate::event::{Event, MouseButton};
use crate::markdown::{
    BlockKind, Metrics, RenderDoc, RenderSpan, TextStyle, TokenClass, parse_markdown,
    render_markdown,
};
use crate::render::{RectBatch, TextBatch};
use crate::text::selection::{self, TextSelection};
use crate::widget::{EventResult, MsgQueue, Widget};
use crate::{Color, Constraints, LightTheme, Point, Rect, Size, Theme};

/// 内容绑定闭包：从类型擦除的应用状态产出 markdown 文本。
type ContentBinding = Box<dyn Fn(&dyn Any) -> String>;

/// 行模型：(顶部 y, 行高, 行宽, 渲染文本)，供命中测试与选区提取。
type Row = (f32, f32, f32, String);

/// markdown 显示组件。
///
/// 内容可静态 ([`Markdown::new`]) 或绑定状态 ([`Markdown::bind`])；
/// 解析排版在 `layout` 按宽度缓存，`paint` 逐块逐行逐段绘制；
/// 拖选选区取渲染文本（[`Markdown::selected_text`]）。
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
    selection_color: Color,
    /// 排版缓存：(排版宽度, 产物)；内容或宽度变化时重排。
    cached: Option<(f32, RenderDoc)>,
    /// 行模型缓存（与排版缓存同步重建）。
    rows: Vec<Row>,
    /// 当前选区（拖选中/已选）。
    selection: Option<TextSelection>,
    /// 拖选进行中。
    dragging: bool,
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
            selection_color: theme.selection(),
            cached: None,
            rows: Vec::new(),
            selection: None,
            dragging: false,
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

    /// 渲染文本全量：行行拼接（无 markdown 定界符、无悬挂 padding）。
    pub fn rendered_text(&self) -> String {
        self.rows
            .iter()
            .map(|r| r.3.as_str())
            .collect::<Vec<_>>()
            .join("\n")
    }

    /// 选区命中的渲染文本；空选区返回 `None`。
    pub fn selected_text(&self) -> Option<String> {
        let sel = self.selection.as_ref()?;
        if sel.is_empty() {
            return None;
        }
        Some(selection::copy_text(sel, &|row| {
            self.rows
                .get(row as usize)
                .map(|r| r.3.clone())
                .unwrap_or_default()
        }))
    }

    /// 命中测试：点 → (行, 行内字节偏移)。行/列均就近夹取。
    fn hit_test(&self, area: Rect, pos: Point) -> (u64, usize) {
        if self.rows.is_empty() {
            return (0, 0);
        }
        let y = pos.y - area.origin.y;
        let x = pos.x - area.origin.x;
        let mut row_i = 0usize;
        for (i, (top, height, _, _)) in self.rows.iter().enumerate() {
            if y >= *top {
                row_i = i;
            }
            if y < *top + *height {
                break;
            }
        }
        let (_, _, width, text) = &self.rows[row_i];
        let chars = text.chars().count();
        let col_char = if *width <= 0.0 || x <= 0.0 {
            0
        } else {
            (((x / *width) * chars as f32).round() as usize).min(chars)
        };
        let byte_off = text
            .char_indices()
            .nth(col_char)
            .map(|(b, _)| b)
            .unwrap_or(text.len());
        (row_i as u64, byte_off)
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
        if constraints.max_width.is_finite() {
            let width = constraints.max_width;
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
            self.rows = build_rows(rendered);
            let height = total_height(rendered);
            return constraints.constrain(Size::new(*w, height));
        }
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
        // ∞ 分支同样写缓存：cached 与 rows 永远出自同一份产物（paint 不空白、不越界）。
        self.cached = Some((f32::INFINITY, rendered));
        let (_, rendered) = self.cached.as_ref().expect("布局缓存刚写入");
        self.rows = build_rows(rendered);
        constraints.constrain(Size::new(w, h))
    }

    fn paint(&self, area: Rect, rects: &mut RectBatch, texts: &mut TextBatch) {
        let Some((_, rendered)) = &self.cached else {
            return;
        };
        let sel = self.selection.filter(|s| !s.is_empty());
        let mut y = area.origin.y;
        let mut row_i = 0u64;
        for block in &rendered.blocks {
            y += block.gap_before;
            let x0 = area.origin.x + block.indent;
            if block.lines.is_empty() {
                // 分割线：左锚满余宽 1px 线。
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
                // 选区底色（Theme selection）：x 定位走绘制同款逐段宽度累计。
                if let Some(sel) = sel
                    && let Some(row) = self.rows.get(row_i as usize)
                    && let Some((start, end)) = selection::row_slice(&sel, row_i, &row.3)
                    && end > start
                {
                    let x_start = x_at_byte(&line.spans, &rendered.styles, start, &mut |t, s| {
                        texts.measure(t, self.px_of(s))
                    });
                    let x_end = x_at_byte(&line.spans, &rendered.styles, end, &mut |t, s| {
                        texts.measure(t, self.px_of(s))
                    });
                    rects.push_rect(
                        Rect::from_xywh(x0 + x_start, y, x_end - x_start, block.line_height),
                        self.selection_color,
                        0.0,
                    );
                }
                let line_px = line
                    .spans
                    .first()
                    .map(|s| self.px_of(rendered.styles[s.style]))
                    .unwrap_or(self.base_px);
                let baseline = y + texts.ascent(f32::from(line_px));
                let mut x = x0;
                for span in &line.spans {
                    let style = rendered.styles[span.style];
                    let px = self.px_of(style);
                    if span.bullet {
                        // 矢量圆点（无序列表标记）：圆角方块 ≈ 字身 1/4 见方，
                        // 色随正文 token——不依赖字形（现役字体缺 •，● 亦嫌重）。
                        let side = (f32::from(px) * 0.25).max(2.0);
                        // 圆点在标记 advance 内居中（advance = 1× 字号，见
                        // 渲染侧 marker_w 口径）。
                        let cx = x + span.width * 0.5;
                        let cy = baseline - f32::from(px) * 0.35;
                        rects.push_rounded_rect(
                            Rect::from_xywh(cx - side / 2.0, cy - side / 2.0, side, side),
                            self.color_of(style, in_code),
                            [side / 2.0; 4],
                        );
                        x += span.width;
                        continue;
                    }
                    if span.text.is_empty() {
                        // 占位 padding（列表续行悬挂对齐）。
                        x += span.width;
                        continue;
                    }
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
                row_i += 1;
            }
        }
    }

    fn event(&mut self, event: &Event, area: Rect, _msgs: &mut MsgQueue) -> EventResult {
        match event {
            Event::MouseInput {
                button: MouseButton::Left,
                pressed: true,
                position,
            } => {
                let (row, col) = self.hit_test(area, *position);
                self.selection = Some(TextSelection::new((row, col), (row, col)));
                self.dragging = true;
                EventResult::Consumed
            }
            Event::CursorMoved(position) if self.dragging => {
                let (row, col) = self.hit_test(area, *position);
                if let Some(sel) = &mut self.selection {
                    sel.caret = (row, col);
                }
                EventResult::Consumed
            }
            Event::MouseInput {
                button: MouseButton::Left,
                pressed: false,
                ..
            } if self.dragging => {
                self.dragging = false;
                // 点按未拖 = 空选区，丢弃。
                if self.selection.is_some_and(|s| s.is_empty()) {
                    self.selection = None;
                }
                EventResult::Consumed
            }
            _ => EventResult::Ignored,
        }
    }
}

/// 字节偏移 → 行内 x 坐标：按绘制同款逐段宽度累计，段内前缀用该段样式测量
/// （标题等大字号段不再被单一基准字号测偏）。
fn x_at_byte(
    spans: &[RenderSpan],
    styles: &[TextStyle],
    byte_off: usize,
    measure: &mut dyn FnMut(&str, TextStyle) -> f32,
) -> f32 {
    let mut x = 0.0;
    let mut at = 0usize;
    for span in spans {
        let len = span.text.len();
        if byte_off <= at {
            return x;
        }
        if byte_off < at + len {
            let (prefix, _) = span.text.split_at(byte_off - at);
            return x + measure(prefix, styles[span.style]);
        }
        x += span.width;
        at += len;
    }
    x
}

/// 行模型：与 `paint` 同一走法摊平（跳过无行块），记录每行 (顶部, 行高, 宽, 文本)。
fn build_rows(doc: &RenderDoc) -> Vec<Row> {
    let mut rows = Vec::new();
    let mut y = 0.0;
    for block in &doc.blocks {
        y += block.gap_before;
        if block.lines.is_empty() {
            y += block.line_height * 0.5;
            continue;
        }
        for line in &block.lines {
            let text: String = line.spans.iter().map(|s| s.text.as_str()).collect();
            rows.push((y, block.line_height, line.width, text));
            y += block.line_height;
        }
    }
    rows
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
    fn paint_draws_vector_bullet_for_unordered_list() {
        // 两个无序项 = 两颗矢量圆点（矢量圆角方块），无字形依赖。
        let mut md = Markdown::new("- 甲\n- 乙");
        let mut texts = TextBatch::new();
        let size = md.layout(Constraints::loose(Size::new(400.0, 900.0)), &mut texts);
        let mut rects = RectBatch::new();
        md.paint(
            Rect::from_xywh(0.0, 0.0, size.width, size.height),
            &mut rects,
            &mut texts,
        );
        assert_eq!(rects.len(), 2, "两个无序项应产出两颗矢量圆点");
    }

    #[test]
    fn layout_is_stable_and_cache_hits() {
        let mut md = Markdown::new("段落重排稳定性测试。");
        let mut texts = TextBatch::new();
        let a = md.layout(Constraints::loose(Size::new(180.0, 900.0)), &mut texts);
        let b = md.layout(Constraints::loose(Size::new(180.0, 900.0)), &mut texts);
        assert_eq!(a, b);
    }

    #[test]
    fn infinite_width_layout_keeps_cache_and_rows_in_sync() {
        // 场景 A：只来 ∞ 宽布局 → paint 不空白（cached 必须同步写入）。
        let mut md = Markdown::new("**粗**文本");
        let mut texts = TextBatch::new();
        let size = md.layout(
            Constraints::loose(Size::new(f32::INFINITY, 900.0)),
            &mut texts,
        );
        let mut rects = RectBatch::new();
        md.paint(
            Rect::from_xywh(0.0, 0.0, size.width.max(10.0), size.height),
            &mut rects,
            &mut texts,
        );
        assert!(!texts.is_empty(), "∞ 宽布局后 paint 不应空白");
        // 场景 B：窄宽多行 → ∞ 宽单行 → 带选区 paint 不得越界 panic。
        let mut md = Markdown::new("一二三四五六七八九十十一十二十三十四十五十六十七十八十九二十");
        let mut texts = TextBatch::new();
        md.layout(Constraints::loose(Size::new(120.0, 900.0)), &mut texts);
        let size = md.layout(
            Constraints::loose(Size::new(f32::INFINITY, 900.0)),
            &mut texts,
        );
        let mut msgs: MsgQueue = Vec::new();
        let area = Rect::from_xywh(0.0, 0.0, 600.0, size.height);
        md.event(
            &Event::MouseInput {
                button: MouseButton::Left,
                pressed: true,
                position: Point::new(1.0, 2.0),
            },
            area,
            &mut msgs,
        );
        md.event(
            &Event::CursorMoved(Point::new(500.0, 900.0)),
            area,
            &mut msgs,
        );
        let mut rects = RectBatch::new();
        md.paint(area, &mut rects, &mut texts);
    }

    #[test]
    fn x_at_byte_walks_span_widths_like_paint() {
        // 段宽按样式累计（粗体段 2× 宽），偏移落在段内按该段样式测前缀。
        let styles = vec![
            TextStyle {
                bold: true,
                ..TextStyle::BODY
            },
            TextStyle::BODY,
        ];
        let spans = vec![
            RenderSpan {
                text: "aa".into(),
                style: 0,
                width: 40.0,
                bullet: false,
            },
            RenderSpan {
                text: "bb".into(),
                style: 1,
                width: 20.0,
                bullet: false,
            },
        ];
        let mut measure =
            |t: &str, s: TextStyle| t.chars().count() as f32 * if s.bold { 20.0 } else { 10.0 };
        assert_eq!(x_at_byte(&spans, &styles, 0, &mut measure), 0.0);
        assert_eq!(x_at_byte(&spans, &styles, 2, &mut measure), 40.0);
        assert_eq!(x_at_byte(&spans, &styles, 3, &mut measure), 50.0);
        assert_eq!(x_at_byte(&spans, &styles, 4, &mut measure), 60.0);
    }

    #[test]
    fn paint_faux_bold_draws_twice_and_link_underlines() {
        // faux-bold 双绘（字形数多于纯文本）；链接下划线出矩形。
        let mut plain = Markdown::new("粗");
        let mut bold = Markdown::new("**粗**");
        let mut link = Markdown::new("[链](u)");
        let mut tp = TextBatch::new();
        let mut tb = TextBatch::new();
        let mut tl = TextBatch::new();
        let sp = plain.layout(Constraints::loose(Size::new(400.0, 900.0)), &mut tp);
        let sb = bold.layout(Constraints::loose(Size::new(400.0, 900.0)), &mut tb);
        let sl = link.layout(Constraints::loose(Size::new(400.0, 900.0)), &mut tl);
        let mut rp = RectBatch::new();
        let mut rb = RectBatch::new();
        let mut rl = RectBatch::new();
        plain.paint(
            Rect::from_xywh(0.0, 0.0, sp.width, sp.height),
            &mut rp,
            &mut tp,
        );
        bold.paint(
            Rect::from_xywh(0.0, 0.0, sb.width, sb.height),
            &mut rb,
            &mut tb,
        );
        link.paint(
            Rect::from_xywh(0.0, 0.0, sl.width, sl.height),
            &mut rl,
            &mut tl,
        );
        assert!(tb.len() > tp.len(), "粗体应双绘出更多字形");
        assert!(!rl.is_empty(), "链接应有下划线矩形");
    }

    #[test]
    fn selection_captures_rendered_text_not_raw_markdown() {
        let mut md = Markdown::new("**粗**和[链](u)");
        let mut texts = TextBatch::new();
        let size = md.layout(Constraints::loose(Size::new(400.0, 900.0)), &mut texts);
        let area = Rect::from_xywh(0.0, 0.0, size.width, size.height);
        let mut msgs: MsgQueue = Vec::new();
        // 整行拖选（按下超出左缘、拖过右缘）→ 选中渲染文本而非源码。
        assert!(matches!(
            md.event(
                &Event::MouseInput {
                    button: MouseButton::Left,
                    pressed: true,
                    position: Point::new(-50.0, 2.0),
                },
                area,
                &mut msgs
            ),
            EventResult::Consumed
        ));
        md.event(
            &Event::CursorMoved(Point::new(9999.0, 2.0)),
            area,
            &mut msgs,
        );
        md.event(
            &Event::MouseInput {
                button: MouseButton::Left,
                pressed: false,
                position: Point::new(9999.0, 2.0),
            },
            area,
            &mut msgs,
        );
        assert_eq!(md.selected_text().as_deref(), Some("粗和链"));
        assert_eq!(md.rendered_text(), "粗和链");
    }

    #[test]
    fn click_without_drag_clears_selection() {
        let mut md = Markdown::new("一行文本");
        let mut texts = TextBatch::new();
        let size = md.layout(Constraints::loose(Size::new(400.0, 900.0)), &mut texts);
        let area = Rect::from_xywh(0.0, 0.0, size.width, size.height);
        let mut msgs: MsgQueue = Vec::new();
        let press = Event::MouseInput {
            button: MouseButton::Left,
            pressed: true,
            position: Point::new(1.0, 2.0),
        };
        let release = Event::MouseInput {
            button: MouseButton::Left,
            pressed: false,
            position: Point::new(1.0, 2.0),
        };
        md.event(&press, area, &mut msgs);
        md.event(&release, area, &mut msgs);
        assert!(md.selected_text().is_none());
    }
}
