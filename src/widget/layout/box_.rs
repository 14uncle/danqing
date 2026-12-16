//! @author 十四叔
//! @date 2026/07/17

//! Box 组件: 带背景色与圆角的矩形块, 可含一个子组件。
//!
//! 默认不可交互 (背景块语义);[`Box::hoverable`] 可开启
//! hover 变亮、pressed 变暗的交互效果。
//!
//! 描边以「外环填充 + 内填充」绘制在**子组件之下**（2026-12-08：双圆角
//! 填充让 1px 描边的四个角不再留缝）；子组件若铺满不透明底色会盖住描边，
//! 需要描边的卡片请让子内容留出内边距或使用透明底。

use crate::event::Event;
use crate::render::{RectBatch, TextBatch};
use crate::widget::{EventResult, MsgQueue, Node, Widget};
use crate::{Color, Constraints, Rect, Size, Theme};

/// 背景色块组件。
///
/// 无子组件时默认占满父组件给的最大尺寸; 有子组件时未显式指定的维度
/// 随子组件内容收缩 (卡片语义); 也可指定显式宽高强制固定尺寸。
/// 颜色绑定闭包: 每帧从类型擦除的应用状态产出背景色 (与 `Button::bind_color` 同构)。
type ColorBinding = std::boxed::Box<dyn Fn(&dyn std::any::Any) -> Color>;
/// 边框色绑定闭包: 每帧从应用状态产出边框色 (输入卡聚焦描边等场景)。
type BorderBinding = std::boxed::Box<dyn Fn(&dyn std::any::Any) -> Color>;

pub struct Box {
    color: Color,
    color_binding: Option<ColorBinding>,
    radius: f32,
    width: Option<f32>,
    height: Option<f32>,
    child: Option<Node>,
    hoverable: bool,
    hovered: bool,
    pressed: bool,
    /// 边框颜色,`None` 表示不绘制边框。
    border_color: Option<Color>,
    /// 边框色绑定 (每帧刷新; 覆盖静态值)。
    border_binding: Option<BorderBinding>,
    /// 边框粗细。
    border_width: f32,
}

impl Box {
    /// 创建背景色块 (直角, 不可交互; 无子组件时占满父约束)。
    pub fn new(color: Color) -> Self {
        Self {
            color,
            color_binding: None,
            radius: 0.0,
            width: None,
            height: None,
            child: None,
            hoverable: false,
            hovered: false,
            pressed: false,
            border_color: None,
            border_binding: None,
            border_width: 1.0,
        }
    }

    /// 使用主题默认值创建背景色块 (表面浮层色 + 中等圆角 + 细边框)。
    pub fn themed(theme: &impl Theme) -> Self {
        Self::new(theme.surface())
            .radius(theme.radius_md())
            .border_color(theme.border())
    }

    /// 设置边框颜色。
    pub fn border_color(mut self, color: Color) -> Self {
        self.border_color = Some(color);
        self
    }

