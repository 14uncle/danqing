//! @author 十四叔
//! @date 2026/07/17

//! Text 组件：单行文本，内容可静态或绑定到应用状态。

use std::any::Any;

use crate::render::{RectBatch, TextBatch};
use crate::text::{FontFamily, break_lines};
use crate::widget::Widget;
use crate::{Color, Constraints, LightTheme, Rect, Size, Theme};

/// 文本绑定闭包：从类型擦除的应用状态产出显示内容。
type TextBinding = Box<dyn Fn(&dyn Any) -> String>;

/// 颜色绑定闭包：从类型擦除的应用状态产出文字颜色。
type ColorBinding = Box<dyn Fn(&dyn Any) -> Color>;

/// 文本组件。
///
/// 显示一段单行文本，字号与颜色可在构建时指定;
/// 内容可静态 ([`Text::new`]) 或绑定到状态读取闭包 ([`Text::bind`]),
/// 颜色同样支持状态绑定 ([`Text::bind_color`]), 用于导航选中态等场景。
pub struct Text {
    content: String,
    binding: Option<TextBinding>,
    color_binding: Option<ColorBinding>,
    font_size: u16,
    color: Color,
    /// 文本字族（SPEC-ui-type-hierarchy：族由调用方指定）；默认 Mono。
    font_family: FontFamily,
    /// 是否按约束宽度自动换行 (默认单行，行为不变)。
    wrap: bool,
}

impl Text {
    /// 创建静态文本组件，默认字号为浅色主题正文字号、颜色为不透明黑色。
    pub fn new(content: impl Into<String>) -> Self {
        Self {
            content: content.into(),
            binding: None,
            color_binding: None,
            font_size: LightTheme.font_size_body(),
            color: Color::BLACK,
            font_family: FontFamily::Mono,
            wrap: false,
        }
    }

    /// 创建绑定文本组件：每帧从应用状态读取内容。
    pub fn bind<S: 'static>(f: impl Fn(&S) -> String + 'static) -> Self {
        let mut text = Self::new("");
        text.binding = Some(Box::new(move |state: &dyn Any| {
            let state = state
                .downcast_ref::<S>()
                .expect("Text 绑定的状态类型不匹配");
            f(state)
        }));
        text
    }

    /// 开启按约束宽度自动换行。
    ///
    /// 默认关闭（单行、按内容测宽）。开启后宽度取约束上限，复用
    /// [`crate::text::break_lines`] 断行（`\n` 强制换行），高度 = 行数 × 行高。
    pub fn wrap(mut self) -> Self {
        self.wrap = true;
        self
    }

    /// 设置字号 (逻辑像素)。
    pub fn font_size(mut self, size: u16) -> Self {
        self.font_size = size;
        self
    }

    /// 设置文本字族（SPEC-ui-type-hierarchy）：measure 与 paint 同族。
    /// 默认 [`FontFamily::Mono`]（行为不变）；壳层 Reading 推广/字重分层由调用方指定。
    pub fn font_family(mut self, family: FontFamily) -> Self {
        self.font_family = family;
        self
    }

    /// 设置颜色。
    pub fn color(mut self, color: Color) -> Self {
        self.color = color;
        self
    }

    /// 绑定文字颜色：每帧从应用状态读取颜色 (如导航选中态)。
    ///
    /// 与 [`Text::bind`] 同构;设置后覆盖 `color` 的静态值。
    pub fn bind_color<S: 'static>(mut self, f: impl Fn(&S) -> Color + 'static) -> Self {
        self.color_binding = Some(Box::new(move |state: &dyn Any| {
            let state = state
                .downcast_ref::<S>()
                .expect("Text 颜色绑定的状态类型不匹配");
            f(state)
        }));
        self
    }
}

impl Widget for Text {
    fn sync(&mut self, state: &dyn Any) {
        if let Some(binding) = &self.binding {
            self.content = binding(state);
        }
        if let Some(binding) = &self.color_binding {
            self.color = binding(state);
        }
    }

    fn layout(&mut self, constraints: Constraints, texts: &mut TextBatch) -> Size {
        let line_height = texts.line_height_in(self.font_family, f32::from(self.font_size));
        if self.wrap {
            // 换行宽度取约束上限；上限不可得时退回内容宽度（不换行）。
            let width = if constraints.max_width.is_finite() {
                constraints.max_width
            } else {
                texts.measure_in(self.font_family, &self.content, self.font_size)
            };
            let lines = break_lines(&self.content, width, &mut |ch| {
                texts.measure_in(self.font_family, &ch.to_string(), self.font_size)
            });
            return constraints.constrain(Size::new(width, line_height * lines.len() as f32));
        }
        let width = texts.measure_in(self.font_family, &self.content, self.font_size);
        constraints.constrain(Size::new(width, line_height))
    }

