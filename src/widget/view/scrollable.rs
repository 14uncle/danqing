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

/// 大纲导轨宽（右缘短横手柄所在列，2026-12-09 走查 2）。
const OUTLINE_RAIL_W: f32 = 22.0;
/// 导轨与正文 / 滚动条之间的间距。
const OUTLINE_RAIL_GAP: f32 = 6.0;

/// 大纲导轨侧位（SPEC-question-nav：问答面左缘 / 台账面右缘维持默认）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum OutlineSide {
    /// 右缘（默认；台账大纲现状——右缘顺序「正文 | 导轨 | 滚动条」）。
    #[default]
    Right,
    /// 左缘（元宝同款提问导轨——左缘顺序「导轨 | 正文 | 滚动条」）。
    Left,
}

/// 导轨短横布局（收起态手柄；2026-12-13 优化——原固定 4 条）：**一目一横**，
/// 按实际条目数排布——默认 6px 节奏、条目多时压向 2px 下限、装不下封顶
/// （保底间距不破）；整体在轨内居中。返回各短横矩形（10×2）。
fn outline_rail_dashes(count: usize, rail: Rect) -> Vec<Rect> {
    const DASH_W: f32 = 10.0;
    const DASH_H: f32 = 2.0;
    const GAP_MAX: f32 = 6.0;
    const GAP_MIN: f32 = 2.0;
    let h = rail.size.height;
    let cap = (((h + GAP_MIN) / (DASH_H + GAP_MIN)).floor() as usize).max(1);
    let n = count.clamp(1, cap);
    let gap = if n <= 1 {
        0.0
    } else {
        ((h - n as f32 * DASH_H) / (n - 1) as f32).clamp(GAP_MIN, GAP_MAX)
    };
    let total = n as f32 * DASH_H + (n as f32 - 1.0) * gap;
    let x = rail.origin.x + (rail.size.width - DASH_W) * 0.5;
    let y0 = rail.origin.y + (h - total) * 0.5;
    (0..n)
        .map(|i| Rect::from_xywh(x, y0 + i as f32 * (DASH_H + gap), DASH_W, DASH_H))
        .collect()
}

/// 可见性区间绑定闭包: 每帧从应用状态读取 (revision, top, height)。
///
/// 语义见 [`Scrollable::bind_visible`]。
type VisibleBinding = Box<dyn Fn(&dyn std::any::Any) -> (u64, f32, f32)>;

/// 跟随底部绑定闭包: 每帧从应用状态读取 revision。
type FollowBinding = Box<dyn Fn(&dyn std::any::Any) -> u64>;

/// 换文档重置绑定闭包: 每帧从应用状态读取 revision。
type ResetBinding = Box<dyn Fn(&dyn std::any::Any) -> u64>;