    /// 绑定边框颜色: 每帧从应用状态读取 (如输入卡聚焦描边 accent / 常态
    /// divider); 设置后覆盖静态值。
    pub fn bind_border_color<S: 'static>(mut self, f: impl Fn(&S) -> Color + 'static) -> Self {
        self.border_binding = Some(std::boxed::Box::new(move |state: &dyn std::any::Any| {
            let state = state
                .downcast_ref::<S>()
                .expect("Box 边框色绑定的状态类型不匹配");
            f(state)
        }));
        self
    }

    /// 绑定背景色: 每帧从应用状态读取 (场景色调流动等);设置后覆盖静态值。
    pub fn bind_color<S: 'static>(mut self, f: impl Fn(&S) -> Color + 'static) -> Self {
        self.color_binding = Some(std::boxed::Box::new(move |state: &dyn std::any::Any| {
            let state = state
                .downcast_ref::<S>()
                .expect("Box 颜色绑定的状态类型不匹配");
            f(state)
        }));
        self
    }

    /// 设置边框粗细。
    pub fn border_width(mut self, width: f32) -> Self {
        self.border_width = width;
        self
    }

    /// 设置圆角半径 (逻辑像素)。
    pub fn radius(mut self, radius: f32) -> Self {
        self.radius = radius;
        self
    }

    /// 设置显式宽高 (未设的维度仍按父约束)。
    pub fn size(mut self, width: f32, height: f32) -> Self {
        self.width = Some(width);
        self.height = Some(height);
        self
    }

    /// 仅设置显式宽度。
    pub fn width(mut self, width: f32) -> Self {
        self.width = Some(width);
        self
    }

    /// 仅设置显式高度。
    pub fn height(mut self, height: f32) -> Self {
        self.height = Some(height);
        self
    }

    /// 设置子组件 (占满 Box 内容区)。
    pub fn child(mut self, child: impl Widget + 'static) -> Self {
        self.child = Some(std::boxed::Box::new(child));
        self
    }

    /// 开关 hover/pressed 交互效果 (默认关)。
    pub fn hoverable(mut self, hoverable: bool) -> Self {
        self.hoverable = hoverable;
        self
    }

    /// 当前是否 hover。
    pub fn is_hovered(&self) -> bool {
        self.hovered
    }

    /// 当前是否按下。
    pub fn is_pressed(&self) -> bool {
        self.pressed
    }

    /// 按交互状态调制后的实际绘制颜色。
    fn effective_color(&self) -> Color {
        if !self.hoverable {
            return self.color;
        }
        let scale = if self.pressed {
            0.7
        } else if self.hovered {
            1.25
        } else {
            1.0
        };
        Color::rgba(
            (self.color.r * scale).min(1.0),
            (self.color.g * scale).min(1.0),
            (self.color.b * scale).min(1.0),
            self.color.a,
        )
    }
}

impl Widget for Box {
    fn sync(&mut self, state: &dyn std::any::Any) {
        if let Some(binding) = &self.color_binding {
            self.color = binding(state);
        }
        if let Some(binding) = &self.border_binding {
            self.border_color = Some(binding(state));
        }
        if let Some(child) = &mut self.child {
            child.sync(state);
        }
    }

    fn animate(&mut self, ctx: &crate::app::AnimationCtx) {
        if let Some(child) = &mut self.child {
            child.animate(ctx);
        }
    }

    fn layout(&mut self, constraints: Constraints, texts: &mut TextBatch) -> Size {
        // 两个维度均显式指定: 尺寸固定, 子组件按 tight 占满内容区。
        if let (Some(width), Some(height)) = (self.width, self.height) {
            let size = constraints.constrain(Size::new(width, height));
            if let Some(child) = &mut self.child {
                child.layout(Constraints::tight(size), texts);
            }
            return size;
        }
        match &mut self.child {
            // 有子组件: 未显式指定的维度随子组件内容收缩,
            // 避免占满父约束上限、把 Flow 中的后续兄弟挤出屏幕。
            Some(child) => {
                // 显式宽度/高度必须收紧子级约束: 否则含 fill 弹性项的子级
                // 会按父约束上限扩张, 溢出 Box 显式尺寸 (统计/报告面板值列越界回归)。
                let child_constraints = match (self.width, self.height) {
                    (Some(w), _) => Constraints {
                        min_width: constraints.min_width.min(w),
                        max_width: constraints.max_width.min(w),
                        ..constraints
                    },
                    (None, Some(h)) => Constraints {
                        min_height: constraints.min_height.min(h),
                        max_height: constraints.max_height.min(h),
                        ..constraints
                    },
                    (None, None) => constraints,
                };
                let child_size = child.layout(child_constraints, texts);
                constraints.constrain(Size::new(
                    self.width.unwrap_or(child_size.width),
                    self.height.unwrap_or(child_size.height),
                ))
            }
            // 无子组件: 保持背景块语义, 未指定的维度占满父约束上限。
            None => constraints.constrain(Size::new(
                self.width.unwrap_or(constraints.max_width),
                self.height.unwrap_or(constraints.max_height),
            )),
        }
    }

