//! @author 十四叔
//! @date 2026/07/17

//! Button 组件：可点击按钮，点击产出应用消息。

use std::any::Any;

use crate::event::{Event, Key, NamedKey};
use crate::render::{RectBatch, TextBatch};
use crate::widget::state;
use crate::widget::{EventResult, Node, Widget};

use super::{IconKind, push_icon_mask};
use crate::{Color, Constraints, Edges, LightTheme, Point, Rect, Size, Theme};

/// 消息工厂：点击时产出一条应用消息。
type MsgFactory = Box<dyn Fn() -> Box<dyn Any>>;

/// 颜色绑定闭包：从类型擦除的应用状态产出按钮背景色。
type ColorBinding = Box<dyn Fn(&dyn Any) -> Color>;

/// 布尔状态绑定闭包（disabled / loading）。
type BoolBinding = Box<dyn Fn(&dyn Any) -> bool>;

/// 按钮组件。
///
/// 内含一个子组件 (通常是文本标签),自带内边距与背景;
/// hover 变亮、pressed 变暗;点击 (按下并原地抬起) 或聚焦时按空格/回车产出消息。
pub struct Button {
    child: Node,
    on_click: Option<MsgFactory>,
    color: Color,
    color_binding: Option<ColorBinding>,
    hover_color: Option<Color>,
    hover_binding: Option<ColorBinding>,
    focus_color: Color,
    focus_binding: Option<ColorBinding>,
    radius: f32,
    padding: Edges,
    hovered: bool,
    pressed: bool,
    focused: bool,
    /// 稳定焦点标识 (按名聚焦: 弹层面板关闭后焦点回到打开面板的按钮)。
    id: Option<&'static str>,
    /// layout 缓存：内容区矩形 (相对自身原点)。
    child_size: Size,
    /// layout 缓存：自身绝对矩形 (用于焦点命中与 IME 区域)。
    area: Rect,
    /// 标准控件高度 (来自 Theme token)。
    control_height: f32,
    /// 垂直内边距 (由 control_height 和子组件高度动态计算，保证精确对齐)。
    vertical_pad: f32,
    /// 禁用态：拦截输入、跳过焦点、整体压淡。
    disabled: bool,
    disabled_binding: Option<BoolBinding>,
    /// 加载态：拦截输入、跳过焦点、显示脉冲 Loading 图标。
    loading: bool,
    loading_binding: Option<BoolBinding>,
    /// 禁用整体遮罩色（themed 取页面背景 @0.55）。
    disabled_scrim: Color,
    disabled_scrim_binding: Option<ColorBinding>,
    /// 加载图标颜色（默认白；ghost 按钮可覆盖）。
    loading_color: Color,
    /// 加载图标边长（themed 取 theme.icon_size()）。
    loading_icon_size: f32,
    /// 当前加载脉冲 alpha（animate 推进）。
    loading_alpha: f32,
    /// 前置图标（icon+文字按钮）；`None` 时行为与无图标按钮一致。
    icon: Option<IconKind>,
    /// 图标边长（默认 `theme.icon_size()`）。
    icon_size: f32,
    /// 图标与文字的间距（默认 `theme.spacing_xs()`）。
    icon_gap: f32,
    /// 图标颜色（默认 `theme.on_accent()`）。
    icon_color: Color,
    icon_color_binding: Option<ColorBinding>,
}

impl Button {
    /// 创建按钮，使用默认浅色主题 token。
    pub fn new(child: impl Widget + 'static) -> Self {
        Self::themed(&LightTheme, child)
    }

    /// 使用指定主题创建按钮。
    pub fn themed(theme: &impl Theme, child: impl Widget + 'static) -> Self {
        Self {
            child: Box::new(child),
            on_click: None,
            color: theme.accent(),
            color_binding: None,
            hover_color: None,
            hover_binding: None,
            focus_color: Color::WHITE,
            focus_binding: None,
            radius: theme.radius_sm(),
            padding: Edges::symmetric(theme.spacing_lg(), theme.spacing_md()),
            hovered: false,
            pressed: false,
            focused: false,
            id: None,
            child_size: Size::ZERO,
            area: Rect::default(),
            control_height: theme.control_height(),
            vertical_pad: 0.0,
            disabled: false,
            disabled_binding: None,
            loading: false,
            loading_binding: None,
            disabled_scrim: state::disabled_scrim(theme),
            disabled_scrim_binding: None,
            loading_color: Color::WHITE,
            loading_icon_size: theme.icon_size(),
            loading_alpha: 1.0,
            icon: None,
            icon_size: theme.icon_size(),
            icon_gap: theme.spacing_xs(),
            icon_color: theme.on_accent(),
            icon_color_binding: None,
        }
    }

    /// 设置稳定焦点标识 (按名聚焦: 面板关闭后焦点回到此按钮)。
    pub fn id(mut self, id: &'static str) -> Self {
        self.id = Some(id);
        self
    }