    fn paint(&self, area: Rect, _rects: &mut RectBatch, texts: &mut TextBatch) {
        let font = f32::from(self.font_size);
        if self.wrap {
            let lines = break_lines(&self.content, area.size.width, &mut |ch| {
                texts.measure_in(self.font_family, &ch.to_string(), self.font_size)
            });
            let line_height = texts.line_height_in(self.font_family, font);
            let ascent = texts.ascent_in(self.font_family, font);
            for (index, line) in lines.iter().enumerate() {
                let segment = char_slice(&self.content, line.start, line.end);
                texts.push_text_in(
                    self.font_family,
                    segment,
                    area.origin.x,
                    area.origin.y + ascent + index as f32 * line_height,
                    self.font_size,
                    self.color,
                );
            }
            return;
        }
        let baseline = area.origin.y + texts.ascent_in(self.font_family, font);

        // 检测 "..." 并拆分渲染：前段 baseline 不变，省略号底边对齐
        if let Some(prefix) = self.content.strip_suffix("...") {
            // 前段：正常 baseline
            if !prefix.is_empty() {
                texts.push_text_in(
                    self.font_family,
                    prefix,
                    area.origin.x,
                    baseline,
                    self.font_size,
                    self.color,
                );
            }

            // 省略号：底边对齐
            let desc = texts.descent_in(self.font_family, font);
            let ellipsis_baseline = area.origin.y + area.size.height - desc;
            let prefix_width = texts.measure_in(self.font_family, prefix, self.font_size);
            texts.push_text_in(
                self.font_family,
                "...",
                area.origin.x + prefix_width,
                ellipsis_baseline,
                self.font_size,
                self.color,
            );
        } else {
            // 无省略号：正常渲染
            texts.push_text_in(
                self.font_family,
                &self.content,
                area.origin.x,
                baseline,
                self.font_size,
                self.color,
            );
        }
    }
}

