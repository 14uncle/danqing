//! @author 十四叔
//! @date 2026/08/25
//!
//! 图标输入框: 左侧文本输入 + 右侧可点击图标按钮。
//!
//! 复合组件: 内部持有 [`TextInput`] (chromeless) + 矢量图标按钮,
//! 共享背景与边框绘制。图标点击产出独立消息, 适用于「搜索框 + 放大镜」
//! 「密码框 + 眼睛」「路径输入 + 文件选择」等场景。

use std::any::Any;
use std::cell::Cell;

use crate::event::{Event, MouseButton};
use crate::render::{RectBatch, TextBatch};
use crate::text::FontFamily;
use crate::widget::base::push_icon_mask_centered;
use crate::widget::form::TextInput;
use crate::widget::{EventResult, IconKind, MsgQueue, Widget};
use crate::{Color, Constraints, Edges, LightTheme, Point, Rect, Size, Theme};

/// 消息工厂: 图标点击时产出一条应用消息。
type MsgFactory = Box<dyn Fn() -> Box<dyn Any>>;
/// 颜色绑定闭包: 从类型擦除的应用状态产出颜色。
type ColorBinding = Box<dyn Fn(&dyn Any) -> Color>;
/// 文本绑定闭包: 从类型擦除的应用状态产出文本。
type TextBinding = Box<dyn Fn(&dyn Any) -> String>;
/// 主题绑定：每帧从应用状态产出随主题流动的颜色。
type ThemeBinding = Box<dyn Fn(&dyn Any) -> IconInputColors>;
/// 眼睛开合绑定: 每帧从应用状态读取 (true = 睁眼, 内容明文可见)。
type EyeOpenBinding = Box<dyn Fn(&dyn Any) -> bool>;

/// 随主题流动的图标输入框颜色子集 (构建后仍可经 [`IconInput::bind_theme`] 每帧刷新)。
///
/// **为什么需要它**: 视图树只在启动时构建一次 (`danqing/src/window/mod.rs` 的
/// `let tree = app.view();`, 之后整棵交给 Handler 不再重建), 所以 `themed(&theme)`
/// 烘进去的颜色不会跟随运行时切主题。`IconInput` 的外框主题色**没有任何每帧通路**。
///
/// **图标色不在其中**: 图标颜色另有 [`IconInput::bind_icon_color`] /
/// [`IconInput::bind_icon_hover_color`] 两条通路, 本绑定不碰它们。
/// 形状与 [`crate::widget::TitleBar::bind_theme`] 一致 —— 后续组件要补时请沿用。
#[derive(Debug, Clone, Copy, PartialEq)]
struct IconInputColors {
    background: Color,
    border: Color,
    focus_border: Color,
}

impl IconInputColors {
    /// 从主题解析 —— `themed` 与 `bind_theme` **共用这一份**, 免得两处各写一套口径。
    fn from_theme(theme: &impl Theme) -> Self {
        Self {
            background: theme.surface_input(),
            border: theme.border(),
            focus_border: theme.accent(),
        }
    }
}

/// 图标按钮区域宽度 (逻辑像素)。
const ICON_AREA_WIDTH: f32 = 32.0;
/// 图标槽边长（逻辑像素）：在右侧 32 宽图标区内居中绘制。
const ICON_GLYPH_SIZE: f32 = 16.0;

/// 图标输入框: 左侧文本输入 + 右侧可点击图标。
///
/// 文本输入复用 [`TextInput`] (chromeless 模式), 外框由本组件统一绘制。
/// 图标由 IconPark 掩码经文本管线绘制（放大镜 [`IconKind::Search`]；
/// 眼睛 [`IconKind::Eye`] / [`IconKind::EyeClose`]），点击产出独立消息。
pub struct IconInput {
    /// 内部文本输入框 (chromeless)。
    input: TextInput,
    /// 是否获得焦点 (来自内部 TextInput)。
    focused: bool,
    /// 图标区域是否悬停。
    icon_hovered: bool,
    /// 图标区域是否按下。
    icon_pressed: bool,
    /// 图标点击时产出的消息工厂。
    on_icon_click: Option<MsgFactory>,
    /// 背景色。
    background: Color,
    /// 边框颜色。
    border_color: Color,
    /// 获得焦点时的边框颜色。
    focus_border_color: Color,
    /// 边框粗细。
    border_width: f32,
    /// 背景圆角半径。
    radius: f32,
    /// 图标颜色绑定。
    icon_color_binding: Option<ColorBinding>,
    /// 主题绑定 (每帧刷新随主题流动的颜色; 见 [`IconInput::bind_theme`])。
    theme_binding: Option<ThemeBinding>,
    /// 最近一帧同步的图标颜色。
    icon_color: Color,
    /// 图标悬停背景色绑定。
    icon_hover_binding: Option<ColorBinding>,
    /// 最近一帧同步的图标悬停背景色。
    icon_hover_bg: Color,
    /// 文本绑定: 从应用状态读取文本, 与内部 TextInput 同步。
    text_binding: Option<TextBinding>,
    /// 图标形态（默认 [`IconKind::Search`]；眼睛走 [`IconInput::eye`] 置 [`IconKind::Eye`]）。
    icon_kind: IconKind,
    /// 眼睛开合 (true = 睁眼, 内容明文可见)。
    eye_open: bool,
    /// 眼睛开合绑定 (每帧取态; 见 [`IconInput::bind_eye_open`])。
    eye_open_binding: Option<EyeOpenBinding>,
    /// 显式宽度 (未指定则按约束上限)。
    width: Option<f32>,
    /// layout 缓存: 自身绝对矩形。
    area: Cell<Rect>,
    /// layout 缓存: 图标区域绝对矩形。
    icon_area: Cell<Rect>,
}

