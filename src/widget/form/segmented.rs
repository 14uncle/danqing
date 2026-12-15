//! @author 十四叔
//! @date 2026/12/08

//! 分段控件：横向等宽分段单选（互斥模式切换）。
//!
//! 胶囊容器（`surface_variant`）+ accent 填充选中段（[`Theme::on_accent`] 文字）；
//! hover 提亮、禁用段走 [`crate::widget::state`] 契约（不 hover、点击不切换不产消息）。
//! 键盘 `←/→` 移动选中（跳禁用、环绕）、`Enter/Space` 重发当前段 —— 与点击同一
//! 消息通道。API 形状对齐 [`crate::widget::Tabs`]。

use std::any::Any;

use crate::event::{Event, Key, MouseButton, NamedKey};
use crate::render::{RectBatch, TextBatch};
use crate::text::FontFamily;
use crate::widget::base::{IconKind, push_icon_mask};
use crate::widget::state;
use crate::widget::{EventResult, MsgQueue, Widget};
use crate::{Color, Constraints, LightTheme, Point, Rect, Size, Theme};

/// 选中索引绑定闭包：每帧从应用状态读取。
type ActiveBinding = Box<dyn Fn(&dyn Any) -> usize>;
/// 禁用段掩码绑定闭包：每帧从应用状态读取（bit i = 第 i 段禁用）。
type DisabledMaskBinding = Box<dyn Fn(&dyn Any) -> u64>;
/// 切换消息工厂：选中变化时产出应用消息。
type ChangeFactory = Box<dyn Fn(usize) -> Box<dyn Any>>;
/// 主题绑定闭包：每帧从应用状态产出随主题流动的颜色。
type ThemeBinding = Box<dyn Fn(&dyn Any) -> SegColors>;

/// 一个分段。
struct Segment {
    label: String,
    icon: Option<IconKind>,
}

/// 随主题流动的颜色子集（形状与 Tabs/Dropdown 一致）。
#[derive(Debug, Clone, Copy, PartialEq)]
struct SegColors {
    /// 胶囊容器底色。
    container: Color,
    /// hover 段底色。
    hover: Color,
    /// 选中段填充色。
    selected: Color,
    /// 普通段文字色。
    text: Color,
    /// 选中段文字色（`on_accent`）。
    on_selected: Color,
    /// 禁用段文字色。
    disabled: Color,
}

impl SegColors {
    fn from_theme(theme: &impl Theme) -> Self {
        Self {
            container: theme.surface_variant(),
            hover: theme.surface(),
            selected: theme.accent(),
            text: theme.text_primary(),
            on_selected: theme.on_accent(),
            disabled: state::disabled_color(theme.text_primary()),
        }
    }
}

/// 分段控件：横向等宽分段单选。
pub struct SegmentedControl {
    segments: Vec<Segment>,
    active: usize,
    active_binding: Option<ActiveBinding>,
    disabled_mask: u64,
    disabled_binding: Option<DisabledMaskBinding>,
    theme_binding: Option<ThemeBinding>,
    on_change: Option<ChangeFactory>,
    colors: SegColors,
    /// 悬停段下标（禁用段不进入）。
    hovered: Option<usize>,
    /// 是否持有焦点。
    focused: bool,
    /// 控件高度。
    height: f32,
    /// 字号。
    font_size: u16,
    /// 文字字族（SPEC-ui-type-hierarchy：族由调用方指定）；默认 Mono。
    font_family: FontFamily,
    /// 图标边长。
    icon_size: f32,
    /// 图标与文字间距。
    icon_gap: f32,
    /// 段水平内边距。
    pad_x: f32,
    /// 段宽（layout 测量缓存，各段相等）。
    seg_width: f32,
    /// 自身矩形缓存（窗口绝对坐标；event 命中用）。
    area: Rect,
}

impl SegmentedControl {
    /// 创建分段控件（默认浅色主题）。
    pub fn new() -> Self {
        Self::themed(&LightTheme)
    }

    /// 使用指定主题创建。
    pub fn themed(theme: &impl Theme) -> Self {
        Self {
            segments: Vec::new(),
            active: 0,
            active_binding: None,
            disabled_mask: 0,
            disabled_binding: None,
            theme_binding: None,
            on_change: None,
            colors: SegColors::from_theme(theme),
            hovered: None,
            focused: false,
            height: theme.control_height(),
            font_size: theme.font_size_body(),
            font_family: FontFamily::Mono,
            icon_size: theme.icon_size(),
            icon_gap: theme.spacing_xs(),
            pad_x: theme.spacing_md(),
            seg_width: 0.0,
            area: Rect::default(),
        }
    }

