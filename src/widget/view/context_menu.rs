//! @author 十四叔
//! @date 2026/12/08

//! 右键上下文菜单：注册区右键在光标处弹出，条目 icon+文字+快捷键+禁用+分隔线。
//!
//! 走既有弹层通道 ([`Widget::popup_area`] / [`Widget::paint_popup`] /
//! [`Widget::on_popup_dismiss`])，与 [`crate::widget::Dropdown`] 同构；
//! 禁用条目走 [`crate::widget::state`] 契约（不 hover、不产消息），
//! 视觉底座与 Dropdown 弹层同款（两层铺底 + 边框 + surface 投影）。

use std::any::Any;

use crate::event::{Event, Key, MouseButton, NamedKey};
use crate::render::{RectBatch, TextBatch};
use crate::widget::base::{IconKind, MASK_SIZE};
use crate::widget::state;
use crate::widget::{EventResult, MsgQueue, Node, Widget};
use crate::{Color, Constraints, LightTheme, Point, Rect, Shadow, Size, Theme};

/// 消息工厂：点击条目时产出一条应用消息。
type MsgFactory = Box<dyn Fn() -> Box<dyn Any>>;
/// 主题绑定闭包：每帧从应用状态产出随主题流动的颜色。
type ThemeBinding = Box<dyn Fn(&dyn Any) -> MenuColors>;

/// 菜单条目。
pub struct MenuItem {
    label: String,
    icon: Option<IconKind>,
    shortcut: Option<String>,
    disabled: bool,
    on_click: Option<MsgFactory>,
}

impl MenuItem {
    /// 创建条目（默认无图标、无快捷键、可点）。
    pub fn new(label: impl Into<String>) -> Self {
        Self {
            label: label.into(),
            icon: None,
            shortcut: None,
            disabled: false,
            on_click: None,
        }
    }

    /// 设置前置图标。
    pub fn icon(mut self, kind: IconKind) -> Self {
        self.icon = Some(kind);
        self
    }

    /// 设置显示用快捷键（右对齐灰字；**只做显示**，不注册热键）。
    pub fn shortcut(mut self, keys: impl Into<String>) -> Self {
        self.shortcut = Some(keys.into());
        self
    }

    /// 设置禁用（不 hover、点击不产消息、文字压淡）。
    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    /// 设置点击时产出的消息。
    pub fn on_click<M: 'static>(mut self, f: impl Fn() -> M + 'static) -> Self {
        self.on_click = Some(Box::new(move || Box::new(f()) as Box<dyn Any>));
        self
    }
}

/// 菜单项：条目或分隔线。
enum MenuEntry {
    Item(MenuItem),
    Separator,
}

/// 随主题流动的菜单颜色子集（形状与 Dropdown 同构）。
#[derive(Debug, Clone, Copy, PartialEq)]
struct MenuColors {
    /// 弹层打底色（不透明，先铺）。
    base: Color,
    /// 弹层表面色（铺在打底之上）。
    bg: Color,
    border: Color,
    text: Color,
    /// 快捷键文字色。
    shortcut: Color,
    /// 行悬停底色。
    hover: Color,
    /// 禁用条目文字色。
    disabled: Color,
    /// 分隔线色。
    separator: Color,
    /// 弹层投影。
    shadow: Shadow,
}

impl MenuColors {
    /// 从主题解析——`new` 与 `bind_theme` 共用这一份。
    fn from_theme(theme: &impl Theme) -> Self {
        Self {
            base: theme.background(),
            bg: theme.surface_input(),
            border: theme.border(),
            text: theme.text_primary(),
            shortcut: theme.text_secondary(),
            hover: theme.surface_variant(),
            disabled: state::disabled_color(theme.text_primary()),
            separator: theme.divider(),
            shadow: theme.shadow_md(),
        }
    }
}

/// 条目行几何（相对菜单矩形；layout 缓存）。
struct RowGeom {
    /// 行矩形（宽度 = 菜单宽，layout 末回填）。
    rect: Rect,
    /// 图标矩形（无图标为 None）。
    icon: Option<Rect>,
}