impl IconInput {
    /// 创建图标输入框，使用默认浅色主题 token。
    pub fn new() -> Self {
        Self::themed(&LightTheme)
    }

    /// 使用指定主题创建图标输入框。
    pub fn themed(theme: &impl Theme) -> Self {
        let colors = IconInputColors::from_theme(theme);
        Self {
            input: TextInput::themed(theme).chromeless(),
            focused: false,
            icon_hovered: false,
            icon_pressed: false,
            on_icon_click: None,
            background: colors.background,
            border_color: colors.border,
            focus_border_color: colors.focus_border,
            border_width: 1.0,
            radius: theme.radius_sm(),
            icon_color_binding: None,
            theme_binding: None,
            icon_color: Color::rgb(0.5, 0.5, 0.5),
            icon_hover_binding: None,
            icon_hover_bg: Color::TRANSPARENT,
            text_binding: None,
            icon_kind: IconKind::Search,
            eye_open: false,
            eye_open_binding: None,
            width: None,
            area: Cell::new(Rect::default()),
            icon_area: Cell::new(Rect::default()),
        }
    }

    /// 绑定主题：每帧从应用状态重取主题, 刷新外框背景/边框/焦点边框色,
    /// 并**喂到内层 [`TextInput`] 的文字色**（密码框的 ● 也要随主题走）;
    /// 图标色仍由 [`IconInput::bind_icon_color`] /
    /// [`IconInput::bind_icon_hover_color`] 各自负责, 本绑定不碰。
    ///
    /// **构建态的颜色不会跟随运行时切主题** —— 视图树只建一次。产品侧若要支持
    /// 明暗切换, 必须挂上这个绑定。形状与 [`crate::widget::TitleBar::bind_theme`] 一致。
    pub fn bind_theme<S: 'static, T: Theme + 'static>(
        mut self,
        f: impl Fn(&S) -> T + 'static,
    ) -> Self {
        let f = std::rc::Rc::new(f);
        let f_outer = std::rc::Rc::clone(&f);
        self.theme_binding = Some(Box::new(move |state: &dyn Any| {
            let state = state
                .downcast_ref::<S>()
                .expect("IconInput 主题绑定的状态类型不匹配");
            IconInputColors::from_theme(&f_outer(state))
        }));
        self.input = self.input.bind_theme(move |state: &S| f(state));
        self
    }

    /// 密文掩码透传 (见 [`TextInput::masked`]): 正文显示 ●, 内部值不变。
    pub fn masked(mut self, masked: bool) -> Self {
        self.input = self.input.masked(masked);
        self
    }