    /// 追加一个段。
    pub fn segment(mut self, label: impl Into<String>) -> Self {
        self.segments.push(Segment {
            label: label.into(),
            icon: None,
        });
        self
    }

    /// 设置文字字族（SPEC-ui-type-hierarchy）：measure 与 paint 同族。
    /// 默认 [`FontFamily::Mono`]（行为不变）。
    pub fn font_family(mut self, family: FontFamily) -> Self {
        self.font_family = family;
        self
    }

    /// 为最近一次追加的段设置前置图标（配对规则同 `Tabs::tab_icon`，后设者覆盖）。
    pub fn segment_icon(mut self, kind: IconKind) -> Self {
        if let Some(last) = self.segments.last_mut() {
            last.icon = Some(kind);
        }
        self
    }

    /// 设置初始选中下标（越界钳到末段）。
    pub fn active(mut self, active: usize) -> Self {
        self.active = active;
        self
    }

    /// 设置控件高度（默认 `theme.control_height()`）。
    pub fn height(mut self, height: f32) -> Self {
        self.height = height;
        self
    }

    /// 禁用第 `index` 段（最多 64 段；越界忽略）。
    pub fn disabled_segment(mut self, index: usize) -> Self {
        if index < 64 {
            self.disabled_mask |= 1u64 << index;
        }
        self
    }

    /// 绑定禁用段掩码：每帧从应用状态读取（bit i = 第 i 段禁用）。
    pub fn bind_disabled_mask<S: 'static>(mut self, f: impl Fn(&S) -> u64 + 'static) -> Self {
        self.disabled_binding = Some(Box::new(move |state: &dyn Any| {
            f(state
                .downcast_ref::<S>()
                .expect("SegmentedControl 禁用掩码绑定的状态类型不匹配"))
        }));
        self
    }

    /// 绑定选中下标：每帧从应用状态读取。
    pub fn bind<S: 'static>(mut self, f: impl Fn(&S) -> usize + 'static) -> Self {
        self.active_binding = Some(Box::new(move |state: &dyn Any| {
            let state = state
                .downcast_ref::<S>()
                .expect("SegmentedControl 绑定的状态类型不匹配");
            f(state)
        }));
        self
    }

    /// 设置切换回调：点击 / 键盘移动选中时产出消息（下标 = 新选中段）。
    pub fn on_change<M: 'static>(mut self, f: impl Fn(usize) -> M + 'static) -> Self {
        self.on_change = Some(Box::new(move |idx| Box::new(f(idx)) as Box<dyn Any>));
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
                .expect("SegmentedControl 主题绑定的状态类型不匹配");
            SegColors::from_theme(&f(state))
        }));
        self
    }

    /// 第 `index` 段是否禁用。
    fn segment_disabled(&self, index: usize) -> bool {
        index < 64 && (self.disabled_mask >> index) & 1 == 1
    }

    /// 钳制 active 到合法范围。
    fn clamp_active(&mut self) {
        let len = self.segments.len();
        if len == 0 {
            self.active = 0;
        } else if self.active >= len {
            self.active = len - 1;
        }
    }

    /// 选中第 `index` 段并产消息（同一入口收口点击与键盘）。
    fn select(&mut self, index: usize, msgs: &mut MsgQueue) {
        if index >= self.segments.len() || self.segment_disabled(index) {
            return;
        }
        let changed = index != self.active;
        self.active = index;
        if changed && let Some(factory) = &self.on_change {
            msgs.push(factory(index));
        }
    }

    /// 相对移动选中（dir > 0 向右、< 0 向左；跳过禁用段，环绕）。
    fn move_active(&mut self, dir: i32, msgs: &mut MsgQueue) {
        let Some(next) = state::ring_next(self.segments.len(), self.active as i32, dir, |i| {
            !self.segment_disabled(i)
        }) else {
            return;
        };
        self.select(next, msgs);
    }

    /// 段下标命中（相对自身 area 的坐标）。
    fn segment_at(&self, pos: Point) -> Option<usize> {
        if self.seg_width <= 0.0 || !self.area.contains(pos) {
            return None;
        }
        let rel_x = pos.x - self.area.origin.x;
        let idx = (rel_x / self.seg_width) as usize;
        (idx < self.segments.len()).then_some(idx)
    }

    /// 第 `i` 段的绝对矩形（各段等宽）。
    fn segment_rect_at(&self, area: Rect, i: usize) -> Rect {
        Rect::from_xywh(
            area.origin.x + self.seg_width * i as f32,
            area.origin.y,
            self.seg_width,
            area.size.height,
        )
    }
}