/// 右键上下文菜单：包裹注册区域，区域内右键在光标处弹出。
pub struct ContextMenu {
    child: Node,
    entries: Vec<MenuEntry>,
    /// 菜单锚点（右键时光标位置；None = 未展开）。
    anchor: Option<Point>,
    /// 键盘/鼠标高亮条目下标（None = 无高亮）。
    highlight: Option<usize>,
    /// 菜单尺寸（layout 测量缓存）。
    menu_size: Size,
    /// 条目行几何（layout 缓存；与 entries 一一对应，分隔线也占位）。
    rows: Vec<RowGeom>,
    colors: MenuColors,
    theme_binding: Option<ThemeBinding>,
    /// 行高（主题 control_height）。
    row_height: f32,
    /// 菜单水平内边距。
    pad_x: f32,
    /// 字号。
    font_size: u16,
    /// 图标边长。
    icon_size: f32,
    /// 图标与文字间距。
    icon_gap: f32,
    /// 条目内容与快捷键之间的最小留白。
    shortcut_gap: f32,
    /// 圆角。
    radius: f32,
}

impl ContextMenu {
    /// 创建右键菜单（默认浅色主题）。
    pub fn new(child: impl Widget + 'static) -> Self {
        Self::themed(&LightTheme, child)
    }

    /// 使用指定主题创建。
    pub fn themed(theme: &impl Theme, child: impl Widget + 'static) -> Self {
        Self {
            child: Box::new(child),
            entries: Vec::new(),
            anchor: None,
            highlight: None,
            menu_size: Size::ZERO,
            rows: Vec::new(),
            colors: MenuColors::from_theme(theme),
            theme_binding: None,
            row_height: theme.control_height(),
            pad_x: theme.spacing_md(),
            font_size: theme.font_size_body(),
            icon_size: theme.icon_size(),
            icon_gap: theme.spacing_xs(),
            shortcut_gap: theme.spacing_xl(),
            radius: theme.radius_sm(),
        }
    }

    /// 追加一个条目。
    pub fn item(mut self, item: MenuItem) -> Self {
        self.entries.push(MenuEntry::Item(item));
        self
    }

    /// 追加一条分隔线（不参与 hover / 命中 / 键盘导航）。
    pub fn separator(mut self) -> Self {
        self.entries.push(MenuEntry::Separator);
        self
    }

    /// 绑定主题：每帧重取随主题流动的颜色（形状与 Dropdown 一致）。
    pub fn bind_theme<S: 'static, T: Theme + 'static>(
        mut self,
        f: impl Fn(&S) -> T + 'static,
    ) -> Self {
        self.theme_binding = Some(Box::new(move |state: &dyn Any| {
            let state = state
                .downcast_ref::<S>()
                .expect("ContextMenu 主题绑定的状态类型不匹配");
            MenuColors::from_theme(&f(state))
        }));
        self
    }

    /// 是否有可点条目（无条目或全分隔线时不弹出）。
    fn has_actionable(&self) -> bool {
        self.entries.iter().any(|e| matches!(e, MenuEntry::Item(_)))
    }

    /// 条目是否禁用（分隔线按禁用处理——不响应）。
    fn entry_disabled(&self, index: usize) -> bool {
        match self.entries.get(index) {
            Some(MenuEntry::Item(item)) => item.disabled,
            _ => true,
        }
    }

    /// 位置命中条目下标（菜单相对坐标；None = 未命中或命中分隔线）。
    fn row_at(&self, rel: Point) -> Option<usize> {
        self.rows
            .iter()
            .enumerate()
            .find(|(i, r)| r.rect.contains(rel) && !self.entry_disabled(*i))
            .map(|(i, _)| i)
    }

    /// 展开菜单（锚点 = 光标）。
    fn open_at(&mut self, pos: Point) {
        self.anchor = Some(pos);
        self.highlight = None;
    }

    /// 收起菜单。
    fn collapse(&mut self) {
        self.anchor = None;
        self.highlight = None;
    }

    /// 触发条目：产消息并收起（仅可点条目）。
    fn activate(&mut self, index: usize, msgs: &mut MsgQueue) {
        if let Some(MenuEntry::Item(item)) = self.entries.get(index)
            && !item.disabled
            && let Some(factory) = &item.on_click
        {
            msgs.push(factory());
        }
        self.collapse();
    }