    /// 掩码态每帧绑定透传 (见 [`TextInput::bind_masked`])。
    pub fn bind_masked<S: 'static>(mut self, f: impl Fn(&S) -> bool + 'static) -> Self {
        self.input = self.input.bind_masked(f);
        self
    }

    /// 清空信号透传 (见 [`TextInput::bind_clear`]): rev 变化清空内层正文
    /// (密码框「保存后清空」链路)。
    pub fn bind_clear<S: 'static>(mut self, f: impl Fn(&S) -> u64 + 'static) -> Self {
        self.input = self.input.bind_clear(f);
        self
    }

    /// 设置显式宽度。
    pub fn width(mut self, width: f32) -> Self {
        self.width = Some(width);
        self
    }

    /// 设置字号。
    pub fn font_size(mut self, size: u16) -> Self {
        self.input = self.input.font_size(size);
        self
    }

    /// 设置文本字族（SPEC-ui-type-hierarchy）：透传内层 [`TextInput`]。
    pub fn font_family(mut self, family: FontFamily) -> Self {
        self.input = self.input.font_family(family);
        self
    }

    /// 设置主文本斜体态（SPEC-widget-italic）：透传内层 [`TextInput`]。
    pub fn italic(mut self, italic: bool) -> Self {
        self.input = self.input.italic(italic);
        self
    }

    /// 设置占位符等辅助文字字族：透传内层 [`TextInput`]。
    pub fn aux_font_family(mut self, family: FontFamily) -> Self {
        self.input = self.input.aux_font_family(family);
        self
    }

    /// 设置占位文字与颜色。
    pub fn placeholder(mut self, text: impl Into<String>, color: Color) -> Self {
        self.input = self.input.placeholder(text, color);
        self
    }

    /// 绑定占位色：透传内层 [`TextInput::bind_placeholder_color`]。
    pub fn bind_placeholder_color<S: 'static>(mut self, f: impl Fn(&S) -> Color + 'static) -> Self {
        self.input = self.input.bind_placeholder_color(f);
        self
    }

    /// 设置文本变化回调。
    pub fn on_change<M: 'static>(mut self, f: impl Fn(&str) -> M + 'static) -> Self {
        self.input = self.input.on_change(f);
        self
    }

    /// 设置图标点击时产出的消息。
    pub fn on_icon_click<M: 'static>(mut self, f: impl Fn() -> M + 'static) -> Self {
        self.on_icon_click = Some(Box::new(move || Box::new(f()) as Box<dyn Any>));
        self
    }

    /// 换用眼睛图标形态 (密码框「显示/隐藏」开关): 睁/闭两态由
    /// [`IconInput::bind_eye_open`] 每帧取态; 点击产出消息机制不变。
    ///
    /// 默认放大镜 (搜索框观感零变化)。睁眼取 [`IconKind::Eye`]
    /// (IconPark preview-open)，闭眼取 [`IconKind::EyeClose`]
    /// (preview-close)，两态一眼可辨。
    pub fn eye(mut self) -> Self {
        self.icon_kind = IconKind::Eye;
        self
    }

    /// 绑定眼睛开合: true = 睁眼 (内容明文可见, 点击可隐藏),
    /// false = 闭眼 (内容已隐藏, 点击可显示)。仅 [`IconInput::eye`] 形态有意义。
    /// 形状与 [`IconInput::bind_icon_color`] 一致。
    pub fn bind_eye_open<S: 'static>(mut self, f: impl Fn(&S) -> bool + 'static) -> Self {
        self.eye_open_binding = Some(Box::new(move |state: &dyn Any| {
            f(state
                .downcast_ref::<S>()
                .expect("IconInput 眼睛绑定的状态类型不匹配"))
        }));
        self
    }

    /// 绑定图标颜色: 每帧从应用状态读取。
    pub fn bind_icon_color<S: 'static>(mut self, f: impl Fn(&S) -> Color + 'static) -> Self {
        self.icon_color_binding = Some(Box::new(move |state: &dyn Any| {
            f(state
                .downcast_ref::<S>()
                .expect("IconInput 图标色绑定的状态类型不匹配"))
        }));
        self
    }

    /// 绑定图标悬停背景色。
    pub fn bind_icon_hover_color<S: 'static>(mut self, f: impl Fn(&S) -> Color + 'static) -> Self {
        self.icon_hover_binding = Some(Box::new(move |state: &dyn Any| {
            f(state
                .downcast_ref::<S>()
                .expect("IconInput 悬停色绑定的状态类型不匹配"))
        }));
        self
    }

    /// 设置背景色。
    pub fn background(mut self, color: Color) -> Self {
        self.background = color;
        self
    }

    /// 设置边框颜色。
    pub fn border_color(mut self, color: Color) -> Self {
        self.border_color = color;
        self
    }

    /// 设置焦点边框颜色。
    pub fn focus_border_color(mut self, color: Color) -> Self {
        self.focus_border_color = color;
        self
    }

    /// 设置圆角半径。
    pub fn radius(mut self, radius: f32) -> Self {
        self.radius = radius;
        self
    }

    /// 设置内边距。
    pub fn padding(mut self, padding: Edges) -> Self {
        self.input = self.input.padding(padding);
        self
    }

    /// 清空文本输入。
    pub fn clear(&mut self) {
        self.input.clear();
    }

    /// 设置文本内容。
    pub fn set_text(&mut self, text: impl Into<String>) {
        self.input.set_text(text);
    }

    /// 绑定文本: 每帧从应用状态读取文本, 与内部 TextInput 同步。
    ///
    /// 用于外部设置文本 (如文件对话框选中路径后回写)。
    /// 仅在应用状态文本与内部文本不同时更新, 避免覆盖用户输入。
    pub fn bind_text<S: 'static>(mut self, f: impl Fn(&S) -> String + 'static) -> Self {
        self.text_binding = Some(Box::new(move |state: &dyn Any| {
            f(state
                .downcast_ref::<S>()
                .expect("IconInput 文本绑定的状态类型不匹配"))
        }));
        self
    }

    /// 当前文本值。
    pub fn value(&self) -> &str {
        self.input.value()
    }

    /// 有效图标种类：默认 [`IconKind::Search`]；眼睛形态按开合取 `Eye` / `EyeClose`。
    fn glyph_kind(icon_kind: IconKind, eye_open: bool) -> IconKind {
        match icon_kind {
            IconKind::Eye if !eye_open => IconKind::EyeClose,
            other => other,
        }
    }
}

impl Default for IconInput {
    fn default() -> Self {
        Self::new()
    }
}

impl Widget for IconInput {
    fn sync(&mut self, state: &dyn Any) {
        if let Some(bind) = &self.theme_binding {
            let c = bind(state);
            self.background = c.background;
            self.border_color = c.border;
            self.focus_border_color = c.focus_border;
        }
        self.input.sync(state);
        self.focused = self.input.is_focused();
        if let Some(bind) = &self.icon_color_binding {
            self.icon_color = bind(state);
        }
        if let Some(bind) = &self.icon_hover_binding {
            self.icon_hover_bg = bind(state);
        }
        if let Some(bind) = &self.eye_open_binding {
            self.eye_open = bind(state);
        }
        // 文本绑定: 应用状态文本与内部 TextInput 同步
        if let Some(bind) = &self.text_binding {
            let external = bind(state);
            if self.input.value() != external {
                self.input.set_text(external);
            }
        }
    }

    fn animate(&mut self, ctx: &crate::app::AnimationCtx) {
        self.input.animate(ctx);
    }