    fn paint(&self, area: Rect, rects: &mut RectBatch, texts: &mut TextBatch) {
        // 填充与描边共用同一份像素对齐几何: 轮廓精确重合 (贴合),
        // 且细描边落在完整像素行上满强度渲染; 子组件随表面对齐。
        let surface = area.snap_to_pixels();
        match self.border_color {
            // 边框 = 内填充 + 环描边（2026-12-16 深色主题适配）：
            // 旧实现先整块铺描边色、再用内缩 1px 的内填充盖住——深色主题
            // surface_input 是白 3.1% 低透明，内填充压不住底下描边色，聚焦
            // 边框的 accent 会透成整卡青绿（输入卡实拍）。改为描边只画边缘环，
            // 卡片底色只来自 self.effective_color()。
            Some(border) => {
                let bold = self.border_width.clamp(0.0, surface.size.width * 0.5);
                let bold = bold.min(surface.size.height * 0.5);
                let inner_w = (surface.size.width - bold * 2.0).max(0.0);
                let inner_h = (surface.size.height - bold * 2.0).max(0.0);
                if inner_w > 0.0 && inner_h > 0.0 {
                    rects.push_rect(
                        Rect::from_xywh(
                            surface.origin.x + bold,
                            surface.origin.y + bold,
                            inner_w,
                            inner_h,
                        ),
                        self.effective_color(),
                        (self.radius - bold).max(0.0),
                    );
                }
                rects.push_rounded_border(surface, border, self.radius, bold);
            }
            None => rects.push_rect(surface, self.effective_color(), self.radius),
        }
        if let Some(child) = &self.child {
            child.paint(surface, rects, texts);
        }
    }

    fn paint_image(&self, area: Rect, images: &mut crate::render::ImageBatch) {
        let surface = area.snap_to_pixels();
        if let Some(child) = &self.child {
            child.paint_image(surface, images);
        }
    }

    fn event(&mut self, event: &Event, area: Rect, msgs: &mut MsgQueue) -> EventResult {
        // 先分发给子组件: 移动/键盘类全发, 鼠标类命中才发
        if let Some(child) = &mut self.child {
            let forward = match event {
                Event::CursorMoved(_) | Event::CursorLeft => true,
                Event::Key { .. } => true,
                e => e.position().is_some_and(|p| area.contains(p)),
            };
            if forward && child.event(event, area, msgs) == EventResult::Consumed {
                return EventResult::Consumed;
            }
        }
        if !self.hoverable {
            return EventResult::Ignored;
        }
        match event {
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
                if *pressed {
                    if area.contains(*position) {
                        self.pressed = true;
                        EventResult::Consumed
                    } else {
                        EventResult::Ignored
                    }
                } else {
                    let was_pressed = self.pressed;
                    self.pressed = false;
                    if was_pressed && area.contains(*position) {
                        EventResult::Consumed
                    } else {
                        EventResult::Ignored
                    }
                }
            }
            _ => EventResult::Ignored,
        }
    }

    fn children(&self) -> &[Node] {
        match &self.child {
            Some(child) => std::slice::from_ref(child),
            None => &[],
        }
    }

    fn children_mut(&mut self) -> &mut [Node] {
        match &mut self.child {
            Some(child) => std::slice::from_mut(child),
            None => &mut [],
        }
    }
}

#[cfg(test)]
impl Box {
    /// 当前背景色 (测试用)。
    pub(crate) fn color(&self) -> Color {
        self.color
    }