    /// 移动高亮到相邻可点条目（dir > 0 向下、< 0 向上；跳过禁用与分隔线，环绕）。
    fn move_highlight(&mut self, dir: i32) {
        let n = self.entries.len();
        if n == 0 {
            return;
        }
        let n_i = n as i32;
        let step = if dir >= 0 { 1 } else { n_i - 1 };
        let mut idx = match self.highlight {
            Some(i) => i as i32,
            None if dir >= 0 => -1,
            None => 0,
        };
        for _ in 0..n {
            idx = (idx + step).rem_euclid(n_i);
            let i = idx as usize;
            if matches!(self.entries.get(i), Some(MenuEntry::Item(item)) if !item.disabled) {
                self.highlight = Some(i);
                return;
            }
        }
        self.highlight = None;
    }
}

impl Widget for ContextMenu {
    fn sync(&mut self, state: &dyn Any) {
        if let Some(binding) = &self.theme_binding {
            self.colors = binding(state);
        }
        self.child.sync(state);
    }

    fn animate(&mut self, ctx: &crate::app::AnimationCtx) {
        self.child.animate(ctx);
    }

    fn layout(&mut self, constraints: Constraints, texts: &mut TextBatch) -> Size {
        // 注册区布局照旧（转发 child）。
        let size = self.child.layout(constraints, texts);
        // 菜单几何另测：行内容宽 = 图标? + 文字 + 留白 + 快捷键?。
        self.rows.clear();
        let mut max_w = 0.0f32;
        let mut y = 0.0f32;
        for entry in &self.entries {
            match entry {
                MenuEntry::Separator => {
                    self.rows.push(RowGeom {
                        rect: Rect::from_xywh(0.0, y, 0.0, SEPARATOR_H),
                        icon: None,
                    });
                    y += SEPARATOR_H;
                }
                MenuEntry::Item(item) => {
                    let mut x = self.pad_x;
                    let icon = item.icon.map(|_| {
                        let r = Rect::from_xywh(x, 0.0, self.icon_size, self.icon_size);
                        x += self.icon_size + self.icon_gap;
                        r
                    });
                    let label_w = texts.measure(&item.label, self.font_size);
                    x += label_w;
                    if item.shortcut.is_some() {
                        x += self.shortcut_gap;
                        x += texts.measure(item.shortcut.as_deref().unwrap_or(""), self.font_size);
                    }
                    x += self.pad_x;
                    max_w = max_w.max(x);
                    self.rows.push(RowGeom {
                        rect: Rect::from_xywh(0.0, y, 0.0, self.row_height),
                        icon,
                    });
                    y += self.row_height;
                }
            }
        }
        self.menu_size = Size::new(max_w.max(1.0), y.max(1.0));
        // 行宽回填 = 菜单宽（行命中 / hover 底铺满整行）。
        for row in &mut self.rows {
            row.rect.size.width = self.menu_size.width;
        }
        size
    }

    fn paint(&self, area: Rect, rects: &mut RectBatch, texts: &mut TextBatch) {
        self.child.paint(area, rects, texts);
    }

    fn paint_image(&self, area: Rect, images: &mut crate::render::ImageBatch) {
        self.child.paint_image(area, images);
    }