    fn layout(&mut self, constraints: Constraints, texts: &mut TextBatch) -> Size {
        let total_width = self
            .width
            .unwrap_or(constraints.max_width)
            .max(ICON_AREA_WIDTH + 40.0);
        let input_constraints = Constraints::loose(Size::new(
            total_width - ICON_AREA_WIDTH,
            constraints.max_height,
        ));
        let input_size = self.input.layout(input_constraints, texts);
        let height = input_size.height;
        let size = constraints.constrain(Size::new(total_width, height));
        self.area.set(Rect::new(Point::ZERO, size));
        // 设置图标区域缓存
        self.icon_area.set(Rect::from_xywh(
            size.width - ICON_AREA_WIDTH,
            0.0,
            ICON_AREA_WIDTH,
            size.height,
        ));
        size
    }

    fn paint(&self, area: Rect, rects: &mut RectBatch, texts: &mut TextBatch) {
        let area = area.snap_to_pixels();
        self.area.set(area);

        // 分割区域: 左侧输入框, 右侧图标
        let input_rect = Rect::from_xywh(
            area.origin.x,
            area.origin.y,
            area.size.width - ICON_AREA_WIDTH,
            area.size.height,
        );
        let icon_rect = Rect::from_xywh(
            area.origin.x + area.size.width - ICON_AREA_WIDTH,
            area.origin.y,
            ICON_AREA_WIDTH,
            area.size.height,
        );
        self.icon_area.set(icon_rect);

        // 共享背景
        rects.push_rect(area, self.background, self.radius);

        // 边框: 聚焦时使用 accent
        let border_color = if self.focused {
            self.focus_border_color
        } else {
            self.border_color
        };
        rects.push_rounded_border(area, border_color, self.radius, self.border_width);

        // 分割线
        let divider_x = area.origin.x + area.size.width - ICON_AREA_WIDTH;
        rects.push_rect(
            Rect::from_xywh(divider_x, area.origin.y + 4.0, 1.0, area.size.height - 8.0),
            border_color,
            0.0,
        );

        // 图标悬停背景
        if self.icon_hovered {
            let icon_bg = Rect::from_xywh(
                icon_rect.origin.x + 1.0,
                icon_rect.origin.y + 1.0,
                icon_rect.size.width - 2.0,
                icon_rect.size.height - 2.0,
            );
            rects.push_rect(icon_bg, self.icon_hover_bg, self.radius);
        }

        // 图标（搜索放大镜 / 眼睛睁闭掩码）：在图标槽内居中 16×16。
        let scale = if self.icon_pressed { 0.7 } else { 1.0 };
        let color = Color::rgba(
            self.icon_color.r * scale,
            self.icon_color.g * scale,
            self.icon_color.b * scale,
            self.icon_color.a,
        );
        let kind = Self::glyph_kind(self.icon_kind, self.eye_open);
        push_icon_mask_centered(texts, kind, icon_rect, ICON_GLYPH_SIZE, color);

        // 内部文本输入 (chromeless, 只画文本/光标/选区)
        // 裁剪到输入区域, 防止长文本溢出到图标区域
        rects.push_clip(input_rect);
        texts.push_clip(input_rect);
        self.input.paint(input_rect, rects, texts);
        texts.pop_clip();
        rects.pop_clip();
    }

    fn event(&mut self, event: &Event, _area: Rect, msgs: &mut MsgQueue) -> EventResult {
        let area = self.area.get();
        let icon_rect = self.icon_area.get();

        match event {
            Event::CursorMoved(p) => {
                let was_icon_hovered = self.icon_hovered;
                self.icon_hovered = icon_rect.contains(*p);
                // 图标区域事件优先
                if self.icon_hovered {
                    self.input.event(event, area, msgs); // 让 input 失去悬停态
                    return EventResult::Consumed;
                }
                // 输入框区域
                let input_rect = Rect::from_xywh(
                    area.origin.x,
                    area.origin.y,
                    area.size.width - ICON_AREA_WIDTH,
                    area.size.height,
                );
                if input_rect.contains(*p) {
                    return self.input.event(event, input_rect, msgs);
                }
                if was_icon_hovered {
                    EventResult::Consumed
                } else {
                    EventResult::Ignored
                }
            }
            Event::CursorLeft => {
                self.icon_hovered = false;
                self.icon_pressed = false;
                self.input.event(event, area, msgs);
                EventResult::Ignored
            }
            Event::MouseInput {
                button: MouseButton::Left,
                pressed: true,
                position,
            } => {
                if icon_rect.contains(*position) {
                    self.icon_pressed = true;
                    return EventResult::Consumed;
                }
                let input_rect = Rect::from_xywh(
                    area.origin.x,
                    area.origin.y,
                    area.size.width - ICON_AREA_WIDTH,
                    area.size.height,
                );
                if input_rect.contains(*position) {
                    return self.input.event(event, input_rect, msgs);
                }
                EventResult::Ignored
            }
            Event::MouseInput {
                button: MouseButton::Left,
                pressed: false,
                position,
            } => {
                if self.icon_pressed && icon_rect.contains(*position) {
                    self.icon_pressed = false;
                    if let Some(factory) = &self.on_icon_click {
                        msgs.push(factory());
                    }
                    return EventResult::Consumed;
                }
                self.icon_pressed = false;
                let input_rect = Rect::from_xywh(
                    area.origin.x,
                    area.origin.y,
                    area.size.width - ICON_AREA_WIDTH,
                    area.size.height,
                );
                self.input.event(event, input_rect, msgs);
                EventResult::Ignored
            }
            Event::FocusIn => self.input.event(event, area, msgs),
            Event::FocusOut => self.input.event(event, area, msgs),
            _ => self.input.event(event, area, msgs),
        }
    }

