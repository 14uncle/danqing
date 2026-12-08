//! @author 十四叔
//! @date 2026/07/18

//! 滚动容器:允许子组件在垂直/水平方向上滚动。
//!
//! `Scrollable` 负责维护滚动偏移、视口裁剪与滚轮事件;
//! 子组件只需报告自然内容尺寸。

use std::cell::Cell;

use crate::event::{Event, MouseButton};
use crate::render::{RectBatch, TextBatch};
use crate::widget::{EventResult, MsgQueue, Node, Widget};
use crate::{Color, Constraints, LightTheme, Point, Rect, Size, Theme};

/// 滚动方向。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScrollAxis {
    /// 仅垂直滚动。
    Vertical,
    /// 仅水平滚动。
    Horizontal,
    /// 双向滚动。
    Both,
}

/// 子组件在滚动轴上允许的最大尺寸。
///
/// 用有限大值代替 `f32::INFINITY`,避免 Flow 等布局算法在分配 Fill 权重时溢出。
const MAX_CONTENT_SIZE: f32 = 1_000_000.0;

/// 可见性区间绑定闭包: 每帧从应用状态读取 (revision, top, height)。
///
/// 语义见 [`Scrollable::bind_visible`]。
type VisibleBinding = Box<dyn Fn(&dyn std::any::Any) -> (u64, f32, f32)>;

/// 跟随底部绑定闭包: 每帧从应用状态读取 revision。
type FollowBinding = Box<dyn Fn(&dyn std::any::Any) -> u64>;

/// 主题绑定：每帧从应用状态产出随主题流动的颜色。
type ThemeBinding = Box<dyn Fn(&dyn std::any::Any) -> ScrollableColors>;

/// 随主题流动的滚动条颜色子集 (构建后仍可经 [`Scrollable::bind_theme`] 每帧刷新)。
///
/// **为什么需要它**: 视图树只在启动时构建一次 (`danqing/src/window/mod.rs` 的
/// `let tree = app.view();`, 之后整棵交给 Handler 不再重建), 所以 `themed(&theme)`
/// 烘进去的颜色不会跟随运行时切主题。`Scrollable` 的滚动条主题色**没有任何每帧通路**。
///
/// 形状与 [`crate::widget::TitleBar::bind_theme`] 一致 —— 后续组件要补时请沿用。
#[derive(Debug, Clone, Copy, PartialEq)]
struct ScrollableColors {
    track_color: Color,
    thumb_color: Color,
    outline_bg: Color,
    outline_hover_bg: Color,
    outline_text: Color,
    outline_accent: Color,
}

impl ScrollableColors {
    /// 从主题解析 —— `themed` 与 `bind_theme` **共用这一份**, 免得两处各写一套口径。
    fn from_theme(theme: &impl Theme) -> Self {
        Self {
            track_color: theme.divider(),
            thumb_color: theme.text_secondary(),
            outline_bg: theme.surface(),
            outline_hover_bg: theme.surface_variant(),
            outline_text: theme.text_secondary(),
            outline_accent: theme.accent(),
        }
    }
}

/// 滚动容器。
pub struct Scrollable {
    child: Node,
    axis: ScrollAxis,
    scroll_offset: Point,
    scroll_speed: f32,
    child_size: Size,
    viewport_size: Size,
    /// 滚动条轨道颜色。
    track_color: Color,
    /// 滚动条滑块颜色。
    thumb_color: Color,
    /// 滚动条宽度。
    track_width: f32,
    /// 滑块圆角半径。
    thumb_radius: f32,
    /// 自身绝对矩形,在 paint 阶段缓存,供 hit_area 使用。
    area: Cell<Rect>,
    /// 可见性区间绑定 (键盘选中跟随等)。
    visible_binding: Option<VisibleBinding>,
    /// 主题绑定 (每帧刷新随主题流动的颜色; 见 [`Scrollable::bind_theme`])。
    theme_binding: Option<ThemeBinding>,
    /// 已应用的绑定 revision; 仅在 revision 变化时纠偏, 滚轮自由。
    applied_rev: u64,
    /// 跟随底部绑定闭包：每帧读取 revision (如聊天消息版本)。
    follow_binding: Option<FollowBinding>,
    /// 已应用的跟随 revision; 仅在变化时吸附。
    follow_rev: u64,
    /// 本帧是否需要吸附到底部（在 layout 拿到内容高度后执行）。
    follow_pending: bool,
    /// 贴底钉（初始钉上）：用户滚离底部即解钉，滚回底部再钉上；
    /// 只有钉着时 revision 变化才吸底（长回答上滚不得被拽回）。
    follow_pinned: bool,
    /// 滚动条 hover 态（交互反馈硬规则：可悬停元素必须有可见反馈）——
    /// 悬停在滚动条条带内时滑块加深、轨道加宽。
    scrollbar_hover: Cell<bool>,
    /// 滑块拖动中（按下滑块/轨道后跟随指针，2026-12-08 条 4）。
    dragging_thumb: bool,
    /// 拖动轴：true = 垂直，false = 水平。
    drag_vertical: bool,
    /// 按下点相对滑块起点的偏移（拖动跟随，避免滑块跳到指针下）。
    drag_grab: f32,
    /// 右侧大纲开关（条 9，产品侧 `.outline()` 打开）。
    outline: bool,
    /// 本帧是否已为大纲让出右侧宽度（layout 回填；短内容/内容变化帧为 false）。
    outline_reserved: bool,
    /// 大纲条目字号。
    outline_px: u16,
    /// 大纲面板圆角。
    outline_radius: f32,
    /// 大纲面板底色 / 悬停条底色 / 文字色 / 当前条目强调色。
    outline_bg: Color,
    outline_hover_bg: Color,
    outline_text: Color,
    outline_accent: Color,
    /// 悬停的大纲条目下标。
    outline_hover: Cell<Option<usize>>,
}

impl Scrollable {
    /// 创建滚动容器,默认垂直滚动,使用默认浅色主题。
    pub fn new(child: impl Widget + 'static) -> Self {
        Self::themed(&LightTheme, child)
    }

    /// 使用指定主题创建滚动容器。
    pub fn themed(theme: &impl Theme, child: impl Widget + 'static) -> Self {
        let colors = ScrollableColors::from_theme(theme);
        Self {
            child: Box::new(child),
            axis: ScrollAxis::Vertical,
            scroll_offset: Point::ZERO,
            scroll_speed: 40.0,
            child_size: Size::ZERO,
            viewport_size: Size::ZERO,
            track_color: colors.track_color,
            thumb_color: colors.thumb_color,
            track_width: theme.spacing_xs(),
            thumb_radius: theme.radius_sm(),
            area: Cell::new(Rect::default()),
            visible_binding: None,
            theme_binding: None,
            applied_rev: 0,
            follow_binding: None,
            follow_rev: 0,
            follow_pending: false,
            follow_pinned: true,
            scrollbar_hover: Cell::new(false),
            dragging_thumb: false,
            drag_vertical: true,
            drag_grab: 0.0,
            outline: false,
            outline_reserved: false,
            outline_px: theme.font_size_small(),
            outline_radius: theme.radius_md(),
            outline_bg: colors.outline_bg,
            outline_hover_bg: colors.outline_hover_bg,
            outline_text: colors.outline_text,
            outline_accent: colors.outline_accent,
            outline_hover: Cell::new(None),
        }
    }

    /// 绑定主题：每帧从应用状态重取主题, 刷新滚动条轨道色与滑块色;
    /// 其余规格 (滚动条宽度、滑块圆角) 保持构建时的值。
    ///
    /// **构建态的颜色不会跟随运行时切主题** —— 视图树只建一次。产品侧若要支持
    /// 明暗切换, 必须挂上这个绑定。形状与 [`crate::widget::TitleBar::bind_theme`] 一致。
    pub fn bind_theme<S: 'static, T: Theme + 'static>(
        mut self,
        f: impl Fn(&S) -> T + 'static,
    ) -> Self {
        self.theme_binding = Some(Box::new(move |state: &dyn std::any::Any| {
            let state = state
                .downcast_ref::<S>()
                .expect("Scrollable 主题绑定的状态类型不匹配");
            ScrollableColors::from_theme(&f(state))
        }));
        self
    }

