//! @author 十四叔
//! @date 2026/12/08

//! 空状态：图标 + 标题 + 说明 + 可选动作按钮，双轴居中。
//!
//! 默认只读（零交互零消息）；`.action(Button)` 挂上即为真实按钮 ——
//! hover / focus / disabled / loading 反馈随 [`crate::widget::Button`] 契约走，
//! 本组件不重造按钮。尺寸 / 间距 / 颜色全部走 [`Theme`] token。

use std::any::Any;

use crate::event::Event;
use crate::render::{RectBatch, TextBatch};
use crate::text::FontFamily;
use crate::widget::base::{IconKind, push_icon_mask};
use crate::widget::{Button, EventResult, MsgQueue, Node, Widget};
use crate::{Color, Constraints, LightTheme, Rect, Shadow, Size, Theme};

/// 主题绑定闭包：每帧从应用状态产出随主题流动的颜色。
type ThemeBinding = Box<dyn Fn(&dyn Any) -> EmptyColors>;

/// 随主题流动的颜色子集（形状与 Tabs/Dropdown 一致）。
#[derive(Debug, Clone, Copy, PartialEq)]
struct EmptyColors {
    title: Color,
    description: Color,
    icon: Color,
}

impl EmptyColors {
    fn from_theme(theme: &impl Theme) -> Self {
        Self {
            title: theme.text_primary(),
            description: theme.text_secondary(),
            icon: theme.text_secondary(),
        }
    }
}

/// 空状态组件。
pub struct EmptyState {
    icon: Option<IconKind>,
    icon_size: f32,
    /// 图标颜色显式覆盖（None = 取主题 `text_secondary`）。
    icon_color: Option<Color>,
    title: String,
    description: Option<String>,
    /// 动作按钮（真实 [`Button`]；None = 只读空态）。
    action: Option<Node>,
    /// 动作按钮投影（`shadow_sm`，`action_elevated` 开启后绘制）。
    action_elevated: bool,
    shadow: Shadow,
    action_radius: f32,
    colors: EmptyColors,
    theme_binding: Option<ThemeBinding>,
    // ── 间距 token ──
    gap_icon_title: f32,
    gap_title_desc: f32,
    gap_desc_action: f32,
    // ── 字号 token ──
    title_size: u16,
    desc_size: u16,
    /// 标题字族（SPEC-ui-type-hierarchy：族由调用方指定）；默认 Mono。
    font_family: FontFamily,
    /// 描述等辅助文字字族；默认 Mono。
    aux_font_family: FontFamily,
    // ── layout 缓存（相对内容原点）──
    icon_rect: Option<Rect>,
    title_rect: Rect,
    desc_rect: Option<Rect>,
    button_rect: Option<Rect>,
    content_size: Size,
}

impl EmptyState {
    /// 创建空状态（默认浅色主题；标题必填，图标与说明可选）。
    pub fn new(title: impl Into<String>) -> Self {
        Self::themed(&LightTheme, title)
    }

    /// 使用指定主题创建。
    pub fn themed(theme: &impl Theme, title: impl Into<String>) -> Self {
        Self {
            icon: None,
            icon_size: theme.icon_size() * 3.0,
            icon_color: None,
            title: title.into(),
            description: None,
            action: None,
            action_elevated: false,
            shadow: theme.shadow_sm(),
            action_radius: theme.radius_sm(),
            colors: EmptyColors::from_theme(theme),
            theme_binding: None,
            gap_icon_title: theme.spacing_md(),
            gap_title_desc: theme.spacing_sm(),
            gap_desc_action: theme.spacing_lg(),
            title_size: theme.font_size_heading(),
            desc_size: theme.font_size_small(),
            font_family: FontFamily::Mono,
            aux_font_family: FontFamily::Mono,
            icon_rect: None,
            title_rect: Rect::default(),
            desc_rect: None,
            button_rect: None,
            content_size: Size::ZERO,
        }
    }

    /// 设置图标（可选；不设则纯文字空态）。
    pub fn icon(mut self, kind: IconKind) -> Self {
        self.icon = Some(kind);
        self
    }

    /// 设置图标边长（默认 `theme.icon_size() * 3`）。
    pub fn icon_size(mut self, size: f32) -> Self {
        self.icon_size = size;
        self
    }

