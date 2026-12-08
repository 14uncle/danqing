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
use std::cell::Cell;

use crate::event::{Event, MouseButton};
use crate::markdown::{
    BlockKind, CODE_TEXT_PAD_X, Metrics, RenderBlock, RenderDoc, RenderSpan, TextStyle, TokenClass,
    parse_markdown, render_markdown,
};
use crate::render::{RectBatch, TextBatch};
use crate::text::selection::{self, TextSelection};
use crate::widget::{EventResult, IconKind, MsgQueue, Widget, paint_icon};
use crate::{Color, Constraints, LightTheme, Point, Rect, Size, Theme};

/// 内容绑定闭包：从类型擦除的应用状态产出 markdown 文本。
type ContentBinding = Box<dyn Fn(&dyn Any) -> String>;

/// 代码块复制消息工厂（点击时携带代码原文产出一条应用消息）。
type CopyCodeFactory = Box<dyn Fn(String) -> Box<dyn Any>>;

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
    /// 上次按下（双击选词判定：300ms / 4px 内二次按下，条 18）。
    last_press: Option<(std::time::Instant, Point)>,
    /// 代码块（块内相对矩形 + 代码原文；复制按钮绘制/命中共用，条 19）。
    code_blocks: Vec<(Rect, String)>,
    /// 悬停位置（复制按钮 hover 反馈；paint 为 &self，走 Cell）。
    hover_pos: Cell<Option<Point>>,
    /// 代码块复制回调（None = 不画按钮）。
    on_copy_code: Option<CopyCodeFactory>,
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
            code_radius: theme.radius_md(),
            selection_color: theme.selection(),
            cached: None,
            rows: Vec::new(),
            selection: None,
            dragging: false,
            last_press: None,
            code_blocks: Vec::new(),
            hover_pos: Cell::new(None),
            on_copy_code: None,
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

    /// 代码块右下角复制按钮（2026-12-07 条 19）：点击产出携带代码原文的应用
    /// 消息；未注册回调则不画按钮（交互必有动作）。
    pub fn on_copy_code<M: 'static>(mut self, f: impl Fn(String) -> M + 'static) -> Self {
        self.on_copy_code = Some(Box::new(move |code| Box::new(f(code))));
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

    /// 表格网格线（2026-12-07 条 6）：表头下线加重，行间/列间细线浅色。
    fn paint_table_grid(&self, rects: &mut RectBatch, x0: f32, y: f32, block: &RenderBlock) {
        let light = Color::rgba(
            self.divider_color.r,
            self.divider_color.g,
            self.divider_color.b,
            self.divider_color.a * 0.55,
        );
        let n = block.lines.len();
        let table_h = n as f32 * block.line_height;
        let table_w = block.lines.iter().map(|l| l.width).fold(0.0f32, f32::max);
        if n >= 1 {
            // 表头下线。
            rects.push_rect(
                Rect::from_xywh(x0, y + block.line_height, table_w, 1.5),
                self.divider_color,
                0.0,
            );
        }
        for li in 1..n.saturating_sub(1) {
            // 行间线（表头下线之外，末行之下不加）。
            rects.push_rect(
                Rect::from_xywh(x0, y + (li as f32 + 1.0) * block.line_height, table_w, 1.0),
                light,
                0.0,
            );
        }
        for sx in &block.table_cols {
            rects.push_rect(Rect::from_xywh(x0 + *sx, y, 1.0, table_h), light, 0.0);
        }
    }

    /// 代码块复制按钮（2026-12-07 条 19）：常显淡色、hover 提亮 + accent。
    fn paint_copy_buttons(&self, rects: &mut RectBatch, area: Rect) {
        if self.on_copy_code.is_none() {
            return;
        }
        for (rel, _) in &self.code_blocks {
            let btn = code_btn_rect(Rect::new(
                Point::new(area.origin.x + rel.origin.x, area.origin.y + rel.origin.y),
                rel.size,
            ));
            let hover = self.hover_pos.get().is_some_and(|p| btn.contains(p));
            let sec = self.secondary_color;
            let bg = Color::rgba(sec.r, sec.g, sec.b, if hover { 0.32 } else { 0.16 });
            rects.push_rect(btn, bg, 4.0);
            let icon_color = if hover { self.accent_color } else { sec };
            let icon_side = 10.0;
            paint_icon(
                rects,
                IconKind::Copy,
                Rect::from_xywh(
                    btn.origin.x + (btn.size.width - icon_side) * 0.5,
                    btn.origin.y + (btn.size.height - icon_side) * 0.5,
                    icon_side,
                    icon_side,
                ),
                icon_color,
            );
        }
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

/// 块纵向走位（paint 与代码块几何的**单一真源**）：每块顶部 y（相对块序列
/// 起点）。空行块（分割线）只占半行高。
fn block_tops(rendered: &RenderDoc) -> Vec<f32> {
    let mut tops = Vec::with_capacity(rendered.blocks.len());
    let mut y = 0.0f32;
    for block in &rendered.blocks {
        y += block.gap_before;
        tops.push(y);
        y += if block.lines.is_empty() {
            block.line_height * 0.5
        } else {
            block.lines.len() as f32 * block.line_height
        };
    }
    tops
}

/// 代码块几何（条 19）：(块内相对矩形, 代码原文)；走位取 [`block_tops`]。
fn code_geometry(rendered: &RenderDoc, width: f32) -> Vec<(Rect, String)> {
    rendered
        .blocks
        .iter()
        .zip(block_tops(rendered))
        .filter(|(block, _)| block.kind == BlockKind::Code)
        .map(|(block, top)| {
            let h = block.lines.len() as f32 * block.line_height;
            (
                Rect::from_xywh(block.indent, top, (width - block.indent).max(0.0), h),
                // 未折行原文（copy 取真码，不取折行拼接）。
                block.code_text.clone(),
            )
        })
        .collect()
}

/// 代码块复制按钮矩形（块内相对；右下角内嵌；窄块夹取不出界）。
fn code_btn_rect(block: Rect) -> Rect {
    let w = 26.0f32.min(block.size.width);
    let h = 16.0f32.min(block.size.height);
    Rect::from_xywh(
        block.origin.x + (block.size.width - w).max(0.0),
        block.origin.y + (block.size.height - h).max(0.0),
        w,
        h,
    )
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
            self.code_blocks = code_geometry(rendered, *w);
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
        self.code_blocks = code_geometry(rendered, w);
        constraints.constrain(Size::new(w, h))
    }

    fn paint(&self, area: Rect, rects: &mut RectBatch, texts: &mut TextBatch) {
        let Some((_, rendered)) = &self.cached else {
            return;
        };
        let sel = self.selection.filter(|s| !s.is_empty());
        // 块纵向走位单一真源（2026-12-08 review：paint 与代码块几何曾各走
        // 一份，整体漂移测试全绿）。
        let tops = block_tops(rendered);
        let mut row_i = 0u64;
        for (block, &top) in rendered.blocks.iter().zip(&tops) {
            let mut y = area.origin.y + top;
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
                continue;
            }
            let in_code = block.kind == BlockKind::Code;
            if in_code {
                // 代码块轻底色 + 内边距（2026-12-07 条 8：平贴灰条太糙、连续块
                // 糊成一片）：上下 6px 呼吸，左右由 CODE_TEXT_PAD_X 给出。
                const CODE_PAD_Y: f32 = 6.0;
                rects.push_rect(
                    Rect::from_xywh(
                        x0,
                        y - CODE_PAD_Y,
                        (area.size.width - block.indent).max(0.0),
                        block.lines.len() as f32 * block.line_height + CODE_PAD_Y * 2.0,
                    ),
                    self.code_bg,
                    self.code_radius,
                );
            }
            if block.kind == BlockKind::Table {
                self.paint_table_grid(rects, x0, y, block);
            }
            // 代码行文字右移 CODE_TEXT_PAD_X（背景块左侧呼吸；右侧由
            // 换行预算同收给出）。
            let text_x0 = x0 + if in_code { CODE_TEXT_PAD_X } else { 0.0 };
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
                        Rect::from_xywh(text_x0 + x_start, y, x_end - x_start, block.line_height),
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
                let mut x = text_x0;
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
        // 代码块复制按钮（2026-12-07 条 19）。
        self.paint_copy_buttons(rects, area);
    }

    fn selected_text(&self) -> Option<String> {
        // 窗口层 Ctrl+C 经此取文（2026-12-07 条 18）；同名固有方法为实现体。
        Markdown::selected_text(self)
    }

    fn event(&mut self, event: &Event, area: Rect, msgs: &mut MsgQueue) -> EventResult {
        match event {
            Event::MouseInput {
                button: MouseButton::Left,
                pressed: true,
                position,
            } => {
                let pos = *position;
                // 代码块复制按钮优先（条 19）：命中即产出消息。
                if self.on_copy_code.is_some() {
                    for (rel, code) in &self.code_blocks {
                        let btn = code_btn_rect(Rect::new(
                            Point::new(area.origin.x + rel.origin.x, area.origin.y + rel.origin.y),
                            rel.size,
                        ));
                        if btn.contains(pos)
                            && let Some(f) = &self.on_copy_code
                        {
                            msgs.push(f(code.clone()));
                            return EventResult::Consumed;
                        }
                    }
                }
                // 双击选词（2026-12-07 条 18）：300ms / 4px 内二次按下按分词取段。
                let double = self.last_press.is_some_and(|(at, p)| {
                    at.elapsed() < std::time::Duration::from_millis(300)
                        && (p.x - pos.x).abs() < 4.0
                        && (p.y - pos.y).abs() < 4.0
                });
                self.last_press = Some((std::time::Instant::now(), pos));
                let (row, col) = self.hit_test(area, pos);
                if double {
                    let line = self
                        .rows
                        .get(row as usize)
                        .map(|r| r.3.clone())
                        .unwrap_or_default();
                    let (start, end) = selection::token_at(&line, col);
                    self.selection = Some(TextSelection::new((row, start), (row, end)));
                    self.dragging = false;
                    return EventResult::Consumed;
                }
                self.selection = Some(TextSelection::new((row, col), (row, col)));
                self.dragging = true;
                EventResult::Consumed
            }
            Event::CursorMoved(position) => {
                self.hover_pos.set(Some(*position));
                if self.dragging {
                    let (row, col) = self.hit_test(area, *position);
                    if let Some(sel) = &mut self.selection {
                        sel.caret = (row, col);
                    }
                    EventResult::Consumed
                } else {
                    EventResult::Ignored
                }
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
            Event::Copy => {
                // Ctrl+C（2026-12-07 条 18）：有选区即消费（窗口层经
                // `selected_text` 取文）。
                if self.selection.is_some_and(|s| !s.is_empty()) {
                    EventResult::Consumed
                } else {
                    EventResult::Ignored
                }
            }
            Event::CursorLeft => {
                // 离窗清 hover + 解拖（2026-12-08 review：只写不清会把复制
                // 按钮永久粘在 hover 提亮态；拖拽若未收到抬起事件，下次
                // CursorMoved 会继续拉选）。
                self.hover_pos.set(None);
                self.dragging = false;
                EventResult::Ignored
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
    // 走位取 [`block_tops`]（单一真源）：末块顶 + 末块高。
    match doc.blocks.last().zip(block_tops(doc).last()) {
        Some((last, top)) => {
            top + if last.lines.is_empty() {
                last.line_height * 0.5
            } else {
                last.lines.len() as f32 * last.line_height
            }
        }
        None => 0.0,
    }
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

    /// 条 18：双击选词按分词取段；有选区时 Ctrl+C 被消费。
    #[test]
    fn double_click_selects_token_and_copy_consumes() {
        let mut md = Markdown::new("hello world");
        let mut texts = TextBatch::new();
        let area = Rect::from_xywh(0.0, 0.0, 400.0, 40.0);
        md.layout(Constraints::tight(Size::new(400.0, 40.0)), &mut texts);
        let press = Event::MouseInput {
            button: MouseButton::Left,
            pressed: true,
            position: Point::new(2.0, 5.0),
        };
        // 单击建空选区；300ms 内二次按下 = 双击取词。
        md.event(&press, area, &mut Vec::new());
        md.event(&press, area, &mut Vec::new());
        assert_eq!(md.selected_text().as_deref(), Some("hello"));
        assert_eq!(
            md.event(&Event::Copy, area, &mut Vec::new()),
            EventResult::Consumed
        );
        // 清选区后 Copy 让行。
        md.selection = None;
        assert_eq!(
            md.event(&Event::Copy, area, &mut Vec::new()),
            EventResult::Ignored
        );
    }

    /// 条 19：代码块右下角复制按钮——命中产出携带代码原文的消息。
    #[test]
    fn code_block_copy_button_emits_code_text() {
        let mut md = Markdown::new("```\nlet x = 1;\n```").on_copy_code(|c| format!("<{c}>"));
        let mut texts = TextBatch::new();
        let area = Rect::from_xywh(0.0, 0.0, 400.0, 80.0);
        md.layout(Constraints::tight(Size::new(400.0, 80.0)), &mut texts);
        assert_eq!(md.code_blocks.len(), 1);
        let (rel, code) = &md.code_blocks[0];
        assert_eq!(code, "let x = 1;");
        let btn = code_btn_rect(Rect::new(
            Point::new(area.origin.x + rel.origin.x, area.origin.y + rel.origin.y),
            rel.size,
        ));
        let mut msgs = MsgQueue::new();
        let hit = Event::MouseInput {
            button: MouseButton::Left,
            pressed: true,
            position: Point::new(
                btn.origin.x + btn.size.width * 0.5,
                btn.origin.y + btn.size.height * 0.5,
            ),
        };
        assert_eq!(md.event(&hit, area, &mut msgs), EventResult::Consumed);
        assert_eq!(msgs.len(), 1);
        assert_eq!(
            msgs[0].downcast_ref::<String>().map(String::as_str),
            Some("<let x = 1;>")
        );
    }

    /// review 抓获（2026-12-08）：长代码行折行后复制不得劈出假换行——
    /// 复制取未折行原文（`RenderBlock.code_text`）。
    #[test]
    fn code_copy_keeps_unwrapped_original() {
        let mut md = Markdown::new("```\nlet x = 111111111111111111111111111111111111111;\n```")
            .on_copy_code(|c| c);
        let mut texts = TextBatch::new();
        // 窄宽强制折行（lines 被劈开，原文不得跟着劈）。
        md.layout(Constraints::tight(Size::new(120.0, 200.0)), &mut texts);
        assert_eq!(md.code_blocks.len(), 1);
        assert_eq!(
            md.code_blocks[0].1,
            "let x = 111111111111111111111111111111111111111;"
        );
    }

    /// review（2026-12-08）：块走位单一真源的数值锁——分割线只占半行高；
    /// 混合文档里代码块几何必须与 paint 同位（曾可整体漂移而测试全绿）。
    #[test]
    fn block_tops_and_code_geometry_stay_aligned() {
        let doc = parse_markdown("段落\n\n---\n\n```\n码\n```");
        let rendered = render_markdown(
            &doc,
            Metrics {
                text_size: 10.0,
                line_height: 16.0,
            },
            400.0,
            &mut |_, _| 10.0,
        );
        // gap 8 → 段落顶 8（1 行 16）→ 分割线顶 36（半高 8）→ 代码顶 52。
        assert_eq!(block_tops(&rendered), vec![8.0, 36.0, 52.0]);
        let geo = code_geometry(&rendered, 400.0);
        assert_eq!(geo.len(), 1);
        assert_eq!(geo[0].0.origin.y, 52.0, "代码块几何必须落在走位上");
    }

    /// 二轮 review 承重锁（2026-12-08）：paint 的纵向走位必须来自
    /// `block_tops`——曾把 paint 改回自带走位，60 个 markdown 测试全绿。
    /// 不假定字体度量：差取自 block_tops 本身，锁「paint 字形差 == 走位差」
    /// 的不变量（走位漂移或 paint 自走都红）。
    #[test]
    fn paint_vertical_placement_follows_block_tops() {
        let mut md = Markdown::new("段落\n\n```\n码\n```");
        let mut texts = TextBatch::new();
        let size = md.layout(Constraints::loose(Size::new(400.0, 900.0)), &mut texts);
        let mut rects = RectBatch::new();
        let mut paint_texts = TextBatch::new();
        md.paint(
            Rect::from_xywh(0.0, 0.0, size.width, size.height),
            &mut rects,
            &mut paint_texts,
        );
        // 用真实度量重算同一文档的走位。
        let metrics = Metrics {
            text_size: f32::from(md.base_px),
            line_height: texts.line_height(f32::from(md.base_px)),
        };
        let doc = parse_markdown("段落\n\n```\n码\n```");
        let rendered = render_markdown(&doc, metrics, size.width, &mut |ch, style| {
            texts.measure(&ch.to_string(), md.px_of(style))
        });
        let tops = block_tops(&rendered);
        // 文档两块：[段落, 代码块]。
        let delta = tops[1] - tops[0];
        let ys: Vec<f32> = paint_texts
            .instance_rects()
            .iter()
            .map(|r| r.origin.y)
            .collect();
        let min = ys.iter().cloned().fold(f32::MAX, f32::min);
        assert!(
            ys.iter().any(|y| (*y - (min + delta)).abs() < 1.5),
            "代码行字形应比段落低 {delta}px（走位来自 block_tops）；实际 y：{ys:?}"
        );
    }

    /// 二轮 review（2026-12-08）：窄块夹取不变量——按钮不得越出代码块。
    #[test]
    fn code_btn_rect_clamps_to_narrow_block() {
        let block = Rect::from_xywh(10.0, 20.0, 20.0, 12.0);
        let btn = code_btn_rect(block);
        assert!(btn.origin.x >= block.origin.x);
        assert!(btn.origin.y >= block.origin.y);
        assert!(btn.origin.x + btn.size.width <= block.origin.x + block.size.width + 0.01);
        assert!(btn.origin.y + btn.size.height <= block.origin.y + block.size.height + 0.01);
    }

    /// review（2026-12-08）：表格网格线 paint 锁——2 行 × 3 列 = 表头下线 1
    /// + 行间线 0（末行不加）+ 列线 2 = 3 个图元。
    #[test]
    fn table_grid_paint_emits_header_rule_and_column_lines() {
        let mut md = Markdown::new("| 甲 | 乙 | 丙 |\n| --- | --- | --- |\n| 1 | 2 | 3 |");
        let mut texts = TextBatch::new();
        let size = md.layout(Constraints::loose(Size::new(400.0, 900.0)), &mut texts);
        let mut rects = RectBatch::new();
        md.paint(
            Rect::from_xywh(0.0, 0.0, size.width, size.height),
            &mut rects,
            &mut texts,
        );
        assert_eq!(rects.len(), 3, "表头下线 1 + 列线 2");
    }

    /// review（2026-12-08）：离窗清 hover——按钮不得永久粘在 hover 提亮态。
    #[test]
    fn cursor_left_clears_copy_button_hover() {
        let mut md = Markdown::new("```\nx\n```").on_copy_code(|c| c);
        let mut texts = TextBatch::new();
        let area = Rect::from_xywh(0.0, 0.0, 400.0, 80.0);
        md.layout(Constraints::tight(Size::new(400.0, 80.0)), &mut texts);
        md.event(
            &Event::CursorMoved(Point::new(350.0, 60.0)),
            area,
            &mut Vec::new(),
        );
        assert!(md.hover_pos.get().is_some());
        md.event(&Event::CursorLeft, area, &mut Vec::new());
        assert!(md.hover_pos.get().is_none(), "离窗必须清 hover");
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