    /// 设置点击时产出的消息。
    pub fn on_click<M: 'static>(mut self, f: impl Fn() -> M + 'static) -> Self {
        self.on_click = Some(Box::new(move || Box::new(f()) as Box<dyn Any>));
        self
    }

    /// 设置背景色。
    pub fn color(mut self, color: Color) -> Self {
        self.color = color;
        self
    }

    /// 绑定背景色：每帧从应用状态读取背景色 (如导航选中态)。
    ///
    /// 与 [`crate::widget::Text::bind`] 同构;设置后覆盖 `color` 的静态值。
    pub fn bind_color<S: 'static>(mut self, f: impl Fn(&S) -> Color + 'static) -> Self {
        self.color_binding = Some(Box::new(move |state: &dyn Any| {
            let state = state
                .downcast_ref::<S>()
                .expect("Button 颜色绑定的状态类型不匹配");
            f(state)
        }));
        self
    }

    /// 绑定悬停背景色：每帧从应用状态读取悬停色。
    ///
    /// 与 [`Button::bind_color`] 同构;设置后悬停不再按 1.2 倍提亮,
    /// 而是直接使用绑定值 (适用于 ghost 按钮等需要精确悬停色的场景)。
    pub fn bind_hover_color<S: 'static>(mut self, f: impl Fn(&S) -> Color + 'static) -> Self {
        self.hover_binding = Some(Box::new(move |state: &dyn Any| {
            let state = state
                .downcast_ref::<S>()
                .expect("Button 悬停色绑定的状态类型不匹配");
            f(state)
        }));
        self
    }

    /// 绑定焦点环颜色：每帧从应用状态读取焦点环色。
    ///
    /// 与 [`Button::bind_color`] 同构;ghost 按钮 (透明背景) 上白色焦点环
    /// 不可见, 可用此绑定切换为 accent 等可见色。
    pub fn bind_focus_color<S: 'static>(mut self, f: impl Fn(&S) -> Color + 'static) -> Self {
        self.focus_binding = Some(Box::new(move |state: &dyn Any| {
            let state = state
                .downcast_ref::<S>()
                .expect("Button 焦点环色绑定的状态类型不匹配");
            f(state)
        }));
        self
    }

    /// 设置圆角半径。
    pub fn radius(mut self, radius: f32) -> Self {
        self.radius = radius;
        self
    }

    /// 设置控件高度（默认取主题 `control_height`）。
    ///
    /// 场景分层用：页面主动作走主题标准高，卡内工具钮/圆形图标钮用更矮的值。
    pub fn height(mut self, height: f32) -> Self {
        self.control_height = height;
        self
    }

    /// 设置内边距。
    pub fn padding(mut self, edges: Edges) -> Self {
        self.padding = edges;
        self
    }

    /// 设置禁用态（拦截输入、跳过焦点、整体压淡）。
    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    /// 绑定禁用态：每帧从应用状态读取。
    pub fn bind_disabled<S: 'static>(mut self, f: impl Fn(&S) -> bool + 'static) -> Self {
        self.disabled_binding = Some(Box::new(move |state: &dyn Any| {
            f(state
                .downcast_ref::<S>()
                .expect("Button 禁用绑定的状态类型不匹配"))
        }));
        self
    }

    /// 设置加载态（拦截输入、跳过焦点、显示脉冲 Loading 图标）。
    pub fn loading(mut self, loading: bool) -> Self {
        self.loading = loading;
        self
    }

    /// 绑定加载态：每帧从应用状态读取。
    pub fn bind_loading<S: 'static>(mut self, f: impl Fn(&S) -> bool + 'static) -> Self {
        self.loading_binding = Some(Box::new(move |state: &dyn Any| {
            f(state
                .downcast_ref::<S>()
                .expect("Button 加载绑定的状态类型不匹配"))
        }));
        self
    }

    /// 设置禁用整体遮罩色（默认取主题页面背景 @0.55）。
    pub fn disabled_scrim(mut self, color: Color) -> Self {
        self.disabled_scrim = color;
        self
    }

    /// 绑定禁用遮罩色：每帧从应用状态读取（主题切换产品用）。
    pub fn bind_disabled_scrim<S: 'static>(mut self, f: impl Fn(&S) -> Color + 'static) -> Self {
        self.disabled_scrim_binding = Some(Box::new(move |state: &dyn Any| {
            f(state
                .downcast_ref::<S>()
                .expect("Button 禁用遮罩绑定的状态类型不匹配"))
        }));
        self
    }

    /// 绑定主题：每帧重取主题派生的禁用遮罩色（`theme.background()` @ 0.55）。
    ///
    /// 构造期 `disabled_scrim` 烘死启动主题色，运行时浅→深切换会让禁用钮
    /// 盖上层浅色遮罩；产品侧需挂本绑定（与 `Tabs`/`Switch`/`TextInput`
    /// 的 `bind_theme` 同形）。与 `bind_disabled_scrim` 二选一，后设置者生效。
    pub fn bind_theme<S: 'static, T: Theme + 'static>(
        mut self,
        f: impl Fn(&S) -> T + 'static,
    ) -> Self {
        self.disabled_scrim_binding = Some(Box::new(move |state: &dyn Any| {
            let state = state
                .downcast_ref::<S>()
                .expect("Button 主题绑定的状态类型不匹配");
            state::disabled_scrim(&f(state))
        }));
        self
    }

    /// 设置加载图标颜色（默认白；ghost 按钮可覆盖）。
    pub fn loading_color(mut self, color: Color) -> Self {
        self.loading_color = color;
        self
    }

    /// 设置前置图标（icon+文字按钮）。
    ///
    /// 图标参与布局：按钮宽度 = 图标边长 + 间距 + 标签宽，图标与标签垂直居中；
    /// 禁用时随标签一起被遮罩压淡，加载时两者都不画、只剩脉冲。
    pub fn icon(mut self, kind: IconKind) -> Self {
        self.icon = Some(kind);
        self
    }

    /// 设置图标边长（默认 `theme.icon_size()`）。
    pub fn icon_size(mut self, size: f32) -> Self {
        self.icon_size = size;
        self
    }

    /// 设置图标与文字的间距（默认 `theme.spacing_xs()`）。
    pub fn icon_gap(mut self, gap: f32) -> Self {
        self.icon_gap = gap;
        self
    }

    /// 设置图标颜色（默认 `theme.on_accent()`；ghost 按钮可覆盖）。
    pub fn icon_color(mut self, color: Color) -> Self {
        self.icon_color = color;
        self
    }

    /// 绑定图标颜色：每帧从应用状态读取（导航选中态等）。
    ///
    /// 与 [`Button::bind_color`] 同构；设置后覆盖 `icon_color` 的静态值。
    pub fn bind_icon_color<S: 'static>(mut self, f: impl Fn(&S) -> Color + 'static) -> Self {
        self.icon_color_binding = Some(Box::new(move |state: &dyn Any| {
            let state = state
                .downcast_ref::<S>()
                .expect("Button 图标颜色绑定的状态类型不匹配");
            f(state)
        }));
        self
    }

    /// 当前是否禁用（测试与调试用）。
    pub fn is_disabled(&self) -> bool {
        self.disabled
    }

    /// 当前是否加载中（测试与调试用）。
    pub fn is_loading(&self) -> bool {
        self.loading
    }

    /// 当前是否获得焦点。
    pub fn is_focused(&self) -> bool {
        self.focused
    }

    /// 当前是否被 blocked（禁用或加载）：拦截输入、跳过焦点。
    fn blocked(&self) -> bool {
        self.disabled || self.loading
    }

    /// 绘制子组件（正常 / 禁用共用）；有图标时右移图标占位。
    fn paint_child(&self, area: Rect, rects: &mut RectBatch, texts: &mut TextBatch) {
        let leading = self.leading_icon_width();
        let inner = Rect::new(
            Point::new(
                area.origin.x + self.padding.left + leading,
                area.origin.y + self.vertical_pad,
            ),
            self.child_size,
        );
        self.child.paint(inner, rects, texts);
    }

    /// 图标占位宽（图标 + 间距）；无图标为 0。
    fn leading_icon_width(&self) -> f32 {
        match self.icon {
            Some(_) => self.icon_size + self.icon_gap,
            None => 0.0,
        }
    }

    /// 绘制前置图标（正常 / 禁用共用）；加载时由调用方跳过。
    fn paint_icon(&self, area: Rect, texts: &mut TextBatch) {
        let Some(kind) = self.icon else {
            return;
        };
        let side = self
            .icon_size
            .min(area.size.width)
            .min(area.size.height)
            .max(0.0);
        if side <= 0.0 {
            return;
        }
        let square = Rect::from_xywh(
            area.origin.x + self.padding.left,
            area.origin.y + (area.size.height - side) * 0.5,
            side,
            side,
        );
        push_icon_mask(texts, kind, square, self.icon_color);
    }

    /// 按交互状态调制后的实际绘制颜色。
    fn effective_color(&self) -> Color {
        let base = if self.hovered {
            self.hover_color.unwrap_or(self.color)
        } else {
            self.color
        };
        let scale = if self.pressed {
            0.7
        } else if self.hovered && self.hover_color.is_none() {
            1.2
        } else if self.focused {
            1.1
        } else {
            1.0
        };
        Color::rgba(
            (base.r * scale).min(1.0),
            (base.g * scale).min(1.0),
            (base.b * scale).min(1.0),
            base.a,
        )
    }
}

