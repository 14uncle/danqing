//! @author 十四叔
//! @date 2026/12/07
//! 图标按钮：固定方形钮面 + 矢量图标（[`IconKind`]），不依赖字体字形。
//!
//! 悬停背景提亮（或产品绑定悬停色）、按下图标变暗、持焦画焦点环；
//! 点击（原地按下抬起）或聚焦按回车/空格产出应用消息。图标种类可绑定
//! 应用状态（发送 ⇄ 停止），底色/图标色同理。

use std::any::Any;
use std::cell::Cell;

use super::icon::{IconKind, push_icon_mask};
use crate::event::{Event, Key, NamedKey};
use crate::render::{RectBatch, TextBatch};
use crate::text::FontFamily;
use crate::widget::state;
use crate::widget::{EventResult, Widget};
use crate::{Color, Constraints, Point, Rect, Size, Theme};

/// 颜色绑定闭包：从类型擦除的应用状态产出颜色。
type ColorBinding = Box<dyn Fn(&dyn Any) -> Color>;
/// 图标种类绑定闭包。
type KindBinding = Box<dyn Fn(&dyn Any) -> IconKind>;
/// 布尔状态绑定闭包（disabled / loading）。
type BoolBinding = Box<dyn Fn(&dyn Any) -> bool>;
/// 消息工厂：点击时产出一条应用消息。
type MsgFactory = Box<dyn Fn() -> Box<dyn Any>>;

/// 图标按钮。
pub struct IconButton {
    kind: IconKind,
    kind_binding: Option<KindBinding>,
    /// 钮面边长（方形）。
    size: f32,
    /// 图标占钮面的比例（图标方形 = size × icon_scale）。
    icon_scale: f32,
    radius: f32,
    /// 底色。
    color: Color,
    color_binding: Option<ColorBinding>,
    /// 显式悬停底色（None = 底色提亮 1.15）。
    hover_color: Option<Color>,
    /// 图标颜色。
    icon_color: Color,
    icon_color_binding: Option<ColorBinding>,
    /// 焦点环颜色。
    focus_color: Color,
    focus_binding: Option<ColorBinding>,
    on_click: Option<MsgFactory>,
    /// 悬停提示文案（空 = 不提示；可绑定状态，如 发送/停止）。
    tip: &'static str,
    tip_binding: Option<TipBinding>,
    tip_px: u16,
    /// 提示文字字族（SPEC-ui-type-hierarchy：族由调用方指定）；默认 Mono。
    font_family: FontFamily,
    hovered: bool,
    pressed: bool,
    focused: bool,
    /// 禁用态：拦截输入、跳过焦点、图标压淡。
    disabled: bool,
    disabled_binding: Option<BoolBinding>,
    /// 加载态：拦截输入、跳过焦点、显示脉冲 Loading 图标。
    loading: bool,
    loading_binding: Option<BoolBinding>,
    /// 当前加载脉冲 alpha（animate 推进）。
    loading_alpha: f32,
    /// 本帧悬停提示框（主树 paint 量出，框架 `paint_tips` 读回开层绘制）。
    tip_rect: Cell<Option<Rect>>,
}

/// 悬停提示文案绑定闭包。
type TipBinding = Box<dyn Fn(&dyn Any) -> &'static str>;

/// 提示框内边距（量宽与绘制共用同一口径）。
const TIP_PAD_X: f32 = 7.0;
const TIP_PAD_Y: f32 = 3.0;

/// 提示框锚点（**左下弹出**语义的唯一口径）：x 对齐钮左缘、y 贴钮下缘 +6。
fn tip_anchor(area: Rect) -> (f32, f32) {
    (area.origin.x, area.origin.y + area.size.height + 6.0)
}

impl IconButton {
    /// 创建图标按钮（默认 28×28、圆角 6、浅底次级图标色）。
    pub fn new(kind: IconKind) -> Self {
        Self {
            kind,
            kind_binding: None,
            size: 28.0,
            icon_scale: 0.62,
            radius: 6.0,
            color: Color::rgba(0.0, 0.0, 0.0, 0.0),
            color_binding: None,
            hover_color: None,
            icon_color: Color::rgb(0.35, 0.4, 0.45),
            icon_color_binding: None,
            focus_color: Color::WHITE,
            focus_binding: None,
            on_click: None,
            tip: "",
            tip_binding: None,
            tip_px: 12,
            font_family: FontFamily::Mono,
            hovered: false,
            pressed: false,
            focused: false,
            disabled: false,
            disabled_binding: None,
            loading: false,
            loading_binding: None,
            loading_alpha: 1.0,
            tip_rect: Cell::new(None),
        }
    }