/// 一次性滚动到锚点绑定闭包: 每帧从应用状态读取 `(revision, 锚点下标)`。
type ScrollAnchorBinding = Box<dyn Fn(&dyn std::any::Any) -> Option<(u64, usize)>>;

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
    outline_border: Color,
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
            // 大纲面板是**浮在正文之上**的卡：底色必须不透明。`surface` 是玻璃色
            // （alpha 0.72），直接画会让底下正文透出来——2026-12-09 走查 3 实录
            // 「面板穿透了，和底下文本重叠」。先按页面底色合成到 alpha 1。
            outline_bg: crate::theme::composite_over(theme.surface(), theme.background()),
            outline_border: theme.border(),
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
    /// 换文档重置绑定闭包（整份内容替换，如切换会话）。
    reset_binding: Option<ResetBinding>,
    /// 已应用的换文档重置 revision；变化时强制吸底并重新钉底。
    reset_rev: u64,
    /// 本帧是否需要换文档重置（在 layout 拿到内容高度后执行）。
    reset_pending: bool,
    /// 一次性滚动到锚点绑定（SPEC-ledger-reference-links）：应用状态给
    /// `(revision, 锚点下标)`，revision 变化登记 pending，layout 子件布局
    /// 完成后消费一次（隐藏页不 layout → 自动保留到切页首帧）。
    scroll_anchor_binding: Option<ScrollAnchorBinding>,
    /// 已接收的锚点定位 revision。
    scroll_anchor_rev: u64,
    /// 待 layout 消费的锚点下标。
    scroll_anchor_pending: Option<usize>,
    /// 滚动条 hover 态（交互反馈硬规则：可悬停元素必须有可见反馈）——
    /// 悬停在滚动条条带内时滑块加深、轨道加宽。
    scrollbar_hover: Cell<bool>,
    /// 滑块拖动中（按下滑块/轨道后跟随指针，2026-12-08 条 4）。
    dragging_thumb: bool,
    /// 拖动轴：true = 垂直，false = 水平。
    drag_vertical: bool,
    /// 按下点相对滑块起点的偏移（拖动跟随，避免滑块跳到指针下）。
    drag_grab: f32,
    /// 大纲开关（条 9，产品侧 `.outline()` 打开；侧位见 `outline_side`）。
    outline: bool,
    /// 导轨侧位（SPEC-question-nav；默认右缘）。
    outline_side: OutlineSide,
    /// 导轨（收起态）悬停：hover 右缘短横手柄即浮出详情面板（2026-12-08 报修 5）。
    outline_rail_hover: Cell<bool>,
    /// 面板展开态（指针在导轨或面板内）。
    outline_open: Cell<bool>,
    /// 大纲条目字号。
    outline_px: u16,
    /// 大纲面板圆角。
    outline_radius: f32,
    /// 大纲面板底色（不透明）/ 描边 / 悬停条底色 / 文字色 / 当前条目强调色。
    outline_bg: Color,
    outline_border: Color,
    outline_hover_bg: Color,
    outline_text: Color,
    outline_accent: Color,
    /// 悬停的大纲条目下标。
    outline_hover: Cell<Option<usize>>,
    /// 大纲面板滚动起点（绝对锚点下标；SPEC-ledger-status-outline T5）。
    /// 锚点数超出面板一屏时可滚轮滚动；面板关闭/锚点收缩时 clamp/复位。
    outline_scroll: Cell<usize>,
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
            reset_binding: None,
            reset_rev: 0,
            reset_pending: false,
            scroll_anchor_binding: None,
            scroll_anchor_rev: 0,
            scroll_anchor_pending: None,
            scrollbar_hover: Cell::new(false),
            dragging_thumb: false,
            drag_vertical: true,
            drag_grab: 0.0,
            outline: false,
            outline_side: OutlineSide::default(),
            outline_rail_hover: Cell::new(false),
            outline_open: Cell::new(false),
            outline_px: theme.font_size_small(),
            outline_radius: theme.radius_md(),
            outline_bg: colors.outline_bg,
            outline_border: colors.outline_border,
            outline_hover_bg: colors.outline_hover_bg,
            outline_text: colors.outline_text,
            outline_accent: colors.outline_accent,
            outline_hover: Cell::new(None),
            outline_scroll: Cell::new(0),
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

    /// 绑定「换文档重置」：revision 变化时无视贴底钉，在下一帧布局完成后
    /// 把纵向偏移吸到底部并重新钉底（横向归零）。
    ///
    /// 与 [`Self::bind_follow_bottom`] 的分工：后者跟随同一份内容的增量
    /// （流式输出），用户上滚解钉后不拽回；本绑定表达整份内容被替换
    /// （如切换会话、换文档）。旧文档的偏移不能带进新文档：若旧偏移超过
    /// 新文档底部，非钉底态按暂态越界锚定规则不会被钳回，新文档整页落在
    /// 视口上方而空白。重置同时恢复钉底，新文档后续增量照常跟随。
    pub fn bind_reset_bottom<S: 'static>(mut self, f: impl Fn(&S) -> u64 + 'static) -> Self {
        self.reset_binding = Some(Box::new(move |state: &dyn std::any::Any| {
            f(state
                .downcast_ref::<S>()
                .expect("Scrollable 换文档重置绑定的状态类型不匹配"))
        }));
        self
    }

    /// 开启大纲导轨（2026-12-08 条 9；2026-12-09 走查 2 改「导轨占宽」；
    /// 侧位默认右缘、可选左缘，见 [`OutlineSide`]）。
    ///
    /// 子组件经 [`Widget::anchors`] 给出条目（如 Markdown 标题）；内容有
    /// ≥2 个锚点且超出视口时，右缘常驻一列**短横导轨**——开启大纲即从正文
    /// 宽度里让出导轨槽（导轨不浮在正文上，参考元宝的缩略导航）；悬停导轨
    /// 浮出不透明详情面板：常态次级色、悬停与当前条目 accent 高亮，点击条目
    /// 滚动定位。特性落在框架，产品只开关本方法。
    pub fn outline(mut self) -> Self {
        self.outline = true;
        self
    }

    /// 导轨侧位（SPEC-question-nav）：默认 [`OutlineSide::Right`]（台账大纲
    /// 现状零回归）；[`OutlineSide::Left`] 时导轨槽从正文**左侧**让出——
    /// 左缘顺序「导轨 22 | 正文 | 滚动条」（竖向滚动条恒右缘不动），悬停
    /// 面板/点击定位/可见性条件两缘同款。
    pub fn outline_side(mut self, side: OutlineSide) -> Self {
        self.outline_side = side;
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

    /// 绑定「一次性滚动到锚点」：每帧 `sync` 时闭包返回
    /// `Some((revision, anchor_index))`（`None` = 无请求）；revision 变化时
    /// 只登记待定位下标，真正的偏移调整在下一帧 `layout` 完成子件布局后执行
    /// （此时 `Widget::anchors()` 坐标与内容高度都是新值；隐藏面板不参与
    /// layout，pending 自动保留到切页后的首帧）。消费一次即失效——用户随后
    /// 自由滚动不会再被拉回；下标越界安全忽略。
    ///
    /// 状态类型 `S` 须与 [`App`](crate::App) 实现者一致。
    pub fn bind_scroll_anchor<S: 'static>(
        mut self,
        f: impl Fn(&S) -> Option<(u64, usize)> + 'static,
    ) -> Self {
        self.scroll_anchor_binding = Some(Box::new(move |state: &dyn std::any::Any| {
            f(state
                .downcast_ref::<S>()
                .expect("Scrollable 锚点定位绑定的状态类型不匹配"))
        }));
        self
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
        // 左缘导轨槽从正文左侧让出：内容右移一个让宽（右缘只缩宽不横移；
        // SPEC-question-nav）。让宽只在纵向 + 开大纲时生效，与 layout 同口径。
        let x_off = if self.outline
            && self.outline_side == OutlineSide::Left
            && self.axis == ScrollAxis::Vertical
        {
            self.outline_reserve()
        } else {
            0.0
        };
        Rect::new(
            Point::new(
                area.origin.x + x_off - self.scroll_offset.x,
                area.origin.y - self.scroll_offset.y,
            ),
            self.child_size,
        )
    }

    fn handle_wheel(&mut self, delta: (f32, f32)) {
        // 暂态越界（SPEC-block-polish T3）：滚动不放大越界——上界顶在滚动前
        // 位置，上滚平滑回合法区后再照常限幅。
        let max = self.max_offset();
        let ceiling = max.y.max(self.scroll_offset.y);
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
        self.scroll_offset.x = self.scroll_offset.x.clamp(0.0, max.x);
        self.scroll_offset.y = self.scroll_offset.y.clamp(0.0, ceiling);
        // 贴底跟随：滚离底部解钉、滚回底部再钉上（见 `bind_follow_bottom`）。
        // 在底（|偏移-底| ≤ 0.5）才算钉底——越过底的暂态越界不判钉。
        self.follow_pinned = (self.scroll_offset.y - max.y).abs() <= 0.5;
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

    /// 导轨几何（短横手柄的悬浮区，侧位跟随 `outline_side`）。未开启 /
    /// 锚点不足 / 内容未超视口 / 视口过窄 → None。
    ///
    /// 导轨落在 [`Self::outline_reserve`] 让出的槽内：右缘顺序「正文 |
    /// 导轨 22 | 滚动条」、左缘「导轨 22 | 正文 | 滚动条」，与元宝的缩略
    /// 导航同形制（2026-12-09 走查 2）。
    fn outline_rail(&self, area: Rect) -> Option<Rect> {
        // 大纲只服务纵向滚动（让宽也只在 Vertical 布局里做）：横向/双向
        // 容器挂 `.outline()` 时一律不画、不命中（review Optional）。
        if !self.outline || self.axis != ScrollAxis::Vertical {
            return None;
        }
        if self.child.anchors().len() < 2 {
            return None;
        }
        if self.child_size.height <= self.viewport_size.height + 1.0 {
            return None;
        }
        if area.size.width < 200.0 {
            return None;
        }
        let w = OUTLINE_RAIL_W;
        let h = 88.0;
        let x = match self.outline_side {
            OutlineSide::Right => {
                area.origin.x + area.size.width - self.track_width - OUTLINE_RAIL_GAP - w
            }
            OutlineSide::Left => area.origin.x + OUTLINE_RAIL_GAP,
        };
        Some(Rect::from_xywh(
            x,
            area.origin.y + (area.size.height - h) * 0.5,
            w,
            h,
        ))
    }

    /// 大纲让出的槽宽（导轨 + 两侧间距；右缘/左缘同值——右缘缩宽不横移，
    /// 左缘缩宽并右移，见 [`Self::child_area`]）。开启大纲即生效——布局不随
    /// 锚点/溢出的出现消失而抖动。
    fn outline_reserve(&self) -> f32 {
        if self.outline {
            OUTLINE_RAIL_W + OUTLINE_RAIL_GAP * 2.0
        } else {
            0.0
        }
    }

    /// 大纲详情面板几何（展开态）：(面板矩形, 显示条目数)。
    /// 只在 `outline_open`（悬停导轨/面板）时给出。
    fn outline_geometry(&self, area: Rect) -> Option<(Rect, usize)> {
        if !self.outline || !self.outline_open.get() || self.axis != ScrollAxis::Vertical {
            return None;
        }
        // 与导轨同一溢出口径：悬停期间内容缩到一屏内时，面板随之收起
        //（不再等下一次鼠标移动；review Optional）。
        if self.child_size.height <= self.viewport_size.height + 1.0 {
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
        let x = match self.outline_side {
            OutlineSide::Right => {
                area.origin.x + area.size.width - self.track_width - 14.0 - panel_w
            }
            OutlineSide::Left => area.origin.x + 14.0,
        };
        let y = area.origin.y + 12.0 + ((area.size.height - 24.0 - panel_h) * 0.5).max(0.0);
        Some((Rect::from_xywh(x, y, panel_w, panel_h), rows))
    }

    fn outline_row_h(&self) -> f32 {
        f32::from(self.outline_px) + 12.0
    }

    /// 大纲面板滚动起点（绝对锚点下标；无溢出/越界自动 clamp）。
    fn outline_offset(&self, rows: usize) -> usize {
        let total = self.child.anchors().len();
        let max = total.saturating_sub(rows);
        let offset = self.outline_scroll.get().min(max);
        if offset != self.outline_scroll.get() {
            self.outline_scroll.set(offset);
        }
        offset
    }

    /// 大纲面板滚轮滚动（SPEC-ledger-status-outline T5）：一格至少一行、
    /// 像素增量按 25 折算行数；滚后清 hover（指针下条目已变，待下次移动重算）。
    fn scroll_outline(&mut self, area: Rect, delta: (f32, f32)) {
        let Some((_, rows)) = self.outline_geometry(area) else {
            return;
        };
        let total = self.child.anchors().len();
        if total <= rows || delta.1 == 0.0 {
            return;
        }
        let max = total - rows;
        let step = ((delta.1.abs() / 25.0).ceil() as usize).max(1);
        let current = self.outline_offset(rows);
        let next = if delta.1 > 0.0 {
            current.saturating_sub(step)
        } else {
            (current + step).min(max)
        };
        self.outline_scroll.set(next);
        self.outline_hover.set(None);
    }

    /// 大纲条目命中（返回绝对锚点下标：滚动起点 + 可见行号）。
    fn outline_entry_at(&self, area: Rect, p: Point) -> Option<usize> {
        let (panel, rows) = self.outline_geometry(area)?;
        if !panel.contains(p) {
            return None;
        }
        let row = ((p.y - panel.origin.y - 10.0) / self.outline_row_h()).floor();
        if row < 0.0 {
            return None;
        }
        let row = row as usize;
        if row >= rows {
            return None;
        }
        let idx = self.outline_offset(rows) + row;
        (idx < self.child.anchors().len()).then_some(idx)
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
        // 面板内非条目处按压：同样吞掉——否则会穿到面板底下的正文触发
        // 文本拖选（2026-12-09 走查 3 的「穿透」不只视觉）。
        if self
            .outline_geometry(area)
            .is_some_and(|(rect, _)| rect.contains(p))
        {
            return Some(EventResult::Consumed);
        }
        // 导轨按压：不让点击穿到正文触发拖选；面板已因悬停展开。
        if self.outline_rail(area).is_some_and(|r| r.contains(p)) {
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
        // 与 handle_wheel 同式（review 统一）：在底才算钉底。
        self.follow_pinned = (self.scroll_offset.y - self.max_offset().y).abs() <= 0.5;
    }

    /// 导轨（收起态）绘制：一列短横手柄（侧位跟随 `outline_side`）；
    /// 悬停/展开时转 accent 色。
    fn draw_outline_rail(&self, area: Rect, rects: &mut RectBatch) {
        let Some(rail) = self.outline_rail(area) else {
            return;
        };
        let active = self.outline_open.get() || self.outline_rail_hover.get();
        let color = if active {
            self.outline_accent
        } else {
            self.outline_text
        };
        // 短横手柄：一目一横、按实际条目数排布（2026-12-13 优化——原固定 4 条）。
        for dash in outline_rail_dashes(self.child.anchors().len(), rail) {
            rects.push_rect(dash, color, 1.0);
        }
    }

    /// 大纲面板绘制（覆盖在内容与滚动条之上，浮卡位置侧位跟随）。
    fn draw_outline(&self, area: Rect, rects: &mut RectBatch, texts: &mut TextBatch) {
        // 导轨常驻；面板只在展开态覆盖绘制。
        self.draw_outline_rail(area, rects);
        let Some((panel, rows)) = self.outline_geometry(area) else {
            return;
        };
        let anchors = self.child.anchors();
        // 面板开**新渲染层**（2026-12-09 第二次走查「文本还是重叠」的根因）：
        // 同层里文本批恒在矩形批之后绘制——面板底矩形挡不住正文本帧的文本，
        // 正文会透到面板之上。只有跨层（矩形→文本整层叠放）才盖得住。
        rects.push_layer();
        texts.push_layer();
        // 不透明底 + 细描边：面板是浮卡，底下正文不得透出。
        rects.push_rect(panel, self.outline_bg, self.outline_radius);
        rects.push_rounded_border(panel, self.outline_border, self.outline_radius, 1.0);
        texts.push_clip(panel);
        let row_h = self.outline_row_h();
        let hover = self.outline_hover.get();
        let current = anchors
            .iter()
            .rposition(|(_, y)| *y <= self.scroll_offset.y + 1.0);
        let px = self.outline_px;
        let ascent = texts.ascent(f32::from(px));
        let offset = self.outline_offset(rows);
        let end = (offset + rows).min(anchors.len());
        for (row_index, anchor) in anchors[offset..end].iter().enumerate() {
            let i = offset + row_index;
            let top = panel.origin.y + 10.0 + row_index as f32 * row_h;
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
            // 截断走规范助手（`fit::ellipsize_tail`，截断补 `…`）——替换原
            // 手写逐字裁剪环；与 topic_list/toast 同一口径（review O2）。
            let label = crate::text::fit::ellipsize_tail(
                &anchor.0,
                (panel.size.width - 26.0).max(1.0),
                |s| texts.measure(s, px),
            );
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
            self.outline_border = c.outline_border;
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
        if let Some(binding) = &self.reset_binding {
            let rev = binding(state);
            if rev != self.reset_rev {
                self.reset_rev = rev;
                self.reset_pending = true;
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
        if let Some(request) = self
            .scroll_anchor_binding
            .as_ref()
            .and_then(|binding| binding(state))
            && request.0 != self.scroll_anchor_rev
        {
            self.scroll_anchor_rev = request.0;
            self.scroll_anchor_pending = Some(request.1);
        }
    }

    fn animate(&mut self, ctx: &crate::app::AnimationCtx) {
        self.child.animate(ctx);
    }

    fn layout(&mut self, constraints: Constraints, texts: &mut TextBatch) -> Size {
        let viewport = constraints.max();
        // 视口尺寸变化（最大化/还原、拖拽改宽、DPI 切换、隐藏页切回）与内容
        // 自身变矮须分开处理：前者必须重新限幅，后者走暂态越界锚定（见下方）。
        let viewport_changed = viewport != self.viewport_size;
        self.viewport_size = viewport;
        // 2026-12-09 走查 2：大纲导轨**占宽**——开启大纲时正文宽度让出右缘
        // 导轨槽（导轨不再浮在正文上）。其余页/无大纲容器不受影响。
        self.child_size = self.child.layout(
            match self.axis {
                ScrollAxis::Vertical => {
                    let content_w = (self.viewport_size.width - self.outline_reserve()).max(1.0);
                    Constraints::loose(Size::new(content_w, MAX_CONTENT_SIZE))
                }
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
        // 换文档重置：整份内容已替换，旧偏移不得带进新文档（旧偏移越界会
        // 整页落在视口上方而空白）；无视钉底强制吸底、重新钉底并把横向归零。
        if self.reset_pending {
            self.reset_pending = false;
            self.follow_pinned = true;
            self.scroll_offset.x = 0.0;
            self.scroll_offset.y = self.max_offset().y;
            self.clamp_offset();
        }
        // 跟随底部：内容高度已定, 此刻吸附才是真正的最底部 (sync 时尺寸还旧)。
        // 只有钉着才吸——用户上滚后新内容到达不得拽回（2026-12-07 条 16）。
        if self.follow_pending {
            self.follow_pending = false;
            if self.follow_pinned {
                self.scroll_offset.y = self.max_offset().y;
            }
        }
        // 一次性锚点定位（SPEC-ledger-reference-links）：在子件布局完成后
        // 按最新锚点 y 置顶并夹紧到最大滚动距离；消费一次即清 pending。
        // 视口零尺寸（窗口最小化/尚未就绪）不消费，留待下一次有效 layout。
        if self.viewport_size.height > 0.0
            && let Some(index) = self.scroll_anchor_pending.take()
            && let Some((_, y)) = self.child.anchors().get(index)
        {
            let max = self.max_offset();
            self.scroll_offset.x = self.scroll_offset.x.clamp(0.0, max.x);
            self.scroll_offset.y = (*y).clamp(0.0, max.y);
            self.follow_pinned = false;
        }
        // 滚动限幅：钉底用户照常贴底（跟随语义，条 16）；非钉底且视口未变时
        // 不强钳上界——暂态越界锚定（SPEC-block-polish T3）：内容自身变矮
        // （折叠过程块等）时保持原位（点击目标不动），用户下次滚动或内容增长
        // 自然回合法区。**视口变化例外**：最大化/改宽让内容随宽度回流骤矮，
        // 旧偏移可能越过整个内容底 → 视口整页空白（2026-12-22 台账最大化
        // 报修）；视口尺寸一变即钳回合法区。
        if self.follow_pinned || viewport_changed {
            self.clamp_offset();
        } else {
            let max = self.max_offset();
            self.scroll_offset.x = self.scroll_offset.x.clamp(0.0, max.x);
            self.scroll_offset.y = self.scroll_offset.y.max(0.0);
        }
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
        // 大纲导轨（条 9；侧位跟随 `outline_side`）。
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
                // 报修 5：悬停右缘导轨/面板 → 展开；离开两者 → 收起。
                let rail_hit = self.outline_rail(area).is_some_and(|r| r.contains(*p));
                let panel_hit = self
                    .outline_geometry(area)
                    .is_some_and(|(r, _)| r.contains(*p));
                self.outline_rail_hover.set(rail_hit);
                // 面板几何只在展开态有效，因此 panel_hit 隐含「原本已展开」。
                self.outline_open.set(rail_hit || panel_hit);
                if !(rail_hit || panel_hit) {
                    // 离开导轨/面板即收起并回到列表顶部（下次悬停从头看）。
                    self.outline_scroll.set(0);
                }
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
                self.outline_rail_hover.set(false);
                self.outline_open.set(false);
                self.outline_scroll.set(0);
                self.dragging_thumb = false;
                self.child.event(event, child_area, msgs);
                return EventResult::Ignored;
            }
            Event::MouseWheel { delta, .. } if inside => {
                // SPEC-ledger-status-outline T5：大纲面板展开且锚点溢出时，
                // 滚轮优先滚动面板列表（不滚正文）；无溢出/未展开走原路。
                let outline_overflow = self.outline_open.get()
                    && self
                        .outline_geometry(area)
                        .is_some_and(|(_, rows)| self.child.anchors().len() > rows);
                if outline_overflow {
                    self.scroll_outline(area, *delta);
                    return EventResult::Consumed;
                }
                // 子件优先（SPEC-block-scrollback）：可滚子区（如消息行内
                // 过程块限高窗口）消费滚轮时外层不滚；子件忽略才滚本层。
                if self.child.event(event, child_area, msgs) == EventResult::Consumed {
                    return EventResult::Consumed;
                }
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

    /// 导轨/大纲面板（可点）→ 手型光标。
    ///
    /// 面板内非条目处（内边距）也算面板本体：面板是不透明卡片，光标不该
    /// 回落成底下正文的 I 型（review Nit）。
    fn cursor_icon(&self) -> Option<crate::CursorIcon> {
        (self.outline_rail_hover.get()
            || self.outline_open.get()
            || self.outline_hover.get().is_some())
        .then_some(crate::CursorIcon::Pointer)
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

    /// SPEC-block-scrollback：子件消费滚轮时外层不滚（如消息行内过程块限高
    /// 窗口的块内回看）；子件忽略才走外层滚动。
    #[test]
    fn child_consumed_wheel_does_not_scroll_outer() {
        struct WheelProbe {
            consume: Rc<RefCell<bool>>,
            seen: Rc<RefCell<usize>>,
        }
        impl Widget for WheelProbe {
            fn layout(&mut self, _c: Constraints, _t: &mut TextBatch) -> Size {
                Size::new(100.0, 500.0)
            }
            fn paint(&self, _a: Rect, _r: &mut RectBatch, _t: &mut TextBatch) {}
            fn event(&mut self, event: &Event, _a: Rect, _m: &mut MsgQueue) -> EventResult {
                if matches!(event, Event::MouseWheel { .. }) {
                    *self.seen.borrow_mut() += 1;
                    if *self.consume.borrow() {
                        return EventResult::Consumed;
                    }
                }
                EventResult::Ignored
            }
            fn children(&self) -> &[Node] {
                &[]
            }
            fn children_mut(&mut self) -> &mut [Node] {
                &mut []
            }
        }
        let mut texts = TextBatch::new();
        let area = Rect::from_xywh(0.0, 0.0, 100.0, 100.0);
        let consume = Rc::new(RefCell::new(true));
        let seen = Rc::new(RefCell::new(0usize));
        let mut scroll = Scrollable::new(WheelProbe {
            consume: Rc::clone(&consume),
            seen: Rc::clone(&seen),
        });
        scroll.layout(Constraints::tight(Size::new(100.0, 100.0)), &mut texts);
        let wheel = Event::MouseWheel {
            delta: (0.0, -5.0),
            position: Point::new(50.0, 50.0),
            shift: false,
            ctrl: false,
            alt: false,
        };
        let result = scroll.event(&wheel, area, &mut Vec::new());
        assert_eq!(result, EventResult::Consumed);
        assert_eq!(*seen.borrow(), 1, "滚轮应先派发子件");
        assert!(
            scroll.scroll_offset.y.abs() < f32::EPSILON,
            "子件消费时外层不滚"
        );

        // 子件忽略：外层照旧滚动。
        *consume.borrow_mut() = false;
        let result = scroll.event(&wheel, area, &mut Vec::new());
        assert_eq!(result, EventResult::Consumed);
        assert!(
            scroll.scroll_offset.y > 0.0,
            "子件忽略时外层滚动：{}",
            scroll.scroll_offset.y
        );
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

    /// 高度可变子件（暂态越界锚定复现；SPEC-block-polish T3）。
    struct ShrinkProbe {
        h: Rc<RefCell<f32>>,
    }

    impl Widget for ShrinkProbe {
        fn sync(&mut self, _: &dyn std::any::Any) {}

        fn layout(&mut self, c: Constraints, _: &mut TextBatch) -> Size {
            c.constrain(Size::new(50.0, *self.h.borrow()))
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
    }

    /// T3 复现（SPEC-block-polish 判据①）：非钉底、近底部位置内容变矮 →
    /// 偏移不得被拽到新底（点击目标原位 = 暂态越界锚定）；流式 rev 到达也不吸底。
    #[test]
    fn shrink_keeps_offset_when_not_pinned() {
        let h = Rc::new(RefCell::new(1000.0f32));
        let mut texts = TextBatch::new();
        let mut scroll = Scrollable::new(ShrinkProbe { h: Rc::clone(&h) })
            .scroll_speed(1.0)
            .bind_follow_bottom(|rev: &u64| *rev);
        scroll.layout(Constraints::tight(Size::new(100.0, 100.0)), &mut texts);
        // 滚到近底部但非底部：offset 850（max 900），解钉。
        scroll.handle_wheel((0.0, -850.0));
        assert_eq!(scroll.scroll_offset.y, 850.0);
        assert!(!scroll.follow_pinned);
        // 内容变矮 300（等价折叠）：max 600，offset 越界。
        *h.borrow_mut() = 700.0;
        scroll.layout(Constraints::tight(Size::new(100.0, 100.0)), &mut texts);
        assert_eq!(
            scroll.scroll_offset.y, 850.0,
            "非钉底变矮不得拽走（暂态越界锚定）"
        );
        // 流式 rev 到达：越界态不得吸底。
        scroll.sync(&1u64);
        scroll.layout(Constraints::tight(Size::new(100.0, 100.0)), &mut texts);
        assert_eq!(scroll.scroll_offset.y, 850.0, "越界态 rev 不吸底");
    }

    /// 2026-12-22 报修（台账最大化后空白）：非钉底偏移不得跨视口尺寸变化沿用——
    /// 窗高不变、仅宽度拉宽（最大化）时内容随宽度回流变矮，旧偏移越过整份内容底，
    /// 视口整页空白。视口变化必须重新钳回合法区；同一视口内内容自身变矮仍走
    /// 暂态越界锚定（SPEC-block-polish T3 不回归）。
    #[test]
    fn viewport_resize_clamps_offset_after_reflow_shrink() {
        let h = Rc::new(RefCell::new(3000.0f32));
        let mut texts = TextBatch::new();
        let mut scroll = Scrollable::new(ShrinkProbe { h: Rc::clone(&h) }).scroll_speed(1.0);
        // 窄窗：内容 3000，视口 960x800；滚到 2100（非钉底，max 2200）。
        scroll.layout(Constraints::tight(Size::new(960.0, 800.0)), &mut texts);
        scroll.handle_wheel((0.0, -2100.0));
        assert_eq!(scroll.scroll_offset.y, 2100.0);
        assert!(!scroll.follow_pinned);
        // 最大化（窗高不变、只有宽度变化）：内容回流缩到 1400（max 600）。
        // 旧偏移 2100 > 内容高 1400 → 不钳回即整页空白。
        *h.borrow_mut() = 1400.0;
        scroll.layout(Constraints::tight(Size::new(1920.0, 800.0)), &mut texts);
        assert_eq!(
            scroll.scroll_offset.y, 600.0,
            "视口尺寸变化后必须钳回合法区（否则整页空白）"
        );
        // 视口未变、内容再变矮（等价折叠）：保持原位，不拽走点击目标。
        *h.borrow_mut() = 800.0;
        scroll.layout(Constraints::tight(Size::new(1920.0, 800.0)), &mut texts);
        assert_eq!(scroll.scroll_offset.y, 600.0, "同一视口内变矮仍暂态锚定");
    }

    /// 2026-12-16 报修（切会话空白，主题切换后复现）：换文档重置绑定在
    /// revision 变化时无视贴底钉，强制吸底并重新钉底——旧偏移不得越界带进
    /// 新文档（旧实现非钉底态偏移留 850 越出新内容，整页空白）。
    #[test]
    fn reset_bottom_forces_bottom_when_unpinned_and_content_shrinks() {
        struct State {
            follow_rev: u64,
            reset_rev: u64,
        }
        let h = Rc::new(RefCell::new(1000.0f32));
        let mut texts = TextBatch::new();
        let mut scroll = Scrollable::new(ShrinkProbe { h: Rc::clone(&h) })
            .scroll_speed(1.0)
            .bind_follow_bottom(|s: &State| s.follow_rev)
            .bind_reset_bottom(|s: &State| s.reset_rev);
        scroll.layout(Constraints::tight(Size::new(100.0, 100.0)), &mut texts);
        // 长会话里上滚：非钉底，offset 850（max 900）。
        scroll.handle_wheel((0.0, -850.0));
        assert_eq!(scroll.scroll_offset.y, 850.0);
        assert!(!scroll.follow_pinned);
        // 换到更短会话（内容 300 → max 200）：重置 revision 变化。
        *h.borrow_mut() = 300.0;
        scroll.sync(&State {
            follow_rev: 1,
            reset_rev: 1,
        });
        scroll.layout(Constraints::tight(Size::new(100.0, 100.0)), &mut texts);
        assert_eq!(scroll.scroll_offset.y, 200.0, "换文档必须吸到新文档底部");
        assert!(scroll.follow_pinned, "换文档后恢复贴底跟随");
        // 新文档里的后续增量仍走跟随语义（非换文档不被重置拽回）。
        scroll.handle_wheel((0.0, 150.0));
        assert_eq!(scroll.scroll_offset.y, 50.0);
        assert!(!scroll.follow_pinned);
        scroll.sync(&State {
            follow_rev: 2,
            reset_rev: 1,
        });
        scroll.layout(Constraints::tight(Size::new(100.0, 100.0)), &mut texts);
        assert_eq!(
            scroll.scroll_offset.y, 50.0,
            "reset rev 未变不得拽回用户上滚"
        );
    }

    /// 换文档重置对更长的新文档同样生效：不沿用旧文档的中段偏移。
    #[test]
    fn reset_bottom_positions_longer_new_document_at_bottom() {
        struct State {
            follow_rev: u64,
            reset_rev: u64,
        }
        let h = Rc::new(RefCell::new(1000.0f32));
        let mut texts = TextBatch::new();
        let mut scroll = Scrollable::new(ShrinkProbe { h: Rc::clone(&h) })
            .scroll_speed(1.0)
            .bind_follow_bottom(|s: &State| s.follow_rev)
            .bind_reset_bottom(|s: &State| s.reset_rev);
        scroll.layout(Constraints::tight(Size::new(100.0, 100.0)), &mut texts);
        scroll.handle_wheel((0.0, -500.0));
        assert_eq!(scroll.scroll_offset.y, 500.0);
        assert!(!scroll.follow_pinned);
        *h.borrow_mut() = 2000.0;
        scroll.sync(&State {
            follow_rev: 1,
            reset_rev: 1,
        });
        scroll.layout(Constraints::tight(Size::new(100.0, 100.0)), &mut texts);
        assert_eq!(scroll.scroll_offset.y, 1900.0, "更长新文档也应从底部开始");
        assert!(scroll.follow_pinned);
    }

    /// 钉底用户保持贴底（跟随语义零回退，条 16）。
    #[test]
    fn shrink_keeps_pinned_user_at_bottom() {
        let h = Rc::new(RefCell::new(1000.0f32));
        let mut texts = TextBatch::new();
        let mut scroll = Scrollable::new(ShrinkProbe { h: Rc::clone(&h) })
            .scroll_speed(1.0)
            .bind_follow_bottom(|rev: &u64| *rev);
        scroll.layout(Constraints::tight(Size::new(100.0, 100.0)), &mut texts);
        scroll.handle_wheel((0.0, -900.0));
        assert!(scroll.follow_pinned);
        *h.borrow_mut() = 700.0;
        scroll.layout(Constraints::tight(Size::new(100.0, 100.0)), &mut texts);
        assert_eq!(scroll.scroll_offset.y, 600.0, "钉底用户贴新底（跟随语义）");
    }

    /// 暂态越界期间：上滚平滑回合法区、滚动不放大越界、不误判钉底。
    #[test]
    fn overscrolled_wheel_recovers_smoothly() {
        let h = Rc::new(RefCell::new(1000.0f32));
        let mut texts = TextBatch::new();
        let mut scroll = Scrollable::new(ShrinkProbe { h: Rc::clone(&h) }).scroll_speed(1.0);
        scroll.layout(Constraints::tight(Size::new(100.0, 100.0)), &mut texts);
        scroll.handle_wheel((0.0, -850.0));
        *h.borrow_mut() = 700.0;
        scroll.layout(Constraints::tight(Size::new(100.0, 100.0)), &mut texts);
        assert_eq!(scroll.scroll_offset.y, 850.0);
        // 上滚一小格：平滑减，不先弹到底。
        scroll.handle_wheel((0.0, 50.0));
        assert_eq!(scroll.scroll_offset.y, 800.0, "上滚平滑回合法区");
        assert!(!scroll.follow_pinned, "越界不得误判钉底");
        // 下滚不放大越界（顶在滚动前位置）。
        scroll.handle_wheel((0.0, -10.0));
        assert_eq!(scroll.scroll_offset.y, 800.0, "越界不因滚动放大");
        // 连续上滚回合法区后照常滚动。
        scroll.handle_wheel((0.0, 500.0));
        assert_eq!(scroll.scroll_offset.y, 300.0, "回合法区后正常滚动");
    }

    /// 越界期间滑块不出轨道（绘制钳位回归锁）。
    #[test]
    fn thumb_stays_in_track_while_overscrolled() {
        let h = Rc::new(RefCell::new(1000.0f32));
        let mut texts = TextBatch::new();
        let mut scroll = Scrollable::new(ShrinkProbe { h: Rc::clone(&h) }).scroll_speed(1.0);
        scroll.layout(Constraints::tight(Size::new(100.0, 100.0)), &mut texts);
        scroll.handle_wheel((0.0, -850.0));
        *h.borrow_mut() = 700.0;
        scroll.layout(Constraints::tight(Size::new(100.0, 100.0)), &mut texts);
        let area = Rect::from_xywh(0.0, 0.0, 100.0, 100.0);
        let thumb = scroll.v_thumb_rect(area).expect("内容超高应有滑块");
        let track = scroll.v_track(area, scroll.track_width).expect("应有轨道");
        assert!(
            thumb.origin.y + thumb.size.height <= track.origin.y + track.size.height + 0.5,
            "越界期滑块不得画出轨道"
        );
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

    /// 2026-12-08 条 9 / 报修 5：悬停导轨浮出面板，点击条目定位到锚点。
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
        scroll.layout(Constraints::tight(Size::new(400.0, 200.0)), &mut texts);
        let mut msgs = MsgQueue::new();
        // 悬停导轨 → 面板展开。
        let rail = scroll.outline_rail(area).expect("溢出内容应有导轨");
        scroll.event(
            &Event::CursorMoved(Point::new(rail.origin.x + 4.0, rail.origin.y + 4.0)),
            area,
            &mut msgs,
        );
        let (panel, rows) = scroll.outline_geometry(area).expect("悬停导轨后应有面板");
        assert_eq!(rows, 3);
        let row_h = scroll.outline_row_h();
        let p = Point::new(panel.origin.x + 20.0, panel.origin.y + 10.0 + row_h * 2.5);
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
        // 指针离开导轨与面板 → 收起。
        scroll.event(&Event::CursorMoved(Point::new(10.0, 10.0)), area, &mut msgs);
        assert!(
            scroll.outline_geometry(area).is_none(),
            "离开导轨/面板后面板应收起"
        );
    }

    /// SPEC-ledger-status-outline T5：大纲面板锚点溢出时滚轮滚面板（正文不动），
    /// 滚到底可点击定位末条；离开面板收起并复位顶部。
    #[test]
    fn outline_panel_scrolls_overflowing_anchors() {
        let anchors: Vec<(String, f32)> = (0..12)
            .map(|i| (format!("锚点{i}"), i as f32 * 300.0))
            .collect();
        let mut scroll = Scrollable::new(AnchorProbe {
            anchors,
            height: 4000.0,
        })
        .outline();
        let area = Rect::from_xywh(0.0, 0.0, 400.0, 200.0);
        let mut texts = TextBatch::new();
        scroll.layout(Constraints::tight(Size::new(400.0, 200.0)), &mut texts);
        let mut msgs = MsgQueue::new();
        let rail = scroll.outline_rail(area).expect("溢出内容应有导轨");
        let rail_point = Point::new(rail.origin.x + 4.0, rail.origin.y + 4.0);
        scroll.event(&Event::CursorMoved(rail_point), area, &mut msgs);
        let (panel, rows) = scroll.outline_geometry(area).expect("悬停后应有面板");
        assert!(rows < 12, "前提：锚点数超过一屏行数（rows={rows}）");
        assert_eq!(scroll.outline_offset(rows), 0);

        // 滚轮向下 1 行（delta -25）：面板列表滚动，正文偏移不动。
        scroll.event(
            &Event::MouseWheel {
                delta: (0.0, -25.0),
                position: rail_point,
                shift: false,
                ctrl: false,
                alt: false,
            },
            area,
            &mut msgs,
        );
        assert_eq!(scroll.outline_offset(rows), 1, "一格面板下移一行");
        assert_eq!(scroll.scroll_offset.y, 0.0, "滚面板不滚正文");

        // 滚后第一可见行 = 绝对锚点 1（y=300）。
        let row_h = scroll.outline_row_h();
        let first_visible = Point::new(panel.origin.x + 20.0, panel.origin.y + 10.0 + row_h * 0.5);
        scroll.event(
            &Event::MouseInput {
                button: MouseButton::Left,
                pressed: true,
                position: first_visible,
            },
            area,
            &mut msgs,
        );
        assert!(
            (scroll.scroll_offset.y - 300.0).abs() < 1.0,
            "滚后首行应定位到第 2 条锚点（实际 {}）",
            scroll.scroll_offset.y
        );

        // 大滚轮到底 → clamp 到末屏；最后一行定位到末条锚点（y=3300）。
        scroll.event(
            &Event::MouseWheel {
                delta: (0.0, -500.0),
                position: rail_point,
                shift: false,
                ctrl: false,
                alt: false,
            },
            area,
            &mut msgs,
        );
        assert_eq!(scroll.outline_offset(rows), 12 - rows, "滚到底 clamp");
        let last_visible = Point::new(
            panel.origin.x + 20.0,
            panel.origin.y + 10.0 + row_h * (rows as f32 - 0.5),
        );
        scroll.event(
            &Event::MouseInput {
                button: MouseButton::Left,
                pressed: true,
                position: last_visible,
            },
            area,
            &mut msgs,
        );
        assert!(
            (scroll.scroll_offset.y - 3300.0).abs() < 1.0,
            "末行应定位到末条锚点（实际 {}）",
            scroll.scroll_offset.y
        );

        // 离开面板 → 收起并复位滚动起点；再次悬停从顶部开始。
        scroll.event(&Event::CursorMoved(Point::new(10.0, 10.0)), area, &mut msgs);
        assert!(scroll.outline_geometry(area).is_none());
        assert_eq!(scroll.outline_scroll.get(), 0, "收起即复位滚动起点");
        scroll.event(&Event::CursorMoved(rail_point), area, &mut msgs);
        assert_eq!(scroll.outline_offset(rows), 0, "再开回到顶部");
    }

    /// SPEC-ledger-status-outline T5 回归锁：面板无溢出（锚点 ≤ 一屏行数）
    /// 时滚轮仍走原路滚正文，不被大纲吞掉。
    #[test]
    fn outline_wheel_without_overflow_still_scrolls_content() {
        let mut scroll = Scrollable::new(AnchorProbe {
            anchors: vec![("甲".into(), 0.0), ("乙".into(), 400.0)],
            height: 1000.0,
        })
        .outline();
        let area = Rect::from_xywh(0.0, 0.0, 400.0, 200.0);
        let mut texts = TextBatch::new();
        scroll.layout(Constraints::tight(Size::new(400.0, 200.0)), &mut texts);
        let mut msgs = MsgQueue::new();
        let rail = scroll.outline_rail(area).expect("溢出内容应有导轨");
        let rail_point = Point::new(rail.origin.x + 4.0, rail.origin.y + 4.0);
        scroll.event(&Event::CursorMoved(rail_point), area, &mut msgs);
        let (_, rows) = scroll.outline_geometry(area).expect("悬停后应有面板");
        assert_eq!(rows, 2, "两条锚点无溢出");
        scroll.event(
            &Event::MouseWheel {
                delta: (0.0, -25.0),
                position: rail_point,
                shift: false,
                ctrl: false,
                alt: false,
            },
            area,
            &mut msgs,
        );
        assert_eq!(scroll.outline_offset(rows), 0);
        assert!(
            (scroll.scroll_offset.y - 800.0).abs() < 1.0,
            "无溢出时滚轮照旧滚正文（实际 {}）",
            scroll.scroll_offset.y
        );
    }

    /// SPEC-question-nav T1：左缘导轨镜像——导轨贴左槽、正文让宽右移、
    /// 悬停面板贴左、条目点击滚动定位（命中逻辑两缘共用）。
    #[test]
    fn outline_left_mirrors_rail_panel_and_content_offset() {
        let mut scroll = Scrollable::new(AnchorProbe {
            anchors: vec![
                ("甲".into(), 0.0),
                ("乙".into(), 400.0),
                ("丙".into(), 800.0),
            ],
            height: 1000.0,
        })
        .outline()
        .outline_side(OutlineSide::Left);
        let area = Rect::from_xywh(0.0, 0.0, 400.0, 200.0);
        let mut texts = TextBatch::new();
        scroll.layout(Constraints::tight(Size::new(400.0, 200.0)), &mut texts);
        // 导轨贴左槽（右缘版贴右）。
        let rail = scroll.outline_rail(area).expect("溢出内容应有导轨");
        assert_eq!(rail.origin.x, OUTLINE_RAIL_GAP, "左缘导轨贴左槽");
        // 正文让宽右移（child_area 是 paint/event 共用真源）。
        let reserve = OUTLINE_RAIL_W + OUTLINE_RAIL_GAP * 2.0;
        assert_eq!(
            scroll.child_area(area).origin.x,
            area.origin.x + reserve,
            "左缘正文应右移让出导轨槽"
        );
        // 悬停左缘导轨 → 面板贴左展开。
        let mut msgs = MsgQueue::new();
        scroll.event(
            &Event::CursorMoved(Point::new(rail.origin.x + 4.0, rail.origin.y + 4.0)),
            area,
            &mut msgs,
        );
        let (panel, rows) = scroll.outline_geometry(area).expect("悬停导轨后应有面板");
        assert_eq!(rows, 3);
        assert!(
            panel.origin.x <= area.origin.x + reserve,
            "左缘面板应贴左（panel.x={}）",
            panel.origin.x
        );
        // 条目点击滚动定位（与右缘同一条代码路径）。
        let row_h = scroll.outline_row_h();
        let p = Point::new(panel.origin.x + 20.0, panel.origin.y + 10.0 + row_h * 2.5);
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

    /// SPEC-question-nav T1：默认右缘回归锁——不调 `.outline_side()` 时
    /// 导轨位置/正文让宽与现状逐项一致（台账大纲零回归）。
    #[test]
    fn outline_default_right_stays_put() {
        let mut scroll = Scrollable::new(AnchorProbe {
            anchors: vec![("甲".into(), 0.0), ("乙".into(), 400.0)],
            height: 1000.0,
        })
        .outline();
        let area = Rect::from_xywh(0.0, 0.0, 400.0, 200.0);
        let mut texts = TextBatch::new();
        scroll.layout(Constraints::tight(Size::new(400.0, 200.0)), &mut texts);
        let rail = scroll.outline_rail(area).expect("溢出内容应有导轨");
        assert_eq!(
            rail.origin.x,
            area.origin.x + area.size.width
                - scroll.track_width
                - OUTLINE_RAIL_GAP
                - OUTLINE_RAIL_W,
            "默认右缘导轨位置不变"
        );
        assert_eq!(
            scroll.child_area(area).origin.x,
            area.origin.x - scroll.scroll_offset.x,
            "右缘正文不横移（让宽只缩宽）"
        );
    }

    /// 缩略导航短横按实际条目数显示（2026-12-13 优化）：一目一横——默认
    /// 6px 节奏、多条目压向 2px 下限、装不下封顶保底间距；4 条目与旧固定
    /// 4 杠几何逐像素一致（回归锁）。
    #[test]
    fn outline_rail_dashes_follow_entry_count() {
        let rail = Rect::from_xywh(0.0, 0.0, 22.0, 88.0);
        // 旧固定 4 杠的几何逐像素回归锁（10×2 居中、6px 节奏）。
        let d4 = outline_rail_dashes(4, rail);
        assert_eq!(d4.len(), 4);
        for (i, r) in d4.iter().enumerate() {
            assert_eq!(r.origin.x, 6.0);
            assert_eq!(r.origin.y, 31.0 + i as f32 * 8.0);
            assert_eq!(r.size.width, 10.0);
            assert_eq!(r.size.height, 2.0);
        }
        // 两条目：同节奏。
        let d2 = outline_rail_dashes(2, rail);
        assert_eq!(d2.len(), 2);
        assert!((d2[1].origin.y - d2[0].origin.y - 8.0).abs() < 0.01);
        // 十条目：节奏仍 6px（88 高装得下）。
        let d10 = outline_rail_dashes(10, rail);
        assert_eq!(d10.len(), 10);
        assert!((d10[1].origin.y - d10[0].origin.y - 8.0).abs() < 0.01);
        // 二十条目：间距压向 2px 下限，不重叠、不越界。
        let d20 = outline_rail_dashes(20, rail);
        assert_eq!(d20.len(), 20);
        let step20 = d20[1].origin.y - d20[0].origin.y;
        assert!(
            (4.0..=8.0).contains(&step20),
            "间距压缩在 2..6 横距：{step20}"
        );
        assert!(d20[19].origin.y + 2.0 <= 88.0 + 0.01);
        // 超载封顶：保底间距不破。
        let d100 = outline_rail_dashes(100, rail);
        assert!(d100.len() <= 22, "封顶：{}", d100.len());
        let step100 = d100[1].origin.y - d100[0].origin.y;
        assert!(step100 >= 3.99, "保底 2px 横距 + 2px 横高：{step100}");
        // 居中：首尾到轨缘等距。
        let top = d100[0].origin.y;
        let bottom = 88.0 - (d100[d100.len() - 1].origin.y + 2.0);
        assert!((top - bottom).abs() < 0.5, "整体居中：{top} vs {bottom}");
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

    /// 2026-12-09 走查 2：大纲导轨**占宽**——开启大纲后正文宽度让出右缘导轨槽
    /// （导轨不浮在正文上，参考元宝缩略导航）；导轨落在让出的槽内。未开大纲
    /// 的容器不受影响，正文仍全宽。
    #[test]
    fn outline_reserves_rail_gutter() {
        let area = Rect::from_xywh(0.0, 0.0, 400.0, 200.0);
        let mut texts = TextBatch::new();
        let seen = Rc::new(RefCell::new(0.0));
        let mut scroll = Scrollable::new(WidthProbe {
            anchors: vec![("甲".into(), 0.0), ("乙".into(), 400.0)],
            height: 1000.0,
            seen: Rc::clone(&seen),
        })
        .outline();
        scroll.layout(Constraints::tight(Size::new(400.0, 200.0)), &mut texts);
        let reserve = OUTLINE_RAIL_W + OUTLINE_RAIL_GAP * 2.0;
        assert_eq!(*seen.borrow(), 400.0 - reserve, "正文宽度应让出导轨槽");
        let rail = scroll.outline_rail(area).expect("溢出内容应有导轨");
        assert!(
            rail.origin.x >= area.origin.x + 400.0 - reserve,
            "导轨必须落在让出的槽内（rail.x={}）",
            rail.origin.x
        );
        // 面板仍只在悬停后出现。
        assert!(scroll.outline_geometry(area).is_none(), "收起态不出面板");

        // 未开大纲：正文全宽、无导轨槽。
        let plain_seen = Rc::new(RefCell::new(0.0));
        let mut plain = Scrollable::new(WidthProbe {
            anchors: vec![("甲".into(), 0.0), ("乙".into(), 400.0)],
            height: 1000.0,
            seen: Rc::clone(&plain_seen),
        });
        plain.layout(Constraints::tight(Size::new(400.0, 200.0)), &mut texts);
        assert_eq!(*plain_seen.borrow(), 400.0, "未开大纲的容器正文全宽");
        assert!(plain.outline_rail(area).is_none(), "未开大纲不出导轨");
    }

    /// 2026-12-09 走查 3：大纲面板底色必须不透明——`surface` 是玻璃色，
    /// 直接画会让底下正文透出来（「面板穿透了，和底下文本重叠」）。
    #[test]
    fn outline_panel_background_is_opaque() {
        let mut scroll = Scrollable::new(AnchorProbe {
            anchors: vec![("甲".into(), 0.0), ("乙".into(), 400.0)],
            height: 1000.0,
        })
        .outline();
        let mut texts = TextBatch::new();
        scroll.layout(Constraints::tight(Size::new(400.0, 200.0)), &mut texts);
        assert!(
            (scroll.outline_bg.a - 1.0).abs() < f32::EPSILON,
            "面板底色 alpha 必须为 1（实际 {}）",
            scroll.outline_bg.a
        );
    }

    /// 2026-12-09 走查 3：面板内非条目处的按压也要被滚动容器吞掉，不得穿到
    /// 面板底下的正文触发文本拖选。
    #[test]
    fn outline_panel_swallows_clicks_off_rows() {
        let area = Rect::from_xywh(0.0, 0.0, 400.0, 200.0);
        let mut scroll = Scrollable::new(AnchorProbe {
            anchors: vec![("甲".into(), 0.0), ("乙".into(), 400.0)],
            height: 1000.0,
        })
        .outline();
        let mut texts = TextBatch::new();
        scroll.layout(Constraints::tight(Size::new(400.0, 200.0)), &mut texts);
        let rail = scroll.outline_rail(area).expect("溢出内容应有导轨");
        let mut msgs = MsgQueue::new();
        scroll.event(
            &Event::CursorMoved(Point::new(rail.origin.x + 4.0, rail.origin.y + 4.0)),
            area,
            &mut msgs,
        );
        let (panel, _rows) = scroll.outline_geometry(area).expect("悬停导轨后应有面板");
        // 面板顶部 10px 内边距：在面板内、但不在任何条目行上。
        let p = Point::new(panel.origin.x + 10.0, panel.origin.y + 4.0);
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
            EventResult::Consumed,
            "面板内按压不得穿到正文"
        );
    }

    /// 2026-12-09 第二次走查（「导航面板文本还是重叠」）：面板必须开**新渲染
    /// 层**——同层里文本批恒在矩形批之后绘制，面板底矩形挡不住正文文本；跨层
    /// 才盖得住。矩形/文本两批的层数必须配对（渲染器 debug_assert 口径）。
    #[test]
    fn outline_panel_opens_its_own_layer() {
        let mut scroll = Scrollable::new(AnchorProbe {
            anchors: vec![("甲".into(), 0.0), ("乙".into(), 400.0)],
            height: 1000.0,
        })
        .outline();
        let area = Rect::from_xywh(0.0, 0.0, 400.0, 200.0);
        let mut texts = TextBatch::new();
        scroll.layout(Constraints::tight(Size::new(400.0, 200.0)), &mut texts);
        let rail = scroll.outline_rail(area).expect("溢出内容应有导轨");
        let mut msgs = MsgQueue::new();
        scroll.event(
            &Event::CursorMoved(Point::new(rail.origin.x + 4.0, rail.origin.y + 4.0)),
            area,
            &mut msgs,
        );
        let mut rects = RectBatch::new();
        let mut texts = TextBatch::new();
        scroll.paint(area, &mut rects, &mut texts);
        assert!(
            rects.layer_spans().len() >= 2,
            "面板应开新层（实际 {} 层）",
            rects.layer_spans().len()
        );
        assert_eq!(
            rects.layer_spans().len(),
            texts.layer_spans().len(),
            "矩形/文本层数必须配对"
        );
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

    /// 导轨只在「内容超视口且锚点 ≥2」时出现。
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
                .outline_rail(Rect::from_xywh(0.0, 0.0, 400.0, 200.0))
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
            one.outline_rail(Rect::from_xywh(0.0, 0.0, 400.0, 200.0))
                .is_none()
        );
    }

    /// review Optional：大纲只服务纵向滚动——横向/双向容器挂 `.outline()`
    /// 不画导轨、也不出面板（让宽只在 Vertical 布局里做）。
    #[test]
    fn outline_ignores_non_vertical_axes() {
        let area = Rect::from_xywh(0.0, 0.0, 400.0, 200.0);
        let mut texts = TextBatch::new();
        let mut both = Scrollable::new(AnchorProbe {
            anchors: vec![("甲".into(), 0.0), ("乙".into(), 400.0)],
            height: 1000.0,
        })
        .axis(ScrollAxis::Both)
        .outline();
        both.layout(Constraints::tight(Size::new(400.0, 200.0)), &mut texts);
        assert!(both.outline_rail(area).is_none(), "Both 轴不出导轨");
        both.outline_open.set(true);
        assert!(both.outline_geometry(area).is_none(), "Both 轴不出面板");
    }

    /// review Optional：悬停期间内容缩到一屏内 → 面板立即收起（不等下一次
    /// 鼠标移动；与导轨同一溢出口径）。
    #[test]
    fn outline_panel_hides_when_content_fits() {
        let area = Rect::from_xywh(0.0, 0.0, 400.0, 200.0);
        let mut texts = TextBatch::new();
        let mut fits = Scrollable::new(AnchorProbe {
            anchors: vec![("甲".into(), 0.0), ("乙".into(), 40.0)],
            height: 100.0,
        })
        .outline();
        fits.layout(Constraints::tight(Size::new(400.0, 200.0)), &mut texts);
        fits.outline_open.set(true);
        assert!(
            fits.outline_geometry(area).is_none(),
            "内容不溢出时面板不得显示"
        );
    }

    /// SPEC-ledger-reference-links：一次性锚点定位——sync 只登记、layout 后
    /// 置顶；消费一次后用户自由滚动不被拉回；新 revision 可再次定位；越界安全忽略。
    #[test]
    fn scroll_anchor_jumps_once_after_layout() {
        struct State {
            req: Option<(u64, usize)>,
        }
        let mut texts = TextBatch::new();
        let mut scroll = Scrollable::new(AnchorProbe {
            anchors: vec![
                ("甲".into(), 0.0),
                ("乙".into(), 300.0),
                ("丙".into(), 700.0),
            ],
            height: 1000.0,
        })
        .scroll_speed(1.0)
        .bind_scroll_anchor(|s: &State| s.req);
        let viewport = Constraints::tight(Size::new(100.0, 100.0));
        scroll.layout(viewport, &mut texts);

        scroll.sync(&State { req: Some((1, 1)) });
        assert_eq!(
            scroll.scroll_offset.y, 0.0,
            "sync 阶段不得改偏移（锚点坐标可能旧）"
        );
        scroll.layout(viewport, &mut texts);
        assert_eq!(scroll.scroll_offset.y, 300.0, "layout 后定位到目标锚点");
        assert!(!scroll.follow_pinned);

        // 用户随后滚动；同一 revision 再 sync/layout 不得拽回。
        scroll.handle_wheel((0.0, -100.0));
        assert_eq!(scroll.scroll_offset.y, 400.0);
        scroll.sync(&State { req: Some((1, 1)) });
        scroll.layout(viewport, &mut texts);
        assert_eq!(scroll.scroll_offset.y, 400.0, "一次性定位不得反复纠偏");

        // 新 revision 定位新目标。
        scroll.sync(&State { req: Some((2, 2)) });
        scroll.layout(viewport, &mut texts);
        assert_eq!(scroll.scroll_offset.y, 700.0);

        // 越界下标安全忽略且消费 pending（不卡死后续定位）。
        scroll.sync(&State { req: Some((3, 99)) });
        scroll.layout(viewport, &mut texts);
        assert_eq!(scroll.scroll_offset.y, 700.0);
        scroll.sync(&State { req: Some((4, 1)) });
        scroll.layout(viewport, &mut texts);
        assert_eq!(scroll.scroll_offset.y, 300.0);

        // None 请求不改变偏移。
        scroll.sync(&State { req: None });
        scroll.layout(viewport, &mut texts);
        assert_eq!(scroll.scroll_offset.y, 300.0);
    }

    /// 隐藏页不 layout（或视口零尺寸）时 pending 保留，待有效 layout 首帧定位；
    /// 目标 y 超过最大滚动距离时夹紧到底部。
    #[test]
    fn scroll_anchor_pending_defers_until_valid_layout_and_clamps() {
        struct State {
            req: Option<(u64, usize)>,
        }
        let mut texts = TextBatch::new();
        let mut scroll = Scrollable::new(AnchorProbe {
            anchors: vec![
                ("甲".into(), 0.0),
                ("乙".into(), 300.0),
                ("丙".into(), 950.0),
            ],
            height: 1000.0,
        })
        .bind_scroll_anchor(|s: &State| s.req);

        // 先 sync、未 layout（等价隐藏页）；重复 sync 同 revision 不丢 pending。
        scroll.sync(&State { req: Some((1, 2)) });
        scroll.sync(&State { req: Some((1, 2)) });
        // 视口零尺寸（未就绪）不消费。
        scroll.layout(Constraints::tight(Size::new(100.0, 0.0)), &mut texts);
        assert_eq!(scroll.scroll_offset.y, 0.0);
        // 有效 layout 首帧：夹紧到 max_offset = 1000 - 100 = 900。
        scroll.layout(Constraints::tight(Size::new(100.0, 100.0)), &mut texts);
        assert_eq!(scroll.scroll_offset.y, 900.0, "定位偏移应夹紧到底部");
    }
}