impl Widget for Button {
    fn sync(&mut self, state: &dyn Any) {
        if let Some(binding) = &self.color_binding {
            self.color = binding(state);
        }
        if let Some(binding) = &self.hover_binding {
            self.hover_color = Some(binding(state));
        }
        if let Some(binding) = &self.focus_binding {
            self.focus_color = binding(state);
        }
        if let Some(binding) = &self.disabled_binding {
            self.disabled = binding(state);
        }
        if let Some(binding) = &self.loading_binding {
            self.loading = binding(state);
        }
        if let Some(binding) = &self.disabled_scrim_binding {
            self.disabled_scrim = binding(state);
        }
        if let Some(binding) = &self.icon_color_binding {
            self.icon_color = binding(state);
        }
        if self.blocked() {
            self.hovered = false;
            self.pressed = false;
            self.focused = false;
        }
        self.child.sync(state);
    }

    fn animate(&mut self, ctx: &crate::app::AnimationCtx) {
        if self.loading && !self.disabled {
            self.loading_alpha = state::loading_alpha(ctx.elapsed);
        }
        self.child.animate(ctx);
    }

    fn layout(&mut self, constraints: Constraints, texts: &mut TextBatch) -> Size {
        let height = self.control_height;
        // 水平方向用 padding 约束，垂直方向不限制子组件（由 vertical_pad 居中）。
        let h_pad = Edges {
            top: 0.0,
            right: self.padding.right,
            bottom: 0.0,
            left: self.padding.left,
        };
        let mut child_constraints = constraints.deflate(h_pad);
        // 垂直轴松开下限：cross_stretch 会传入 tight 约束 (min==max==36)，
        // 若透传给 Text 会导致 layout 返回 36 而非自然行高，vertical_pad 归零，
        // 文字贴顶、省略号贴底。松开后 Text 返回自然行高，居中正确。
        child_constraints.min_height = 0.0;
        self.child_size = self.child.layout(child_constraints, texts);
        let vertical_pad = ((height - self.child_size.height) / 2.0).max(0.0);
        let size = constraints.constrain(Size::new(
            self.child_size.width + self.padding.horizontal() + self.leading_icon_width(),
            height,
        ));
        self.area = Rect::new(Point::ZERO, size);
        self.vertical_pad = vertical_pad;
        size
    }