impl Default for SegmentedControl {
    fn default() -> Self {
        Self::new()
    }
}

impl Widget for SegmentedControl {
    fn sync(&mut self, state: &dyn Any) {
        if let Some(binding) = &self.theme_binding {
            self.colors = binding(state);
        }
        if let Some(binding) = &self.active_binding {
            self.active = binding(state);
        }
        if let Some(binding) = &self.disabled_binding {
            self.disabled_mask = binding(state);
        }
        self.clamp_active();
        if self.hovered.is_some_and(|i| self.segment_disabled(i)) {
            self.hovered = None;
        }
    }

    fn layout(&mut self, constraints: Constraints, texts: &mut TextBatch) -> Size {
        self.clamp_active();
        if self.segments.is_empty() {
            self.seg_width = 0.0;
            self.area = Rect::default();
            return Size::ZERO;
        }
        // 段内容宽取最大段测量值，各段等分同宽。
        let mut content_w = 0.0f32;
        for seg in &self.segments {
            let mut w = texts.measure_in(self.font_family, &seg.label, self.font_size);
            if seg.icon.is_some() {
                w += self.icon_size + self.icon_gap;
            }
            content_w = content_w.max(w);
        }
        self.seg_width = content_w + self.pad_x * 2.0;
        let total = Size::new(self.seg_width * self.segments.len() as f32, self.height);
        let size = constraints.constrain(total);
        self.area = Rect::new(Point::ZERO, size);
        size
    }

    fn paint(&self, area: Rect, rects: &mut RectBatch, texts: &mut TextBatch) {
        if self.segments.is_empty() {
            return;
        }
        let area = area.snap_to_pixels();
        let radius = area.size.height / 2.0;
        // 胶囊容器。
        rects.push_rect(area, self.colors.container, radius);
        // hover 段底（未选中、可点）。
        if let Some(i) = self.hovered
            && i != self.active
            && !self.segment_disabled(i)
        {
            let seg = self.segment_rect_at(area, i);
            rects.push_rect(seg.inset(2.0), self.colors.hover, radius - 2.0);
        }
        // 选中段填充。
        let sel = self.segment_rect_at(area, self.active);
        rects.push_rect(sel.inset(2.0), self.colors.selected, radius - 2.0);
        // 各段图标 + 文字。
        let px = f32::from(self.font_size);
        for (i, seg) in self.segments.iter().enumerate() {
            let color = if self.segment_disabled(i) {
                self.colors.disabled
            } else if i == self.active {
                self.colors.on_selected
            } else {
                self.colors.text
            };
            let r = self.segment_rect_at(area, i);
            let icon_w = if seg.icon.is_some() {
                self.icon_size + self.icon_gap
            } else {
                0.0
            };
            let label_w = texts.measure_in(self.font_family, &seg.label, self.font_size);
            let mut x = r.origin.x + (r.size.width - icon_w - label_w) / 2.0;
            let baseline = r.origin.y
                + (r.size.height - texts.line_height_in(self.font_family, px)) / 2.0
                + texts.ascent_in(self.font_family, px);
            if let Some(kind) = seg.icon {
                let icon_y = r.origin.y + (r.size.height - self.icon_size) / 2.0;
                push_icon_mask(
                    texts,
                    kind,
                    Rect::from_xywh(x, icon_y, self.icon_size, self.icon_size),
                    color,
                );
                x += self.icon_size + self.icon_gap;
            }
            texts.push_text_in(
                self.font_family,
                &seg.label,
                x,
                baseline,
                self.font_size,
                color,
            );
        }
        // 焦点环（Button 同款内缩虚线）。
        if self.focused {
            let inset = 3.0;
            let ring = area.inset(inset);
            rects.push_dashed_border(ring, self.colors.selected, radius - inset, 4.0, 2.0, 1.0);
        }
    }

