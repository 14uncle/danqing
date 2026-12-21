//! @author 十四叔
//! @date 2026/12/16
//!
//! 虚拟列表: 行级视口虚拟化容器（SPEC-viewport-virtualization-2026-12-16）。
//!
//! `VirtualList` 复用 `Scrollable` 的滚轮/滚动条/大纲/主题/贴底跟随/换文档重置
//! 交互件, 仅在内部放一个 `VirtualCanvas`：子件不是整棵内容树，而是按需回调
//! `VirtualRows` 数据源——只对可见行做 measure/paint/event，屏外行不布局、
//! 不栅格字形。行高「未测估算 + 可见行精确回写」, 估算与实测的偏移缓存于
//! `VirtualShared`；总高交给 Scrollable 作为虚拟内容高，滚动条/跟随/大纲均复用。
//!
//! 行号用 `u64`, 行内偏移由 Scrollable 的像素滚动偏移换算（1M 上下文典型
//! 上下文回合数万级、总高 ~1e7 逻辑像素, f32 精度约 0.5px 可接受；精确行定位
//! 仍走行号索引）。
//!
//! 行为边界：单条极端超长消息（单行即超一屏/图集容量）不做块级切分。

use std::any::Any;
use std::cell::RefCell;
use std::rc::Rc;

use crate::event::{CursorIcon, Event};
use crate::render::{ImageBatch, RectBatch, TextBatch};
use crate::widget::{EventResult, MsgQueue, Node, Widget};
use crate::{Constraints, LightTheme, Point, Rect, Size, Theme};

use super::scrollable::{OutlineSide, Scrollable};

/// 大纲锚点（行号锚定）：标签 + 目标行 + 行内偏移（逻辑像素）。
#[derive(Debug, Clone)]
pub struct VirtualAnchor {
    pub label: String,
    pub row: u64,
    pub offset: f32,
}

/// 虚拟列表行数据源（产品实现）。
///
/// `sync_rows` 每帧由 [`VirtualList::sync`] 调用；`row_count`/`estimate_row_height`
/// 廉价无 `TextBatch`；`measure_row` 只在可见窗口（含 overscan）调用；`paint_window`
/// 只绘制可见窗口；`event_row` 只收到命中/悬停可见行的事件（行局部坐标 area）。
pub trait VirtualRows {
    /// 每帧同步应用状态（行数据/主题/交互态）。
    fn sync_rows(&mut self, state: &dyn Any);
    /// 行总数（接口用 u64；内部索引仍按 usize 校验）。
    fn row_count(&self) -> u64;
    /// 未测量行的估算高度（逻辑像素；不得碰 TextBatch）。
    fn estimate_row_height(&self, row: u64, width: f32) -> f32;
    /// 每次布局开始的通知（如取阅读行高/过程行高；仅可见窗口前调一次）。
    fn prepare(&mut self, _width: f32, _texts: &mut TextBatch) {}
    /// 精确测量一行（只对可见行调用；返回行高，不含行间距）。
    fn measure_row(&mut self, row: u64, width: f32, texts: &mut TextBatch) -> f32;
    /// 绘制可见行窗口 `[first, last)`（`origin.x` 为内容左缘，`origin.y` 为
    /// `first` 行屏幕顶缘，`width` 为内容宽；只画窗口内行）。
    fn paint_window(
        &self,
        first: u64,
        last: u64,
        origin: Point,
        width: f32,
        rects: &mut RectBatch,
        texts: &mut TextBatch,
    );
    /// 可见行图像绘制（附件缩略图；默认空）。
    fn paint_image_window(
        &self,
        _first: u64,
        _last: u64,
        _origin: Point,
        _width: f32,
        _images: &mut ImageBatch,
    ) {
    }
    /// 可见行事件（行局部 area；只对命中/悬停行调用）。
    fn event_row(
        &mut self,
        _row: u64,
        _event: &Event,
        _area: Rect,
        _msgs: &mut MsgQueue,
    ) -> EventResult {
        EventResult::Ignored
    }
    /// 指针离开某行但窗口未离（移到另一行/行间隙）时的通知。默认按离窗
    /// 语义向该行转发 `Event::CursorLeft`（清 hover/解拖）；需要跨行拖选
    /// 或按压保持的实现可覆写为只清该行 hover 反馈并保留拖态。
    fn pointer_left_row(&mut self, row: u64, area: Rect, msgs: &mut MsgQueue) -> EventResult {
        self.event_row(row, &Event::CursorLeft, area, msgs)
    }
    /// 无坐标事件（Copy 等命令事件）转发。
    fn event_command(&mut self, _event: &Event, _msgs: &mut MsgQueue) -> EventResult {
        EventResult::Ignored
    }
    /// 某可见行的指针形状。
    fn cursor_icon_row(&self, _row: u64, _area: Rect, _pos: Point) -> Option<CursorIcon> {
        None
    }
    /// 本行「行前间距」覆写（`None` = 用 `VirtualList::row_gap` 配置；返回
    /// `Some(g)` 时该行与上一行之间用 `g`，如同一消息的续块传 `Some(0.0)`）。
    fn row_gap_before(&self, _row: u64) -> Option<f32> {
        None
    }
    /// 大纲锚点（行号锚定）。
    fn anchors(&self) -> Vec<VirtualAnchor> {
        Vec::new()
    }
    /// 内容代：行数/内容整体变化时递增，触发行高缓存失效。
    fn content_generation(&self) -> u64 {
        0
    }
    /// 当前选中文本（焦点路径 Ctrl+C 取文口）。
    fn selected_text(&self) -> Option<String> {
        None
    }
    /// 空内容时的最小内容高（保持既有行距下限口径；默认 1.0）。
    fn min_height(&self) -> f32 {
        1.0
    }
}