    fn paint(&self, area: Rect, rects: &mut RectBatch, texts: &mut TextBatch) {
        rects.push_rect(area, self.effective_color(), self.radius);

        if self.disabled {
            // 禁用：内容（图标 + 标签）照画，再盖一层页面背景半透明遮罩，整体压淡。
            self.paint_icon(area, texts);
            self.paint_child(area, rects, texts);
            rects.push_rect(area, self.disabled_scrim, self.radius);
            return;
        }

        if self.loading {
            // 加载：不画子组件（布局尺寸已由 layout 保住），居中画脉冲图标。
            state::paint_loading(
                texts,
                area,
                self.loading_icon_size,
                self.loading_color,
                self.loading_alpha,
            );
            return;
        }

        if self.focused {
            // 焦点环：内缩 3px 的白色圆角虚线边框 (线宽 1px),跟随按钮圆角。
            let inset = 3.0;
            let focus_rect = Rect::new(
                Point::new(area.origin.x + inset, area.origin.y + inset),
                Size::new(
                    area.size.width - inset * 2.0,
                    area.size.height - inset * 2.0,
                ),
            );
            // 虚线参数：划线 4px、空隙 2px。
            rects.push_dashed_border(focus_rect, self.focus_color, self.radius, 4.0, 2.0, 1.0);
        }
        self.paint_icon(area, texts);
        self.paint_child(area, rects, texts);
    }

    fn event(&mut self, event: &Event, area: Rect, msgs: &mut Vec<Box<dyn Any>>) -> EventResult {
        self.area = area;
        if self.blocked() {
            return match event {
                Event::CursorMoved(position) => {
                    self.hovered = false;
                    if area.contains(*position) {
                        EventResult::Consumed
                    } else {
                        EventResult::Ignored
                    }
                }
                Event::CursorLeft => {
                    self.hovered = false;
                    self.pressed = false;
                    EventResult::Ignored
                }
                Event::MouseInput { position, .. } => {
                    if area.contains(*position) {
                        EventResult::Consumed
                    } else {
                        EventResult::Ignored
                    }
                }
                Event::FocusIn | Event::FocusOut => {
                    self.focused = false;
                    self.pressed = false;
                    EventResult::Consumed
                }
                _ => EventResult::Ignored,
            };
        }
        match event {
            Event::FocusIn => {
                self.focused = true;
                EventResult::Consumed
            }
            Event::FocusOut => {
                self.focused = false;
                self.pressed = false;
                EventResult::Consumed
            }
            Event::Key {
                key: Key::Named(NamedKey::Enter | NamedKey::Space),
                pressed: true,
                ..
            } => {
                if let Some(factory) = &self.on_click {
                    msgs.push(factory());
                }
                EventResult::Consumed
            }
            Event::CursorMoved(p) => {
                self.hovered = area.contains(*p);
                if self.hovered {
                    EventResult::Consumed
                } else {
                    EventResult::Ignored
                }
            }
            Event::CursorLeft => {
                self.hovered = false;
                self.pressed = false;
                EventResult::Ignored
            }
            Event::MouseInput {
                pressed, position, ..
            } => {
                let inside = area.contains(*position);
                if *pressed {
                    if inside {
                        self.pressed = true;
                        EventResult::Consumed
                    } else {
                        EventResult::Ignored
                    }
                } else {
                    let clicked = self.pressed && inside;
                    self.pressed = false;
                    if clicked {
                        if let Some(factory) = &self.on_click {
                            msgs.push(factory());
                        }
                        EventResult::Consumed
                    } else {
                        EventResult::Ignored
                    }
                }
            }
            _ => EventResult::Ignored,
        }
    }