    /// 设置图标颜色（默认 `theme.text_secondary()`）。
    pub fn icon_color(mut self, color: Color) -> Self {
        self.icon_color = Some(color);
        self
    }

    /// 设置说明文字（可选）。
    /// 设置标题字族（SPEC-ui-type-hierarchy）：measure 与 paint 同族。
    /// 默认 [`FontFamily::Mono`]（行为不变）。
    pub fn font_family(mut self, family: FontFamily) -> Self {
        self.font_family = family;
        self
    }

    /// 设置描述等辅助文字字族；默认 [`FontFamily::Mono`]。
    pub fn aux_font_family(mut self, family: FontFamily) -> Self {
        self.aux_font_family = family;
        self
    }

    pub fn description(mut self, text: impl Into<String>) -> Self {
        self.description = Some(text.into());
        self
    }

    /// 挂动作按钮（真实 [`Button`]；可选 —— 不设则只读空态）。
    pub fn action(mut self, button: Button) -> Self {
        self.action = Some(Box::new(button));
        self
    }

    /// 给动作按钮铺 `shadow_sm` 投影（默认不开）。
    pub fn action_elevated(mut self) -> Self {
        self.action_elevated = true;
        self
    }

    /// 绑定主题：每帧重取随主题流动的颜色（形状与 Tabs/Dropdown 一致）。
    pub fn bind_theme<S: 'static, T: Theme + 'static>(
        mut self,
        f: impl Fn(&S) -> T + 'static,
    ) -> Self {
        self.theme_binding = Some(Box::new(move |state: &dyn Any| {
            let state = state
                .downcast_ref::<S>()
                .expect("EmptyState 主题绑定的状态类型不匹配");
            EmptyColors::from_theme(&f(state))
        }));
        self
    }

    /// 内容原点（内容块在 area 内双轴居中）。
    fn content_origin(&self, area: Rect) -> crate::Point {
        crate::Point::new(
            area.origin.x + (area.size.width - self.content_size.width) / 2.0,
            area.origin.y + (area.size.height - self.content_size.height) / 2.0,
        )
    }

    /// 动作按钮的绝对矩形（paint / event / 测试共用）。
    fn button_abs_rect(&self, area: Rect) -> Option<Rect> {
        let origin = self.content_origin(area);
        self.button_rect.map(|r| r.translate(origin.x, origin.y))
    }
}

impl Widget for EmptyState {
    fn sync(&mut self, state: &dyn Any) {
        if let Some(binding) = &self.theme_binding {
            self.colors = binding(state);
        }
        if let Some(action) = &mut self.action {
            action.sync(state);
        }
    }

    fn animate(&mut self, ctx: &crate::app::AnimationCtx) {
        if let Some(action) = &mut self.action {
            action.animate(ctx);
        }
    }

    fn layout(&mut self, constraints: Constraints, texts: &mut TextBatch) -> Size {
        // 各段自然尺寸。
        let title_w = texts.measure_in(self.font_family, &self.title, self.title_size);
        let title_h = texts.line_height_in(self.font_family, f32::from(self.title_size));
        let desc = self.description.as_deref().map(|d| {
            (
                texts.measure_in(self.aux_font_family, d, self.desc_size),
                texts.line_height_in(self.aux_font_family, f32::from(self.desc_size)),
            )
        });
        let button_size = self
            .action
            .as_mut()
            .map(|button| button.layout(Constraints::loose(constraints.max()), texts));
        let content_w = self
            .icon
            .map(|_| self.icon_size)
            .unwrap_or(0.0)
            .max(title_w)
            .max(desc.map(|(w, _)| w).unwrap_or(0.0))
            .max(button_size.map(|s| s.width).unwrap_or(0.0));

        // 垂直堆叠（间距只在相邻段之间）。
        let mut y = 0.0f32;
        if self.icon.is_some() {
            self.icon_rect = Some(Rect::from_xywh(
                (content_w - self.icon_size) / 2.0,
                y,
                self.icon_size,
                self.icon_size,
            ));
            y += self.icon_size + self.gap_icon_title;
        } else {
            self.icon_rect = None;
        }
        self.title_rect = Rect::from_xywh((content_w - title_w) / 2.0, y, title_w, title_h);
        y += title_h;
        if let Some((w, h)) = desc {
            y += self.gap_title_desc;
            self.desc_rect = Some(Rect::from_xywh((content_w - w) / 2.0, y, w, h));
            y += h;
        } else {
            self.desc_rect = None;
        }
        if let Some(s) = button_size {
            y += self.gap_desc_action;
            self.button_rect = Some(Rect::from_xywh(
                (content_w - s.width) / 2.0,
                y,
                s.width,
                s.height,
            ));
            y += s.height;
        } else {
            self.button_rect = None;
        }
        self.content_size = Size::new(content_w.max(1.0), y.max(1.0));

        // 空态默认双轴填满父区域，内容在 paint 时居中。
        constraints.constrain(constraints.max())
    }