    /// 绑定「跟随底部」：revision 变化且**当前贴底**时把纵向偏移吸到底部。
    ///
    /// 贴底跟随语义（2026-12-07 条 16「长回答上滚被拽回」修复）：用户滚离
    /// 底部即解钉——后续 revision 不再拽回；用户自行滚回底部再钉上继续跟随。
    /// 吸附在 **layout 之后**执行——新内容的尺寸只有布局完才知道。
    /// 内容不足一屏时偏移钳为 0。
    ///
    /// 典型用法：聊天正文外层绑定 `app.chat_rev`，新消息到达且用户贴底才跟随。
    pub fn bind_follow_bottom<S: 'static>(mut self, f: impl Fn(&S) -> u64 + 'static) -> Self {
        self.follow_binding = Some(Box::new(move |state: &dyn std::any::Any| {
            f(state
                .downcast_ref::<S>()
                .expect("Scrollable 跟随底部绑定的状态类型不匹配"))
        }));
        self
    }

    /// 开启右侧大纲导航（2026-12-08 条 9）。
    ///
    /// 子组件经 [`Widget::anchors`] 给出条目（如 Markdown 标题）；内容有
    /// ≥2 个锚点且超出视口时，右缘浮动绘制条目列表：常态次级色、悬停与
    /// 当前条目 accent 高亮，点击滚动定位。特性落在框架，产品只开关本方法。
    pub fn outline(mut self) -> Self {
        self.outline = true;
        self
    }

    /// 设置滚动方向。
    pub fn axis(mut self, axis: ScrollAxis) -> Self {
        self.axis = axis;
        self
    }

    /// 设置滚轮每次滚动的逻辑像素数。
    pub fn scroll_speed(mut self, speed: f32) -> Self {
        self.scroll_speed = speed;
        self
    }

    /// 当前滚动偏移。
    pub fn scroll_offset(&self) -> Point {
        self.scroll_offset
    }

    /// 绑定「保持可见」区间: 每帧 `sync` 时经闭包读取 `(revision, top, height)`
    /// (内容坐标), revision 变化时调整滚动偏移使该区间落入视口。
    ///
    /// 典型用法: 键盘选中行跟随 —— 应用把选中行的 revision / y / 行高
    /// 放进状态, 选中变化 (revision 递增) 时容器把该行滚入视口。
    /// revision 不变则不纠偏: 滚轮滚远后不会被每帧绑回, 滚轮自由。
    ///
    /// 仅对纵向滚动生效 (纠偏只调 y 轴); 请勿用于 Horizontal / Both 容器。
    ///
    /// 状态类型 `S` 须与 [`App`](crate::App) 实现者一致。
    pub fn bind_visible<S: 'static>(mut self, f: impl Fn(&S) -> (u64, f32, f32) + 'static) -> Self {
        self.visible_binding = Some(Box::new(move |state: &dyn std::any::Any| {
            let state = state
                .downcast_ref::<S>()
                .expect("Scrollable::bind_visible 绑定的状态类型不匹配");
            f(state)
        }));
        self
    }

    /// 调整偏移使纵向区间 [top, top+height] 落入视口 (最小纠偏)。
    fn ensure_visible(&mut self, top: f32, height: f32) {
        let bottom = top + height;
        let view_bottom = self.scroll_offset.y + self.viewport_size.height;
        if top < self.scroll_offset.y {
            self.scroll_offset.y = top;
        } else if bottom > view_bottom {
            self.scroll_offset.y = bottom - self.viewport_size.height;
        }
        self.clamp_offset();
    }

    fn max_offset(&self) -> Point {
        Point::new(
            (self.child_size.width - self.viewport_size.width).max(0.0),
            (self.child_size.height - self.viewport_size.height).max(0.0),
        )
    }

    fn clamp_offset(&mut self) {
        let max = self.max_offset();
        self.scroll_offset.x = self.scroll_offset.x.clamp(0.0, max.x);
        self.scroll_offset.y = self.scroll_offset.y.clamp(0.0, max.y);
    }

    /// 交给子组件的矩形: 原点「视口原点 − 滚动偏移」, 尺寸取内容尺寸。
    ///
    /// **`paint` / `paint_image` / `event` 三处必须走这一个函数** —— 子组件在 paint
    /// 里缓存这个矩形、在 event 里拿它做命中判定 (`Button`/`Switch`/`Dropdown` 都
    /// 写 `area.contains(pos)`), 三处一旦不同源就会「滚过去点不中」。
    ///
    /// 事件坐标因此**保持屏幕坐标, 不做任何变换**: 屏幕点落在这个被上移了偏移的
    /// 矩形里, 恰好等价于内容坐标下压中的那条像素。若改成传内容坐标系的
    /// `(0, 0, child_size)`, 视口原点不为零时 (showcase 表单页 origin.x ≈ 250) 整个
    /// 容器会瞬间失去全部交互。
    ///
    /// 2026-09-12 修此 bug 时前后两版写法都错过, 全过程记在 `tasks/todo-dropdown.md`
    /// T6 —— 抽成函数就是为了让「逐字一致」成为函数级保证, 而不是注释级约定。
    fn child_area(&self, area: Rect) -> Rect {
        Rect::new(
            Point::new(
                area.origin.x - self.scroll_offset.x,
                area.origin.y - self.scroll_offset.y,
            ),
            self.child_size,
        )
    }

    fn handle_wheel(&mut self, delta: (f32, f32)) {
        match self.axis {
            ScrollAxis::Vertical => {
                self.scroll_offset.y -= delta.1 * self.scroll_speed;
            }
            ScrollAxis::Horizontal => {
                self.scroll_offset.x -= delta.0 * self.scroll_speed;
            }
            ScrollAxis::Both => {
                if delta.1 != 0.0 {
                    self.scroll_offset.y -= delta.1 * self.scroll_speed;
                } else if delta.0 != 0.0 {
                    self.scroll_offset.x -= delta.0 * self.scroll_speed;
                }
            }
        }
        self.clamp_offset();
        // 贴底跟随：滚离底部解钉、滚回底部再钉上（见 `bind_follow_bottom`）。
        self.follow_pinned = self.scroll_offset.y >= self.max_offset().y - 0.5;
    }

    /// 垂直滚动条轨道矩形（内容超高才有；宽由调用者给——hit 用基础宽、
    /// hover 绘制用加宽）。
    fn v_track(&self, area: Rect, width: f32) -> Option<Rect> {
        (self.child_size.height > self.viewport_size.height).then(|| {
            Rect::from_xywh(
                area.origin.x + area.size.width - width,
                area.origin.y,
                width,
                area.size.height,
            )
        })
    }

    /// 水平滚动条轨道矩形（内容超宽才有）。
    fn h_track(&self, area: Rect, width: f32) -> Option<Rect> {
        (self.child_size.width > self.viewport_size.width).then(|| {
            Rect::from_xywh(
                area.origin.x,
                area.origin.y + area.size.height - width,
                area.size.width,
                width,
            )
        })
    }

    /// 滚动条条带命中（与 [`Self::draw_scrollbar`] 同几何单源；hover 开关）。
    fn scrollbar_hit(&self, area: Rect, p: Point) -> bool {
        let w = self.track_width;
        self.v_track(area, w).is_some_and(|r| r.contains(p))
            || self.h_track(area, w).is_some_and(|r| r.contains(p))
    }

    /// 垂直滑块矩形（绘制 / hover / 拖动 / 点击共用同一几何）。
    fn v_thumb_rect(&self, area: Rect) -> Option<Rect> {
        let track = self.v_track(area, self.track_width)?;
        let ratio = self.viewport_size.height / self.child_size.height;
        let h = (self.viewport_size.height * ratio).max(self.track_width);
        let travel = (self.viewport_size.height - h).max(0.0);
        let max_off = self.max_offset().y;
        let top = if max_off > 0.0 {
            (self.scroll_offset.y / max_off).clamp(0.0, 1.0) * travel
        } else {
            0.0
        };
        Some(Rect::from_xywh(
            track.origin.x,
            area.origin.y + top,
            track.size.width,
            h,
        ))
    }

    /// 水平滑块矩形。
    fn h_thumb_rect(&self, area: Rect) -> Option<Rect> {
        let track = self.h_track(area, self.track_width)?;
        let ratio = self.viewport_size.width / self.child_size.width;
        let w = (self.viewport_size.width * ratio).max(self.track_width);
        let travel = (self.viewport_size.width - w).max(0.0);
        let max_off = self.max_offset().x;
        let left = if max_off > 0.0 {
            (self.scroll_offset.x / max_off).clamp(0.0, 1.0) * travel
        } else {
            0.0
        };
        Some(Rect::from_xywh(
            area.origin.x + left,
            track.origin.y,
            w,
            track.size.height,
        ))
    }

    /// 大纲面板几何：(面板矩形, 显示条目数)。未开启 / 锚点不足 / 内容
    /// 未超视口 / 视口过窄 → None。
    fn outline_geometry(&self, area: Rect) -> Option<(Rect, usize)> {
        // 只在 layout 已让出右侧宽度的帧出面板（review D1）：短内容不缩宽，
        // 内容变化帧不出面板——面板与正文永不重叠。
        if !self.outline || !self.outline_reserved {
            return None;
        }
        let n = self.child.anchors().len();
        if n < 2 {
            return None;
        }
        let row_h = self.outline_row_h();
        let panel_w = (area.size.width * 0.30).clamp(150.0, 260.0);
        if area.size.width < panel_w + 160.0 {
            return None;
        }
        // 面板上下各留 12/20px：可用高扣掉 44px，底缘不越出视口（review O4）。
        let max_rows = (((area.size.height - 44.0) / row_h).floor() as usize).max(1);
        let rows = n.min(max_rows);
        let panel_h = rows as f32 * row_h + 20.0;
        let x = area.origin.x + area.size.width - self.track_width - 14.0 - panel_w;
        let y = area.origin.y + 12.0 + ((area.size.height - 24.0 - panel_h) * 0.5).max(0.0);
        Some((Rect::from_xywh(x, y, panel_w, panel_h), rows))
    }

    fn outline_row_h(&self) -> f32 {
        f32::from(self.outline_px) + 12.0
    }

    /// 大纲条目命中（面板内第几条）。
    fn outline_entry_at(&self, area: Rect, p: Point) -> Option<usize> {
        let (panel, rows) = self.outline_geometry(area)?;
        if !panel.contains(p) {
            return None;
        }
        let idx = ((p.y - panel.origin.y - 10.0) / self.outline_row_h()).floor();
        if idx < 0.0 {
            return None;
        }
        let idx = idx as usize;
        (idx < rows).then_some(idx)
    }

    /// 指针按下：滚动条（含轨道点击）与大纲优先于子件。
    fn begin_pointer(&mut self, area: Rect, p: Point) -> Option<EventResult> {
        if !area.contains(p) {
            return None;
        }
        if let Some(track) = self.v_track(area, self.track_width)
            && track.contains(p)
        {
            let thumb = self.v_thumb_rect(area).unwrap_or(track);
            self.drag_vertical = true;
            self.dragging_thumb = true;
            if thumb.contains(p) {
                self.drag_grab = p.y - thumb.origin.y;
            } else {
                // 轨道点击：滑块中心跳到指针，随后可继续拖。
                self.drag_grab = thumb.size.height * 0.5;
                self.drag_to(area, p);
            }
            return Some(EventResult::Consumed);
        }
        if let Some(track) = self.h_track(area, self.track_width)
            && track.contains(p)
        {
            let thumb = self.h_thumb_rect(area).unwrap_or(track);
            self.drag_vertical = false;
            self.dragging_thumb = true;
            if thumb.contains(p) {
                self.drag_grab = p.x - thumb.origin.x;
            } else {
                self.drag_grab = thumb.size.width * 0.5;
                self.drag_to(area, p);
            }
            return Some(EventResult::Consumed);
        }
        if let Some(idx) = self.outline_entry_at(area, p) {
            let anchors = self.child.anchors();
            if let Some((_, y)) = anchors.get(idx) {
                self.scroll_offset.y = y.clamp(0.0, self.max_offset().y);
                self.follow_pinned = false;
                self.clamp_offset();
            }
            return Some(EventResult::Consumed);
        }
        None
    }

    /// 拖动滑块：指针位置 → 滚动偏移（贴底即重新钉上）。
    fn drag_to(&mut self, area: Rect, p: Point) {
        if self.drag_vertical {
            if self.v_track(area, self.track_width).is_none() {
                return;
            }
            let ratio = self.viewport_size.height / self.child_size.height;
            let thumb_h = (self.viewport_size.height * ratio).max(self.track_width);
            let travel = (self.viewport_size.height - thumb_h).max(0.0);
            if travel <= 0.0 {
                return;
            }
            let top = (p.y - area.origin.y - self.drag_grab).clamp(0.0, travel);
            self.scroll_offset.y = (top / travel) * self.max_offset().y;
        } else {
            if self.h_track(area, self.track_width).is_none() {
                return;
            }
            let ratio = self.viewport_size.width / self.child_size.width;
            let thumb_w = (self.viewport_size.width * ratio).max(self.track_width);
            let travel = (self.viewport_size.width - thumb_w).max(0.0);
            if travel <= 0.0 {
                return;
            }
            let left = (p.x - area.origin.x - self.drag_grab).clamp(0.0, travel);
            self.scroll_offset.x = (left / travel) * self.max_offset().x;
        }
        self.clamp_offset();
        self.follow_pinned = self.scroll_offset.y >= self.max_offset().y - 0.5;
    }

    /// 大纲面板绘制（覆盖在内容与滚动条之上，右侧浮动）。
    fn draw_outline(&self, area: Rect, rects: &mut RectBatch, texts: &mut TextBatch) {
        let Some((panel, rows)) = self.outline_geometry(area) else {
            return;
        };
        let anchors = self.child.anchors();
        rects.push_rect(panel, self.outline_bg, self.outline_radius);
        texts.push_clip(panel);
        let row_h = self.outline_row_h();
        let hover = self.outline_hover.get();
        let current = anchors
            .iter()
            .rposition(|(_, y)| *y <= self.scroll_offset.y + 1.0);
        let px = self.outline_px;
        let ascent = texts.ascent(f32::from(px));
        for (i, anchor) in anchors.iter().enumerate().take(rows) {
            let top = panel.origin.y + 10.0 + i as f32 * row_h;
            if hover == Some(i) {
                rects.push_rect(
                    Rect::from_xywh(
                        panel.origin.x + 4.0,
                        top,
                        (panel.size.width - 8.0).max(0.0),
                        row_h,
                    ),
                    self.outline_hover_bg,
                    4.0,
                );
            }
            if current == Some(i) {
                // 当前条目左侧 accent 竖条（滚动位置反馈）。
                rects.push_rect(
                    Rect::from_xywh(panel.origin.x + 6.0, top + 4.0, 2.0, (row_h - 8.0).max(1.0)),
                    self.outline_accent,
                    1.0,
                );
            }
            let color = if hover == Some(i) || current == Some(i) {
                self.outline_accent
            } else {
                self.outline_text
            };
            let mut label = anchor.0.clone();
            let max_w = (panel.size.width - 26.0).max(1.0);
            while !label.is_empty() && texts.measure(&label, px) > max_w {
                label.pop();
            }
            texts.push_text(
                &label,
                panel.origin.x + 14.0,
                top + (row_h - f32::from(px)) * 0.5 + ascent,
                px,
                color,
            );
        }
        texts.pop_clip();
    }

    /// 滑块绘制色：hover 加深 0.72×（可见反馈）。
    fn thumb_paint_color(&self) -> Color {
        if self.scrollbar_hover.get() {
            let c = self.thumb_color;
            Color::rgba(c.r * 0.72, c.g * 0.72, c.b * 0.72, c.a)
        } else {
            self.thumb_color
        }
    }

    /// 轨道绘制宽：hover 加宽 2px（可见反馈）。
    fn track_paint_width(&self) -> f32 {
        if self.scrollbar_hover.get() {
            self.track_width + 2.0
        } else {
            self.track_width
        }
    }

    fn draw_scrollbar(&self, area: Rect, rects: &mut RectBatch) {
        let track_color = self.track_color;
        let thumb_color = self.thumb_paint_color();
        let track_width = self.track_paint_width();

        // 垂直滚动条
        if let Some(track) = self.v_track(area, track_width) {
            let ratio = self.viewport_size.height / self.child_size.height;
            let thumb_height = (self.viewport_size.height * ratio).max(track_width);
            let max_offset_y = (self.child_size.height - self.viewport_size.height).max(0.0);
            let thumb_offset_y = if max_offset_y > 0.0 {
                (self.scroll_offset.y / max_offset_y) * (self.viewport_size.height - thumb_height)
            } else {
                0.0
            };
            rects.push_rect(track, track_color, 0.0);
            rects.push_rect(
                Rect::from_xywh(
                    track.origin.x,
                    area.origin.y + thumb_offset_y,
                    track_width,
                    thumb_height,
                ),
                thumb_color,
                self.thumb_radius,
            );
        }

        // 水平滚动条
        if let Some(track) = self.h_track(area, track_width) {
            let ratio = self.viewport_size.width / self.child_size.width;
            let thumb_width = (self.viewport_size.width * ratio).max(track_width);
            let max_offset_x = (self.child_size.width - self.viewport_size.width).max(0.0);
            let thumb_offset_x = if max_offset_x > 0.0 {
                (self.scroll_offset.x / max_offset_x) * (self.viewport_size.width - thumb_width)
            } else {
                0.0
            };
            rects.push_rect(track, track_color, 0.0);
            rects.push_rect(
                Rect::from_xywh(
                    area.origin.x + thumb_offset_x,
                    track.origin.y,
                    thumb_width,
                    track_width,
                ),
                thumb_color,
                self.thumb_radius,
            );
        }
    }
}