    fn focusable(&self) -> bool {
        !self.blocked()
    }

    /// 重置焦点视觉: 清除焦点环与按压态 (面板隐藏时被容器调用)。
    fn reset_focus(&mut self) {
        self.focused = false;
        self.pressed = false;
    }

    /// 稳定焦点标识 (`.id()` 设置; 供 `App::focus_request` 按名聚焦)。
    fn focus_id(&self) -> Option<&'static str> {
        self.id
    }

    fn children(&self) -> &[Node] {
        std::slice::from_ref(&self.child)
    }

    fn ime_area(&self) -> Option<Rect> {
        Some(self.area)
    }

    fn hit_area(&self) -> Option<Rect> {
        Some(self.area)
    }

    fn children_mut(&mut self) -> &mut [Node] {
        std::slice::from_mut(&mut self.child)
    }
}

#[cfg(test)]
impl Button {
    /// 当前背景色 (测试用)。
    pub(crate) fn color_value(&self) -> Color {
        self.color
    }

    /// 当前焦点环颜色 (测试用)。
    pub(crate) fn focus_color_value(&self) -> Color {
        self.focus_color
    }

    /// 当前悬停色 (测试用)。
    pub(crate) fn hover_color_value(&self) -> Option<Color> {
        self.hover_color
    }

    /// 当前圆角半径 (测试用)。
    pub(crate) fn radius_value(&self) -> f32 {
        self.radius
    }

    /// 当前内边距 (测试用)。
    pub(crate) fn padding_value(&self) -> Edges {
        self.padding
    }

    /// 当前标准控件高度 (测试用)。
    pub(crate) fn control_height_value(&self) -> f32 {
        self.control_height
    }

    /// 当前前置图标 (测试用)。
    pub(crate) fn icon_value(&self) -> Option<IconKind> {
        self.icon
    }

    /// 当前图标边长 (测试用)。
    pub(crate) fn icon_size_value(&self) -> f32 {
        self.icon_size
    }

    /// 当前图标间距 (测试用)。
    pub(crate) fn icon_gap_value(&self) -> f32 {
        self.icon_gap
    }

    /// 当前图标颜色 (测试用)。
    pub(crate) fn icon_color_value(&self) -> Color {
        self.icon_color
    }