    fn focusable(&self) -> bool {
        true
    }

    fn reset_focus(&mut self) {
        self.input.reset_focus();
        self.focused = false;
        self.icon_pressed = false;
    }

    fn children(&self) -> &[crate::widget::Node] {
        &[]
    }

    fn selected_text(&self) -> Option<String> {
        self.input.selected_text()
    }

    fn wants_ime(&self) -> bool {
        self.input.wants_ime()
    }

    fn ime_area(&self) -> Option<Rect> {
        self.input.ime_area()
    }

    fn hit_area(&self) -> Option<Rect> {
        Some(self.area.get())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::event::Key;
    use crate::render::TextBatch;
    use crate::widget::MsgQueue;

    fn icon_input_area() -> Rect {
        Rect::from_xywh(0.0, 0.0, 200.0, 32.0)
    }

    /// 主题 token 在**实例里**的表示 —— 与 `RectBatch::instance_colors` 同一表示。
    ///
    /// 实例里存的是**线性空间**值 (GPU 边界做 sRGB→linear, 见 `render/linear.rs`),
    /// 所以这里必须同样解码。拿 token 的原始 sRGB 分量去比, 断言的是修好双重
    /// gamma **之前**的旧行为。
    fn rgba_of(c: Color) -> [f32; 4] {
        let l = crate::render::LinearRgba::from(c);
        [l.r, l.g, l.b, l.a]
    }

    /// 外框**上边**那条 1px 描边段的颜色。
    ///
    /// 按几何定位而非「批次里出现过 accent」: accent 同时会出现在其他绘制段,
    /// 只看颜色会让测试因错误的原因变绿。图标已走文本管线掩码（不在 RectBatch），
    /// 外框上边按 1px 高长条几何筛选。
    fn frame_top_border_color(ii: &mut IconInput) -> [f32; 4] {
        let a = icon_input_area();
        let mut rects = RectBatch::new();
        let mut texts = TextBatch::new();
        ii.paint(a, &mut rects, &mut texts);
        let colors = rects.instance_colors();
        let idx = rects
            .instance_rects()
            .iter()
            .position(|r| r.origin.y == a.origin.y && r.size.height == 1.0 && r.size.width > 1.0)
            .expect("外框上边应被绘制");
        colors[idx]
    }

    #[test]
    fn focus_in_turns_the_frame_border_accent_through_the_inner_input() {
        // IconInput 的焦点态是**派生**的, 不是自己收 FocusIn 得来的: `event` 把
        // FocusIn/FocusOut 转给内部 TextInput (`icon_input.rs:430`), `sync` 再从
        // `input.is_focused()` 取回 (`:242`), paint 才据此选色。所以本测试必须走
        // 「转交 → sync → paint」整条链路 —— 只给 IconInput 单独置位测不到真实路径。
        let mut ii = IconInput::new().width(200.0);
        let resting = rgba_of(LightTheme.border());
        let focused = rgba_of(LightTheme.accent());
        assert_ne!(
            resting, focused,
            "前提: 两个 token 必须不同, 否则本测试无法证伪"
        );

        ii.sync(&());
        assert_eq!(
            frame_top_border_color(&mut ii),
            resting,
            "静默态: 常规边框色"
        );

        let mut msgs = MsgQueue::new();
        ii.event(&Event::FocusIn, icon_input_area(), &mut msgs);
        ii.sync(&());
        assert_eq!(
            frame_top_border_color(&mut ii),
            focused,
            "焦点态: 外框转 accent (经内部 TextInput 转交)"
        );

        ii.event(&Event::FocusOut, icon_input_area(), &mut msgs);
        ii.sync(&());
        assert_eq!(
            frame_top_border_color(&mut ii),
            resting,
            "失焦后: 复原常规边框色"
        );
    }

    #[test]
    fn layout_respects_width() {
        let mut icon_input = IconInput::new().width(200.0);
        let mut texts = TextBatch::new();
        let size = icon_input.layout(Constraints::loose(Size::new(400.0, 400.0)), &mut texts);
        assert_eq!(size.width, 200.0, "应使用指定宽度");
    }

    #[test]
    fn layout_height_equals_control_height() {
        let mut icon_input = IconInput::new().width(200.0);
        let mut texts = TextBatch::new();
        let size = icon_input.layout(Constraints::loose(Size::new(400.0, 400.0)), &mut texts);
        assert!(
            (size.height - LightTheme.control_height()).abs() < 0.01,
            "IconInput 高度应精确等于 control_height {}, 实际 {}",
            LightTheme.control_height(),
            size.height
        );
    }

    #[test]
    fn icon_click_emits_message() {
        let mut icon_input = IconInput::new().width(200.0).on_icon_click(|| 42u8);
        let mut msgs = MsgQueue::new();
        icon_input.layout(
            Constraints::loose(Size::new(400.0, 400.0)),
            &mut TextBatch::new(),
        );
        let area = icon_input_area();
        // 点击图标区域 (右侧 32px)
        let icon_point = Point::new(184.0, 16.0);
        icon_input.event(
            &Event::MouseInput {
                button: MouseButton::Left,
                pressed: true,
                position: icon_point,
            },
            area,
            &mut msgs,
        );
        icon_input.event(
            &Event::MouseInput {
                button: MouseButton::Left,
                pressed: false,
                position: icon_point,
            },
            area,
            &mut msgs,
        );
        assert_eq!(msgs.len(), 1, "图标点击应产出消息");
        assert_eq!(msgs[0].downcast_ref::<u8>(), Some(&42));
    }

    #[test]
    fn text_input_still_works() {
        let mut icon_input = IconInput::new()
            .width(200.0)
            .on_change(|t: &str| t.to_string());
        let mut msgs = MsgQueue::new();
        icon_input.layout(
            Constraints::loose(Size::new(400.0, 400.0)),
            &mut TextBatch::new(),
        );
        let area = icon_input_area();
        // 点击输入框区域
        let input_point = Point::new(50.0, 16.0);
        icon_input.event(
            &Event::MouseInput {
                button: MouseButton::Left,
                pressed: true,
                position: input_point,
            },
            area,
            &mut msgs,
        );
        icon_input.event(
            &Event::MouseInput {
                button: MouseButton::Left,
                pressed: false,
                position: input_point,
            },
            area,
            &mut msgs,
        );
        // 输入字符
        icon_input.event(
            &Event::Key {
                key: Key::Character("a".into()),
                pressed: true,
                shift: false,
                ctrl: false,
                alt: false,
            },
            area,
            &mut msgs,
        );
        assert_eq!(icon_input.value(), "a", "文本输入应正常工作");
        assert!(!msgs.is_empty(), "应产生 on_change 消息");
    }

    /// 图标形态选择：默认放大镜；眼睛形态睁/闭分别取 Eye / EyeClose 掩码。
    #[test]
    fn glyph_kind_maps_search_and_eye_states() {
        assert_eq!(
            IconInput::glyph_kind(IconKind::Search, false),
            IconKind::Search,
            "默认放大镜不随 eye_open 变"
        );
        assert_eq!(
            IconInput::glyph_kind(IconKind::Search, true),
            IconKind::Search,
            "默认放大镜不随 eye_open 变"
        );
        assert_eq!(
            IconInput::glyph_kind(IconKind::Eye, true),
            IconKind::Eye,
            "睁眼取 Eye 掩码"
        );
        assert_eq!(
            IconInput::glyph_kind(IconKind::Eye, false),
            IconKind::EyeClose,
            "闭眼取 EyeClose 掩码"
        );
    }

    /// 图标改走文本管线掩码：空输入框 paint 只产出 1 个 16×16 居中图标实例，
    /// 图标槽内不再有手绘矩形几何。
    #[test]
    fn paint_draws_one_centered_16px_icon_mask() {
        let mut ii = IconInput::new().width(200.0);
        ii.sync(&());
        ii.layout(
            Constraints::loose(Size::new(400.0, 400.0)),
            &mut TextBatch::new(),
        );
        let mut rects = RectBatch::new();
        let mut texts = TextBatch::new();
        ii.paint(icon_input_area(), &mut rects, &mut texts);

        assert_eq!(texts.len(), 1, "空输入框应恰有 1 个图标实例");
        assert_eq!(
            texts.icon_mask_ids(),
            vec![IconKind::Search.id()],
            "默认形态应画 Search 掩码"
        );
        assert_eq!(
            texts.instance_rects()[0],
            Rect::from_xywh(176.0, 8.0, 16.0, 16.0),
            "图标应在右侧 32 宽槽内居中 16×16"
        );
        let hand_drawn_in_slot = rects
            .instance_rects()
            .iter()
            .filter(|r| {
                r.origin.x >= 169.0
                    && r.origin.x + r.size.width <= 199.0
                    && r.origin.y >= 2.0
                    && r.origin.y + r.size.height <= 30.0
            })
            .count();
        assert_eq!(hand_drawn_in_slot, 0, "图标槽内不应再有手绘几何");
    }

    /// 睁/闭两态都恰产出 1 个居中图标实例，且图标槽内无手绘矩形差异。
    #[test]
    fn eye_open_state_switches_mask_icon_without_hand_drawn_rects() {
        let build = |open: bool| {
            let mut ii = IconInput::new()
                .width(200.0)
                .eye()
                .bind_eye_open(move |_: &()| open);
            ii.sync(&());
            ii.layout(
                Constraints::loose(Size::new(400.0, 400.0)),
                &mut TextBatch::new(),
            );
            let mut rects = RectBatch::new();
            let mut texts = TextBatch::new();
            ii.paint(icon_input_area(), &mut rects, &mut texts);
            (rects, texts)
        };
        let (rects_open, texts_open) = build(true);
        let (rects_closed, texts_closed) = build(false);
        assert_eq!(texts_open.len(), 1, "睁眼恰 1 个图标实例");
        assert_eq!(texts_closed.len(), 1, "闭眼恰 1 个图标实例");
        assert_eq!(
            texts_open.icon_mask_ids(),
            vec![IconKind::Eye.id()],
            "睁眼必须画 Eye 掩码"
        );
        assert_eq!(
            texts_closed.icon_mask_ids(),
            vec![IconKind::EyeClose.id()],
            "闭眼必须画 EyeClose 掩码"
        );
        assert_eq!(
            texts_open.instance_rects(),
            texts_closed.instance_rects(),
            "两态图标落点一致"
        );
        let count_hand_drawn = |r: &RectBatch| {
            r.instance_rects()
                .iter()
                .filter(|r| {
                    r.origin.x >= 169.0
                        && r.origin.x + r.size.width <= 199.0
                        && r.origin.y >= 2.0
                        && r.origin.y + r.size.height <= 30.0
                })
                .count()
        };
        assert_eq!(count_hand_drawn(&rects_open), 0, "睁眼态无手绘几何");
        assert_eq!(count_hand_drawn(&rects_closed), 0, "闭眼态无手绘几何");
    }

    /// 眼睛开合经每帧绑定通道切换 (密码框「显示/隐藏」开关的显示侧)。
    #[test]
    fn bind_eye_open_toggles_eye_state_per_frame() {
        struct S(bool);
        let mut ii = IconInput::new().eye().bind_eye_open(|s: &S| s.0);
        ii.sync(&S(true));
        assert!(ii.eye_open, "绑定为真应睁眼 (明文可见)");
        ii.sync(&S(false));
        assert!(!ii.eye_open, "绑定为假应闭眼 (密文隐藏)");
        ii.sync(&S(true));
        assert!(ii.eye_open);
    }

    /// 眼睛态点击照样产出消息 (与放大镜同一机制, 两态都可点)。
    #[test]
    fn eye_icon_click_emits_message() {
        for open in [true, false] {
            let mut ii = IconInput::new()
                .width(200.0)
                .eye()
                .bind_eye_open(move |_: &()| open)
                .on_icon_click(|| 7u8);
            let mut msgs = MsgQueue::new();
            ii.sync(&());
            ii.layout(
                Constraints::loose(Size::new(400.0, 400.0)),
                &mut TextBatch::new(),
            );
            let icon_point = Point::new(184.0, 16.0);
            ii.event(
                &Event::MouseInput {
                    button: MouseButton::Left,
                    pressed: true,
                    position: icon_point,
                },
                icon_input_area(),
                &mut msgs,
            );
            ii.event(
                &Event::MouseInput {
                    button: MouseButton::Left,
                    pressed: false,
                    position: icon_point,
                },
                icon_input_area(),
                &mut msgs,
            );
            assert_eq!(msgs.len(), 1, "眼睛态 (open={open}) 点击应产出消息");
            assert_eq!(msgs[0].downcast_ref::<u8>(), Some(&7));
        }
    }

    /// `masked` 透传: 内层输入画掩码 ● (每字符一个), 内部值不变。
    #[test]
    fn masked_passthrough_shows_dots_in_inner_input() {
        let mut ii = IconInput::new().width(200.0).masked(true);
        ii.set_text("sk");
        assert_eq!(ii.value(), "sk", "内部值保持原文");
        ii.layout(
            Constraints::loose(Size::new(400.0, 400.0)),
            &mut TextBatch::new(),
        );
        let mut rects = RectBatch::new();
        let mut texts = TextBatch::new();
        ii.paint(icon_input_area(), &mut rects, &mut texts);
        let dot_adv = texts.measure("*", LightTheme.font_size_body());
        let xs: Vec<f32> = texts
            .glyph_clips()
            .filter(|g| g.0[0] < 160.0)
            .map(|g| g.0[0])
            .collect();
        // 图标实例在右侧槽（x≥168），不计入正文掩码字形；正文恰 2 个掩码字形。
        let text_glyphs = xs.len();
        assert_eq!(text_glyphs, 2, "内部输入应画 2 个掩码字形, 实际 {xs:?}");
        if let (Some(&x0), Some(&x1)) = (xs.first(), xs.get(1)) {
            assert!(
                (x1 - x0 - dot_adv).abs() < 1.0,
                "掩码步进应为掩码字形宽（像素取整容差）"
            );
        }
    }

    /// `bind_clear` 透传: rev 变化清空内层正文 (密码框「保存后清空」链路)。
    #[test]
    fn bind_clear_passthrough_clears_inner_text() {
        struct S(u64);
        let mut ii = IconInput::new().width(200.0).bind_clear(|s: &S| s.0);
        ii.set_text("secret-key");
        ii.sync(&S(0));
        assert_eq!(ii.value(), "secret-key", "首次同步 (同 rev) 不清");
        ii.sync(&S(1));
        assert_eq!(ii.value(), "", "rev 变化 → 清空");
    }

    /// `bind_theme` 必须喂到内层输入的文字色 (密码框 ● 也要随主题走)。
    /// 用 `SceneTheme` 同 TextInput 成法: 同一类型换调色板。
    #[test]
    fn bind_theme_feeds_inner_input_text_color() {
        use crate::theme::{ScenePalette, SceneTheme};
        struct S(SceneTheme);
        let palette = ScenePalette {
            base: Color::WHITE,
            accent: Color::WHITE,
            text_primary: Color::from_srgb8(9, 9, 9),
            text_secondary: Color::WHITE,
            surface: Color::WHITE,
            surface_input: Color::WHITE,
            backdrop_light: Color::WHITE,
            backdrop_dark: Color::WHITE,
        };
        let mut ii = IconInput::new().width(200.0).bind_theme(|s: &S| s.0);
        ii.sync(&S(SceneTheme::new(palette)));
        assert_eq!(
            ii.input.text_color(),
            Color::from_srgb8(9, 9, 9),
            "内层正文色应来自每帧主题绑定"
        );
    }

    /// pressed 图标变暗必须落实到文本管线实例色（symbol/icon_color × 0.7）。
    #[test]
    fn pressed_darkens_icon_mask_tint() {
        let mut ii = IconInput::new().width(200.0);
        ii.sync(&());
        let mut layout_texts = TextBatch::new();
        let size = ii.layout(
            Constraints::loose(Size::new(400.0, 400.0)),
            &mut layout_texts,
        );
        let area = Rect::new(Point::ZERO, size);
        let icon_area = ii.icon_area.get();
        let icon_point = Point::new(
            icon_area.origin.x + icon_area.size.width / 2.0,
            icon_area.origin.y + icon_area.size.height / 2.0,
        );
        let mut msgs = MsgQueue::new();
        ii.event(
            &Event::MouseInput {
                button: crate::event::MouseButton::Left,
                pressed: true,
                position: icon_point,
            },
            area,
            &mut msgs,
        );
        assert!(ii.icon_pressed, "按下图标槽应进入 pressed 态");
        let mut rects = RectBatch::new();
        let mut texts = TextBatch::new();
        ii.paint(area, &mut rects, &mut texts);
        assert_eq!(texts.len(), 1, "应恰画一枚图标掩码实例");
        let base = ii.icon_color;
        let expected = crate::render::LinearRgba::from(Color::rgba(
            base.r * 0.7,
            base.g * 0.7,
            base.b * 0.7,
            base.a,
        ));
        let got = texts.instance_colors()[0];
        assert!(
            (got.r - expected.r).abs() < 1e-5
                && (got.g - expected.g).abs() < 1e-5
                && (got.b - expected.b).abs() < 1e-5
                && (got.a - expected.a).abs() < 1e-5,
            "pressed 图标色应为 icon_color × 0.7（got {got:?}, want {expected:?}）"
        );
    }

    /// 图标色/悬停色每帧绑定通路 (密码框眼睛随主题走的必经处; review Required 回归钉)。
    #[test]
    fn bind_icon_color_and_hover_refresh_each_frame() {
        struct S(Color, Color);
        let mut ii = IconInput::new()
            .bind_icon_color(|s: &S| s.0)
            .bind_icon_hover_color(|s: &S| s.1);
        ii.sync(&S(Color::from_srgb8(1, 2, 3), Color::from_srgb8(4, 5, 6)));
        assert_eq!(ii.icon_color, Color::from_srgb8(1, 2, 3), "图标色每帧取态");
        assert_eq!(
            ii.icon_hover_bg,
            Color::from_srgb8(4, 5, 6),
            "悬停色每帧取态"
        );
    }

    /// 占位色绑定转发到内层 TextInput（评审 Optional 回归钉：深色主题下
    /// 密码框占位符经 `bind_placeholder_color` 随主题）。
    #[test]
    fn bind_placeholder_color_reaches_inner_text_input() {
        struct S(Color);
        let mut ii = IconInput::themed(&LightTheme)
            .width(200.0)
            .placeholder("提示", Color::BLACK)
            .bind_placeholder_color(|s: &S| s.0);
        ii.sync(&S(Color::from_srgb8(7, 8, 9)));
        let mut texts = TextBatch::new();
        ii.layout(Constraints::loose(Size::new(400.0, 400.0)), &mut texts);
        let mut rects = RectBatch::new();
        let mut texts = TextBatch::new();
        ii.paint(icon_input_area(), &mut rects, &mut texts);
        let want = crate::render::LinearRgba::from(Color::from_srgb8(7, 8, 9));
        assert!(
            texts.instance_colors().contains(&want),
            "占位符应以绑定色绘制（got {:?}）",
            texts.instance_colors()
        );
    }

    /// 斜体旋钮必须透传到内层 TextInput（SPEC-widget-italic）。
    #[test]
    fn italic_reaches_inner_text_input() {
        let px = LightTheme.font_size_body();
        let mut input = IconInput::new()
            .width(200.0)
            .italic(true)
            .font_family(FontFamily::MonoRegular);
        input.set_text("W");
        let mut texts = TextBatch::new();
        let size = input.layout(Constraints::loose(Size::new(400.0, 400.0)), &mut texts);
        input.paint(
            Rect::new(Point::ZERO, size),
            &mut RectBatch::new(),
            &mut texts,
        );
        assert_eq!(texts.len(), 2, "应先画图标，再画一个正文字形");
        texts.push_text_in(
            FontFamily::MonoRegularItalic,
            "W",
            0.0,
            -50.0,
            px,
            Color::BLACK,
        );
        texts.push_text_in(FontFamily::MonoRegular, "W", 0.0, -50.0, px, Color::BLACK);
        let uvs = texts.instance_uv_rects();
        assert_eq!(uvs[1], uvs[2], "内层正文应画 MonoRegularItalic");
        assert_ne!(uvs[1], uvs[3], "透传缺失时会退回 MonoRegular");
    }
}