    fn paint(&self, area: Rect, rects: &mut RectBatch, texts: &mut TextBatch) {
        let origin = self.content_origin(area);
        if let (Some(kind), Some(rect)) = (self.icon, self.icon_rect) {
            let color = self.icon_color.unwrap_or(self.colors.icon);
            push_icon_mask(texts, kind, rect.translate(origin.x, origin.y), color);
        }
        let px = f32::from(self.title_size);
        texts.push_text_in(
            self.font_family,
            &self.title,
            self.title_rect.origin.x + origin.x,
            self.title_rect.origin.y + origin.y + texts.ascent_in(self.font_family, px),
            self.title_size,
            self.colors.title,
        );
        if let (Some(desc), Some(rect)) = (self.description.as_deref(), self.desc_rect) {
            let dpx = f32::from(self.desc_size);
            texts.push_text_in(
                self.aux_font_family,
                desc,
                rect.origin.x + origin.x,
                rect.origin.y + origin.y + texts.ascent_in(self.aux_font_family, dpx),
                self.desc_size,
                self.colors.description,
            );
        }
        if let Some(button) = &self.action {
            // 未布局时按钮矩形缺失：跳过绘制（事件路径同理，不 panic——
            // UI 框架事件/绘制路径不留 panic 面，评审发现 3）。
            let Some(rect) = self.button_abs_rect(area) else {
                return;
            };
            if self.action_elevated {
                rects.push_soft_shadow(
                    rect,
                    self.action_radius,
                    self.shadow.offset,
                    self.shadow.blur_radius,
                    self.shadow.color,
                );
            }
            button.paint(rect, rects, texts);
        }
    }

    fn paint_image(&self, area: Rect, images: &mut crate::render::ImageBatch) {
        if let Some(button) = &self.action
            && let Some(rect) = self.button_abs_rect(area)
        {
            button.paint_image(rect, images);
        }
    }

    fn event(&mut self, event: &Event, area: Rect, msgs: &mut MsgQueue) -> EventResult {
        let Some(rect) = self.button_abs_rect(area) else {
            return EventResult::Ignored;
        };
        let Some(button) = &mut self.action else {
            return EventResult::Ignored;
        };
        button.event(event, rect, msgs)
    }

    fn children(&self) -> &[Node] {
        self.action.as_slice()
    }