    fn event(&mut self, event: &Event, area: Rect, msgs: &mut MsgQueue) -> EventResult {
        match event {
            Event::MouseInput {
                button: MouseButton::Right,
                pressed: true,
                position,
            } => {
                // 菜单内右键：无操作（Q3）。
                if let Some(menu) = self.popup_area()
                    && menu.contains(*position)
                {
                    return EventResult::Consumed;
                }
                // 注册区内右键：有可点条目才弹出（已展开时 = 重锚定）。
                if area.contains(*position) && self.has_actionable() {
                    self.open_at(*position);
                    return EventResult::Consumed;
                }
                EventResult::Ignored
            }
            Event::MouseInput {
                button: MouseButton::Left,
                pressed: true,
                position,
            } => {
                if let Some(menu) = self.popup_area() {
                    if menu.contains(*position) {
                        let rel =
                            Point::new(position.x - menu.origin.x, position.y - menu.origin.y);
                        match self.row_at(rel) {
                            Some(i) => {
                                self.activate(i, msgs);
                                return EventResult::Consumed;
                            }
                            None => return EventResult::Consumed, // 分隔线/空白：吞掉不收起
                        }
                    }
                    // 菜单外按下走 dismiss_popup_at（点外收起）；此处不消费。
                }
                self.child.event(event, area, msgs)
            }
            Event::CursorMoved(p) => {
                if let Some(menu) = self.popup_area() {
                    let rel = Point::new(p.x - menu.origin.x, p.y - menu.origin.y);
                    self.highlight = if menu.contains(*p) {
                        self.row_at(rel)
                    } else {
                        None
                    };
                }
                self.child.event(event, area, msgs)
            }
            Event::CursorLeft => {
                self.highlight = None;
                self.child.event(event, area, msgs)
            }
            // 菜单键盘导航（经 dispatch_popup_key 直达；条目是虚拟行不在焦点链）。
            Event::Key {
                key, pressed: true, ..
            } if self.anchor.is_some() => match key {
                Key::Named(NamedKey::ArrowDown) => {
                    self.move_highlight(1);
                    EventResult::Consumed
                }
                Key::Named(NamedKey::ArrowUp) => {
                    self.move_highlight(-1);
                    EventResult::Consumed
                }
                Key::Named(NamedKey::Enter | NamedKey::Space) => match self.highlight.take() {
                    Some(i) => {
                        self.activate(i, msgs);
                        EventResult::Consumed
                    }
                    // 无高亮: 收起（与点外等效），不产消息。
                    None => {
                        self.collapse();
                        EventResult::Consumed
                    }
                },
                Key::Named(NamedKey::Escape) => {
                    self.collapse();
                    EventResult::Consumed
                }
                _ => EventResult::Ignored,
            },
            _ => self.child.event(event, area, msgs),
        }
    }

    fn popup_area(&self) -> Option<Rect> {
        self.anchor
            .map(|a| Rect::from_xywh(a.x, a.y, self.menu_size.width, self.menu_size.height))
    }

    fn paint_popup(&self, area: Rect, rects: &mut RectBatch, texts: &mut TextBatch) {
        let area = area.snap_to_pixels();
        // 投影 → 不透明打底 → 表面 → 边框（与 Dropdown 弹层同构）。
        rects.push_soft_shadow(
            area,
            self.radius,
            self.colors.shadow.offset,
            self.colors.shadow.blur_radius,
            self.colors.shadow.color,
        );
        rects.push_rect(area, self.colors.base, self.radius);
        rects.push_rect(area, self.colors.bg, self.radius);
        rects.push_rounded_border(area, self.colors.border, self.radius, 1.0);

        let px = f32::from(self.font_size);
        for (i, entry) in self.entries.iter().enumerate() {
            let Some(geom) = self.rows.get(i) else {
                continue;
            };
            let row = Rect::new(
                Point::new(
                    area.origin.x + geom.rect.origin.x,
                    area.origin.y + geom.rect.origin.y,
                ),
                Size::new(area.size.width, geom.rect.size.height),
            );
            match entry {
                MenuEntry::Separator => {
                    let y = row.origin.y + (SEPARATOR_H - 1.0) / 2.0;
                    rects.push_rect(
                        Rect::from_xywh(
                            row.origin.x + self.pad_x,
                            y,
                            row.size.width - self.pad_x * 2.0,
                            1.0,
                        ),
                        self.colors.separator,
                        0.0,
                    );
                }
                MenuEntry::Item(item) => {
                    if self.highlight == Some(i) {
                        // 悬停底：水平满宽 + 垂直内缩 2px（对称；inset+translate
                        // 的写法会让右缘多缩 4px——评审发现 2）。
                        rects.push_rect(
                            Rect::from_xywh(
                                row.origin.x,
                                row.origin.y + 2.0,
                                row.size.width,
                                (row.size.height - 4.0).max(0.0),
                            ),
                            self.colors.hover,
                            self.radius,
                        );
                    }
                    let color = if item.disabled {
                        self.colors.disabled
                    } else {
                        self.colors.text
                    };
                    if let (Some(kind), Some(icon_rect)) = (item.icon, geom.icon) {
                        // row 已含 area.origin（绝对坐标），y 不得再加一次 —— 双加会把
                        // 图标推出面板（tabs.rs 2026-09-22 同类事故）。
                        let dst = Rect::new(
                            Point::new(
                                area.origin.x + icon_rect.origin.x,
                                row.origin.y + (row.size.height - self.icon_size) / 2.0,
                            ),
                            icon_rect.size,
                        );
                        texts.push_icon(kind.id(), kind.mask(), MASK_SIZE, dst, color);
                    }
                    let text_x = area.origin.x
                        + geom
                            .icon
                            .map(|r| r.origin.x + r.size.width + self.icon_gap)
                            .unwrap_or(self.pad_x);
                    let baseline = row.origin.y
                        + (row.size.height - texts.line_height(px)) / 2.0
                        + texts.ascent(px);
                    texts.push_text(&item.label, text_x, baseline, self.font_size, color);
                    if let Some(shortcut) = &item.shortcut {
                        let w = texts.measure(shortcut, self.font_size);
                        texts.push_text(
                            shortcut,
                            area.origin.x + row.size.width - self.pad_x - w,
                            baseline,
                            self.font_size,
                            self.colors.shortcut,
                        );
                    }
                }
            }
        }
    }