#[derive(Debug, Clone, Copy)]
struct PaintInfo {
    first: usize,
    last: usize,
    origin_x: f32,
    width: f32,
    first_row_y: f32,
}

struct VirtualShared {
    source: Box<dyn VirtualRows>,
    row_gap: f32,
    width: f32,
    generation: u64,
    heights: Vec<Option<f32>>,
    /// 行顶偏移；`offsets[n] = total`。
    offsets: Vec<f32>,
    total: f32,
    offsets_dirty: bool,
    /// 当前 Scrollable 视口屏幕矩形（VirtualList paint/event 写入）。
    viewport: Rect,
    hover: Option<(u64, Rect)>,
    /// 最近一次按下派发的行（指针捕获）：间隙/视口外抬起的派发回退。
    pressed: Option<(u64, Rect)>,
    hover_pos: Option<Point>,
    last_paint: Option<PaintInfo>,
}

impl VirtualShared {
    fn new(source: Box<dyn VirtualRows>) -> Self {
        Self {
            source,
            row_gap: 0.0,
            width: 0.0,
            generation: u64::MAX,
            heights: Vec::new(),
            offsets: Vec::new(),
            total: 0.0,
            offsets_dirty: true,
            viewport: Rect::default(),
            hover: None,
            pressed: None,
            hover_pos: None,
            last_paint: None,
        }
    }

    /// 刷新行高/前缀偏移缓存（按需；宽度或内容代变化时清空已测高度）。
    fn refresh(&mut self, width: f32) {
        let n = self.source.row_count() as usize;
        let generation = self.source.content_generation();
        let width_changed = (self.width - width).abs() > 0.01;
        if width_changed || generation != self.generation || self.heights.len() != n {
            self.heights = vec![None; n];
            self.generation = generation;
            self.width = width;
            self.offsets_dirty = true;
            self.hover = None;
            self.pressed = None;
            self.last_paint = None;
        }
        if !self.offsets_dirty && self.offsets.len() == n + 1 {
            return;
        }
        self.recompute_offsets();
    }

    /// 第 `i` 行之后的行间距：取决于下一行是否有 `row_gap_before` 覆写；
    /// 末行沿用配置 `row_gap`（保持既有总高口径）。
    fn gap_after(&self, i: usize) -> f32 {
        let n = self.heights.len();
        if i + 1 < n {
            match self.source.row_gap_before((i + 1) as u64) {
                Some(g) => g.max(0.0),
                None => self.row_gap,
            }
        } else {
            self.row_gap
        }
    }

    fn recompute_offsets(&mut self) {
        let n = self.heights.len();
        self.offsets.clear();
        self.offsets.reserve(n + 1);
        let mut y = 0.0f32;
        for i in 0..n {
            self.offsets.push(y);
            let h = self.heights[i].unwrap_or_else(|| {
                self.source
                    .estimate_row_height(i as u64, self.width)
                    .max(1.0)
            });
            y += h + self.gap_after(i);
        }
        self.offsets.push(y);
        self.total = y;
        self.offsets_dirty = false;
    }

    fn row_bottom(&self, i: usize) -> f32 {
        let next = self.offsets.get(i + 1).copied().unwrap_or(self.total);
        (next - self.gap_after(i)).max(self.offsets[i])
    }

    fn row_height(&self, i: usize) -> f32 {
        (self.row_bottom(i) - self.offsets[i]).max(0.0)
    }

    /// 求与 `[clip_top, clip_bottom)` 相交的行区间 `[first, last)`（不测量）。
    fn visible_range(&self, clip_top: f32, clip_bottom: f32) -> (usize, usize) {
        let n = self.heights.len();
        if n == 0 {
            return (0, 0);
        }
        let mut first = self
            .offsets
            .partition_point(|&top| top <= clip_top)
            .saturating_sub(1);
        while first < n && self.row_bottom(first) <= clip_top {
            first += 1;
        }
        let mut last = first;
        while last < n && self.offsets[last] < clip_bottom {
            last += 1;
        }
        (first, last)
    }

    /// 可见行区间（含 overscan 上下各 1 行），测量并回写实测高度。
    fn measure_visible(
        &mut self,
        texts: &mut TextBatch,
        clip_top: f32,
        clip_bottom: f32,
    ) -> (usize, usize) {
        let mut first = 0usize;
        let mut last = 0usize;
        for _pass in 0..2 {
            let n = self.heights.len();
            if n == 0 {
                return (0, 0);
            }
            let (f, l) = self.visible_range(clip_top, clip_bottom);
            first = f;
            last = l;
            let mut changed = false;
            for i in f..l {
                let h = self
                    .source
                    .measure_row(i as u64, self.width, texts)
                    .max(1.0);
                let old = self.heights[i];
                if old.is_none_or(|v| (v - h).abs() > 0.01) {
                    self.heights[i] = Some(h);
                    changed = true;
                }
            }
            if !changed {
                break;
            }
            self.recompute_offsets();
        }
        (first, last)
    }