impl Widget for Scrollable {
    fn sync(&mut self, state: &dyn std::any::Any) {
        if let Some(binding) = &self.theme_binding {
            let c = binding(state);
            self.track_color = c.track_color;
            self.thumb_color = c.thumb_color;
            self.outline_bg = c.outline_bg;
            self.outline_hover_bg = c.outline_hover_bg;
            self.outline_text = c.outline_text;
            self.outline_accent = c.outline_accent;
        }
        self.child.sync(state);
        if let Some(binding) = &self.follow_binding {
            let rev = binding(state);
            if rev != self.follow_rev {
                self.follow_rev = rev;
                self.follow_pending = true;
            }
        }
        if let Some(binding) = &self.visible_binding {
            let (rev, top, height) = binding(state);
            // 视口未就绪 (首帧 sync 在 layout 前, viewport 仍为 ZERO) 时不消费
            // revision: 此时 ensure_visible 算出的偏移会被 clamp 归零, 纠偏无效,
            // 若消费了 rev 该项将永远滚不进视口, 直到下一次 rev 变化。
            if rev != self.applied_rev && self.viewport_size.height > 0.0 {
                self.applied_rev = rev;
                self.ensure_visible(top, height);
            }
        }
    }

    fn animate(&mut self, ctx: &crate::app::AnimationCtx) {
        self.child.animate(ctx);
    }