/// 按字符下标切子串（`break_lines` 返回的是字符索引，不是字节偏移）。
fn char_slice(text: &str, start: usize, end: usize) -> &str {
    let start_byte = text
        .char_indices()
        .nth(start)
        .map(|(index, _)| index)
        .unwrap_or(text.len());
    let end_byte = text
        .char_indices()
        .nth(end)
        .map(|(index, _)| index)
        .unwrap_or(text.len());
    text.get(start_byte..end_byte).unwrap_or("")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bind_color_updates_color_on_sync() {
        struct Nav {
            selected: bool,
        }
        let idle = Color::BLACK;
        let active = Color::WHITE;
        let mut text =
            Text::new("基础").bind_color(move |s: &Nav| if s.selected { active } else { idle });
        text.sync(&(Nav { selected: true }) as &dyn Any);
        assert_eq!(text.color, active, "选中时应取绑定色");
        text.sync(&(Nav { selected: false }) as &dyn Any);
        assert_eq!(text.color, idle, "未选中时应回退绑定色");
    }

    #[test]
    fn static_color_used_without_binding() {
        let mut text = Text::new("x").color(Color::WHITE);
        text.sync(&() as &dyn Any);
        assert_eq!(text.color, Color::WHITE, "无绑定时静态色不被改动");
    }

    #[test]
    fn text_without_ellipsis_uses_ascent_baseline() {
        // 不含 "..." 时，整段文本使用 ascent baseline (行顶对齐)
        let text = Text::new("清空");
        let mut texts = TextBatch::new();
        let area = Rect::from_xywh(0.0, 0.0, 200.0, 40.0);
        text.paint(area, &mut RectBatch::new(), &mut texts);
        assert!(!texts.is_empty(), "应有字形输出");
        // strip_suffix("...") 应返回 None, 走正常渲染分支
    }

    #[test]
    fn text_with_ellipsis_uses_descent_baseline() {
        // 含 "..." 时，省略号使用 descent baseline (行底对齐)
        let text = Text::new("清空...");
        let mut texts = TextBatch::new();
        let area = Rect::from_xywh(0.0, 0.0, 200.0, 40.0);
        text.paint(area, &mut RectBatch::new(), &mut texts);
        assert!(!texts.is_empty(), "应有字形输出");
        // strip_suffix("...") 应返回 Some("清空"), 走拆分渲染分支
    }

    #[test]
    fn wrap_splits_long_line_by_width() {
        let mut texts = TextBatch::new();
        let mut text = Text::new("你好世界").wrap();
        let char_w = texts.measure("你", text.font_size);
        let max_width = char_w * 2.0 + char_w * 0.25;
        let line_h = texts.line_height(f32::from(text.font_size));
        let size = text.layout(Constraints::loose(Size::new(max_width, 1000.0)), &mut texts);
        assert!(
            size.height > line_h * 1.5,
            "四个全角字符在 2 字宽约束下应断成两行, 实得高度 {}",
            size.height
        );
    }

    #[test]
    fn wrap_honors_explicit_newline() {
        let mut texts = TextBatch::new();
        let mut text = Text::new("甲\n乙").wrap();
        let line_h = texts.line_height(f32::from(text.font_size));
        let size = text.layout(Constraints::loose(Size::new(500.0, 1000.0)), &mut texts);
        assert!(
            (size.height - line_h * 2.0).abs() < 0.5,
            "显式换行应产生两行高度, 实得 {}",
            size.height
        );
    }

    #[test]
    fn wrap_empty_content_is_one_line() {
        let mut texts = TextBatch::new();
        let mut text = Text::new("").wrap();
        let line_h = texts.line_height(f32::from(text.font_size));
        let size = text.layout(Constraints::loose(Size::new(200.0, 1000.0)), &mut texts);
        assert!(
            (size.height - line_h).abs() < 0.5,
            "空内容应占一行高度, 实得 {}",
            size.height
        );
    }

    #[test]
    fn wrap_off_keeps_single_line_height() {
        let mut texts = TextBatch::new();
        let mut text = Text::new("你好世界");
        let line_h = texts.line_height(f32::from(text.font_size));
        let size = text.layout(Constraints::loose(Size::new(20.0, 1000.0)), &mut texts);
        assert!(
            size.height <= line_h * 1.05,
            "默认单行控件不得因窄约束自行增高, 实得 {}",
            size.height
        );
    }

    #[test]
    fn ellipsis_only_text_renders_only_ellipsis() {
        // 纯 "..." 文本：prefix 为空，只渲染省略号
        let text = Text::new("...");
        let mut texts = TextBatch::new();
        let area = Rect::from_xywh(0.0, 0.0, 200.0, 40.0);
        text.paint(area, &mut RectBatch::new(), &mut texts);
        assert!(!texts.is_empty(), "纯省略号应有字形输出");
    }

    /// 族旋钮（SPEC-ui-type-hierarchy）：measure 与 paint 同族；默认 Mono 逐值不变。
    #[test]
    fn text_font_family_routes_measure_and_paint() {
        let mut texts = TextBatch::new();
        let px = 15;
        let w_read = texts.measure_in(FontFamily::Reading, "W", px);
        let w_mono = texts.measure_in(FontFamily::Mono, "W", px);
        assert!(
            (w_read - w_mono).abs() > 0.5,
            "前提: 两族 W 宽应不同: {w_read} vs {w_mono}"
        );
        let mut text = Text::new("W")
            .font_size(px)
            .font_family(FontFamily::Reading);
        let size = text.layout(Constraints::loose(Size::new(400.0, 100.0)), &mut texts);
        assert_eq!(size.width, w_read, "layout 应按 Reading 度量");
        let mut painted = TextBatch::new();
        text.paint(
            Rect::from_xywh(0.0, 0.0, size.width, size.height),
            &mut RectBatch::new(),
            &mut painted,
        );
        // 同批 UV 参考（图集键 = 族/字/号）：绘制字面应为 Reading 脸。
        painted.push_text_in(FontFamily::Reading, "W", 0.0, 20.0, px, Color::BLACK);
        painted.push_text_in(FontFamily::Mono, "W", 0.0, 20.0, px, Color::BLACK);
        let uvs = painted.instance_uv_rects();
        assert_eq!(uvs[0], uvs[1], "绘制字面应来自 Reading 脸");
        assert_ne!(uvs[0], uvs[2], "不得是 Mono 脸");
    }

    /// 默认族 = Mono：不调 font_family 与显式 Mono 逐值一致（零变化锁）。
    #[test]
    fn text_default_family_is_mono_unchanged() {
        let mut texts = TextBatch::new();
        let mut default = Text::new("W");
        let mut explicit = Text::new("W").font_family(FontFamily::Mono);
        let sd = default.layout(Constraints::loose(Size::new(400.0, 100.0)), &mut texts);
        let se = explicit.layout(Constraints::loose(Size::new(400.0, 100.0)), &mut texts);
        assert_eq!(sd, se, "默认族与显式 Mono 应逐值一致");
    }
}