    fn on_popup_dismiss(&mut self) {
        self.collapse();
    }

    fn focusable(&self) -> bool {
        false
    }

    fn children(&self) -> &[Node] {
        std::slice::from_ref(&self.child)
    }

    fn children_mut(&mut self) -> &mut [Node] {
        std::slice::from_mut(&mut self.child)
    }
}

/// 分隔线行高（上下留白 + 1px 线）。
const SEPARATOR_H: f32 = 9.0;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::widget::Text;

    /// 注册区测试尺寸。
    fn reg_area() -> Rect {
        Rect::from_xywh(10.0, 20.0, 400.0, 300.0)
    }

    fn menu() -> ContextMenu {
        ContextMenu::new(Text::new("body"))
            .item(
                MenuItem::new("复制")
                    .icon(IconKind::Copy)
                    .shortcut("Ctrl+C")
                    .on_click(|| "copy"),
            )
            .separator()
            .item(MenuItem::new("粘贴").disabled(true))
            .item(MenuItem::new("设置").on_click(|| "settings"))
    }

    fn right_press(p: Point) -> Event {
        Event::MouseInput {
            button: MouseButton::Right,
            pressed: true,
            position: p,
        }
    }

    fn key_down(key: Key) -> Event {
        Event::Key {
            key,
            pressed: true,
            shift: false,
            ctrl: false,
            alt: false,
        }
    }

    fn left_press(p: Point) -> Event {
        Event::MouseInput {
            button: MouseButton::Left,
            pressed: true,
            position: p,
        }
    }

    /// layout 一遍让菜单几何缓存就绪。
    fn laid_out(m: &mut ContextMenu) {
        let mut texts = TextBatch::default();
        m.layout(Constraints::loose(Size::new(400.0, 300.0)), &mut texts);
    }

    #[test]
    fn right_click_opens_menu_at_cursor() {
        let mut m = menu();
        laid_out(&mut m);
        assert!(m.popup_area().is_none(), "未右键时无弹层");

        let mut msgs = MsgQueue::new();
        let pos = Point::new(100.0, 80.0);
        let r = m.event(&right_press(pos), reg_area(), &mut msgs);
        assert_eq!(r, EventResult::Consumed);
        let popup = m.popup_area().expect("右键后应展开");
        assert_eq!(popup.origin, pos, "锚点 = 光标");
        assert!(popup.size.width > 0.0 && popup.size.height > 0.0);
    }

    #[test]
    fn right_click_outside_registration_is_ignored() {
        let mut m = menu();
        laid_out(&mut m);
        let mut msgs = MsgQueue::new();
        let r = m.event(&right_press(Point::new(5.0, 5.0)), reg_area(), &mut msgs);
        assert_eq!(r, EventResult::Ignored);
        assert!(m.popup_area().is_none(), "注册区外右键不弹出");
    }

    #[test]
    fn empty_menu_does_not_open() {
        for entries in [
            ContextMenu::new(Text::new("body")),
            ContextMenu::new(Text::new("body")).separator().separator(),
        ] {
            let mut m = entries;
            laid_out(&mut m);
            let mut msgs = MsgQueue::new();
            m.event(&right_press(Point::new(50.0, 50.0)), reg_area(), &mut msgs);
            assert!(m.popup_area().is_none(), "空菜单不得弹出");
        }
    }

    #[test]
    fn item_click_emits_message_and_collapses() {
        let mut m = menu();
        laid_out(&mut m);
        let mut msgs = MsgQueue::new();
        m.event(&right_press(Point::new(100.0, 80.0)), reg_area(), &mut msgs);
        let popup = m.popup_area().unwrap();
        // 第一行（复制）中心。
        let row0 = Point::new(
            popup.origin.x + popup.size.width / 2.0,
            popup.origin.y + m.row_height / 2.0,
        );
        let r = m.event(&left_press(row0), reg_area(), &mut msgs);
        assert_eq!(r, EventResult::Consumed);
        assert_eq!(msgs.len(), 1);
        assert_eq!(*msgs[0].downcast_ref::<&str>().unwrap(), "copy");
        assert!(m.popup_area().is_none(), "触发后收起");
    }

    #[test]
    fn disabled_item_ignores_click_and_hover() {
        let mut m = menu();
        laid_out(&mut m);
        let mut msgs = MsgQueue::new();
        m.event(&right_press(Point::new(100.0, 80.0)), reg_area(), &mut msgs);
        let popup = m.popup_area().unwrap();
        // 第三行（粘贴，禁用）：行 0 = 复制，行 1 = 分隔线(9px)，行 2 = 粘贴。
        let row2 = Point::new(
            popup.origin.x + popup.size.width / 2.0,
            popup.origin.y + m.row_height + SEPARATOR_H + m.row_height / 2.0,
        );
        let r = m.event(&left_press(row2), reg_area(), &mut msgs);
        assert_eq!(r, EventResult::Consumed);
        assert!(msgs.is_empty(), "禁用条目不得产消息");
        assert!(m.popup_area().is_some(), "禁用条目不收起菜单");
        m.event(&Event::CursorMoved(row2), reg_area(), &mut msgs);
        assert_eq!(m.highlight, None, "禁用条目不得高亮");
    }

    #[test]
    fn separator_is_inert() {
        let mut m = menu();
        laid_out(&mut m);
        let mut msgs = MsgQueue::new();
        m.event(&right_press(Point::new(100.0, 80.0)), reg_area(), &mut msgs);
        let popup = m.popup_area().unwrap();
        let sep = Point::new(
            popup.origin.x + popup.size.width / 2.0,
            popup.origin.y + m.row_height + SEPARATOR_H / 2.0,
        );
        let r = m.event(&left_press(sep), reg_area(), &mut msgs);
        assert_eq!(r, EventResult::Consumed);
        assert!(msgs.is_empty(), "分隔线不得产消息");
        assert!(m.popup_area().is_some(), "分隔线不收起菜单");
    }

    #[test]
    fn right_click_inside_open_menu_is_noop() {
        let mut m = menu();
        laid_out(&mut m);
        let mut msgs = MsgQueue::new();
        m.event(&right_press(Point::new(100.0, 80.0)), reg_area(), &mut msgs);
        let popup = m.popup_area().unwrap();
        let r = m.event(&right_press(popup.origin), reg_area(), &mut msgs);
        assert_eq!(r, EventResult::Consumed);
        assert_eq!(
            m.popup_area().unwrap().origin,
            popup.origin,
            "菜单内右键不移动锚点"
        );
    }

    #[test]
    fn right_click_on_registration_reanchors() {
        let mut m = menu();
        laid_out(&mut m);
        let mut msgs = MsgQueue::new();
        m.event(&right_press(Point::new(100.0, 80.0)), reg_area(), &mut msgs);
        // 注册区内另一处右键（须在展开菜单之外）：净效果 = 移动锚点。
        let new_pos = Point::new(350.0, 250.0);
        assert!(
            !m.popup_area().unwrap().contains(new_pos),
            "测试点须在菜单外"
        );
        m.event(&right_press(new_pos), reg_area(), &mut msgs);
        assert_eq!(m.popup_area().unwrap().origin, new_pos);
    }

    #[test]
    fn hover_highlights_actionable_row_only() {
        let mut m = menu();
        laid_out(&mut m);
        let mut msgs = MsgQueue::new();
        m.event(&right_press(Point::new(100.0, 80.0)), reg_area(), &mut msgs);
        let popup = m.popup_area().unwrap();
        let row0 = Point::new(
            popup.origin.x + popup.size.width / 2.0,
            popup.origin.y + m.row_height / 2.0,
        );
        m.event(&Event::CursorMoved(row0), reg_area(), &mut msgs);
        assert_eq!(m.highlight, Some(0), "可点行 hover 高亮");
        // 分隔线不高亮。
        let sep = Point::new(
            popup.origin.x + popup.size.width / 2.0,
            popup.origin.y + m.row_height + SEPARATOR_H / 2.0,
        );
        m.event(&Event::CursorMoved(sep), reg_area(), &mut msgs);
        assert_eq!(m.highlight, None, "分隔线不高亮");
    }

    #[test]
    fn popup_paints_shadow_then_grounded_layers() {
        let mut m = menu();
        laid_out(&mut m);
        let mut msgs = MsgQueue::new();
        m.event(&right_press(Point::new(100.0, 80.0)), reg_area(), &mut msgs);
        let popup = m.popup_area().unwrap();
        let mut rects = RectBatch::default();
        let mut texts = TextBatch::default();
        m.paint_popup(popup, &mut rects, &mut texts);

        let n = crate::render::SOFT_SHADOW_LAYERS as usize;
        let inst = rects.instance_rects();
        assert!(inst.len() > n + 2);
        for r in &inst[..n] {
            assert!(r.size.width > popup.size.width, "阴影层应外扩");
        }
        assert_eq!(inst[n], popup, "打底层满面积且紧随阴影");
        assert_eq!(inst[n + 1], popup, "表面层与打底同几何");
    }

    #[test]
    fn shortcut_right_aligned_label_left() {
        let mut m = menu();
        laid_out(&mut m);
        let mut msgs = MsgQueue::new();
        m.event(&right_press(Point::new(100.0, 80.0)), reg_area(), &mut msgs);
        let popup = m.popup_area().unwrap();
        let mut rects = RectBatch::default();
        let mut texts = TextBatch::default();
        m.paint_popup(popup, &mut rects, &mut texts);

        // 行 0 push 顺序: icon(1) → label「复制」(2 字形) → shortcut "Ctrl+C"(6 字形)。
        let inst = texts.instance_rects();
        assert!(inst.len() >= 9, "行 0 icon + label + shortcut + 其余条目");
        let label_first = inst[1];
        let shortcut_first = inst[3];
        assert!(
            shortcut_first.origin.x > label_first.origin.x + m.icon_size,
            "shortcut 应在 label 右侧: {inst:?}"
        );
        // shortcut 是全菜单最右内容：最大右缘应贴菜单右内边距（字形墨迹盒 ≈ advance）。
        let max_right = inst
            .iter()
            .map(|r| r.origin.x + r.size.width)
            .fold(0.0f32, f32::max);
        let inner_right = popup.origin.x + popup.size.width - m.pad_x;
        assert!(
            (max_right - inner_right).abs() < 2.0,
            "shortcut 应右对齐到 pad_x 内缘: max_right={max_right} inner={inner_right}"
        );
    }

    /// 图标落点必须在行带内（防坐标双加回归：tabs.rs 2026-09-22 同类事故）。
    #[test]
    fn icon_instance_sits_inside_its_row_band() {
        let mut m = menu();
        laid_out(&mut m);
        let mut msgs = MsgQueue::new();
        let anchor = Point::new(100.0, 80.0);
        m.event(&right_press(anchor), reg_area(), &mut msgs);
        let popup = m.popup_area().unwrap();
        let mut rects = RectBatch::default();
        let mut texts = TextBatch::default();
        m.paint_popup(popup, &mut rects, &mut texts);

        // push 顺序中首个实例即复制的图标（行 0）。
        let icon = texts.instance_rects()[0];
        assert!(
            (icon.size.width - m.icon_size).abs() < 0.01,
            "首实例应是图标"
        );
        let expect_y = popup.origin.y + (m.row_height - m.icon_size) / 2.0;
        assert!(
            (icon.origin.y - expect_y).abs() < 1.0,
            "图标应在行带内: 实际 y={} 期望 {}",
            icon.origin.y,
            expect_y
        );
    }

    #[test]
    fn keyboard_arrow_navigation_skips_disabled_and_separators() {
        let mut m = menu();
        laid_out(&mut m);
        let mut msgs = MsgQueue::new();
        m.event(&right_press(Point::new(100.0, 80.0)), reg_area(), &mut msgs);
        assert_eq!(m.highlight, None, "弹出时无高亮（Q4）");

        // ↓: 第一个可点条目（复制 = 0）。
        m.event(
            &key_down(Key::Named(NamedKey::ArrowDown)),
            reg_area(),
            &mut msgs,
        );
        assert_eq!(m.highlight, Some(0));
        // ↓: 跳过分隔线(1) 与禁用(2)，落到设置(3)。
        m.event(
            &key_down(Key::Named(NamedKey::ArrowDown)),
            reg_area(),
            &mut msgs,
        );
        assert_eq!(m.highlight, Some(3));
        // ↓: 环绕回复制。
        m.event(
            &key_down(Key::Named(NamedKey::ArrowDown)),
            reg_area(),
            &mut msgs,
        );
        assert_eq!(m.highlight, Some(0));
        // ↑: 环绕到设置。
        m.event(
            &key_down(Key::Named(NamedKey::ArrowUp)),
            reg_area(),
            &mut msgs,
        );
        assert_eq!(m.highlight, Some(3));
    }

    #[test]
    fn enter_activates_highlighted_item_and_collapses() {
        let mut m = menu();
        laid_out(&mut m);
        let mut msgs = MsgQueue::new();
        m.event(&right_press(Point::new(100.0, 80.0)), reg_area(), &mut msgs);
        m.event(
            &key_down(Key::Named(NamedKey::ArrowDown)),
            reg_area(),
            &mut msgs,
        );
        m.event(
            &key_down(Key::Named(NamedKey::Enter)),
            reg_area(),
            &mut msgs,
        );
        assert_eq!(msgs.len(), 1);
        assert_eq!(*msgs[0].downcast_ref::<&str>().unwrap(), "copy");
        assert!(m.popup_area().is_none(), "触发后收起");
    }

    #[test]
    fn escape_collapses_without_msg() {
        let mut m = menu();
        laid_out(&mut m);
        let mut msgs = MsgQueue::new();
        m.event(&right_press(Point::new(100.0, 80.0)), reg_area(), &mut msgs);
        let r = m.event(
            &key_down(Key::Named(NamedKey::Escape)),
            reg_area(),
            &mut msgs,
        );
        assert_eq!(r, EventResult::Consumed);
        assert!(msgs.is_empty());
        assert!(m.popup_area().is_none());
    }

    #[test]
    fn enter_without_highlight_collapses_silently() {
        let mut m = menu();
        laid_out(&mut m);
        let mut msgs = MsgQueue::new();
        m.event(&right_press(Point::new(100.0, 80.0)), reg_area(), &mut msgs);
        m.event(
            &key_down(Key::Named(NamedKey::Enter)),
            reg_area(),
            &mut msgs,
        );
        assert!(msgs.is_empty(), "无高亮 Enter 不得产消息");
        assert!(m.popup_area().is_none());
    }

    /// 评审发现 2 回归锁：悬停底 = 水平满宽 + 垂直内缩 2px，左右对称
    /// （inset+translate 写法会让右缘多缩 4px）。
    #[test]
    fn hover_fill_is_symmetric_full_width() {
        let mut m = menu();
        laid_out(&mut m);
        let mut msgs = MsgQueue::new();
        m.event(&right_press(Point::new(100.0, 80.0)), reg_area(), &mut msgs);
        let popup = m.popup_area().unwrap();
        let row0 = Point::new(
            popup.origin.x + popup.size.width / 2.0,
            popup.origin.y + m.row_height / 2.0,
        );
        m.event(&Event::CursorMoved(row0), reg_area(), &mut msgs);
        let mut rects = RectBatch::default();
        let mut texts = TextBatch::default();
        m.paint_popup(popup, &mut rects, &mut texts);

        let hover = crate::render::LinearRgba::from(m.colors.hover);
        let fill = rects
            .instance_rects()
            .into_iter()
            .zip(rects.instance_colors())
            .find(|(_, c)| *c == [hover.r, hover.g, hover.b, hover.a])
            .map(|(r, _)| r)
            .expect("悬停行应有 hover 底");
        assert_eq!(fill.origin.x, popup.origin.x, "hover 底左缘平齐");
        assert_eq!(fill.size.width, popup.size.width, "hover 底满宽");
        assert!(
            (fill.origin.y - (popup.origin.y + 2.0)).abs() < 0.01,
            "上内缩 2"
        );
        assert!(
            (fill.size.height - (m.row_height - 4.0)).abs() < 0.01,
            "下内缩 2（总高 -4）"
        );
    }
}