    fn layout(&mut self, constraints: Constraints, texts: &mut TextBatch) -> Size {
        self.viewport_size = constraints.max();
        // 大纲缩宽（review D1）：只在「内容确实超视口（上一帧高度）且有
        // 锚点」时让出面板宽——短文档不得被永久压窄；内容变化帧 anchors
        // 为空 → 本题全宽，面板也不画（避免面板盖正文一帧）。
        let mut shrink = self.outline
            && self.axis == ScrollAxis::Vertical
            && self.child.anchors().len() >= 2
            && self.child_size.height > self.viewport_size.height + 1.0;
        let mut content_w = self.viewport_size.width;
        if shrink {
            let panel_w = (self.viewport_size.width * 0.30).clamp(150.0, 260.0);
            if self.viewport_size.width >= panel_w + 160.0 {
                content_w = (self.viewport_size.width - panel_w - self.track_width - 14.0).max(1.0);
            } else {
                shrink = false;
            }
        }
        self.child_size = self.child.layout(
            match self.axis {
                ScrollAxis::Vertical => Constraints::loose(Size::new(content_w, MAX_CONTENT_SIZE)),
                ScrollAxis::Horizontal => {
                    Constraints::loose(Size::new(MAX_CONTENT_SIZE, self.viewport_size.height))
                }
                // Both 恢复旧口径（review D2）：内容必须能横向溢出，否则横向
                // 滚动永远失效；大纲只服务纵向滚动。
                ScrollAxis::Both => {
                    Constraints::loose(Size::new(MAX_CONTENT_SIZE, MAX_CONTENT_SIZE))
                }
            },
            texts,
        );
        // 内容缩到一屏内：撤销本帧缩宽，恢复全宽（否则会留一条无面板的窄列）。
        if shrink && self.child_size.height <= self.viewport_size.height + 1.0 {
            self.child_size = self.child.layout(
                Constraints::loose(Size::new(self.viewport_size.width, MAX_CONTENT_SIZE)),
                texts,
            );
            shrink = false;
        }
        self.outline_reserved = shrink && self.child_size.height > self.viewport_size.height + 1.0;
        // 跟随底部：内容高度已定, 此刻吸附才是真正的最底部 (sync 时尺寸还旧)。
        // 只有钉着才吸——用户上滚后新内容到达不得拽回（2026-12-07 条 16）。
        if self.follow_pending {
            self.follow_pending = false;
            if self.follow_pinned {
                self.scroll_offset.y = self.max_offset().y;
            }
        }
        // 子组件可能比视口小;滚动偏移需要重新限幅。
        self.clamp_offset();
        self.area.set(Rect::new(Point::ZERO, self.viewport_size));
        self.viewport_size
    }

    fn paint(&self, area: Rect, rects: &mut RectBatch, texts: &mut TextBatch) {
        self.area.set(area);

        rects.push_clip(area);
        texts.push_clip(area);

        self.child.paint(self.child_area(area), rects, texts);

        texts.pop_clip();
        rects.pop_clip();

        // 绘制滚动条(在裁剪区外,不需要再裁剪)。
        self.draw_scrollbar(area, rects);
        // 右侧大纲（条 9）。
        self.draw_outline(area, rects, texts);
    }

    fn paint_image(&self, area: Rect, images: &mut crate::render::ImageBatch) {
        // 与 paint 一致: 图像同样裁剪到视口, 滚出视口的不进批次
        images.push_clip(area);
        self.child.paint_image(self.child_area(area), images);
        images.pop_clip();
    }