    fn row_at(&self, content_y: f32) -> Option<(usize, f32)> {
        let n = self.heights.len();
        if n == 0 || content_y < 0.0 || content_y >= self.total {
            return None;
        }
        let i = self.offsets.partition_point(|&top| top <= content_y);
        let i = i.saturating_sub(1);
        if i >= n {
            return None;
        }
        let top = self.offsets[i];
        let bottom = self.row_bottom(i);
        if content_y >= top && content_y < bottom {
            Some((i, bottom - top))
        } else {
            None
        }
    }
}

/// 虚拟画布：`Scrollable` 的直接子件，把整棵内容高报给 Scrollable，
/// 实际只对可见窗口回调数据源。
struct VirtualCanvas {
    shared: Rc<RefCell<VirtualShared>>,
}

impl VirtualCanvas {
    /// 把内容坐标换算成屏幕可见区间（clip_top/clip_bottom）。
    fn clip_range(shared: &VirtualShared, area: Rect) -> (f32, f32) {
        let vp = shared.viewport;
        let clip_top = vp.origin.y - area.origin.y;
        let clip_bottom = clip_top + vp.size.height.max(1.0);
        (clip_top, clip_bottom)
    }

    fn row_rect(shared: &VirtualShared, area: Rect, row: usize) -> Rect {
        let top = area.origin.y + shared.offsets[row];
        let h = shared.row_height(row);
        Rect::from_xywh(area.origin.x, top, area.size.width, h)
    }
}

impl Widget for VirtualCanvas {
    fn sync(&mut self, _state: &dyn Any) {}

    fn layout(&mut self, constraints: Constraints, texts: &mut TextBatch) -> Size {
        let width = constraints.max_width.max(1.0);
        let mut s = self.shared.borrow_mut();
        s.source.prepare(width, texts);
        s.refresh(width);
        let min_h = s.source.min_height().max(1.0);
        // 总高不得被 Scrollable 的 MAX_CONTENT_SIZE（1e6）钳断：1M 上下文长会话
        // 总高可超 1e6；返回自然高，与旧 MessageList::layout 口径一致。
        Size::new(width, s.total.max(min_h))
    }

    fn paint(&self, area: Rect, rects: &mut RectBatch, texts: &mut TextBatch) {
        let mut s = self.shared.borrow_mut();
        let width = area.size.width.max(1.0);
        s.refresh(width);
        let (clip_top, clip_bottom) = Self::clip_range(&s, area);
        let (first, last) = s.measure_visible(texts, clip_top, clip_bottom);
        if first >= last {
            s.last_paint = None;
            return;
        }
        let first_row_y = area.origin.y + s.offsets[first];
        let info = PaintInfo {
            first,
            last,
            origin_x: area.origin.x,
            width,
            first_row_y,
        };
        s.last_paint = Some(info);
        s.source.paint_window(
            info.first as u64,
            info.last as u64,
            Point::new(info.origin_x, info.first_row_y),
            info.width,
            rects,
            texts,
        );
    }

    fn paint_image(&self, area: Rect, images: &mut ImageBatch) {
        let mut s = self.shared.borrow_mut();
        if let Some(info) = s.last_paint {
            s.source.paint_image_window(
                info.first as u64,
                info.last as u64,
                Point::new(info.origin_x, info.first_row_y),
                info.width,
                images,
            );
            return;
        }
        let width = area.size.width.max(1.0);
        s.refresh(width);
        let (clip_top, clip_bottom) = Self::clip_range(&s, area);
        let (first, last) = s.visible_range(clip_top, clip_bottom);
        if first < last {
            let first_row_y = area.origin.y + s.offsets[first];
            s.source.paint_image_window(
                first as u64,
                last as u64,
                Point::new(area.origin.x, first_row_y),
                width,
                images,
            );
        }
    }