    /// 当前禁用遮罩色 (测试用)。
    pub(crate) fn disabled_scrim_value(&self) -> Color {
        self.disabled_scrim
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::event::MouseButton;
    use crate::widget::{MsgQueue, Text};

    #[test]
    fn button_new_uses_light_theme_defaults() {
        let button = Button::new(Text::new("OK"));
        assert_eq!(button.color_value(), LightTheme.accent());
        assert_eq!(button.focus_color_value(), Color::WHITE);
        assert_eq!(button.radius_value(), LightTheme.radius_sm());
        assert_eq!(
            button.padding_value(),
            Edges::symmetric(LightTheme.spacing_lg(), LightTheme.spacing_md())
        );
        assert_eq!(button.control_height_value(), LightTheme.control_height());
    }

    #[test]
    fn button_layout_height_equals_control_height() {
        let mut button = Button::new(Text::new("OK"));
        let mut texts = TextBatch::new();
        let size = button.layout(Constraints::loose(Size::new(200.0, 100.0)), &mut texts);
        assert!(
            (size.height - LightTheme.control_height()).abs() < 0.01,
            "按钮高度应精确等于 control_height {}, 实际 {}",
            LightTheme.control_height(),
            size.height
        );
    }

    #[test]
    fn height_builder_overrides_control_height() {
        // 场景分层: 卡内工具钮用更矮的显式高度, 不再被主题标准高撑满。
        let mut button = Button::new(Text::new("工具")).height(28.0);
        let mut texts = TextBatch::new();
        let size = button.layout(Constraints::loose(Size::new(200.0, 100.0)), &mut texts);
        assert!(
            (size.height - 28.0).abs() < 0.01,
            "显式高度应生效, 实际 {}",
            size.height
        );
    }

    #[test]
    fn button_themed_uses_provided_theme() {
        let button = Button::themed(&LightTheme, Text::new("OK"));
        assert_eq!(button.color_value(), LightTheme.accent());
        assert_eq!(button.radius_value(), LightTheme.radius_sm());
    }

    #[test]
    fn button_custom_overrides_theme() {
        let custom = Color::from_srgb8(255, 0, 0);
        let button = Button::new(Text::new("OK")).color(custom).radius(16.0);
        assert_eq!(button.color_value(), custom);
        assert_eq!(button.radius_value(), 16.0);
    }

    #[test]
    fn bind_color_updates_color_on_sync() {
        struct Nav {
            selected: bool,
        }
        let idle = LightTheme.accent();
        let active = Color::from_srgb8(37, 99, 235);
        let mut button = Button::new(Text::new("基础"))
            .bind_color(move |s: &Nav| if s.selected { active } else { idle });
        button.sync(&(Nav { selected: true }) as &dyn Any);
        assert_eq!(button.color_value(), active, "选中时应取绑定色");
        button.sync(&(Nav { selected: false }) as &dyn Any);
        assert_eq!(button.color_value(), idle, "未选中时应回退绑定色");
    }

    #[test]
    fn bind_theme_refreshes_disabled_scrim() {
        use crate::theme::{ScenePalette, SceneTheme};

        struct S(SceneTheme);
        let scene = SceneTheme::new(ScenePalette {
            base: Color::WHITE,
            accent: Color::WHITE,
            text_primary: Color::WHITE,
            text_secondary: Color::WHITE,
            surface: Color::WHITE,
            surface_input: Color::WHITE,
            backdrop_light: Color::WHITE,
            backdrop_dark: Color::WHITE,
        });
        let mut button = Button::new(Text::new("禁用")).bind_theme(|s: &S| s.0);
        // sync 前是构造期浅色遮罩；sync 后换成当前主题背景 @0.55。
        assert_ne!(
            button.disabled_scrim_value(),
            state::disabled_scrim(&scene),
            "前提：构造遮罩与新主题遮罩必须不同，否则测试无法证伪"
        );
        button.sync(&S(scene));
        assert_eq!(button.disabled_scrim_value(), state::disabled_scrim(&scene));
    }

    #[test]
    fn bind_hover_color_updates_on_sync() {
        struct Nav {
            selected: bool,
        }
        let hover_selected = Color::from_srgb8(12, 94, 88);
        let hover_idle = Color::from_srgb8(238, 246, 242);
        let mut button = Button::new(Text::new("基础")).bind_hover_color(move |s: &Nav| {
            if s.selected {
                hover_selected
            } else {
                hover_idle
            }
        });
        assert_eq!(button.hover_color_value(), None, "sync 前无悬停色");
        button.sync(&(Nav { selected: true }) as &dyn Any);
        assert_eq!(button.hover_color_value(), Some(hover_selected));
        button.sync(&(Nav { selected: false }) as &dyn Any);
        assert_eq!(button.hover_color_value(), Some(hover_idle));
    }

    #[test]
    fn bind_focus_color_updates_on_sync() {
        struct Nav {
            selected: bool,
        }
        let focus_selected = Color::WHITE;
        let focus_idle = LightTheme.accent();
        let mut button = Button::new(Text::new("基础")).bind_focus_color(move |s: &Nav| {
            if s.selected {
                focus_selected
            } else {
                focus_idle
            }
        });
        button.sync(&(Nav { selected: true }) as &dyn Any);
        assert_eq!(button.focus_color_value(), focus_selected);
        button.sync(&(Nav { selected: false }) as &dyn Any);
        assert_eq!(button.focus_color_value(), focus_idle);
    }

    // ---- 禁用 / 加载 ----

    fn button_area() -> Rect {
        Rect::from_xywh(0.0, 0.0, 120.0, 36.0)
    }

    fn click_button(button: &mut Button, area: Rect, msgs: &mut MsgQueue) {
        let point = Point::new(10.0, 10.0);
        button.event(
            &Event::MouseInput {
                button: MouseButton::Left,
                pressed: true,
                position: point,
            },
            area,
            msgs,
        );
        button.event(
            &Event::MouseInput {
                button: MouseButton::Left,
                pressed: false,
                position: point,
            },
            area,
            msgs,
        );
    }

    fn press_enter(button: &mut Button, area: Rect, msgs: &mut MsgQueue) {
        button.event(
            &Event::Key {
                key: Key::Named(NamedKey::Enter),
                pressed: true,
                shift: false,
                ctrl: false,
                alt: false,
            },
            area,
            msgs,
        );
    }

    #[test]
    fn disabled_blocks_click_and_key() {
        let mut button = Button::new(Text::new("OK"))
            .on_click(|| "clicked")
            .disabled(true);
        let area = button_area();
        let mut msgs = MsgQueue::new();
        click_button(&mut button, area, &mut msgs);
        press_enter(&mut button, area, &mut msgs);
        assert!(msgs.is_empty(), "禁用按钮不得产消息");
    }

    #[test]
    fn loading_blocks_click_and_key() {
        let mut button = Button::new(Text::new("OK"))
            .on_click(|| "clicked")
            .loading(true);
        let area = button_area();
        let mut msgs = MsgQueue::new();
        click_button(&mut button, area, &mut msgs);
        press_enter(&mut button, area, &mut msgs);
        assert!(msgs.is_empty(), "加载按钮不得产消息");
    }

    #[test]
    fn disabled_and_loading_are_not_focusable() {
        assert!(!Button::new(Text::new("OK")).disabled(true).focusable());
        assert!(!Button::new(Text::new("OK")).loading(true).focusable());
        assert!(Button::new(Text::new("OK")).focusable());
    }

    #[test]
    fn disabled_paints_background_and_scrim() {
        let button = Button::new(Text::new("OK")).disabled(true);
        let area = button_area();
        let mut rects = RectBatch::new();
        let mut texts = TextBatch::new();
        button.paint(area, &mut rects, &mut texts);

        let geometry = rects.instance_rects();
        let colors = rects.instance_colors();
        assert_eq!(geometry.len(), 2, "底色 + 遮罩");
        assert_eq!(geometry[1], area);
        assert!(
            (colors[1][3] - state::DISABLED_SCRIM_ALPHA).abs() < 1e-5,
            "遮罩 alpha 应为 {}",
            state::DISABLED_SCRIM_ALPHA
        );
    }

    #[test]
    fn loading_paints_loading_icon_and_hides_child() {
        let button = Button::new(Text::new("OK")).loading(true);
        let area = button_area();
        let mut rects = RectBatch::new();
        let mut texts = TextBatch::new();
        button.paint(area, &mut rects, &mut texts);

        assert_eq!(rects.instance_rects().len(), 1, "只画底色");
        assert_eq!(texts.len(), 1, "只画加载图标，不画子组件文本");
        let icon = texts.instance_rects()[0];
        assert!((icon.size.width - button.loading_icon_size).abs() < 0.01);
    }

    #[test]
    fn loading_keeps_layout_size() {
        let mut normal = Button::new(Text::new("保存"));
        let mut loading = Button::new(Text::new("保存")).loading(true);
        let mut texts = TextBatch::new();
        let constraints = Constraints::loose(Size::new(400.0, 100.0));
        let normal_size = normal.layout(constraints, &mut texts);
        let loading_size = loading.layout(constraints, &mut texts);
        assert_eq!(normal_size, loading_size, "loading 不得改变布局尺寸");
    }

    #[test]
    fn bind_disabled_follows_state() {
        struct State {
            off: bool,
        }
        let mut button = Button::new(Text::new("OK")).bind_disabled(|s: &State| s.off);
        button.sync(&State { off: true });
        assert!(button.is_disabled());
        button.sync(&State { off: false });
        assert!(!button.is_disabled());
    }

    #[test]
    fn bind_loading_follows_state() {
        struct State {
            busy: bool,
        }
        let mut button = Button::new(Text::new("OK")).bind_loading(|s: &State| s.busy);
        button.sync(&State { busy: true });
        assert!(button.is_loading());
        button.sync(&State { busy: false });
        assert!(!button.is_loading());
    }

    #[test]
    fn blocked_state_clears_focus_and_hover() {
        struct State {
            off: bool,
        }
        let mut button = Button::new(Text::new("OK")).bind_disabled(|s: &State| s.off);
        let area = button_area();
        let mut msgs = MsgQueue::new();
        button.event(&Event::FocusIn, area, &mut msgs);
        button.event(&Event::CursorMoved(Point::new(10.0, 10.0)), area, &mut msgs);
        assert!(button.is_focused());
        assert!(button.hovered);

        button.sync(&State { off: true });
        assert!(!button.is_focused());
        assert!(!button.hovered);
        assert!(!button.pressed);
    }

    /// 供 icon 测试使用的布局 + 绘制区（原点在 0）。
    fn laid_out_area(button: &mut Button, texts: &mut TextBatch) -> Rect {
        let constraints = Constraints::loose(Size::new(400.0, 100.0));
        let size = button.layout(constraints, texts);
        Rect::new(Point::ZERO, size)
    }

    #[test]
    fn default_button_has_no_icon_and_theme_defaults() {
        let button = Button::new(Text::new("OK"));
        assert!(button.icon_value().is_none());
        assert!((button.icon_size_value() - LightTheme.icon_size()).abs() < 0.01);
        assert!((button.icon_gap_value() - LightTheme.spacing_xs()).abs() < 0.01);
        assert_eq!(button.icon_color_value(), LightTheme.on_accent());
    }

    #[test]
    fn icon_grows_layout_width_by_icon_plus_gap() {
        let mut plain = Button::new(Text::new("保存"));
        let mut with_icon = Button::new(Text::new("保存")).icon(IconKind::Save);
        let mut texts = TextBatch::new();
        let constraints = Constraints::loose(Size::new(400.0, 100.0));
        let plain_size = plain.layout(constraints, &mut texts);
        let icon_size = with_icon.layout(constraints, &mut texts);
        let extra = LightTheme.icon_size() + LightTheme.spacing_xs();
        assert!(
            (icon_size.width - plain_size.width - extra).abs() < 0.01,
            "有图标宽度应多出 {}，实际多出 {}",
            extra,
            icon_size.width - plain_size.width
        );
        assert!(
            (icon_size.height - plain_size.height).abs() < 0.01,
            "高度不变"
        );
    }

    #[test]
    fn icon_builders_override_size_and_gap() {
        let mut plain = Button::new(Text::new("保存"));
        let mut custom = Button::new(Text::new("保存"))
            .icon(IconKind::Save)
            .icon_size(20.0)
            .icon_gap(6.0);
        let mut texts = TextBatch::new();
        let constraints = Constraints::loose(Size::new(400.0, 100.0));
        let plain_size = plain.layout(constraints, &mut texts);
        let custom_size = custom.layout(constraints, &mut texts);
        assert!(
            (custom_size.width - plain_size.width - 26.0).abs() < 0.01,
            "自定义 20+6 应生效，实际多出 {}",
            custom_size.width - plain_size.width
        );
    }

    #[test]
    fn icon_is_vertically_centered_and_starts_at_left_padding() {
        let mut button = Button::new(Text::new("OK")).icon(IconKind::Save);
        let mut layout_texts = TextBatch::new();
        let area = laid_out_area(&mut button, &mut layout_texts);
        let mut rects = RectBatch::new();
        let mut texts = TextBatch::new();
        button.paint(area, &mut rects, &mut texts);

        let icon = texts.instance_rects()[0];
        let padding = LightTheme.spacing_lg();
        assert!(
            (icon.origin.x - padding).abs() < 0.01,
            "图标起点 = 左 padding"
        );
        let expected_y = (area.size.height - LightTheme.icon_size()) / 2.0;
        assert!(
            (icon.origin.y - expected_y).abs() < 0.01,
            "图标应垂直居中：期望 y={expected_y}，实际 {}",
            icon.origin.y
        );
        assert!((icon.size.width - LightTheme.icon_size()).abs() < 0.01);
    }

    #[test]
    fn icon_paints_before_label() {
        let mut button = Button::new(Text::new("OK")).icon(IconKind::Save);
        let mut layout_texts = TextBatch::new();
        let area = laid_out_area(&mut button, &mut layout_texts);
        let mut rects = RectBatch::new();
        let mut texts = TextBatch::new();
        button.paint(area, &mut rects, &mut texts);

        assert!(texts.len() >= 2, "图标实例 + 至少一个文字实例");
        let icon = texts.instance_rects()[0];
        assert!((icon.size.width - LightTheme.icon_size()).abs() < 0.01);
    }

    #[test]
    fn icon_color_binding_follows_state() {
        struct State {
            active: bool,
        }
        let mut button = Button::new(Text::new("OK"))
            .icon(IconKind::Save)
            .bind_icon_color(
                |s: &State| {
                    if s.active { Color::WHITE } else { Color::BLACK }
                },
            );
        button.sync(&State { active: true });
        assert_eq!(button.icon_color_value(), Color::WHITE);
        button.sync(&State { active: false });
        assert_eq!(button.icon_color_value(), Color::BLACK);
    }

    #[test]
    fn disabled_keeps_icon_under_scrim() {
        let mut button = Button::new(Text::new("OK"))
            .icon(IconKind::Save)
            .disabled(true);
        let mut layout_texts = TextBatch::new();
        let area = laid_out_area(&mut button, &mut layout_texts);
        let mut rects = RectBatch::new();
        let mut texts = TextBatch::new();
        button.paint(area, &mut rects, &mut texts);

        let geometry = rects.instance_rects();
        let colors = rects.instance_colors();
        assert_eq!(geometry.len(), 2, "底色 + 遮罩");
        assert!(
            (colors[1][3] - state::DISABLED_SCRIM_ALPHA).abs() < 1e-5,
            "遮罩仍最后绘制"
        );
        assert!(texts.len() >= 2, "禁用时图标与标签照画");
    }

    #[test]
    fn loading_with_icon_paints_only_pulse() {
        let mut button = Button::new(Text::new("OK"))
            .icon(IconKind::Save)
            .loading(true);
        let mut layout_texts = TextBatch::new();
        let area = laid_out_area(&mut button, &mut layout_texts);
        let mut rects = RectBatch::new();
        let mut texts = TextBatch::new();
        button.paint(area, &mut rects, &mut texts);

        assert_eq!(texts.len(), 1, "加载时只画脉冲图标");
        let pulse = texts.instance_rects()[0];
        assert!((pulse.size.width - button.loading_icon_size).abs() < 0.01);
    }
}