    fn event(&mut self, event: &Event, area: Rect, msgs: &mut MsgQueue) -> EventResult {
        self.area = area.snap_to_pixels();
        match event {
            Event::CursorMoved(p) => {
                self.hovered = self.segment_at(*p).filter(|i| !self.segment_disabled(*i));
                if self.hovered.is_some() {
                    EventResult::Consumed
                } else {
                    EventResult::Ignored
                }
            }
            Event::CursorLeft => {
                self.hovered = None;
                EventResult::Ignored
            }
            Event::MouseInput {
                button: MouseButton::Left,
                pressed: true,
                position,
            } => {
                if !self.area.contains(*position) {
                    return EventResult::Ignored;
                }
                if let Some(i) = self.segment_at(*position) {
                    if self.segment_disabled(i) {
                        self.hovered = None;
                        return EventResult::Consumed;
                    }
                    self.select(i, msgs);
                }
                EventResult::Consumed
            }
            Event::FocusIn => {
                self.focused = true;
                EventResult::Consumed
            }
            Event::FocusOut => {
                self.focused = false;
                EventResult::Consumed
            }
            Event::Key {
                key, pressed: true, ..
            } => {
                match key {
                    Key::Named(NamedKey::ArrowRight) => {
                        self.move_active(1, msgs);
                        EventResult::Consumed
                    }
                    Key::Named(NamedKey::ArrowLeft) => {
                        self.move_active(-1, msgs);
                        EventResult::Consumed
                    }
                    // Enter/Space 重发当前段（与 Button 键盘语义一致）。
                    Key::Named(NamedKey::Enter | NamedKey::Space) => {
                        if !self.segment_disabled(self.active)
                            && let Some(factory) = &self.on_change
                        {
                            msgs.push(factory(self.active));
                        }
                        EventResult::Consumed
                    }
                    _ => EventResult::Ignored,
                }
            }
            _ => EventResult::Ignored,
        }
    }

    fn focusable(&self) -> bool {
        // 全段禁用 = 死控件，不入焦点链（焦点环不套在不可操作的控件上）。
        !self.segments.is_empty() && !(0..self.segments.len()).all(|i| self.segment_disabled(i))
    }