    fn event(&mut self, event: &Event, area: Rect, msgs: &mut MsgQueue) -> EventResult {
        let mut s = self.shared.borrow_mut();
        let width = area.size.width.max(1.0);
        s.refresh(width);
        if matches!(event, Event::CursorLeft) {
            let prev = s.hover.take();
            let pressed = s.pressed.take();
            s.hover_pos = None;
            let mut res = EventResult::Ignored;
            if let Some((row, rect)) = prev {
                res = s.source.event_row(row, event, rect, msgs);
            }
            // 按压捕获行与 hover 行不同（按住拖到别行后离窗）：也补离窗通知。
            if let Some((row, rect)) = pressed
                && Some((row, rect)) != prev
            {
                let _ = s.source.event_row(row, event, rect, msgs);
            }
            return res;
        }
        let Some(pos) = event.position() else {
            return s.source.event_command(event, msgs);
        };
        s.hover_pos = Some(pos);
        let vp = s.viewport;
        let content_y = pos.y - area.origin.y;
        let row = if vp.contains(pos) {
            s.row_at(content_y).map(|(i, _)| i)
        } else {
            None
        };
        let prev = s.hover;
        match event {
            Event::CursorMoved(_) => {
                if let Some((prev_row, prev_rect)) = prev {
                    let same = row.is_some_and(|r| r as u64 == prev_row);
                    if !same {
                        // 视口内行间/行→间隙：指针离行通知（实现可保留跨行拖态）；
                        // 离开视口：按离窗处理（收 hover/拖态——视口外收不到
                        // 抬起事件，留拖态回视口会继续拉选）。
                        if vp.contains(pos) {
                            let _ = s.source.pointer_left_row(prev_row, prev_rect, msgs);
                        } else {
                            let _ =
                                s.source
                                    .event_row(prev_row, &Event::CursorLeft, prev_rect, msgs);
                        }
                        s.hover = None;
                    }
                }
                if let Some(i) = row {
                    let rect = Self::row_rect(&s, area, i);
                    s.hover = Some((i as u64, rect));
                    let _ = s.source.event_row(i as u64, event, rect, msgs);
                } else {
                    s.hover = None;
                }
                EventResult::Ignored
            }
            _ => {
                // 按下/抬起类事件：命中行派发；行间隙/视口外释放转给上一 hover
                // 行或按压捕获行（让按下锚点/拖选按既有「area 外取消」语义复位）。
                let target = if let Some(i) = row {
                    Some((i as u64, Self::row_rect(&s, area, i)))
                } else if matches!(event, Event::MouseInput { .. }) {
                    prev.or(s.pressed)
                } else {
                    None
                };
                if let Event::MouseInput { pressed, .. } = event {
                    s.pressed = if *pressed { target } else { None };
                }
                match target {
                    Some((r, rect)) => s.source.event_row(r, event, rect, msgs),
                    None => EventResult::Ignored,
                }
            }
        }
    }

    fn anchors(&self) -> Vec<(String, f32)> {
        let mut s = self.shared.borrow_mut();
        let w = if s.width > 0.0 {
            s.width
        } else {
            s.viewport.size.width.max(1.0)
        };
        s.refresh(w);
        let anchors = s.source.anchors();
        anchors
            .into_iter()
            .map(|a| {
                let y = s.offsets.get(a.row as usize).copied().unwrap_or(s.total) + a.offset;
                (a.label, y)
            })
            .collect()
    }

    fn cursor_icon(&self) -> Option<CursorIcon> {
        let s = self.shared.borrow();
        let (row, rect) = s.hover?;
        let pos = s.hover_pos?;
        s.source.cursor_icon_row(row, rect, pos)
    }

    fn focusable(&self) -> bool {
        true
    }

    fn selected_text(&self) -> Option<String> {
        self.shared.borrow().source.selected_text()
    }

    fn hit_area(&self) -> Option<Rect> {
        let vp = self.shared.borrow().viewport;
        (vp.size.width > 0.0 && vp.size.height > 0.0).then_some(vp)
    }

    fn children(&self) -> &[Node] {
        &[]
    }

    fn children_mut(&mut self) -> &mut [Node] {
        &mut []
    }
}

/// 框架级虚拟列表（SPEC-viewport-virtualization-2026-12-16）。
///
/// 外层复用 `Scrollable` 的滚轮/滚动条/大纲/主题/跟随/重置交互；内层
/// `VirtualCanvas` 只对可见行回调 [`VirtualRows`]。
pub struct VirtualList {
    scroll: Scrollable,
    shared: Rc<RefCell<VirtualShared>>,
}

impl VirtualList {
    /// 用行数据源创建虚拟列表（默认浅色主题/垂直滚动）。
    pub fn new(source: impl VirtualRows + 'static) -> Self {
        let shared = Rc::new(RefCell::new(VirtualShared::new(Box::new(source))));
        let canvas = VirtualCanvas {
            shared: Rc::clone(&shared),
        };
        Self {
            scroll: Scrollable::themed(&LightTheme, canvas),
            shared,
        }
    }

    /// 统一行间距（逻辑像素；计在行高之外）。
    pub fn row_gap(self, gap: f32) -> Self {
        {
            let mut s = self.shared.borrow_mut();
            s.row_gap = gap.max(0.0);
            s.offsets_dirty = true;
        }
        self
    }

    /// 主题绑定（转发 Scrollable 的滚动条/大纲配色刷新）。
    pub fn bind_theme<S: 'static, T: Theme + 'static>(
        mut self,
        f: impl Fn(&S) -> T + 'static,
    ) -> Self {
        self.scroll = self.scroll.bind_theme(f);
        self
    }

    /// 绑定「跟随底部」：revision 变化且当前贴底时把纵向偏移吸到底部。
    pub fn bind_follow_bottom<S: 'static>(mut self, f: impl Fn(&S) -> u64 + 'static) -> Self {
        self.scroll = self.scroll.bind_follow_bottom(f);
        self
    }

    /// 绑定「换文档重置」：revision 变化时无视贴底钉强制吸底并重新钉底。
    pub fn bind_reset_bottom<S: 'static>(mut self, f: impl Fn(&S) -> u64 + 'static) -> Self {
        self.scroll = self.scroll.bind_reset_bottom(f);
        self
    }

    /// 开启大纲导轨（复用 Scrollable 大纲）。
    pub fn outline(mut self) -> Self {
        self.scroll = self.scroll.outline();
        self
    }

    /// 大纲导轨侧位（复用 Scrollable）。
    pub fn outline_side(mut self, side: OutlineSide) -> Self {
        self.scroll = self.scroll.outline_side(side);
        self
    }

    /// 当前滚动偏移 y（测试/诊断用）。
    pub fn scroll_offset_y(&self) -> f32 {
        self.scroll.scroll_offset().y
    }
}