    fn event(&mut self, event: &Event, area: Rect, msgs: &mut MsgQueue) -> EventResult {
        self.area.set(area);
        let inside = match event.position() {
            Some(p) => area.contains(p),
            None => false,
        };

        let child_area = self.child_area(area);

        match event {
            Event::CursorMoved(p) => {
                // hover 反馈开关；**视口外也派发子件**（子件按绝对坐标自判）：
                // 否则从视口内移到视口外（如消息区 → 输入框）子件的 hover
                // 永不解除，编辑钮/图标钮常亮（2026-12-08 review）。
                self.scrollbar_hover.set(self.scrollbar_hit(area, *p));
                self.outline_hover.set(self.outline_entry_at(area, *p));
                // 拖动滑块（条 4）：拖动中指针事件优先，不再下传给子件
                //（否则会误启动文本拖选）。指针移出视口（留 24px 余量）即
                // 结束拖动——抬起事件若落在视口外不会派发到这里，不收尾会
                // 让滑块「粘」在指针上继续滚（2026-12-08 review）。
                if self.dragging_thumb {
                    let margin = 24.0;
                    let within = p.x >= area.origin.x - margin
                        && p.x <= area.origin.x + area.size.width + margin
                        && p.y >= area.origin.y - margin
                        && p.y <= area.origin.y + area.size.height + margin;
                    if within {
                        self.drag_to(area, *p);
                    } else {
                        self.dragging_thumb = false;
                    }
                    return EventResult::Consumed;
                }
                let _ = self.child.event(event, child_area, msgs);
                return EventResult::Ignored;
            }
            Event::CursorLeft => {
                self.scrollbar_hover.set(false);
                self.outline_hover.set(None);
                self.dragging_thumb = false;
                self.child.event(event, child_area, msgs);
                return EventResult::Ignored;
            }
            Event::MouseWheel { delta, .. } if inside => {
                self.handle_wheel(*delta);
                return EventResult::Consumed;
            }
            // 滚动条按下（含轨道点击）/ 大纲条目点击：先于子件处理。
            Event::MouseInput {
                button: MouseButton::Left,
                pressed: true,
                position,
            } => {
                if let Some(result) = self.begin_pointer(area, *position) {
                    return result;
                }
            }
            Event::MouseInput {
                button: MouseButton::Left,
                pressed: false,
                ..
            } if self.dragging_thumb => {
                self.dragging_thumb = false;
                return EventResult::Consumed;
            }
            _ => {}
        }

        if !inside {
            return EventResult::Ignored;
        }

        // 对鼠标按键,只有真正落在子组件内容区(含滚动偏移)才消费;
        // 否则仍视为在视口内点击,消费事件防止冒泡到应用层。
        let child_result = self.child.event(event, child_area, msgs);
        if child_result == EventResult::Consumed {
            child_result
        } else {
            EventResult::Consumed
        }
    }

    fn children(&self) -> &[Node] {
        std::slice::from_ref(&self.child)
    }

    fn children_mut(&mut self) -> &mut [Node] {
        std::slice::from_mut(&mut self.child)
    }

    fn hit_area(&self) -> Option<Rect> {
        Some(self.area.get())
    }
}

#[cfg(test)]
impl Scrollable {
    /// 当前轨道颜色(测试用)。
    pub(crate) fn track_color(&self) -> Color {
        self.track_color
    }

    /// 当前滑块颜色(测试用)。
    pub(crate) fn thumb_color(&self) -> Color {
        self.thumb_color
    }

    /// 当前滚动条宽度(测试用)。
    pub(crate) fn track_width(&self) -> f32 {
        self.track_width
    }