    /// 使用主题默认值创建（浅底药丸底、次级图标色、accent 焦点环）。
    pub fn themed(theme: &impl Theme, kind: IconKind) -> Self {
        Self::new(kind)
            .radius(theme.radius_sm())
            .color(theme.surface_variant())
            .icon_color(theme.text_secondary())
            .focus_color(theme.accent())
            .tip_size(theme.font_size_small())
    }

    /// 设置悬停提示文案（图标钮的语义靠它兜底）。
    pub fn tip(mut self, tip: &'static str) -> Self {
        self.tip = tip;
        self
    }

    /// 绑定悬停提示文案（每帧从应用状态读取）。
    pub fn bind_tip<S: 'static>(mut self, f: impl Fn(&S) -> &'static str + 'static) -> Self {
        self.tip_binding = Some(Box::new(move |state: &dyn Any| {
            f(state
                .downcast_ref::<S>()
                .expect("IconButton 提示绑定的状态类型不匹配"))
        }));
        self
    }

    /// 设置提示字号。
    pub fn tip_size(mut self, px: u16) -> Self {
        self.tip_px = px;
        self
    }

    /// 设置提示文字字族（SPEC-ui-type-hierarchy）：measure 与 paint 同族。
    /// 默认 [`FontFamily::Mono`]（行为不变）。
    pub fn font_family(mut self, family: FontFamily) -> Self {
        self.font_family = family;
        self
    }

    /// 设置钮面边长（方形；半径取半即圆形钮）。
    pub fn size(mut self, size: f32) -> Self {
        self.size = size;
        self
    }

    /// 设置图标占钮面的比例（默认 0.62）。
    pub fn icon_scale(mut self, scale: f32) -> Self {
        self.icon_scale = scale;
        self
    }

    /// 设置钮面圆角。
    pub fn radius(mut self, radius: f32) -> Self {
        self.radius = radius;
        self
    }

    /// 设置底色。
    pub fn color(mut self, color: Color) -> Self {
        self.color = color;
        self
    }

    /// 绑定底色：每帧从应用状态读取（覆盖静态值）。
    pub fn bind_color<S: 'static>(mut self, f: impl Fn(&S) -> Color + 'static) -> Self {
        self.color_binding = Some(Box::new(move |state: &dyn Any| {
            f(state
                .downcast_ref::<S>()
                .expect("IconButton 底色绑定的状态类型不匹配"))
        }));
        self
    }

    /// 设置显式悬停底色（None = 底色提亮 1.15）。
    pub fn hover_color(mut self, color: Color) -> Self {
        self.hover_color = Some(color);
        self
    }

    /// 设置图标颜色。
    pub fn icon_color(mut self, color: Color) -> Self {
        self.icon_color = color;
        self
    }

    /// 绑定图标颜色：每帧从应用状态读取（覆盖静态值）。
    pub fn bind_icon_color<S: 'static>(mut self, f: impl Fn(&S) -> Color + 'static) -> Self {
        self.icon_color_binding = Some(Box::new(move |state: &dyn Any| {
            f(state
                .downcast_ref::<S>()
                .expect("IconButton 图标色绑定的状态类型不匹配"))
        }));
        self
    }

    /// 绑定图标种类：每帧从应用状态读取（如发送 ⇄ 停止）。
    pub fn bind_kind<S: 'static>(mut self, f: impl Fn(&S) -> IconKind + 'static) -> Self {
        self.kind_binding = Some(Box::new(move |state: &dyn Any| {
            f(state
                .downcast_ref::<S>()
                .expect("IconButton 图标种类绑定的状态类型不匹配"))
        }));
        self
    }

    /// 设置焦点环颜色。
    pub fn focus_color(mut self, color: Color) -> Self {
        self.focus_color = color;
        self
    }

    /// 绑定焦点环颜色。
    pub fn bind_focus_color<S: 'static>(mut self, f: impl Fn(&S) -> Color + 'static) -> Self {
        self.focus_binding = Some(Box::new(move |state: &dyn Any| {
            f(state
                .downcast_ref::<S>()
                .expect("IconButton 焦点色绑定的状态类型不匹配"))
        }));
        self
    }

    /// 设置点击时产出的消息。
    pub fn on_click<M: 'static>(mut self, f: impl Fn() -> M + 'static) -> Self {
        self.on_click = Some(Box::new(move || Box::new(f()) as Box<dyn Any>));
        self
    }

    /// 设置禁用态（拦截输入、跳过焦点、图标压淡）。
    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    /// 绑定禁用态：每帧从应用状态读取。
    pub fn bind_disabled<S: 'static>(mut self, f: impl Fn(&S) -> bool + 'static) -> Self {
        self.disabled_binding = Some(Box::new(move |state: &dyn Any| {
            f(state
                .downcast_ref::<S>()
                .expect("IconButton 禁用绑定的状态类型不匹配"))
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
                .expect("IconButton 加载绑定的状态类型不匹配"))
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

    /// 当前是否被 blocked（禁用或加载）。
    fn blocked(&self) -> bool {
        self.disabled || self.loading
    }

    /// 当前是否持焦（测试与调试用）。
    pub fn is_focused(&self) -> bool {
        self.focused
    }

    /// 当前图标种类（测试与调试用）。
    pub fn kind(&self) -> IconKind {
        self.kind
    }

    /// 当前悬停提示矩形（未悬停 / 被阻止 / 无文案时为 None）。
    fn tip_geometry(&self, area: Rect, texts: &mut TextBatch) -> Option<Rect> {
        if !self.hovered || self.blocked() || self.tip.is_empty() {
            return None;
        }
        let text_w = texts.measure_in(self.font_family, self.tip, self.tip_px);
        let line_h = texts.line_height_in(self.font_family, f32::from(self.tip_px));
        let tip_w = text_w + TIP_PAD_X * 2.0;
        let tip_h = line_h + TIP_PAD_Y * 2.0;
        let (tip_x, tip_y) = tip_anchor(area);
        Some(Rect::from_xywh(tip_x, tip_y, tip_w, tip_h))
    }
}

impl Widget for IconButton {
    fn sync(&mut self, state: &dyn Any) {
        if let Some(bind) = &self.kind_binding {
            self.kind = bind(state);
        }
        if let Some(bind) = &self.color_binding {
            self.color = bind(state);
        }
        if let Some(bind) = &self.icon_color_binding {
            self.icon_color = bind(state);
        }
        if let Some(bind) = &self.focus_binding {
            self.focus_color = bind(state);
        }
        if let Some(bind) = &self.tip_binding {
            self.tip = bind(state);
        }
        if let Some(bind) = &self.disabled_binding {
            self.disabled = bind(state);
        }
        if let Some(bind) = &self.loading_binding {
            self.loading = bind(state);
        }
        if self.blocked() {
            self.hovered = false;
            self.pressed = false;
            self.focused = false;
        }
    }

    fn animate(&mut self, ctx: &crate::app::AnimationCtx) {
        if self.loading && !self.disabled {
            self.loading_alpha = state::loading_alpha(ctx.elapsed);
        }
    }

    fn layout(&mut self, constraints: Constraints, _texts: &mut TextBatch) -> Size {
        constraints.constrain(Size::new(self.size, self.size))
    }

    fn paint(&self, area: Rect, rects: &mut RectBatch, texts: &mut TextBatch) {
        let area = area.snap_to_pixels();
        // 悬停提示不内联画主层（同层矩形先画、文本后画会被后续兄弟文本盖穿）：
        // 此处只量出提示框矩形，框架 `paint_tips` 在全部主树之后开新层绘制。
        self.tip_rect.set(self.tip_geometry(area, texts));
        let bg = if self.hovered && !self.blocked() {
            self.hover_color.unwrap_or_else(|| {
                let scale = 1.15;
                Color::rgba(
                    (self.color.r * scale).min(1.0),
                    (self.color.g * scale).min(1.0),
                    (self.color.b * scale).min(1.0),
                    self.color.a,
                )
            })
        } else {
            self.color
        };
        if bg.a > 0.0 {
            rects.push_rect(area, bg, self.radius);
        }
        if self.focused && !self.blocked() {
            // 焦点环与 Button / CloseButton 同款（内缩 3px、虚线 4/2/1）。
            let inset = 3.0;
            let focus_rect = Rect::new(
                Point::new(area.origin.x + inset, area.origin.y + inset),
                Size::new(
                    area.size.width - inset * 2.0,
                    area.size.height - inset * 2.0,
                ),
            );
            rects.push_dashed_border(
                focus_rect,
                self.focus_color,
                self.radius.max(4.0),
                4.0,
                2.0,
                1.0,
            );
        }
        let icon_side = area.size.width.min(area.size.height) * self.icon_scale;
        let icon_rect = Rect::from_xywh(
            area.origin.x + (area.size.width - icon_side) * 0.5,
            area.origin.y + (area.size.height - icon_side) * 0.5,
            icon_side,
            icon_side,
        );
        if self.disabled {
            push_icon_mask(
                texts,
                self.kind,
                icon_rect,
                state::disabled_color(self.icon_color),
            );
        } else if self.loading {
            state::paint_loading(texts, area, icon_side, self.icon_color, self.loading_alpha);
        } else {
            let scale = if self.pressed { 0.7 } else { 1.0 };
            let icon_color = Color::rgba(
                self.icon_color.r * scale,
                self.icon_color.g * scale,
                self.icon_color.b * scale,
                self.icon_color.a,
            );
            push_icon_mask(texts, self.kind, icon_rect, icon_color);
        }
    }

    fn tip_area(&self) -> Option<Rect> {
        self.tip_rect.get()
    }

    /// 悬停提示（图标钮没有文字，语义靠它兜底）：深底浅字，**左下弹出**
    /// （x 对齐钮左缘、y 贴钮下方——2026-12-07 用户定，不走上方居中）。
    /// 由框架 `paint_tips` 在主树之后开新层调用，层内矩形 → 文本，恒在最上。
    fn paint_tip(&self, area: Rect, rects: &mut RectBatch, texts: &mut TextBatch) {
        rects.push_rect(area, Color::rgba(0.06, 0.09, 0.16, 0.96), 4.0);
        texts.push_text_in(
            self.font_family,
            self.tip,
            area.origin.x + TIP_PAD_X,
            area.origin.y + TIP_PAD_Y + texts.ascent_in(self.font_family, f32::from(self.tip_px)),
            self.tip_px,
            Color::WHITE,
        );
    }

    fn event(
        &mut self,
        event: &Event,
        area: Rect,
        msgs: &mut crate::widget::MsgQueue,
    ) -> EventResult {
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
            Event::CursorMoved(p) => {
                self.hovered = area.contains(*p);
                if self.hovered {
                    EventResult::Consumed
                } else {
                    self.pressed = false;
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
            Event::FocusIn => {
                self.focused = true;
                EventResult::Consumed
            }
            Event::FocusOut => {
                self.focused = false;
                self.pressed = false;
                EventResult::Consumed
            }
            _ => EventResult::Ignored,
        }
    }

    fn focusable(&self) -> bool {
        !self.blocked()
    }

    fn reset_focus(&mut self) {
        self.focused = false;
        self.pressed = false;
        // 容器隐藏子树时清悬停与提示几何，避免再显示时残留上一轮提示。
        self.hovered = false;
        self.tip_rect.set(None);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::event::MouseButton;
    use crate::widget::MsgQueue;

    struct State {
        pending: bool,
    }

    fn area() -> Rect {
        Rect::from_xywh(0.0, 0.0, 28.0, 28.0)
    }

    #[test]
    fn layout_is_fixed_square() {
        let mut button = IconButton::new(IconKind::Copy).size(24.0);
        let mut texts = TextBatch::new();
        let size = button.layout(Constraints::loose(Size::new(300.0, 300.0)), &mut texts);
        assert_eq!(size, Size::new(24.0, 24.0));
    }

    #[test]
    fn click_inside_release_inside_emits_message() {
        let mut button = IconButton::new(IconKind::Retry).on_click(|| "retry");
        let mut msgs = MsgQueue::new();
        let a = area();
        button.event(
            &Event::MouseInput {
                button: MouseButton::Left,
                pressed: true,
                position: Point::new(10.0, 10.0),
            },
            a,
            &mut msgs,
        );
        button.event(
            &Event::MouseInput {
                button: MouseButton::Left,
                pressed: false,
                position: Point::new(10.0, 10.0),
            },
            a,
            &mut msgs,
        );
        assert_eq!(msgs.len(), 1);
        assert_eq!(msgs[0].downcast_ref::<&str>(), Some(&"retry"));
    }

    #[test]
    fn bind_kind_follows_state() {
        let mut button = IconButton::new(IconKind::Send).bind_kind(|s: &State| {
            if s.pending {
                IconKind::Stop
            } else {
                IconKind::Send
            }
        });
        button.sync(&State { pending: false });
        assert_eq!(button.kind(), IconKind::Send);
        button.sync(&State { pending: true });
        assert_eq!(button.kind(), IconKind::Stop);
    }

    #[test]
    fn tip_anchor_is_bottom_left_of_button() {
        // 左下弹出语义（2026-12-07 用户定）：x 对齐钮左缘、y 在钮下缘外 6px。
        let (x, y) = tip_anchor(Rect::from_xywh(40.0, 10.0, 28.0, 28.0));
        assert_eq!(x, 40.0);
        assert_eq!(y, 44.0);
    }

    /// 回归：悬停提示不得在主树同层内联绘制（同层「矩形先画、文本后画」会让
    /// 后续兄弟文本盖穿提示框底）。提示改走框架 `paint_tips` 叠加层。
    #[test]
    fn tip_is_not_painted_inline_in_main_layer() {
        let mut button = IconButton::new(IconKind::Copy).tip("提示");
        let area = Rect::from_xywh(0.0, 0.0, 32.0, 32.0);
        let mut msgs: MsgQueue = Vec::new();
        button.event(&Event::CursorMoved(Point::new(16.0, 16.0)), area, &mut msgs);
        let mut rects = RectBatch::new();
        let mut texts = TextBatch::new();
        button.paint(area, &mut rects, &mut texts);

        assert_eq!(texts.len(), 1, "主树 paint 只画图标；提示字留给叠加层");
        assert_eq!(rects.layer_spans().len(), 1, "主树 paint 不得自行开层");
    }

    /// 提示门控：仅「悬停 + 未禁用/加载 + 非空文案」才产出提示区域；
    /// 其余一律 None（变异锁：去掉任一条件都应红）。
    #[test]
    fn tip_area_none_unless_hovered_unblocked_and_nonempty() {
        let area = Rect::from_xywh(0.0, 0.0, 28.0, 28.0);
        let hover = |button: &mut IconButton| {
            let mut msgs: MsgQueue = Vec::new();
            button.event(&Event::CursorMoved(Point::new(10.0, 10.0)), area, &mut msgs);
        };
        let paint_and_tip = |button: &IconButton| {
            button.paint(area, &mut RectBatch::new(), &mut TextBatch::new());
            button.tip_area()
        };

        let plain = IconButton::new(IconKind::Copy).tip("复制");
        assert_eq!(paint_and_tip(&plain), None, "未悬停不得出提示");

        let mut hovered = IconButton::new(IconKind::Copy).tip("复制");
        hover(&mut hovered);
        assert!(paint_and_tip(&hovered).is_some(), "悬停且有文案应出提示");

        let mut empty = IconButton::new(IconKind::Copy);
        hover(&mut empty);
        assert_eq!(paint_and_tip(&empty), None, "空文案不得出提示");

        let mut disabled = IconButton::new(IconKind::Copy).tip("复制").disabled(true);
        hover(&mut disabled);
        assert_eq!(paint_and_tip(&disabled), None, "禁用不得出提示");

        let mut loading = IconButton::new(IconKind::Copy).tip("复制").loading(true);
        hover(&mut loading);
        assert_eq!(paint_and_tip(&loading), None, "加载不得出提示");

        // reset_focus（容器隐藏子树）清悬停与提示，再显示时未重新悬停不得复出。
        hovered.reset_focus();
        assert_eq!(hovered.tip_area(), None, "reset_focus 应清提示");
        assert_eq!(paint_and_tip(&hovered), None, "reset_focus 后不得复出提示");
    }

    /// 提示叠加层：框架 `paint_tips` 在主树之后配对开新层，提示框矩形与文字
    /// 都落在高层，盖得住主层后续兄弟文本（不穿透）。
    #[test]
    fn tip_paints_on_overlay_layer_above_main_texts() {
        use crate::widget::{Node, node, paint_tips};

        struct Host(Vec<Node>);
        impl Widget for Host {
            fn layout(&mut self, constraints: Constraints, _texts: &mut TextBatch) -> Size {
                constraints.constrain(Size::new(100.0, 100.0))
            }
            fn paint(&self, area: Rect, rects: &mut RectBatch, texts: &mut TextBatch) {
                for child in &self.0 {
                    child.paint(area, rects, texts);
                }
            }
            fn children(&self) -> &[Node] {
                &self.0
            }
        }

        let mut button = IconButton::new(IconKind::Copy).tip("返回");
        let area = Rect::from_xywh(0.0, 0.0, 28.0, 28.0);
        let mut msgs: MsgQueue = Vec::new();
        button.event(&Event::CursorMoved(Point::new(10.0, 10.0)), area, &mut msgs);
        let root = node(Host(vec![node(button)]));

        let mut rects = RectBatch::new();
        let mut texts = TextBatch::new();
        root.paint(area, &mut rects, &mut texts);
        texts.push_text_in(FontFamily::Mono, "同步", 0.0, 20.0, 12, Color::BLACK);
        let main_rects = rects.len();
        paint_tips(&root, &mut rects, &mut texts);

        let rspans = rects.layer_spans();
        let tspans = texts.layer_spans();
        assert_eq!(rspans.len(), 2, "主层 + 提示层");
        assert_eq!(tspans.len(), 2, "push_layer 必须配对");
        assert_eq!(rspans[0].end, main_rects, "主层矩形不含提示框");
        assert_eq!(rspans[1].len(), 1, "提示框单独在更高层");
        assert!(!tspans[1].is_empty(), "提示文字在更高层");
    }

    #[test]
    fn paint_draws_something_for_every_kind() {
        for kind in IconKind::ALL {
            let button = IconButton::new(kind).color(Color::BLACK);
            let mut rects = RectBatch::new();
            let mut texts = TextBatch::new();
            button.paint(area(), &mut rects, &mut texts);
            assert!(!rects.is_empty(), "按钮底色应被绘制");
            assert_eq!(texts.len(), 1, "图标 {kind:?} 应经文本管线绘制");
        }
    }

    // ---- 禁用 / 加载 ----

    fn click(button: &mut IconButton, msgs: &mut MsgQueue) {
        let position = Point::new(10.0, 10.0);
        button.event(
            &Event::MouseInput {
                button: MouseButton::Left,
                pressed: true,
                position,
            },
            area(),
            msgs,
        );
        button.event(
            &Event::MouseInput {
                button: MouseButton::Left,
                pressed: false,
                position,
            },
            area(),
            msgs,
        );
    }

    #[test]
    fn disabled_blocks_click() {
        let mut button = IconButton::new(IconKind::Send)
            .on_click(|| "clicked")
            .disabled(true);
        let mut msgs = MsgQueue::new();
        click(&mut button, &mut msgs);
        assert!(msgs.is_empty(), "禁用图标钮不得产消息");
    }

    #[test]
    fn loading_blocks_click() {
        let mut button = IconButton::new(IconKind::Send)
            .on_click(|| "clicked")
            .loading(true);
        let mut msgs = MsgQueue::new();
        click(&mut button, &mut msgs);
        assert!(msgs.is_empty(), "加载图标钮不得产消息");
    }

    #[test]
    fn disabled_and_loading_are_not_focusable() {
        assert!(!IconButton::new(IconKind::Copy).disabled(true).focusable());
        assert!(!IconButton::new(IconKind::Copy).loading(true).focusable());
        assert!(IconButton::new(IconKind::Copy).focusable());
    }

    #[test]
    fn disabled_icon_is_muted() {
        let button = IconButton::new(IconKind::Copy)
            .color(Color::BLACK)
            .icon_color(Color::WHITE)
            .disabled(true);
        let mut rects = RectBatch::new();
        let mut texts = TextBatch::new();
        button.paint(area(), &mut rects, &mut texts);

        assert_eq!(texts.len(), 1);
        let color = texts.instance_colors()[0];
        assert!(
            (color.a - state::DISABLED_ALPHA).abs() < 1e-4,
            "禁用图标 alpha 应为 {}",
            state::DISABLED_ALPHA
        );
    }

    #[test]
    fn loading_paints_loading_icon() {
        let button = IconButton::new(IconKind::Copy)
            .color(Color::BLACK)
            .loading(true);
        let mut rects = RectBatch::new();
        let mut texts = TextBatch::new();
        button.paint(area(), &mut rects, &mut texts);

        assert_eq!(rects.instance_rects().len(), 1, "只画底色");
        assert_eq!(texts.len(), 1, "只画加载图标");
        let icon = texts.instance_rects()[0];
        assert!(icon.size.width < area().size.width, "加载图标应小于钮面");
    }

    #[test]
    fn loading_keeps_layout_size() {
        let mut normal = IconButton::new(IconKind::Copy).size(28.0);
        let mut loading = IconButton::new(IconKind::Copy).size(28.0).loading(true);
        let mut texts = TextBatch::new();
        let constraints = Constraints::loose(Size::new(100.0, 100.0));
        assert_eq!(
            normal.layout(constraints, &mut texts),
            loading.layout(constraints, &mut texts)
        );
    }

    #[test]
    fn bind_disabled_follows_state() {
        struct Flag {
            off: bool,
        }
        let mut button = IconButton::new(IconKind::Copy).bind_disabled(|s: &Flag| s.off);
        button.sync(&Flag { off: true });
        assert!(button.is_disabled());
        button.sync(&Flag { off: false });
        assert!(!button.is_disabled());
    }

    #[test]
    fn bind_loading_follows_state() {
        struct Flag {
            busy: bool,
        }
        let mut button = IconButton::new(IconKind::Copy).bind_loading(|s: &Flag| s.busy);
        button.sync(&Flag { busy: true });
        assert!(button.is_loading());
        button.sync(&Flag { busy: false });
        assert!(!button.is_loading());
    }

    /// 族旋钮（SPEC-ui-type-hierarchy）：提示字面按族绘制；默认 Mono 不变。
    /// 字面身份借同批 UV 参考对照断言（图集键 = 族/字/号）。
    #[test]
    fn icon_button_font_family_routes_tip() {
        use crate::event::{Event, MouseButton};
        use crate::widget::{EventResult, MsgQueue};

        let mut button = IconButton::new(IconKind::Copy)
            .tip("提")
            .font_family(FontFamily::Reading);
        let area = Rect::from_xywh(0.0, 0.0, 32.0, 32.0);
        let mut msgs: MsgQueue = Vec::new();
        let result = button.event(&Event::CursorMoved(Point::new(16.0, 16.0)), area, &mut msgs);
        assert!(matches!(
            result,
            EventResult::Consumed | EventResult::Ignored
        ));
        let mut texts = TextBatch::new();
        let mut rects = RectBatch::new();
        button.paint(area, &mut rects, &mut texts);
        let tip_area = button.tip_area().expect("悬停应产生提示区域");
        button.paint_tip(tip_area, &mut rects, &mut texts);
        texts.push_text_in(FontFamily::Reading, "提", 0.0, -50.0, 12, Color::WHITE);
        texts.push_text_in(FontFamily::Mono, "提", 0.0, -50.0, 12, Color::WHITE);
        let uvs = texts.instance_uv_rects();
        let n = uvs.len();
        let painted = &uvs[..n - 2];
        assert!(painted.contains(&uvs[n - 2]), "提示字面应来自 Reading 脸");
        assert!(!painted.contains(&uvs[n - 1]), "不得是 Mono 脸");
        let _ = MouseButton::Left;
    }
}