impl Widget for VirtualList {
    fn sync(&mut self, state: &dyn Any) {
        self.shared.borrow_mut().source.sync_rows(state);
        self.scroll.sync(state);
    }

    fn layout(&mut self, constraints: Constraints, texts: &mut TextBatch) -> Size {
        self.scroll.layout(constraints, texts)
    }

    fn paint(&self, area: Rect, rects: &mut RectBatch, texts: &mut TextBatch) {
        self.shared.borrow_mut().viewport = area;
        self.scroll.paint(area, rects, texts);
    }

    fn paint_image(&self, area: Rect, images: &mut ImageBatch) {
        self.shared.borrow_mut().viewport = area;
        self.scroll.paint_image(area, images);
    }

    fn event(&mut self, event: &Event, area: Rect, msgs: &mut MsgQueue) -> EventResult {
        self.shared.borrow_mut().viewport = area;
        self.scroll.event(event, area, msgs)
    }

    fn cursor_icon(&self) -> Option<CursorIcon> {
        self.scroll
            .cursor_icon()
            .or_else(|| self.scroll.children().first().and_then(|c| c.cursor_icon()))
    }

    fn children(&self) -> &[Node] {
        self.scroll.children()
    }

    fn children_mut(&mut self) -> &mut [Node] {
        self.scroll.children_mut()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Probe {
        rows: u64,
        est: f32,
        actual: f32,
        measured: Rc<RefCell<Vec<u64>>>,
        painted: Rc<RefCell<Vec<(u64, u64)>>>,
        anchors: Vec<VirtualAnchor>,
        gaps: Vec<(u64, f32)>,
    }

    impl VirtualRows for Probe {
        fn sync_rows(&mut self, _state: &dyn Any) {}
        fn row_count(&self) -> u64 {
            self.rows
        }
        fn estimate_row_height(&self, _row: u64, _width: f32) -> f32 {
            self.est
        }
        fn measure_row(&mut self, row: u64, _width: f32, _texts: &mut TextBatch) -> f32 {
            self.measured.borrow_mut().push(row);
            self.actual
        }
        fn paint_window(
            &self,
            first: u64,
            last: u64,
            _origin: Point,
            _width: f32,
            _rects: &mut RectBatch,
            _texts: &mut TextBatch,
        ) {
            self.painted.borrow_mut().push((first, last));
        }
        fn anchors(&self) -> Vec<VirtualAnchor> {
            self.anchors.clone()
        }
        fn row_gap_before(&self, row: u64) -> Option<f32> {
            self.gaps.iter().find(|(r, _)| *r == row).map(|(_, g)| *g)
        }
    }

    #[test]
    fn visible_window_measure_and_paint_only_visible_rows() {
        let measured = Rc::new(RefCell::new(Vec::new()));
        let painted = Rc::new(RefCell::new(Vec::new()));
        let mut list = VirtualList::new(Probe {
            rows: 100,
            est: 20.0,
            actual: 20.0,
            measured: Rc::clone(&measured),
            painted: Rc::clone(&painted),
            anchors: Vec::new(),
            gaps: Vec::new(),
        });
        let mut texts = TextBatch::new();
        list.sync(&());
        list.layout(Constraints::tight(Size::new(100.0, 100.0)), &mut texts);
        let area = Rect::from_xywh(0.0, 0.0, 100.0, 100.0);
        list.paint(area, &mut RectBatch::new(), &mut texts);
        let first_rows = measured.borrow().clone();
        assert!(!first_rows.is_empty(), "可见行必须被测量");
        assert!(
            first_rows.iter().all(|&r| r < 6),
            "首屏只测可见行: {first_rows:?}"
        );
        let p = *painted.borrow().last().unwrap();
        assert!(p.1 - p.0 <= 6, "只画可见窗口: {p:?}");

        measured.borrow_mut().clear();
        painted.borrow_mut().clear();
        // 滚轮下滚一屏（默认 scroll_speed 40 → delta -2.5 = 100px）。
        let event = Event::MouseWheel {
            delta: (0.0, -2.5),
            position: Point::new(50.0, 50.0),
            shift: false,
            ctrl: false,
            alt: false,
        };
        let _ = list.event(&event, area, &mut Vec::new());
        list.layout(Constraints::tight(Size::new(100.0, 100.0)), &mut texts);
        list.paint(area, &mut RectBatch::new(), &mut texts);
        let scrolled = measured.borrow().clone();
        assert!(!scrolled.is_empty());
        assert!(
            scrolled.iter().all(|&r| (3..13).contains(&r)),
            "滚动后只测新可见行: {scrolled:?}"
        );
        let p = *painted.borrow().last().unwrap();
        assert!(p.1 - p.0 <= 7, "滚动后只画可见窗口: {p:?}");
    }

    /// SPEC-block-scrollback：VirtualList 把滚轮派发给光标命中行；行消费时
    /// 不滚外层（消息行内过程块窗口回看），行忽略时外层照旧滚动。
    #[test]
    fn row_consumed_wheel_is_routed_and_blocks_outer_scroll() {
        struct WheelRows {
            consume: Rc<RefCell<bool>>,
            seen: Rc<RefCell<Vec<u64>>>,
        }
        impl VirtualRows for WheelRows {
            fn sync_rows(&mut self, _state: &dyn Any) {}
            fn row_count(&self) -> u64 {
                20
            }
            fn estimate_row_height(&self, _row: u64, _width: f32) -> f32 {
                20.0
            }
            fn measure_row(&mut self, _row: u64, _width: f32, _texts: &mut TextBatch) -> f32 {
                20.0
            }
            fn paint_window(
                &self,
                _first: u64,
                _last: u64,
                _origin: Point,
                _width: f32,
                _rects: &mut RectBatch,
                _texts: &mut TextBatch,
            ) {
            }
            fn event_row(
                &mut self,
                row: u64,
                event: &Event,
                _area: Rect,
                _msgs: &mut MsgQueue,
            ) -> EventResult {
                if matches!(event, Event::MouseWheel { .. }) {
                    self.seen.borrow_mut().push(row);
                    if *self.consume.borrow() {
                        return EventResult::Consumed;
                    }
                }
                EventResult::Ignored
            }
        }

        let consume = Rc::new(RefCell::new(true));
        let seen = Rc::new(RefCell::new(Vec::new()));
        let mut list = VirtualList::new(WheelRows {
            consume: Rc::clone(&consume),
            seen: Rc::clone(&seen),
        });
        let mut texts = TextBatch::new();
        let area = Rect::from_xywh(0.0, 0.0, 100.0, 100.0);
        list.sync(&());
        list.layout(Constraints::tight(Size::new(100.0, 100.0)), &mut texts);
        let wheel = Event::MouseWheel {
            delta: (0.0, -2.5),
            position: Point::new(50.0, 50.0),
            shift: false,
            ctrl: false,
            alt: false,
        };
        let result = list.event(&wheel, area, &mut Vec::new());
        assert_eq!(result, EventResult::Consumed);
        assert_eq!(*seen.borrow(), vec![2], "滚轮应派发给光标命中行（第 3 行）");
        assert!(
            list.scroll_offset_y().abs() < 0.01,
            "行消费滚轮时外层不滚：{}",
            list.scroll_offset_y()
        );

        // 行忽略：外层照旧滚动一屏。
        *consume.borrow_mut() = false;
        seen.borrow_mut().clear();
        let result = list.event(&wheel, area, &mut Vec::new());
        assert_eq!(result, EventResult::Consumed);
        assert_eq!(*seen.borrow(), vec![2], "忽略态也先经过命中行");
        assert!(
            (list.scroll_offset_y() - 100.0).abs() < 0.01,
            "行忽略后外层滚动：{}",
            list.scroll_offset_y()
        );
    }

    #[test]
    fn variable_height_measured_on_visible_and_total_refined() {
        let measured = Rc::new(RefCell::new(Vec::new()));
        let painted = Rc::new(RefCell::new(Vec::new()));
        let mut list = VirtualList::new(Probe {
            rows: 20,
            est: 10.0,
            actual: 30.0,
            measured: Rc::clone(&measured),
            painted: Rc::clone(&painted),
            anchors: Vec::new(),
            gaps: Vec::new(),
        });
        let mut texts = TextBatch::new();
        list.sync(&());
        let viewport = Size::new(100.0, 100.0);
        let c = Constraints::loose(Size::new(viewport.width, 4000.0));
        list.layout(c, &mut texts);
        let before = list.shared.borrow().total;
        assert!((before - 200.0).abs() < 0.01, "估算总高: {before}");
        list.paint(
            Rect::from_xywh(0.0, 0.0, viewport.width, viewport.height),
            &mut RectBatch::new(),
            &mut texts,
        );
        assert!(!measured.borrow().is_empty(), "可见行应被实测");
        let after = list.shared.borrow().total;
        assert!(
            after > before,
            "可见行实测回写后总高应精化: {before} -> {after}"
        );
    }

    #[test]
    fn follow_bottom_keeps_user_scroll_and_reset_bottom_forces_bottom() {
        struct State {
            follow: u64,
            reset: u64,
        }
        let measured = Rc::new(RefCell::new(Vec::new()));
        let painted = Rc::new(RefCell::new(Vec::new()));
        let mut list = VirtualList::new(Probe {
            rows: 100,
            est: 20.0,
            actual: 20.0,
            measured,
            painted,
            anchors: Vec::new(),
            gaps: Vec::new(),
        })
        .bind_follow_bottom(|s: &State| s.follow)
        .bind_reset_bottom(|s: &State| s.reset);
        let mut texts = TextBatch::new();
        let area = Rect::from_xywh(0.0, 0.0, 100.0, 100.0);
        list.sync(&State {
            follow: 1,
            reset: 0,
        });
        list.layout(Constraints::tight(Size::new(100.0, 100.0)), &mut texts);
        assert!(
            (list.scroll_offset_y() - 1900.0).abs() < 0.01,
            "贴底跟随: {}",
            list.scroll_offset_y()
        );
        // 上滚解钉：下滚量取负值？handle_wheel: offset -= delta.1 * speed
        let wheel = Event::MouseWheel {
            delta: (0.0, 5.0),
            position: Point::new(50.0, 50.0),
            shift: false,
            ctrl: false,
            alt: false,
        };
        let _ = list.event(&wheel, area, &mut Vec::new());
        assert!(list.scroll_offset_y() < 1900.0, "上滚离开底部");
        let up = list.scroll_offset_y();
        list.sync(&State {
            follow: 2,
            reset: 0,
        });
        list.layout(Constraints::tight(Size::new(100.0, 100.0)), &mut texts);
        assert!(
            (list.scroll_offset_y() - up).abs() < 0.01,
            "上滚解钉后流式 revision 不拽回"
        );
        list.sync(&State {
            follow: 2,
            reset: 1,
        });
        list.layout(Constraints::tight(Size::new(100.0, 100.0)), &mut texts);
        assert!(
            (list.scroll_offset_y() - 1900.0).abs() < 0.01,
            "换文档重置强制吸底: {}",
            list.scroll_offset_y()
        );
    }

    #[test]
    fn anchors_report_row_index_offsets_as_content_y() {
        let measured = Rc::new(RefCell::new(Vec::new()));
        let painted = Rc::new(RefCell::new(Vec::new()));
        let mut list = VirtualList::new(Probe {
            rows: 100,
            est: 20.0,
            actual: 20.0,
            measured,
            painted,
            anchors: vec![VirtualAnchor {
                label: "目标".into(),
                row: 50,
                offset: 2.0,
            }],
            gaps: Vec::new(),
        });
        let mut texts = TextBatch::new();
        list.sync(&());
        list.layout(Constraints::tight(Size::new(100.0, 100.0)), &mut texts);
        let anchors = list.scroll.children()[0].anchors();
        assert_eq!(anchors.len(), 1);
        assert_eq!(anchors[0].0, "目标");
        assert!(
            (anchors[0].1 - (50.0 * 20.0 + 2.0)).abs() < 0.01,
            "行号锚点换算为内容 y: {}",
            anchors[0].1
        );
    }

    /// 长会话总高超过 Scrollable 的 MAX_CONTENT_SIZE(1e6) 时，Canvas 不得被
    /// constrain 钳断（否则滚不到底/滚动条比例错）。
    #[test]
    fn total_height_above_scrollable_max_is_not_capped() {
        let shared = Rc::new(RefCell::new(VirtualShared::new(Box::new(Probe {
            rows: 60_000,
            est: 20.0,
            actual: 20.0,
            measured: Rc::new(RefCell::new(Vec::new())),
            painted: Rc::new(RefCell::new(Vec::new())),
            anchors: Vec::new(),
            gaps: Vec::new(),
        }))));
        let mut canvas = VirtualCanvas {
            shared: Rc::clone(&shared),
        };
        let mut texts = TextBatch::new();
        let size = canvas.layout(
            Constraints::loose(Size::new(100.0, 1_000_000.0)),
            &mut texts,
        );
        assert!(
            (size.height - 1_200_000.0).abs() < 0.01,
            "总高不得被 MAX_CONTENT_SIZE 钳断: {}",
            size.height
        );
    }

    /// SPEC-message-chunking：`row_gap_before` 覆写——续行 `Some(0.0)` 不占
    /// 行间距，自定义 `Some(g)` 生效，默认行仍用 `VirtualList::row_gap`；
    /// 偏移/总高/可见窗口一致。
    #[test]
    fn per_row_gap_before_override_zeroes_continuation_gaps() {
        let measured = Rc::new(RefCell::new(Vec::new()));
        let painted = Rc::new(RefCell::new(Vec::new()));
        let mut list = VirtualList::new(Probe {
            rows: 6,
            est: 20.0,
            actual: 20.0,
            measured: Rc::clone(&measured),
            painted: Rc::clone(&painted),
            anchors: Vec::new(),
            // 第 2、3 行是续块：与上一行零间距；第 5 行自定义行前间距 4。
            gaps: vec![(2, 0.0), (3, 0.0), (5, 4.0)],
        })
        .row_gap(10.0);
        let mut texts = TextBatch::new();
        let area = Rect::from_xywh(0.0, 0.0, 100.0, 100.0);
        list.sync(&());
        list.layout(Constraints::tight(area.size), &mut texts);
        let shared = list.shared.borrow();
        // 行顶：0, 30, 50, 70, 100, 124；总高（含末行尾 gap）= 154。
        assert_eq!(
            shared.offsets,
            vec![0.0, 30.0, 50.0, 70.0, 100.0, 124.0, 154.0]
        );
        assert!(
            (shared.total - 154.0).abs() < 0.01,
            "总高: {}",
            shared.total
        );
        drop(shared);
        list.paint(area, &mut RectBatch::new(), &mut texts);
        let p = *painted.borrow().last().unwrap();
        assert!(p.1 - p.0 <= 6, "可见窗口只画可见行: {p:?}");
        // 首屏 100px 可见行 0..4（行 4 顶 100 起超出，不含）。
        assert!(
            measured.borrow().iter().all(|&r| r < 5),
            "只见窗口附近行: {:?}",
            measured.borrow()
        );
    }

    /// 指针事件探针：记录 event_row / pointer_left_row 调用顺序。
    struct EventProbe {
        log: Rc<RefCell<Vec<String>>>,
    }

    impl VirtualRows for EventProbe {
        fn sync_rows(&mut self, _state: &dyn Any) {}
        fn row_count(&self) -> u64 {
            4
        }
        fn estimate_row_height(&self, _row: u64, _width: f32) -> f32 {
            20.0
        }
        fn measure_row(&mut self, _row: u64, _width: f32, _texts: &mut TextBatch) -> f32 {
            20.0
        }
        fn paint_window(
            &self,
            _first: u64,
            _last: u64,
            _origin: Point,
            _width: f32,
            _rects: &mut RectBatch,
            _texts: &mut TextBatch,
        ) {
        }
        fn event_row(
            &mut self,
            row: u64,
            event: &Event,
            _area: Rect,
            _msgs: &mut MsgQueue,
        ) -> EventResult {
            let kind = match event {
                Event::CursorMoved(_) => "move",
                Event::CursorLeft => "left",
                Event::MouseInput { pressed: true, .. } => "press",
                Event::MouseInput { pressed: false, .. } => "release",
                _ => "other",
            };
            self.log.borrow_mut().push(format!("row{row}:{kind}"));
            EventResult::Ignored
        }
        fn pointer_left_row(&mut self, row: u64, _area: Rect, _msgs: &mut MsgQueue) -> EventResult {
            self.log.borrow_mut().push(format!("leave{row}"));
            EventResult::Ignored
        }
    }

    /// 行间移动走 `pointer_left_row`（不冒充离窗 CursorLeft）；离开视口与离窗
    /// 仍发 CursorLeft；间隙抬起回退派发到按压捕获行。
    #[test]
    fn row_transition_uses_pointer_left_and_pressed_row_captures_release() {
        use crate::event::MouseButton;
        let log = Rc::new(RefCell::new(Vec::new()));
        let mut list = VirtualList::new(EventProbe {
            log: Rc::clone(&log),
        })
        .row_gap(4.0);
        let mut texts = TextBatch::new();
        let area = Rect::from_xywh(0.0, 0.0, 100.0, 100.0);
        list.sync(&());
        list.layout(Constraints::tight(area.size), &mut texts);
        list.paint(area, &mut RectBatch::new(), &mut texts);
        let press = |y: f32| Event::MouseInput {
            button: MouseButton::Left,
            pressed: true,
            position: Point::new(10.0, y),
        };
        let release = |y: f32| Event::MouseInput {
            button: MouseButton::Left,
            pressed: false,
            position: Point::new(10.0, y),
        };
        // 行高 20 + 间距 4：row0 0..20、row1 24..44、row2 48..68、row3 72..92。
        // 悬停 row0 → 按下 row0 → 移到 row1；再移到行间隙（y=22）并在间隙抬起。
        list.event(
            &Event::CursorMoved(Point::new(10.0, 5.0)),
            area,
            &mut Vec::new(),
        );
        list.event(&press(5.0), area, &mut Vec::new());
        list.event(
            &Event::CursorMoved(Point::new(10.0, 30.0)),
            area,
            &mut Vec::new(),
        );
        list.event(
            &Event::CursorMoved(Point::new(10.0, 22.0)),
            area,
            &mut Vec::new(),
        );
        list.event(&release(22.0), area, &mut Vec::new());
        assert_eq!(
            *log.borrow(),
            vec![
                "row0:move",
                "row0:press",
                "leave0",
                "row1:move",
                "leave1",
                "row0:release",
            ],
            "行间移动/间隙释放的派发序列"
        );
        // 离开视口（y 超 area）→ 旧行按离窗 CursorLeft 处理（收拖态）。
        log.borrow_mut().clear();
        list.event(
            &Event::CursorMoved(Point::new(10.0, 80.0)),
            area,
            &mut Vec::new(),
        );
        list.event(
            &Event::CursorMoved(Point::new(10.0, 150.0)),
            area,
            &mut Vec::new(),
        );
        assert_eq!(
            *log.borrow(),
            vec!["row3:move", "row3:left"],
            "离开视口按离窗通知旧行"
        );
        // 窗口离窗：hover 行与按压捕获行不同也各自收到 CursorLeft。
        log.borrow_mut().clear();
        list.event(
            &Event::CursorMoved(Point::new(10.0, 50.0)),
            area,
            &mut Vec::new(),
        );
        list.event(&press(50.0), area, &mut Vec::new());
        list.event(
            &Event::CursorMoved(Point::new(10.0, 80.0)),
            area,
            &mut Vec::new(),
        );
        list.event(&Event::CursorLeft, area, &mut Vec::new());
        assert_eq!(
            *log.borrow(),
            vec![
                "row2:move",
                "row2:press",
                "leave2",
                "row3:move",
                "row3:left",
                "row2:left",
            ],
            "离窗：hover 行与按压行都收 CursorLeft"
        );
    }
}