    /// 当前滑块圆角(测试用)。
    pub(crate) fn thumb_radius(&self) -> f32 {
        self.thumb_radius
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Color;
    use crate::event::MouseButton;
    use crate::widget::Box as UiBox;
    use std::cell::RefCell;
    use std::rc::Rc;

    #[test]
    fn scrollable_uses_theme_defaults() {
        let scroll = Scrollable::new(UiBox::new(Color::BLACK).size(50.0, 500.0));
        assert_eq!(scroll.track_color(), LightTheme.divider());
        assert_eq!(scroll.thumb_color(), LightTheme.text_secondary());
        assert_eq!(scroll.track_width(), LightTheme.spacing_xs());
        assert_eq!(scroll.thumb_radius(), LightTheme.radius_sm());
    }

    #[test]
    fn vertical_scroll_clamps_offset() {
        let mut texts = TextBatch::new();
        let mut scroll = Scrollable::new(UiBox::new(Color::BLACK).size(50.0, 500.0));
        scroll.layout(Constraints::tight(Size::new(100.0, 100.0)), &mut texts);
        assert_eq!(scroll.viewport_size, Size::new(100.0, 100.0));
        assert_eq!(scroll.child_size, Size::new(50.0, 500.0));

        // 滚轮向下滚动 1000 像素,应被限幅到 content - viewport = 400。
        scroll.handle_wheel((0.0, -25.0));
        assert!((scroll.scroll_offset.y - 400.0).abs() < f32::EPSILON);

        // 滚轮向上回滚,应回到 0。
        scroll.handle_wheel((0.0, 25.0));
        assert!(scroll.scroll_offset.y.abs() < f32::EPSILON);
    }

    #[test]
    fn wheel_outside_viewport_is_ignored() {
        let mut texts = TextBatch::new();
        let mut scroll = Scrollable::new(UiBox::new(Color::BLACK).size(50.0, 500.0));
        scroll.layout(Constraints::tight(Size::new(100.0, 100.0)), &mut texts);

        let event = Event::MouseWheel {
            delta: (0.0, -5.0),
            position: Point::new(200.0, 200.0),
            shift: false,
            ctrl: false,
            alt: false,
        };
        let result = scroll.event(
            &event,
            Rect::from_xywh(0.0, 0.0, 100.0, 100.0),
            &mut Vec::new(),
        );
        assert_eq!(result, EventResult::Ignored);
        assert!(scroll.scroll_offset.y.abs() < f32::EPSILON);
    }

    /// 交互反馈硬规则（2026-12-07）：滚动条 hover 必须有可见反馈——滑块加深 + 轨道加宽。
    #[test]
    fn scrollbar_hover_darkens_thumb_and_widens_track() {
        let mut texts = TextBatch::new();
        let mut scroll = Scrollable::new(UiBox::new(Color::BLACK).size(50.0, 500.0));
        scroll.layout(Constraints::tight(Size::new(100.0, 100.0)), &mut texts);
        let area = Rect::from_xywh(0.0, 0.0, 100.0, 100.0);
        let idle_thumb = scroll.thumb_paint_color();
        let idle_width = scroll.track_paint_width();

        // 光标落在右侧滚动条条带内 → hover。
        let x = 100.0 - scroll.track_width() * 0.5;
        scroll.event(
            &Event::CursorMoved(Point::new(x, 50.0)),
            area,
            &mut Vec::new(),
        );
        assert!(scroll.scrollbar_hover.get(), "条带内应进入 hover");
        assert_ne!(scroll.thumb_paint_color(), idle_thumb, "hover 滑块应变色");
        assert!(scroll.track_paint_width() > idle_width, "hover 轨道应加宽");

        // 光标离开窗口 → hover 清除回常态。
        scroll.event(&Event::CursorLeft, area, &mut Vec::new());
        assert_eq!(scroll.thumb_paint_color(), idle_thumb);
        assert_eq!(scroll.track_paint_width(), idle_width);
    }

    /// 视口内但不在条带上：不得触发 hover。
    #[test]
    fn scrollbar_hover_only_on_track_strip() {
        let mut texts = TextBatch::new();
        let mut scroll = Scrollable::new(UiBox::new(Color::BLACK).size(50.0, 500.0));
        scroll.layout(Constraints::tight(Size::new(100.0, 100.0)), &mut texts);
        let area = Rect::from_xywh(0.0, 0.0, 100.0, 100.0);
        scroll.event(
            &Event::CursorMoved(Point::new(50.0, 50.0)),
            area,
            &mut Vec::new(),
        );
        assert!(!scroll.scrollbar_hover.get());
    }

    /// 2026-12-08 review：视口外也派发 CursorMoved——否则「从视口内移到
    /// 视口外（输入框等兄弟件）」时子件 hover 永久粘住。
    #[test]
    fn cursor_moved_outside_viewport_still_reaches_child() {
        struct Probe {
            seen: Rc<Cell<usize>>,
        }
        impl Widget for Probe {
            fn layout(&mut self, _c: Constraints, _t: &mut TextBatch) -> Size {
                Size::new(100.0, 1000.0)
            }
            fn paint(&self, _a: Rect, _r: &mut RectBatch, _t: &mut TextBatch) {}
            fn event(&mut self, event: &Event, _a: Rect, _m: &mut MsgQueue) -> EventResult {
                if matches!(event, Event::CursorMoved(_)) {
                    self.seen.set(self.seen.get() + 1);
                }
                EventResult::Ignored
            }
        }
        let seen = Rc::new(Cell::new(0));
        let mut texts = TextBatch::new();
        let mut scroll = Scrollable::new(Probe {
            seen: Rc::clone(&seen),
        });
        scroll.layout(Constraints::tight(Size::new(100.0, 100.0)), &mut texts);
        let viewport = Rect::from_xywh(0.0, 0.0, 100.0, 100.0);
        scroll.event(
            &Event::CursorMoved(Point::new(300.0, 300.0)),
            viewport,
            &mut Vec::new(),
        );
        assert!(seen.get() > 0, "视口外 CursorMoved 必须仍派发子件");
    }

    #[test]
    fn horizontal_axis_uses_x_delta() {
        let mut texts = TextBatch::new();
        let mut scroll = Scrollable::new(UiBox::new(Color::BLACK).size(500.0, 50.0))
            .axis(ScrollAxis::Horizontal);
        scroll.layout(Constraints::tight(Size::new(100.0, 100.0)), &mut texts);
        scroll.handle_wheel((-5.0, 0.0));
        assert!(scroll.scroll_offset.x > 0.0);
        assert!(scroll.scroll_offset.y.abs() < f32::EPSILON);
    }

    #[test]
    fn bind_visible_scrolls_into_view_only_on_revision_change() {
        struct State {
            rev: u64,
            top: f32,
        }
        let mut texts = TextBatch::new();
        let mut scroll = Scrollable::new(UiBox::new(Color::BLACK).size(100.0, 1000.0))
            .bind_visible(|s: &State| (s.rev, s.top, 50.0));
        scroll.layout(Constraints::tight(Size::new(100.0, 100.0)), &mut texts);

        // 初次应用: 目标区间 [800, 850] 在视口 [0, 100] 之下, 纠偏为底对齐。
        scroll.sync(&State { rev: 1, top: 800.0 });
        assert!((scroll.scroll_offset.y - 750.0).abs() < f32::EPSILON);

        // revision 不变: 滚轮滚回顶部后不绑回 (滚轮自由)。
        scroll.handle_wheel((0.0, 25.0));
        scroll.sync(&State { rev: 1, top: 800.0 });
        assert!(scroll.scroll_offset.y.abs() < f32::EPSILON);

        // revision 变化: 新区间 [0, 50] 在当前视口之上, 纠偏为顶对齐。
        scroll.handle_wheel((0.0, -25.0));
        scroll.sync(&State { rev: 2, top: 0.0 });
        assert!(scroll.scroll_offset.y.abs() < f32::EPSILON);
    }

    /// 生命周期是 sync → layout: 首帧 sync 时视口仍为 ZERO, 此时不得消费
    /// revision —— 否则纠偏被 clamp 归零且 rev 已记, 该项永远滚不进视口。
    #[test]
    fn bind_visible_defers_revision_until_viewport_ready() {
        struct State {
            rev: u64,
            top: f32,
        }
        let mut texts = TextBatch::new();
        let mut scroll = Scrollable::new(UiBox::new(Color::BLACK).size(100.0, 1000.0))
            .bind_visible(|s: &State| (s.rev, s.top, 50.0));

        // layout 前 sync: revision 不被消费, 偏移不变 (无可纠偏的视口)。
        scroll.sync(&State { rev: 1, top: 800.0 });
        assert!(scroll.scroll_offset.y.abs() < f32::EPSILON);
        assert_eq!(scroll.applied_rev, 0);

        // layout 后 rev 仍未消费: 下一帧 sync 正常纠偏 (底对齐 750)。
        scroll.layout(Constraints::tight(Size::new(100.0, 100.0)), &mut texts);
        scroll.sync(&State { rev: 1, top: 800.0 });
        assert!((scroll.scroll_offset.y - 750.0).abs() < f32::EPSILON);
        assert_eq!(scroll.applied_rev, 1);
    }

    #[test]
    fn bind_follow_bottom_jumps_on_revision_while_pinned() {
        struct State {
            rev: u64,
        }
        let mut texts = TextBatch::new();
        let mut scroll = Scrollable::new(UiBox::new(Color::BLACK).size(100.0, 1000.0))
            .bind_follow_bottom(|s: &State| s.rev);
        scroll.layout(Constraints::tight(Size::new(100.0, 100.0)), &mut texts);
        assert!(scroll.scroll_offset.y.abs() < f32::EPSILON);

        // revision 变化（贴底钉初始在）: 下一帧 layout 完成后吸到底部 (1000 - 100 = 900)。
        scroll.sync(&State { rev: 1 });
        scroll.layout(Constraints::tight(Size::new(100.0, 100.0)), &mut texts);
        assert!((scroll.scroll_offset.y - 900.0).abs() < f32::EPSILON);

        // 未滚离底部: 新 revision 继续跟随。
        scroll.sync(&State { rev: 2 });
        scroll.layout(Constraints::tight(Size::new(100.0, 100.0)), &mut texts);
        assert!((scroll.scroll_offset.y - 900.0).abs() < f32::EPSILON);
    }

    /// 2026-12-07 条 16 回归锁（「长回答上滚被拽回」）：用户滚离底部即解钉，
    /// 流式新内容到达不得拉回；用户滚回底部再钉上恢复跟随。
    #[test]
    fn follow_bottom_keeps_user_scroll_when_scrolled_up() {
        struct State {
            rev: u64,
        }
        let mut texts = TextBatch::new();
        let mut scroll = Scrollable::new(UiBox::new(Color::BLACK).size(100.0, 1000.0))
            .bind_follow_bottom(|s: &State| s.rev);
        scroll.layout(Constraints::tight(Size::new(100.0, 100.0)), &mut texts);
        scroll.sync(&State { rev: 1 });
        scroll.layout(Constraints::tight(Size::new(100.0, 100.0)), &mut texts);
        assert!((scroll.scroll_offset.y - 900.0).abs() < f32::EPSILON);

        // 用户上滚到顶：解钉。
        scroll.handle_wheel((0.0, 900.0 / 25.0));
        assert!(!scroll.follow_pinned);
        // 流式新 revision 到达：不得拽回。
        scroll.sync(&State { rev: 2 });
        scroll.layout(Constraints::tight(Size::new(100.0, 100.0)), &mut texts);
        assert!(scroll.scroll_offset.y.abs() < f32::EPSILON);

        // 用户滚回底部：重新钉上，恢复跟随。
        scroll.handle_wheel((0.0, -900.0 / 25.0));
        assert!(scroll.follow_pinned);
        scroll.sync(&State { rev: 3 });
        scroll.layout(Constraints::tight(Size::new(100.0, 100.0)), &mut texts);
        assert!((scroll.scroll_offset.y - 900.0).abs() < f32::EPSILON);
    }

    /// 内容不足一屏时跟随底部不得产生负偏移。
    #[test]
    fn bind_follow_bottom_clamps_short_content_to_zero() {
        struct State {
            rev: u64,
        }
        let mut texts = TextBatch::new();
        let mut scroll = Scrollable::new(UiBox::new(Color::BLACK).size(100.0, 50.0))
            .bind_follow_bottom(|s: &State| s.rev);
        scroll.layout(Constraints::tight(Size::new(100.0, 100.0)), &mut texts);
        scroll.sync(&State { rev: 1 });
        scroll.layout(Constraints::tight(Size::new(100.0, 100.0)), &mut texts);
        assert!(scroll.scroll_offset.y.abs() < f32::EPSILON);
    }

    /// 子组件在子坐标系底部推图像; 视口高 100。
    struct BottomImage;
    impl Widget for BottomImage {
        fn layout(&mut self, _c: Constraints, _t: &mut TextBatch) -> Size {
            Size::new(100.0, 1000.0)
        }
        fn paint(&self, _a: Rect, _r: &mut RectBatch, _t: &mut TextBatch) {}
        fn paint_image(&self, area: Rect, images: &mut crate::render::ImageBatch) {
            let data = [255u8; 4];
            images.push_image(
                &data,
                1,
                1,
                Rect::from_xywh(area.origin.x, area.origin.y + 950.0, 40.0, 40.0),
            );
        }
    }

    /// paint 有 push_clip/pop_clip, paint_image 也必须裁剪到视口,
    /// 否则滚出视口的图像仍会被绘制 (clipboard 列表缩略图场景踩实)。
    #[test]
    fn paint_image_clips_to_viewport() {
        let mut texts = TextBatch::new();
        let mut scroll = Scrollable::new(BottomImage);
        scroll.layout(Constraints::tight(Size::new(100.0, 100.0)), &mut texts);
        let viewport = Rect::from_xywh(0.0, 0.0, 100.0, 100.0);

        // 未滚动: 图像在子坐标 950..990, 完全在视口之下 → 应被裁掉
        let mut images = crate::render::ImageBatch::new();
        scroll.paint_image(viewport, &mut images);
        assert_eq!(images.len(), 0, "视口外的图像不应进入批次");

        // 滚动 900: 图像落在视口 y 50..90 → 保留
        scroll.handle_wheel((0.0, -900.0 / 25.0)); // 每单位 25px
        let mut images = crate::render::ImageBatch::new();
        scroll.paint_image(viewport, &mut images);
        assert_eq!(images.len(), 1, "滚入视口的图像应保留");
    }

    /// 探针: 记录子组件在 event 中收到的 (矩形, 事件坐标) 与在 paint 中收到的
    /// 矩形, 并模拟真实子组件的自命中判定 (`area.contains(pos)` —— Button /
    /// Switch / Dropdown 都是这么写的)。
    struct AreaProbe {
        seen: Rc<RefCell<(Option<Rect>, Option<Point>)>>,
        self_hit: Rc<Cell<bool>>,
        paint_area: Rc<Cell<Rect>>,
    }

    impl Widget for AreaProbe {
        fn layout(&mut self, _c: Constraints, _t: &mut TextBatch) -> Size {
            Size::new(100.0, 1000.0)
        }

        fn paint(&self, area: Rect, _r: &mut RectBatch, _t: &mut TextBatch) {
            self.paint_area.set(area);
        }

        fn event(&mut self, event: &Event, area: Rect, _m: &mut MsgQueue) -> EventResult {
            let pos = event.position();
            *self.seen.borrow_mut() = (Some(area), pos);
            let hit = pos.is_some_and(|p| area.contains(p));
            self.self_hit.set(hit);
            if hit {
                EventResult::Consumed
            } else {
                EventResult::Ignored
            }
        }
    }

    /// 回归锁 (2026-09-12): 子组件在 event 中收到的矩形必须与 `paint` 给它的
    /// **逐字一致**, 且事件坐标**保持屏幕坐标不做变换**。
    ///
    /// 三条断言各自锁一个曾经坏过的点:
    /// 1. `area == paint 的 area` —— 子组件拿 paint 缓存的矩形做命中, 两处
    ///    一旦不同源就全盘错位;
    /// 2. 坐标为屏幕坐标 —— 曾把事件坐标改成内容坐标 (加偏移), 与矩形差 2×offset;
    /// 3. 视口**不在原点** —— showcase 表单页视口 origin.x ≈ 250 (侧栏右侧),
    ///    任何把子组件矩形当 `(0,0,child_size)` 的写法在这里当场翻车 (2026-09-12
    ///    真实踩过: 整个表单页交互失灵, 下拉点不开)。
    ///
    /// 这个 bug 的恶毒之处: 视口在原点且未滚动时一切正常, 只有两个条件之一被打破
    /// 才暴露 —— 极易被当成玄学。
    #[test]
    fn child_event_area_matches_paint_area_at_any_viewport_origin() {
        let mut texts = TextBatch::new();
        let seen = Rc::new(RefCell::new((None, None)));
        let self_hit = Rc::new(Cell::new(false));
        let paint_area = Rc::new(Cell::new(Rect::default()));
        let mut scroll = Scrollable::new(AreaProbe {
            seen: Rc::clone(&seen),
            self_hit: Rc::clone(&self_hit),
            paint_area: Rc::clone(&paint_area),
        });
        scroll.layout(Constraints::tight(Size::new(100.0, 100.0)), &mut texts);

        // 视口刻意不在原点 (侧栏右侧的表单页几何)。
        let viewport = Rect::from_xywh(250.0, 40.0, 100.0, 100.0);
        scroll.handle_wheel((0.0, -900.0 / 25.0)); // 每单位 25px → 滚 900
        assert!((scroll.scroll_offset.y - 900.0).abs() < f32::EPSILON);

        // 先取绘制期交给子组件的矩形 (子组件会缓存它做命中判定)。
        let mut rects = RectBatch::new();
        scroll.paint(viewport, &mut rects, &mut texts);
        let painted = paint_area.get();

        // 视口内 (300, 90) 按下 → 内容坐标 y = 90 - (40 - 900) = 950 (子组件高 1000)
        scroll.event(
            &Event::MouseInput {
                button: MouseButton::Left,
                pressed: true,
                position: Point::new(300.0, 90.0),
            },
            viewport,
            &mut Vec::new(),
        );

        let (area, pos) = *seen.borrow();
        let area = area.expect("子组件应收到事件");
        let pos = pos.expect("事件应带坐标");
        assert_eq!(area, painted, "event 的矩形必须与 paint 的逐字一致");
        assert_eq!(pos, Point::new(300.0, 90.0), "事件坐标保持屏幕坐标");
        assert!(
            area.contains(pos),
            "屏幕按下点必须落在该矩形内 (area={area:?}, pos={pos:?})"
        );
        assert!(self_hit.get(), "子组件的自命中判定必须成立");
    }

    /// 大纲测试子件：固定锚点 + 内容高度。
    struct AnchorProbe {
        anchors: Vec<(String, f32)>,
        height: f32,
    }

    impl Widget for AnchorProbe {
        fn sync(&mut self, _: &dyn std::any::Any) {}

        fn layout(&mut self, c: Constraints, _: &mut TextBatch) -> Size {
            c.constrain(Size::new(50.0, self.height))
        }

        fn paint(&self, _: Rect, _: &mut RectBatch, _: &mut TextBatch) {}

        fn event(&mut self, _: &Event, _: Rect, _: &mut MsgQueue) -> EventResult {
            EventResult::Ignored
        }

        fn children(&self) -> &[Node] {
            &[]
        }

        fn children_mut(&mut self) -> &mut [Node] {
            &mut []
        }

        fn anchors(&self) -> Vec<(String, f32)> {
            self.anchors.clone()
        }
    }

    /// 2026-12-08 条 4：按下滑块并拖动 → 偏移跟随；抬起后移动不再滚动。
    #[test]
    fn thumb_drag_scrolls_and_release_stops() {
        let mut scroll = Scrollable::new(UiBox::new(Color::BLACK).size(50.0, 1000.0));
        let area = Rect::from_xywh(0.0, 0.0, 200.0, 100.0);
        let mut texts = TextBatch::new();
        scroll.layout(Constraints::tight(Size::new(200.0, 100.0)), &mut texts);
        let thumb = scroll.v_thumb_rect(area).expect("内容超高应有滑块");
        let start = Point::new(
            thumb.origin.x + thumb.size.width * 0.5,
            thumb.origin.y + thumb.size.height * 0.5,
        );
        let mut msgs = MsgQueue::new();
        assert_eq!(
            scroll.event(
                &Event::MouseInput {
                    button: MouseButton::Left,
                    pressed: true,
                    position: start,
                },
                area,
                &mut msgs
            ),
            EventResult::Consumed
        );
        let moved = Point::new(start.x, start.y + 30.0);
        scroll.event(&Event::CursorMoved(moved), area, &mut msgs);
        let after_drag = scroll.scroll_offset.y;
        assert!(after_drag > 0.0, "拖动应滚动内容");
        scroll.event(
            &Event::MouseInput {
                button: MouseButton::Left,
                pressed: false,
                position: moved,
            },
            area,
            &mut msgs,
        );
        let before = scroll.scroll_offset.y;
        scroll.event(
            &Event::CursorMoved(Point::new(moved.x, moved.y + 20.0)),
            area,
            &mut msgs,
        );
        assert_eq!(scroll.scroll_offset.y, before, "抬起后指针移动不得再滚动");
    }

    /// review（2026-12-08）：拖动中指针移出视口 → 结束拖动（抬起事件在
    /// 视口外派发不到这里，不收尾会让滑块粘住指针继续滚）。
    #[test]
    fn thumb_drag_ends_when_pointer_leaves_viewport() {
        let mut scroll = Scrollable::new(UiBox::new(Color::BLACK).size(50.0, 1000.0));
        let area = Rect::from_xywh(0.0, 0.0, 200.0, 100.0);
        let mut texts = TextBatch::new();
        scroll.layout(Constraints::tight(Size::new(200.0, 100.0)), &mut texts);
        let thumb = scroll.v_thumb_rect(area).expect("内容超高应有滑块");
        let start = Point::new(
            thumb.origin.x + thumb.size.width * 0.5,
            thumb.origin.y + thumb.size.height * 0.5,
        );
        let mut msgs = MsgQueue::new();
        scroll.event(
            &Event::MouseInput {
                button: MouseButton::Left,
                pressed: true,
                position: start,
            },
            area,
            &mut msgs,
        );
        // 拖出视口下缘（远离视口）。
        scroll.event(
            &Event::CursorMoved(Point::new(start.x, 500.0)),
            area,
            &mut msgs,
        );
        let after_leave = scroll.scroll_offset.y;
        // 指针再回到视口：不得继续拖动。
        scroll.event(
            &Event::CursorMoved(Point::new(start.x, 60.0)),
            area,
            &mut msgs,
        );
        assert_eq!(
            scroll.scroll_offset.y, after_leave,
            "移出视口后拖动应结束，回移不得继续滚"
        );
    }

    /// 2026-12-08 条 9：大纲面板绘制并可点击定位到锚点。
    #[test]
    fn outline_click_scrolls_to_anchor() {
        let mut scroll = Scrollable::new(AnchorProbe {
            anchors: vec![
                ("甲".into(), 0.0),
                ("乙".into(), 400.0),
                ("丙".into(), 800.0),
            ],
            height: 1000.0,
        })
        .outline();
        let area = Rect::from_xywh(0.0, 0.0, 400.0, 200.0);
        let mut texts = TextBatch::new();
        // 首帧不知溢出（全宽不出面板），次帧才缩宽并出面板。
        scroll.layout(Constraints::tight(Size::new(400.0, 200.0)), &mut texts);
        scroll.layout(Constraints::tight(Size::new(400.0, 200.0)), &mut texts);
        let (panel, rows) = scroll.outline_geometry(area).expect("应有大纲面板");
        assert_eq!(rows, 3);
        let row_h = scroll.outline_row_h();
        let p = Point::new(panel.origin.x + 20.0, panel.origin.y + 10.0 + row_h * 2.5);
        let mut msgs = MsgQueue::new();
        assert_eq!(
            scroll.event(
                &Event::MouseInput {
                    button: MouseButton::Left,
                    pressed: true,
                    position: p,
                },
                area,
                &mut msgs
            ),
            EventResult::Consumed
        );
        assert!(
            (scroll.scroll_offset.y - 800.0).abs() < 1.0,
            "点击第三条应滚到锚点 y=800（实际 {}）",
            scroll.scroll_offset.y
        );
    }

    /// 记录布局宽度的子件（review D1 用）。
    struct WidthProbe {
        anchors: Vec<(String, f32)>,
        height: f32,
        seen: Rc<RefCell<f32>>,
    }

    impl Widget for WidthProbe {
        fn sync(&mut self, _: &dyn std::any::Any) {}

        fn layout(&mut self, c: Constraints, _: &mut TextBatch) -> Size {
            *self.seen.borrow_mut() = c.max_width;
            c.constrain(Size::new(50.0, self.height))
        }

        fn paint(&self, _: Rect, _: &mut RectBatch, _: &mut TextBatch) {}

        fn event(&mut self, _: &Event, _: Rect, _: &mut MsgQueue) -> EventResult {
            EventResult::Ignored
        }

        fn children(&self) -> &[Node] {
            &[]
        }

        fn children_mut(&mut self) -> &mut [Node] {
            &mut []
        }

        fn anchors(&self) -> Vec<(String, f32)> {
            self.anchors.clone()
        }
    }

    /// review D1：短内容即使有锚点也不得缩宽（否则右侧空白且无面板）；
    /// 长内容首帧全宽、次帧缩宽并出面板。
    #[test]
    fn outline_reserves_width_only_when_content_overflows() {
        let area = Rect::from_xywh(0.0, 0.0, 400.0, 200.0);
        let mut texts = TextBatch::new();
        // 短内容：高度不足一屏。
        let short_seen = Rc::new(RefCell::new(0.0));
        let mut short = Scrollable::new(WidthProbe {
            anchors: vec![("甲".into(), 0.0), ("乙".into(), 40.0)],
            height: 100.0,
            seen: Rc::clone(&short_seen),
        })
        .outline();
        short.layout(Constraints::tight(Size::new(400.0, 200.0)), &mut texts);
        assert_eq!(*short_seen.borrow(), 400.0, "短内容不得缩宽");
        assert!(short.outline_geometry(area).is_none(), "短内容不出面板");

        // 长内容：首帧全宽，次帧缩宽。
        let long_seen = Rc::new(RefCell::new(0.0));
        let mut long = Scrollable::new(WidthProbe {
            anchors: vec![("甲".into(), 0.0), ("乙".into(), 400.0)],
            height: 1000.0,
            seen: Rc::clone(&long_seen),
        })
        .outline();
        long.layout(Constraints::tight(Size::new(400.0, 200.0)), &mut texts);
        assert_eq!(*long_seen.borrow(), 400.0, "首帧全宽（尚未知溢出）");
        assert!(long.outline_geometry(area).is_none(), "首帧不出面板");
        long.layout(Constraints::tight(Size::new(400.0, 200.0)), &mut texts);
        assert!(*long_seen.borrow() < 400.0, "溢出后应让出面板宽");
        assert!(long.outline_geometry(area).is_some(), "溢出后出面板");
    }

    /// review D2：Both 轴内容必须能横向溢出（曾退化为只纵向滚）。
    #[test]
    fn both_axis_allows_horizontal_overflow() {
        let mut scroll =
            Scrollable::new(UiBox::new(Color::BLACK).size(500.0, 50.0)).axis(ScrollAxis::Both);
        let mut texts = TextBatch::new();
        scroll.layout(Constraints::tight(Size::new(200.0, 100.0)), &mut texts);
        scroll.handle_wheel((-100.0, 0.0));
        assert!(
            scroll.scroll_offset.x > 0.0,
            "Both 轴应允许横向滚动（offset.x={}）",
            scroll.scroll_offset.x
        );
    }

    /// 大纲只在「内容超视口且锚点 ≥2」时出现。
    #[test]
    fn outline_hidden_without_scroll_or_anchors() {
        // 内容不足一屏。
        let mut short = Scrollable::new(AnchorProbe {
            anchors: vec![("甲".into(), 0.0), ("乙".into(), 40.0)],
            height: 100.0,
        })
        .outline();
        let mut texts = TextBatch::new();
        short.layout(Constraints::tight(Size::new(400.0, 200.0)), &mut texts);
        assert!(
            short
                .outline_geometry(Rect::from_xywh(0.0, 0.0, 400.0, 200.0))
                .is_none()
        );
        // 锚点不足。
        let mut one = Scrollable::new(AnchorProbe {
            anchors: vec![("甲".into(), 0.0)],
            height: 1000.0,
        })
        .outline();
        one.layout(Constraints::tight(Size::new(400.0, 200.0)), &mut texts);
        assert!(
            one.outline_geometry(Rect::from_xywh(0.0, 0.0, 400.0, 200.0))
                .is_none()
        );
    }
}