    fn hit_area(&self) -> Option<Rect> {
        // 必须实现：visit_hits 只探测有 hit_area 的节点——缺了它点击定焦找不到
        // 控件，键盘 ←/→ 在鼠标使用后不可达（与 Switch/Checkbox/Button 同款）。
        Some(self.area)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::render::LinearRgba;

    fn loose() -> Constraints {
        Constraints::loose(Size::new(400.0, 300.0))
    }

    /// layout 一遍。
    fn laid_out(sc: &mut SegmentedControl) -> Rect {
        let mut texts = TextBatch::new();
        let size = sc.layout(loose(), &mut texts);
        Rect::new(Point::ZERO, size)
    }

    /// 段中点（第 i 段）。
    fn seg_center(sc: &SegmentedControl, i: usize) -> Point {
        Point::new(sc.seg_width * (i as f32 + 0.5), sc.height / 2.0)
    }

    fn press(p: Point) -> Event {
        Event::MouseInput {
            button: MouseButton::Left,
            pressed: true,
            position: p,
        }
    }

    fn key(k: Key) -> Event {
        Event::Key {
            key: k,
            pressed: true,
            shift: false,
            ctrl: false,
            alt: false,
        }
    }

    #[test]
    fn segments_have_equal_width_and_fitting_total() {
        let mut sc = SegmentedControl::new()
            .segment("日")
            .segment("周")
            .segment("月");
        let area = laid_out(&mut sc);
        // 各段等宽（seg_width 是唯一缓存，总宽即其倍数）。
        assert!(
            (area.size.width - sc.seg_width * 3.0).abs() < 0.01,
            "等宽 × 段数"
        );
        assert!((area.size.height - LightTheme.control_height()).abs() < 0.01);
        // 段宽足以容纳最长段内容 + padding。
        let mut texts = TextBatch::new();
        let max_w = texts.measure("周", LightTheme.font_size_body());
        assert!(sc.seg_width >= max_w + LightTheme.spacing_md() * 2.0);
    }

    #[test]
    fn click_switches_active_and_emits_index() {
        let mut sc = SegmentedControl::new()
            .segment("日")
            .segment("周")
            .segment("月")
            .on_change(|i| i);
        let area = laid_out(&mut sc);
        let mut msgs = MsgQueue::new();

        sc.event(&press(seg_center(&sc, 2)), area, &mut msgs);
        assert_eq!(sc.active, 2);
        assert_eq!(msgs.len(), 1);
        assert_eq!(*msgs[0].downcast_ref::<usize>().unwrap(), 2);

        // 同段点击不重发。
        sc.event(&press(seg_center(&sc, 2)), area, &mut msgs);
        assert_eq!(msgs.len(), 1, "同段点击不得重发");
    }

    #[test]
    fn disabled_segment_ignores_click() {
        let mut sc = SegmentedControl::new()
            .segment("日")
            .segment("周")
            .segment("月")
            .disabled_segment(1)
            .on_change(|i| i);
        let area = laid_out(&mut sc);
        let mut msgs = MsgQueue::new();

        sc.event(&press(seg_center(&sc, 1)), area, &mut msgs);
        assert_eq!(sc.active, 0, "禁用段不得切换");
        assert!(msgs.is_empty(), "禁用段不得产消息");
        sc.event(&Event::CursorMoved(seg_center(&sc, 1)), area, &mut msgs);
        assert_eq!(sc.hovered, None, "禁用段不得 hover");
    }

    #[test]
    fn keyboard_arrows_move_selection() {
        let mut sc = SegmentedControl::new()
            .segment("日")
            .segment("周")
            .segment("月")
            .disabled_segment(1)
            .on_change(|i| i);
        let area = laid_out(&mut sc);
        let mut msgs = MsgQueue::new();

        // →: 跳过禁用段 1，落到 2。
        sc.event(&key(Key::Named(NamedKey::ArrowRight)), area, &mut msgs);
        assert_eq!(sc.active, 2);
        assert_eq!(msgs.len(), 1);
        // →: 环绕回 0（跳过禁用 1）。
        sc.event(&key(Key::Named(NamedKey::ArrowRight)), area, &mut msgs);
        assert_eq!(sc.active, 0);
        // ←: 环绕到 2。
        sc.event(&key(Key::Named(NamedKey::ArrowLeft)), area, &mut msgs);
        assert_eq!(sc.active, 2);
        assert_eq!(msgs.len(), 3, "每次移动产一条消息");
    }

    #[test]
    fn enter_and_space_reemit_current_segment() {
        let mut sc = SegmentedControl::new()
            .segment("日")
            .segment("周")
            .on_change(|i| i);
        let area = laid_out(&mut sc);
        let mut msgs = MsgQueue::new();
        sc.event(&key(Key::Named(NamedKey::Enter)), area, &mut msgs);
        assert_eq!(msgs.len(), 1);
        assert_eq!(*msgs[0].downcast_ref::<usize>().unwrap(), 0);
        sc.event(&key(Key::Named(NamedKey::Space)), area, &mut msgs);
        assert_eq!(msgs.len(), 2, "Enter/Space 各重发一次");
    }

    #[test]
    fn active_clamps_to_last_segment() {
        let mut sc = SegmentedControl::new()
            .segment("日")
            .segment("周")
            .active(99);
        laid_out(&mut sc);
        assert_eq!(sc.active, 1, "越界 active 钳到末段");
    }

    #[test]
    fn paint_selected_uses_accent_fill_and_on_accent_text() {
        let mut sc = SegmentedControl::new()
            .segment("日")
            .segment("周")
            .active(1);
        let area = laid_out(&mut sc);
        let mut rects = RectBatch::new();
        let mut texts = TextBatch::new();
        sc.paint(area, &mut rects, &mut texts);

        // 矩形: 胶囊容器 + 选中填充（rects[1] = accent）。
        let seg_colors = rects.instance_colors();
        let accent = LinearRgba::from(LightTheme.accent());
        assert_eq!(
            seg_colors[1],
            [accent.r, accent.g, accent.b, accent.a],
            "选中段填充 = accent"
        );
        // 文字按段序推送：实例 0 = 「日」(普通色)、实例 1 = 「周」(选中段 on_accent)。
        let text_colors = texts.instance_colors();
        let on_accent = LinearRgba::from(LightTheme.on_accent());
        let text = LinearRgba::from(LightTheme.text_primary());
        assert_eq!(text_colors[0], text, "普通段文字 = text_primary");
        assert_eq!(text_colors[1], on_accent, "选中段文字 = on_accent");
    }

    #[test]
    fn segment_icon_pairs_with_segment() {
        let sc = SegmentedControl::new()
            .segment("A")
            .segment("B")
            .segment_icon(IconKind::List);
        assert!(sc.segments[0].icon.is_none(), "图标挂在最近段");
        assert_eq!(sc.segments[1].icon, Some(IconKind::List));

        // 后设覆盖。
        let sc = sc.segment_icon(IconKind::Menu).segment_icon(IconKind::Home);
        assert_eq!(sc.segments[1].icon, Some(IconKind::Home));
    }

    #[test]
    fn bind_follows_state() {
        struct S {
            active: usize,
            mask: u64,
        }
        let mut sc = SegmentedControl::new()
            .segment("日")
            .segment("周")
            .segment("月")
            .bind(|s: &S| s.active)
            .bind_disabled_mask(|s: &S| s.mask);
        sc.sync(&S {
            active: 2,
            mask: 0b010,
        });
        assert_eq!(sc.active, 2);
        assert!(sc.segment_disabled(1));
        sc.sync(&S {
            active: 99,
            mask: 0,
        });
        assert_eq!(sc.active, 2, "越界绑定值钳到末段");
        assert!(!sc.segment_disabled(1));
    }

    /// 评审发现 1 回归锁：visit_hits 只探测有 hit_area 的节点——缺 hit_area
    /// 则点击定焦找不到控件，键盘 ←/→ 在鼠标使用后不可达。
    #[test]
    fn click_focuses_control_for_keyboard_nav() {
        let mut sc = SegmentedControl::new().segment("日").segment("周");
        let area = laid_out(&mut sc);
        let root = crate::widget::node(sc);
        let mut focus = crate::widget::FocusManager::new();
        focus.rebuild(&root);
        focus.set_by_click(
            &root,
            Point::new(area.size.width / 2.0, area.size.height / 2.0),
        );
        assert!(
            focus.current().is_some(),
            "点击应把焦点定到分段控件（键盘导航前提）"
        );
    }

    /// 评审发现 4：全段禁用 = 死控件，不入焦点链。
    #[test]
    fn all_disabled_is_not_focusable() {
        let sc = SegmentedControl::new()
            .segment("日")
            .segment("周")
            .disabled_segment(0)
            .disabled_segment(1);
        assert!(!sc.focusable(), "全段禁用不得进焦点链");
    }

    /// 族旋钮（SPEC-ui-type-hierarchy）：段标签 measure 与 paint 同族；默认 Mono 不变。
    /// 字面身份借同批 UV 参考对照断言（图集键 = 族/字/号）。
    #[test]
    fn segmented_font_family_routes_label() {
        let mut sc = SegmentedControl::new()
            .segment("W")
            .font_family(FontFamily::Reading);
        let px = LightTheme.font_size_body();
        let mut texts = TextBatch::new();
        let size = sc.layout(Constraints::loose(Size::new(300.0, 40.0)), &mut texts);
        let mut rects = RectBatch::new();
        sc.paint(
            Rect::from_xywh(0.0, 0.0, size.width, size.height),
            &mut rects,
            &mut texts,
        );
        texts.push_text_in(FontFamily::Reading, "W", 0.0, -50.0, px, Color::BLACK);
        texts.push_text_in(FontFamily::Mono, "W", 0.0, -50.0, px, Color::BLACK);
        let uvs = texts.instance_uv_rects();
        let n = uvs.len();
        let painted = &uvs[..n - 2];
        assert!(painted.contains(&uvs[n - 2]), "段标签字面应来自 Reading 脸");
        assert!(!painted.contains(&uvs[n - 1]), "不得是 Mono 脸");

        // 度量/绘制同族锁（review M5 变异捕获缺口）：seg_width 必须按族度量，
        // 否则选中底/标签居中几何与字面漂移。
        let mut texts = TextBatch::new();
        let w_read = texts.measure_in(FontFamily::Reading, "W", px);
        let w_mono = texts.measure_in(FontFamily::Mono, "W", px);
        assert!((w_read - w_mono).abs() > 0.5, "前提: 两族 W 宽应不同");
        let mut sc = SegmentedControl::new()
            .segment("W")
            .font_family(FontFamily::Reading);
        sc.layout(Constraints::loose(Size::new(300.0, 40.0)), &mut texts);
        assert_eq!(
            sc.seg_width,
            w_read + sc.pad_x * 2.0,
            "seg_width 必须按 Reading 度量（与绘制同族）"
        );
    }
}