    /// 当前圆角半径 (测试用)。
    pub(crate) fn radius_value(&self) -> f32 {
        self.radius
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::LightTheme;

    /// 记录收到布局约束的测试组件。
    struct ConstraintRecorder {
        got: std::rc::Rc<std::cell::RefCell<Option<Constraints>>>,
    }

    impl Widget for ConstraintRecorder {
        fn sync(&mut self, _: &dyn std::any::Any) {}

        fn layout(&mut self, c: Constraints, _t: &mut TextBatch) -> Size {
            *self.got.borrow_mut() = Some(c);
            c.constrain(Size::new(100.0, 20.0))
        }

        fn paint(&self, _: Rect, _r: &mut RectBatch, _t: &mut TextBatch) {}

        fn event(
            &mut self,
            _: &crate::event::Event,
            _: Rect,
            _m: &mut crate::widget::MsgQueue,
        ) -> crate::widget::EventResult {
            crate::widget::EventResult::Ignored
        }

        fn children(&self) -> &[crate::widget::Node] {
            &[]
        }

        fn children_mut(&mut self) -> &mut [crate::widget::Node] {
            &mut []
        }
    }

    #[test]
    fn box_with_explicit_width_constrains_child_to_width() {
        // 回归: Box 显式宽度必须收紧子级约束, 否则含 fill 弹性项的子级
        // 会按父约束上限扩张 (统计/报告面板值列越界回归)。
        let got = std::rc::Rc::new(std::cell::RefCell::new(None));
        let mut texts = TextBatch::new();
        let mut box_ = Box::new(Color::WHITE)
            .width(200.0)
            .child(ConstraintRecorder {
                got: std::rc::Rc::clone(&got),
            });
        box_.layout(Constraints::loose(Size::new(960.0, 640.0)), &mut texts);
        let c = got.borrow().expect("子级应收到布局约束");
        assert_eq!(
            c.max_width, 200.0,
            "子级最大宽度应被钳到 Box 显式宽度, 而非父约束上限 960"
        );
    }

    #[test]
    fn themed_box_uses_theme_surface_and_medium_radius() {
        let theme = LightTheme;
        let box_ = Box::themed(&theme);
        assert_eq!(box_.color(), theme.surface());
        assert_eq!(box_.radius_value(), theme.radius_md());
    }

    #[test]
    fn new_box_preserves_explicit_color_and_zero_radius() {
        let color = Color::from_srgb8(255, 0, 0);
        let box_ = Box::new(color);
        assert_eq!(box_.color(), color);
        assert_eq!(box_.radius_value(), 0.0);
    }

    #[test]
    fn box_with_child_wraps_unspecified_dimensions() {
        // 有子组件时, 未显式指定的维度随内容收缩,
        // 而不是占满父约束上限 (showcase 卡片回归)。
        let mut texts = TextBatch::new();
        let mut box_ = Box::new(Color::WHITE).child(Box::new(Color::BLACK).size(120.0, 80.0));
        let size = box_.layout(Constraints::loose(Size::new(1280.0, 800.0)), &mut texts);
        assert_eq!(size, Size::new(120.0, 80.0));
    }

    #[test]
    fn box_without_child_fills_parent_max() {
        // 无子组件时保持背景块语义: 占满父约束上限。
        let mut texts = TextBatch::new();
        let mut box_ = Box::new(Color::WHITE);
        let size = box_.layout(Constraints::loose(Size::new(1280.0, 800.0)), &mut texts);
        assert_eq!(size, Size::new(1280.0, 800.0));
    }

    #[test]
    fn box_with_explicit_size_keeps_size_and_child_fills() {
        // 显式尺寸不受子组件影响, 子组件仍按 tight 占满。
        let mut texts = TextBatch::new();
        let mut box_ = Box::new(Color::WHITE)
            .size(400.0, 160.0)
            .child(Box::new(Color::BLACK));
        let size = box_.layout(Constraints::loose(Size::new(1280.0, 800.0)), &mut texts);
        assert_eq!(size, Size::new(400.0, 160.0));
    }

    fn linear(c: Color) -> [f32; 4] {
        let l = crate::render::LinearRgba::from(c);
        [l.r, l.g, l.b, l.a]
    }

    #[test]
    fn paint_snaps_fill_and_border_to_same_pixel_grid() {
        // 填充与描边必须共用同一份像素对齐几何: 填充按边框粗细内缩、描边
        // 落在完整像素行上 (输入框底边发虚回归)。
        // 2026-12-16 深色主题适配: 描边由「整块外环填充 + 内填充」改为
        // 「内填充 + 环描边」——外环整块填充会在低 alpha 表面下透成整卡底色。
        let theme = LightTheme;
        let box_ = Box::themed(&theme);
        let area = Rect::from_xywh(208.3, 127.553, 400.0, 65.9);
        let snapped = area.snap_to_pixels();
        let mut rects = RectBatch::new();
        let mut texts = TextBatch::new();
        box_.paint(area, &mut rects, &mut texts);
        let instances = rects.instance_rects();
        let colors = rects.instance_colors();
        let w = box_.border_width;
        let inner_fill = instances
            .iter()
            .zip(&colors)
            .find(|(_, c)| **c == linear(box_.effective_color()))
            .map(|(r, _)| *r)
            .expect("内填充应被绘制");
        assert!((inner_fill.origin.x - (snapped.origin.x + w)).abs() < 1e-4);
        assert!((inner_fill.origin.y - (snapped.origin.y + w)).abs() < 1e-4);
        assert!((inner_fill.size.width - (snapped.size.width - 2.0 * w)).abs() < 1e-4);
        assert!((inner_fill.size.height - (snapped.size.height - 2.0 * w)).abs() < 1e-4);
        // 描边色只能落在环带，不得铺进卡片内部。
        let border_lin = linear(theme.border());
        let center = crate::Point::new(
            snapped.origin.x + snapped.size.width * 0.5,
            snapped.origin.y + snapped.size.height * 0.5,
        );
        for (r, c) in instances.iter().zip(&colors) {
            if *c == border_lin {
                assert!(!r.contains(center), "描边不得铺进卡片内部: {r:?}");
            }
        }
        // 所有实例不得越出对齐矩形。
        let eps = 1e-4;
        let (sx0, sy0) = (snapped.origin.x, snapped.origin.y);
        let (sx1, sy1) = (sx0 + snapped.size.width, sy0 + snapped.size.height);
        for r in &instances {
            assert!(
                r.origin.x >= sx0 - eps
                    && r.origin.y >= sy0 - eps
                    && r.origin.x + r.size.width <= sx1 + eps
                    && r.origin.y + r.size.height <= sy1 + eps,
                "实例不得越出对齐矩形: {r:?}"
            );
        }
    }

    #[test]
    fn border_does_not_tint_translucent_dark_surface() {
        // 深色主题 surface_input 是白 3.1% 低透明；描边 accent 不得被半透明
        // 内填充透成整卡底色（2026-12-16 深色输入卡整块青绿回归锁）。
        use crate::DarkTheme;
        let theme = DarkTheme;
        let box_ = Box::new(theme.surface_input())
            .border_color(theme.accent())
            .radius(theme.radius_lg())
            .border_width(1.0);
        let area = Rect::from_xywh(10.0, 20.0, 400.0, 120.0);
        let mut rects = RectBatch::new();
        let mut texts = TextBatch::new();
        box_.paint(area, &mut rects, &mut texts);
        let instances = rects.instance_rects();
        let colors = rects.instance_colors();
        let accent = linear(theme.accent());
        let surface = linear(theme.surface_input());
        assert!(
            instances
                .iter()
                .zip(&colors)
                .any(|(r, c)| *c == surface && r.size.width > 390.0 && r.size.height > 110.0),
            "应有一枚 surface_input 内填充"
        );
        let center = crate::Point::new(210.0, 80.0);
        let mut accent_area = 0.0;
        for (r, c) in instances.iter().zip(&colors) {
            if *c == accent {
                assert!(!r.contains(center), "描边色不得覆盖卡片内部: {r:?}");
                accent_area += r.size.width * r.size.height;
            }
        }
        assert!(accent_area > 0.0, "描边应存在");
        assert!(
            accent_area < 400.0 * 120.0 * 0.05,
            "描边只能是 1px 环带，不得铺满卡面: {accent_area}"
        );
    }
}