    fn children_mut(&mut self) -> &mut [Node] {
        self.action.as_mut_slice()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Point;
    use crate::widget::Text;

    fn big() -> Constraints {
        Constraints::loose(Size::new(400.0, 300.0))
    }

    /// layout 一遍并返回控件区域。
    fn laid_out(es: &mut EmptyState) -> Rect {
        let mut texts = TextBatch::new();
        let size = es.layout(big(), &mut texts);
        Rect::new(Point::ZERO, size)
    }

    fn press(p: Point) -> Event {
        Event::MouseInput {
            button: crate::event::MouseButton::Left,
            pressed: true,
            position: p,
        }
    }

    fn release(p: Point) -> Event {
        Event::MouseInput {
            button: crate::event::MouseButton::Left,
            pressed: false,
            position: p,
        }
    }

    #[test]
    fn layout_fills_parent_and_centers_content() {
        let mut es = EmptyState::new("没有结果")
            .icon(IconKind::Search)
            .description("换个关键词试试");
        let area = laid_out(&mut es);
        assert_eq!(area.size, Size::new(400.0, 300.0), "双轴填满父区域");

        // 内容块（绝对坐标 = content_origin + 相对）中线 = 控件中线。
        let origin = es.content_origin(area);
        assert!(
            (origin.x + es.content_size.width / 2.0 - 200.0).abs() < 0.01,
            "内容水平居中"
        );
        assert!(
            (origin.y + es.content_size.height / 2.0 - 150.0).abs() < 0.01,
            "内容垂直居中"
        );
    }

    #[test]
    fn icon_title_description_stack_with_tokens() {
        let mut es = EmptyState::new("标题")
            .icon(IconKind::Search)
            .description("说明");
        laid_out(&mut es);

        let icon = es.icon_rect.unwrap();
        let title = es.title_rect;
        let desc = es.desc_rect.unwrap();
        assert!(
            (icon.origin.y + icon.size.height + es.gap_icon_title - title.origin.y).abs() < 0.01,
            "图标↔标题间距 = spacing_md"
        );
        assert!(
            (title.origin.y + title.size.height + es.gap_title_desc - desc.origin.y).abs() < 0.01,
            "标题↔说明间距 = spacing_sm"
        );
        // 各段水平中线一致。
        let centers = [
            icon.origin.x + icon.size.width / 2.0,
            title.origin.x + title.size.width / 2.0,
            desc.origin.x + desc.size.width / 2.0,
        ];
        assert!(
            centers.windows(2).all(|w| (w[0] - w[1]).abs() < 0.01),
            "各段中线对齐: {centers:?}"
        );
    }

    #[test]
    fn without_action_is_inert() {
        let mut es = EmptyState::new("空").icon(IconKind::Folder);
        let area = laid_out(&mut es);
        assert!(es.children().is_empty(), "无按钮无子件");
        let mut msgs = MsgQueue::new();
        let r = es.event(&press(Point::new(10.0, 10.0)), area, &mut msgs);
        assert_eq!(r, EventResult::Ignored);
        assert!(msgs.is_empty(), "只读空态不得产消息");
    }

    #[test]
    fn action_button_emits_message() {
        let mut es = EmptyState::new("台账是空的")
            .action(Button::new(Text::new("记一笔")).on_click(|| "create"));
        let area = laid_out(&mut es);
        let btn = es.button_abs_rect(area).expect("按钮已布局");
        let center = Point::new(
            btn.origin.x + btn.size.width / 2.0,
            btn.origin.y + btn.size.height / 2.0,
        );
        let mut msgs = MsgQueue::new();
        es.event(&press(center), area, &mut msgs);
        es.event(&release(center), area, &mut msgs);
        assert_eq!(msgs.len(), 1, "点击动作按钮应产消息");
        assert_eq!(*msgs[0].downcast_ref::<&str>().unwrap(), "create");
    }

    #[test]
    fn action_button_paints_same_as_bare_button() {
        // 对拍：同一按钮在 EmptyState 内与独立绘制的实例序列一致（标题留空避开字形噪声）。
        let mut es = EmptyState::new("").action(Button::new(Text::new("动作")).on_click(|| 1));
        let area = laid_out(&mut es);
        let btn_rect = es.button_abs_rect(area).unwrap();
        let mut r_es = RectBatch::new();
        let mut t_es = TextBatch::new();
        es.paint(area, &mut r_es, &mut t_es);

        let mut bare = Button::new(Text::new("动作")).on_click(|| 1);
        let mut t_bare = TextBatch::new();
        bare.layout(big(), &mut t_bare);
        let mut r_bare = RectBatch::new();
        let mut t_bare = TextBatch::new();
        bare.paint(btn_rect, &mut r_bare, &mut t_bare);

        assert_eq!(
            r_es.instance_rects(),
            r_bare.instance_rects(),
            "按钮矩形实例一致"
        );
        assert_eq!(
            t_es.instance_rects(),
            t_bare.instance_rects(),
            "按钮字形实例一致"
        );
    }

    #[test]
    fn action_elevated_adds_shadow_layers() {
        let mut plain =
            EmptyState::new("空").action(Button::new(Text::new("记一笔")).on_click(|| 1));
        let mut elevated = EmptyState::new("空")
            .action(Button::new(Text::new("记一笔")).on_click(|| 1))
            .action_elevated();
        let area_p = laid_out(&mut plain);
        let area_e = laid_out(&mut elevated);
        let mut r_p = RectBatch::new();
        let mut t_p = TextBatch::new();
        plain.paint(area_p, &mut r_p, &mut t_p);
        let mut r_e = RectBatch::new();
        let mut t_e = TextBatch::new();
        elevated.paint(area_e, &mut r_e, &mut t_e);

        let n = crate::render::SOFT_SHADOW_LAYERS as usize;
        assert_eq!(
            r_e.instance_rects().len(),
            r_p.instance_rects().len() + n,
            "elevated 应多 SOFT_SHADOW_LAYERS 层"
        );
        let btn = plain.button_abs_rect(area_p).unwrap();
        let shadow_first = r_e.instance_rects()[0];
        assert!(shadow_first.size.width > btn.size.width, "阴影层应外扩按钮");
    }

    #[test]
    fn icon_color_binding_follows_theme() {
        // bind_theme 闭包须返回同一 T：用 SceneTheme 两套调色板模拟明暗切换。
        fn scene(text_gray: u8) -> crate::SceneTheme {
            crate::SceneTheme::new(crate::ScenePalette {
                base: Color::from_srgb8(240, 248, 246),
                accent: Color::from_srgb8(15, 118, 110),
                text_primary: Color::from_srgb8(15, 23, 42),
                text_secondary: Color::from_srgb8(text_gray, text_gray, text_gray),
                surface: Color::rgba(1.0, 1.0, 1.0, 0.72),
                surface_input: Color::rgba(1.0, 1.0, 1.0, 0.95),
                backdrop_light: Color::from_srgb8(235, 248, 250),
                backdrop_dark: Color::from_srgb8(140, 190, 205),
            })
        }
        struct S {
            dark: bool,
        }
        let mut es = EmptyState::new("空")
            .icon(IconKind::Search)
            .bind_theme(|s: &S| if s.dark { scene(200) } else { scene(71) });
        es.sync(&S { dark: false });
        let light = es.colors.icon;
        es.sync(&S { dark: true });
        let dark = es.colors.icon;
        assert_ne!(light, dark, "bind_theme 应刷新图标颜色");

        // 显式覆盖优先。
        let custom = Color::from_srgb8(1, 2, 3);
        let mut es = es.icon_color(custom);
        es.sync(&S { dark: true });
        assert_eq!(es.icon_color, Some(custom), "icon_color 覆盖保留");
    }

    /// 族旋钮（SPEC-ui-type-hierarchy）：标题与描述分族；默认 Mono 不变。
    /// 字面身份借同批 UV 参考对照断言（图集键 = 族/字/号；观测用单字——
    /// 每条参考 push 恰 1 实例，索引才稳）。
    #[test]
    fn empty_state_font_family_routes_title_and_desc() {
        let mut es = EmptyState::new("标")
            .description("描")
            .font_family(FontFamily::Reading)
            .aux_font_family(FontFamily::ReadingRegular);
        let mut texts = TextBatch::new();
        let size = es.layout(Constraints::loose(Size::new(300.0, 200.0)), &mut texts);
        let mut rects = RectBatch::new();
        es.paint(
            Rect::from_xywh(0.0, 0.0, size.width, size.height),
            &mut rects,
            &mut texts,
        );
        let (title_px, desc_px) = (es.title_size, es.desc_size);
        texts.push_text_in(
            FontFamily::Reading,
            "标",
            0.0,
            -50.0,
            title_px,
            Color::WHITE,
        );
        texts.push_text_in(FontFamily::Mono, "标", 0.0, -50.0, title_px, Color::WHITE);
        texts.push_text_in(
            FontFamily::ReadingRegular,
            "描",
            0.0,
            -50.0,
            desc_px,
            Color::WHITE,
        );
        texts.push_text_in(FontFamily::Mono, "描", 0.0, -50.0, desc_px, Color::WHITE);
        let uvs = texts.instance_uv_rects();
        let n = uvs.len();
        let painted = &uvs[..n - 4];
        assert!(painted.contains(&uvs[n - 4]), "标题字面应来自 Reading 脸");
        assert!(!painted.contains(&uvs[n - 3]), "标题不得是 Mono 脸");
        assert!(painted.contains(&uvs[n - 2]), "描述字面应来自轻脸");
        assert!(!painted.contains(&uvs[n - 1]), "描述不得是 Mono 脸");
    }
}
