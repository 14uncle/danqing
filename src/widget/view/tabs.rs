//! @author 十四叔
//! @date 2026/08/18
//!
//! Tabs 组件：带可视化 tab 栏的多面板切换容器。
//!
//! 横向（默认，水平顶部）或纵向（[`Tabs::vertical`]，侧栏导航）tab 栏 + 面板切换。
//! tab 栏自绘 (文字 + 选中指示线：横向在条目底、纵向在条目左)，
//! 面板切换逻辑与 [`MultiPanel`] 一致：sync 传播全部子组件，
//! layout/paint/event 只作用于 active 面板（横向面板在栏下、纵向在栏右）。

use std::any::Any;

use crate::app::AnimationCtx;
use crate::event::{Event, MouseButton};
use crate::render::{RectBatch, TextBatch};
use crate::text::FontFamily;
use crate::widget::base::{IconKind, push_icon_mask};
use crate::widget::state;
use crate::widget::{EventResult, MsgQueue, Node, Widget};
use crate::{Color, Constraints, Point, Rect, Size, Theme};

/// active 索引绑定闭包：每帧从应用状态读取。
type ActiveBinding = Box<dyn Fn(&dyn Any) -> usize>;
/// 主题绑定闭包：每帧从应用状态产出随主题流动的颜色。
type ThemeBinding = Box<dyn Fn(&dyn Any) -> TabColors>;
/// 禁用页签掩码绑定闭包：每帧从应用状态读取（bit i = 第 i 个页签禁用）。
type DisabledMaskBinding = Box<dyn Fn(&dyn Any) -> u64>;
/// tab 切换时产出的应用消息工厂。
type ChangeFactory = Box<dyn Fn(usize) -> Box<dyn Any>>;
/// 页签图标来源。
enum TabIcon {
    /// 既有 RGBA 像素 (兼容路径; 走 `paint_image`, 颜色烘死在像素里)。
    Rgba(Vec<u8>, u32, u32),
    /// IconPark 矢量图标 (走文本管线, 颜色跟随页签文字四态)。
    Vector(IconKind),
}
/// tab 角标显隐绑定闭包：每帧从应用状态读取该 tab 是否画角标。
type BadgeBinding = Box<dyn Fn(&dyn Any) -> bool>;

/// 随主题流动的 tab 颜色子集 (构建后仍可经 [`Tabs::bind_theme`] 每帧刷新)。
///
/// **为什么需要它**: 视图树只在启动时构建一次 (`danqing/src/window/mod.rs` 的
/// `let tree = app.view();`, 之后整棵交给 Handler 不再重建), 所以
/// `Tabs::new(&theme)` 烘进去的颜色**不会**跟着运行时切主题走 —— 浅色启动切暗色,
/// 未选中 tab 会停在浅色主题的 `text_secondary`(深灰) 上, 压在暗色面板上读不了。
/// `Tabs` 原本只有 `bind(active_index)`, 没有任何主题侧的绑定可用。
///
/// 形状与 [`crate::widget::TitleBar::bind_theme`] 一致 (那是框架里第一个、
/// 此前也是唯一一个 per-frame 主题绑定) —— 后续组件要补时请沿用同一形状,
/// 不要再发明第二种。
#[derive(Debug, Clone, Copy, PartialEq)]
struct TabColors {
    active: Color,
    inactive: Color,
    indicator: Color,
    hover: Color,
    /// 悬停页签的底色 (仅 [`Tabs::hover_highlight`] 开启时绘制)。
    hover_fill: Color,
    /// 禁用页签文字色（前景乘 0.45）。
    disabled: Color,
}

impl TabColors {
    /// 从主题解析 —— `new` 与 `bind_theme` **共用这一份**, 免得两处各写一套口径
    /// (两处各写一份正是本仓漂过的典型)。
    fn from_theme(theme: &impl Theme) -> Self {
        Self {
            active: theme.accent(),
            inactive: theme.text_secondary(),
            indicator: theme.accent(),
            hover: theme.text_primary(),
            hover_fill: theme.surface_variant(),
            disabled: state::disabled_color(theme.text_secondary()),
        }
    }
}

/// 带 tab 栏的多面板切换容器。
///
/// 与 [`MultiPanel`](crate::widget::MultiPanel) 类似，保留全部子组件实例，
/// 只让 active 子组件参与布局 / 绘制 / 事件。额外在顶部渲染可点击的 tab 栏。
///
/// 用法：
/// ```ignore
/// Tabs::new(&theme)
///     .tab("常规")
///     .tab("设置")
///     .child(常规面板)
///     .child(设置面板)
///     .bind(|app: &App| app.tab_index)
/// ```
///
/// 也支持**只挂页签、不挂面板**（标题栏导航条等「页签即按钮」的场景，面板交给
/// [`MultiPanel`](crate::widget::MultiPanel) 保活）：此时不占面板间距、宽度按
/// 页签内容计，选中态照常跟随 `active`。挂面板时页签数与面板数须一致。
pub struct Tabs {
    /// tab 标签文字。
    labels: Vec<String>,
    /// tab 图标 (与 labels 一一对应，None 表示无图标)。
    icons: Vec<Option<TabIcon>>,
    /// 面板子组件 (与 labels 一一对应)。
    children: Vec<Node>,
    /// 当前 active 索引。
    active: usize,
    /// 应用状态绑定闭包。
    binding: Option<ActiveBinding>,
    /// 主题绑定闭包 (每帧刷新随主题流动的颜色; 见 [`Tabs::bind_theme`])。
    theme_binding: Option<ThemeBinding>,
    /// tab 栏中各 tab 的区域 (layout 缓存，点击判定用)。
    tab_areas: Vec<Rect>,
    /// 鼠标悬停的 tab 索引。
    hovered: Option<usize>,
    /// active 子组件的 layout 尺寸缓存。
    active_size: Size,
    /// tab 切换时的消息工厂。
    on_change: Option<ChangeFactory>,
    /// tab 栏高度 (含 indicator)。
    tab_bar_height: f32,
    /// 选中 tab 文字色。
    color_active: Color,
    /// 未选中 tab 文字色。
    color_inactive: Color,
    /// 选中指示线颜色。
    color_indicator: Color,
    /// hover 文字色。
    color_hover: Color,
    /// hover 页签底色 (随主题刷新)。
    color_hover_fill: Color,
    /// 禁用页签文字色 (随主题刷新)。
    color_disabled: Color,
    /// 是否绘制 hover 底色 —— 默认关, 既有产品观感不变
    /// (标题栏导航这类「页签即按钮」的场景用 [`Tabs::hover_highlight`] 打开)。
    hover_highlight: bool,
    /// hover 底色圆角。
    hover_radius: f32,
    /// tab 文字字号。
    font_size: u16,
    /// tab 文字字族（SPEC-ui-type-hierarchy：族由调用方指定）；默认 Mono。
    /// 选中/未选中同族（异宽会造成切换回流），选中信号由色 + 指示线承担。
    font_family: FontFamily,
    /// icon 尺寸 (正方形，逻辑像素)。
    icon_size: f32,
    /// icon 与文字间距。
    icon_gap: f32,
    /// tab icon 目标区域 (layout 缓存，paint_image 用；与 icons 一一对应)。
    icon_rects: Vec<Option<Rect>>,
    /// tab 点击热区 (layout 缓存，hit_test 用；与 labels 一一对应)。
    hit_rects: Vec<Rect>,
    /// tab 角标显隐绑定 (与 labels 一一对应，None = 该 tab 永无角标)。
    badge_bindings: Vec<Option<BadgeBinding>>,
    /// tab 角标显隐状态 (sync 缓存，paint 消费；与 labels 一一对应)。
    badges: Vec<bool>,
    /// 面板顶部间距 (theme token)。
    panel_pad: f32,
    /// 纵向模式（侧栏导航）：条目自上而下堆叠、指示线在条目左侧、面板在条右侧。
    /// 默认 false（横向，既有观感零变化）。
    vertical: bool,
    /// 纵向条目行宽铺满父约束（侧栏导航：hover 底色要平满侧栏宽度，
    /// 2026-12-08 报修 6）。默认 false，行宽按最宽条目计。
    fill_width: bool,
    /// 禁用页签掩码（bit i = 第 i 个页签禁用；最多 64 个）。
    disabled_mask: u64,
    /// 禁用掩码绑定闭包（每帧从应用状态读取）。
    disabled_binding: Option<DisabledMaskBinding>,
}

/// tab 栏底部指示线高度。
const INDICATOR_H: f32 = 2.0;
/// 指示线文字两侧延伸量。
const INDICATOR_PAD: f32 = 8.0;
/// 角标圆点直径 (SPEC-update-hint-ui D1: 与产品侧底栏角标同参 6px)。
const BADGE_DOT_D: f32 = 6.0;
/// 角标圆点与标题右缘的间距 (D1: 右缘外 2px)。
const BADGE_DOT_GAP: f32 = 2.0;
/// hover 底色的左右内缩 (与相邻页签热区留缝)。
const HOVER_FILL_PAD_X: f32 = 2.0;
/// hover 底色的上下内缩 (不贴页签栏上下边)。
const HOVER_FILL_PAD_Y: f32 = 4.0;
/// hover 底色整体下移量: 文字基线走标题口径后比页签几何中心低约半个 descent,
/// 底色跟着下移保持视觉居中 (2026-12-04 用户目视)。
const HOVER_FILL_SHIFT_Y: f32 = 2.0;
/// 角标绑定下标上限 (笔误防线): 超出视为 builder 打错 —— 拒绝预约, 防天文下标
/// (如 `usize::MAX`) 把 `badge_bindings` 撑爆。真实页签数远低于此。
const BADGE_BIND_MAX_INDEX: usize = 64;
/// 面板内容与 tab 栏之间的间距 (取 theme spacing_md token，约 12px)。
fn panel_top_pad(theme: &impl Theme) -> f32 {
    theme.spacing_md()
}

impl Tabs {
    /// 创建空 Tabs, 从 theme 读取颜色和字号 token。
    pub fn new(theme: &impl Theme) -> Self {
        let font_size = theme.font_size_body();
        let colors = TabColors::from_theme(theme);
        // tab 栏高度：字号 + 上下 padding
        let tab_bar_height = font_size as f32 + 16.0;
        Self {
            labels: Vec::new(),
            icons: Vec::new(),
            children: Vec::new(),
            active: 0,
            binding: None,
            theme_binding: None,
            tab_areas: Vec::new(),
            hovered: None,
            active_size: Size::ZERO,
            on_change: None,
            tab_bar_height,
            color_active: colors.active,
            color_inactive: colors.inactive,
            color_indicator: colors.indicator,
            color_hover: colors.hover,
            color_hover_fill: colors.hover_fill,
            color_disabled: colors.disabled,
            hover_highlight: false,
            hover_radius: theme.radius_sm(),
            font_size,
            font_family: FontFamily::Mono,
            icon_size: 16.0,
            icon_gap: 4.0,
            icon_rects: Vec::new(),
            hit_rects: Vec::new(),
            badge_bindings: Vec::new(),
            badges: Vec::new(),
            panel_pad: panel_top_pad(theme),
            vertical: false,
            fill_width: false,
            disabled_mask: 0,
            disabled_binding: None,
        }
    }

    /// 追加一个 tab 标签。
    pub fn tab(mut self, label: impl Into<String>) -> Self {
        self.labels.push(label.into());
        self
    }

    /// 设置 tab 文字字族（SPEC-ui-type-hierarchy）：measure 与 paint 同族。
    /// 默认 [`FontFamily::Mono`]（行为不变）。
    pub fn font_family(mut self, family: FontFamily) -> Self {
        self.font_family = family;
        self
    }

    /// 追加一个面板 (与 tab 标签一一对应)。
    pub fn child(mut self, widget: impl Widget + 'static) -> Self {
        self.children.push(Box::new(widget));
        self
    }

    /// 为最近一次追加的 tab 设置图标 (RGBA 像素数据, 宽, 高)。
    ///
    /// 图标在 tab 栏中渲染于文字左侧，宽度计入 tab 标题总宽。
    /// 未设 icon 的 tab 在 measure_tabs 中自动填 None。
    ///
    /// 这是**兼容路径**：颜色烘死在像素里、不随主题态流动；新代码推荐
    /// [`Tabs::tab_icon`]（矢量图标，颜色跟随页签文字）。同一页签后设者覆盖。
    pub fn icon(mut self, data: Vec<u8>, width: u32, height: u32) -> Self {
        self.set_icon(TabIcon::Rgba(data, width, height));
        self
    }

    /// 为最近一次追加的 tab 设置矢量图标 ([`IconKind`]，IconPark)。
    ///
    /// 图标颜色跟随该页签文字色（选中 / hover / 未选中 / 禁用四态同源，
    /// `bind_theme` 切主题时自动流动），与属性文字一起走文本管线绘制。
    /// 尺寸 / 间距沿用 [`Tabs::icon_size`] / [`Tabs::icon_gap`]；
    /// 同一页签后设者覆盖（与 [`Tabs::icon`] 共用槽位）。
    pub fn tab_icon(mut self, kind: IconKind) -> Self {
        self.set_icon(TabIcon::Vector(kind));
        self
    }

    /// 写入最近一次追加的 tab 图标槽位（补齐 + 覆盖，两入口共用）。
    fn set_icon(&mut self, icon: TabIcon) {
        // 补齐到 labels 同长 (前面没设 icon 的 tab 填 None)
        while self.icons.len() < self.labels.len() {
            self.icons.push(None);
        }
        // 覆盖当前位置 (labels 刚增长时 len 刚好对齐；连续调 icon 时覆盖上一个)
        let idx = self.labels.len().saturating_sub(1);
        if idx < self.icons.len() {
            self.icons[idx] = Some(icon);
        } else {
            self.icons.push(Some(icon));
        }
    }

    /// 设置 icon 尺寸 (正方形，逻辑像素，默认 16)。
    pub fn icon_size(mut self, size: f32) -> Self {
        self.icon_size = size;
        self
    }

    /// 设置 icon 与文字间距 (逻辑像素，默认 4)。
    pub fn icon_gap(mut self, gap: f32) -> Self {
        self.icon_gap = gap;
        self
    }

    /// 开启 hover 高亮：鼠标悬停的页签画一块 `surface_variant` 圆角底。
    ///
    /// 默认关 —— 既有产品的页签观感不变。页签被当**导航按钮**用
    /// (标题栏导航、工具条) 时打开: 只换文字色的一档色差太弱, 用户看不出可点。
    pub fn hover_highlight(mut self) -> Self {
        self.hover_highlight = true;
        self
    }

    /// 切换为纵向页签条（侧栏导航）：条目自上而下堆叠、行行紧贴、行宽统一
    /// （取最宽条目 + 左右 padding），选中指示线旋转到条目左侧竖线，
    /// hover 高亮/角标/选中文字色沿用横向同一套成法。
    ///
    /// 默认横向（标题栏页签、面板容器观感零变化）。纯页签条（不挂面板）时
    /// 高度按条目数计、宽度按行宽计；挂面板时面板在条右侧（镜像横向的「栏下」）。
    pub fn vertical(mut self) -> Self {
        self.vertical = true;
        self
    }

    /// 纵向条目行宽铺满父约束（配合 [`Self::vertical`] 的侧栏导航用）：
    /// hover 底色/点击热区覆盖整条侧栏，而不是只包住文字（2026-12-08 报修 6）。
    ///
    /// 只在纵向生效；横向忽略。父级应给出有限宽（如侧栏固定宽），否则会铺满
    /// 整窗——这是调用方的几何责任。
    pub fn fill_width(mut self) -> Self {
        self.fill_width = true;
        self
    }

    /// 禁用第 `index` 个页签（最多 64 个；越界忽略）。
    ///
    /// 禁用页签不进入 hover、点击不切换、文字压淡；active 指示线不受影响。
    pub fn disabled_tab(mut self, index: usize) -> Self {
        if index < 64 {
            self.disabled_mask |= 1u64 << index;
        }
        self
    }

    /// 绑定禁用页签掩码：每帧从应用状态读取（bit i = 第 i 个页签禁用）。
    pub fn bind_disabled_mask<S: 'static>(mut self, f: impl Fn(&S) -> u64 + 'static) -> Self {
        self.disabled_binding = Some(Box::new(move |state: &dyn Any| {
            f(state
                .downcast_ref::<S>()
                .expect("Tabs 禁用掩码绑定的状态类型不匹配"))
        }));
        self
    }

    /// 第 `index` 个页签是否禁用（最多 64 个）。
    fn tab_disabled(&self, index: usize) -> bool {
        index < 64 && (self.disabled_mask >> index) & 1 == 1
    }

    /// 设置初始 active 索引。
    pub fn active(mut self, active: usize) -> Self {
        self.active = active;
        self
    }

    /// 绑定主题：每帧从应用状态重取主题，刷新随主题流动的颜色
    /// (选中/未选中文字、指示线、hover); 其余规格 (字号、tab 栏高度、面板间距、
    /// icon 尺寸) 保持构建时的主题值。
    ///
    /// **构建态的颜色不会跟随运行时切主题** —— 视图树只建一次。产品侧若要支持
    /// 明暗切换, 必须挂上这个绑定。形状与 [`crate::widget::TitleBar::bind_theme`]
    /// 一致。
    pub fn bind_theme<S: 'static, T: Theme + 'static>(
        mut self,
        f: impl Fn(&S) -> T + 'static,
    ) -> Self {
        self.theme_binding = Some(Box::new(move |state: &dyn Any| {
            let state = state
                .downcast_ref::<S>()
                .expect("Tabs 主题绑定的状态类型不匹配");
            TabColors::from_theme(&f(state))
        }));
        self
    }

    /// 绑定应用状态：每帧 `sync` 时经闭包读取 active 索引。
    pub fn bind<S: 'static>(mut self, f: impl Fn(&S) -> usize + 'static) -> Self {
        self.binding = Some(Box::new(move |state: &dyn Any| {
            let state = state
                .downcast_ref::<S>()
                .expect("Tabs 绑定的状态类型不匹配");
            f(state)
        }));
        self
    }

    /// 绑定某 tab 的角标显隐：每帧 `sync` 时经闭包读取, true = 在该 tab 标题右上
    /// 画 accent 圆点 (SPEC-update-hint-ui 腿 A 语义: token 同 D1、零布局位移、
    /// 不改命中与切换; false / 未绑定 = 零痕迹)。
    ///
    /// `index` 允许**预约** (超出当前 tab 数 = 留给后续 `.tab()`), 超过
    /// [`BADGE_BIND_MAX_INDEX`] 视为笔误直接忽略 —— 不 panic 不 OOM。
    pub fn bind_tab_badge<S: 'static>(
        mut self,
        index: usize,
        f: impl Fn(&S) -> bool + 'static,
    ) -> Self {
        if index >= BADGE_BIND_MAX_INDEX {
            log::warn!("角标绑定下标 {index} 超出合理页签数, 已忽略 (笔误?)");
            return self;
        }
        // Box<dyn Fn> 非 Clone, 不能 resize —— 逐个 push None 补齐。
        while self.badge_bindings.len() <= index {
            self.badge_bindings.push(None);
        }
        self.badge_bindings[index] = Some(Box::new(move |state: &dyn Any| {
            let state = state
                .downcast_ref::<S>()
                .expect("Tabs 角标绑定的状态类型不匹配");
            f(state)
        }));
        self
    }

    /// 设置 tab 切换回调：点击 tab 时经闭包产出消息，推入应用消息队列。
    ///
    /// 闭包接收新选中的 tab 索引，返回应用消息。
    pub fn on_change<M: 'static>(mut self, f: impl Fn(usize) -> M + 'static) -> Self {
        self.on_change = Some(Box::new(move |idx| Box::new(f(idx)) as Box<dyn Any>));
        self
    }

    /// tab 栏与面板之间的间距；**没有面板时不占位** —— 纯页签条的高度等于
    /// 页签栏本身，否则多出的间距会把整条嵌进标题栏的页签往上顶
    /// （2026-12-04 围炉实机：页签文字比标题高出约 5px）。
    fn panel_gap(&self) -> f32 {
        if self.children.is_empty() {
            0.0
        } else {
            self.panel_pad
        }
    }

    /// 钳制 active 到合法范围。
    ///
    /// 界以 `labels` 为准而不是 `children`: 产品可以把 `Tabs` 当**纯页签条**用
    /// (标题栏导航, 面板交给 `MultiPanel` 保活), 此时 children 为空但页签照常
    /// 存在。按 children 判界会把 active 每帧打回 0 —— 点击后消息照发 (页面切了),
    /// 选中态却永远停在第 0 个 (2026-12-04 围炉实机 bug)。
    fn clamp_active(&mut self) {
        let len = self.labels.len();
        if len == 0 {
            self.active = 0;
        } else if self.active >= len {
            self.active = len - 1;
        }
    }

    /// active 子组件的可见切片范围。
    fn active_range(&self) -> std::ops::Range<usize> {
        if self.children.is_empty() {
            return 0..0;
        }
        let active = self.active.min(self.children.len() - 1);
        active..active + 1
    }

    /// 计算各 tab 的 (icon+文字) 总宽度并填充 tab_areas / icon_rects (layout 阶段调用)。
    ///
    /// 布局方式：从左往右紧凑排列，每个 tab 宽度 = title_w + 左右 padding。
    /// 有 icon 时: 标题宽 = icon_size + icon_gap + text_w;
    /// 无 icon 时: 标题宽 = text_w。
    fn measure_tabs(&mut self, texts: &mut TextBatch, avail_w: f32) {
        let n = self.labels.len();
        if n == 0 {
            self.tab_areas.clear();
            self.icon_rects.clear();
            return;
        }
        // 补齐 icons 长度
        while self.icons.len() < n {
            self.icons.push(None);
        }
        self.tab_areas.resize(n, Rect::default());
        self.icon_rects.resize(n, None);
        self.hit_rects.resize(n, Rect::default());
        let tab_pad = 12.0; // 每个 tab 左右 padding
        // 纵向：条目自上而下堆叠，行宽统一 (最宽条目 + 左右 padding) ——
        // 侧栏热区/hover 底成整齐一列，不随文字长短参差。
        if self.vertical {
            let mut title_ws = Vec::with_capacity(n);
            for (i, label) in self.labels.iter().enumerate() {
                let text_w = texts.measure_in(self.font_family, label, self.font_size);
                let has_icon = self.icons.get(i).and_then(|o| o.as_ref()).is_some();
                title_ws.push(if has_icon {
                    self.icon_size + self.icon_gap + text_w
                } else {
                    text_w
                });
            }
            let content_w = title_ws.iter().fold(0.0f32, |a, &b| a.max(b)) + tab_pad * 2.0;
            // 侧栏导航：行宽铺满父约束，hover 底色平满侧栏（报修 6）。
            let row_w = if self.fill_width && avail_w.is_finite() {
                avail_w.max(content_w)
            } else {
                content_w
            };
            // 行内基线口径与横向一致 (行高 = tab_bar_height)。
            let baseline = texts.title_baseline_in(
                self.font_family,
                self.tab_bar_height,
                f32::from(self.font_size),
            );
            for (i, title_w) in title_ws.iter().enumerate() {
                // 行偏移必须进 tab_areas/icon_rects: paint 消费的是这两个数组,
                // 漏加行偏移会让全部标签叠印在第一行 (review Critical)。
                let row_y = i as f32 * self.tab_bar_height;
                self.tab_areas[i] = Rect::new(
                    Point::new(tab_pad, row_y + baseline),
                    Size::new(*title_w, 0.0),
                );
                self.icon_rects[i] = if self.icons.get(i).and_then(|o| o.as_ref()).is_some() {
                    let icon_y = (self.tab_bar_height - self.icon_size) / 2.0;
                    Some(Rect::new(
                        Point::new(tab_pad, row_y + icon_y),
                        Size::new(self.icon_size, self.icon_size),
                    ))
                } else {
                    None
                };
                self.hit_rects[i] = Rect::new(
                    Point::new(0.0, row_y),
                    Size::new(row_w, self.tab_bar_height),
                );
            }
            return;
        }
        let mut x = 0.0f32;
        for (i, label) in self.labels.iter().enumerate() {
            let text_w = texts.measure_in(self.font_family, label, self.font_size);
            let has_icon = self.icons.get(i).and_then(|o| o.as_ref()).is_some();
            let title_w = if has_icon {
                self.icon_size + self.icon_gap + text_w
            } else {
                text_w
            };
            let title_x = x + tab_pad;
            // 与标题栏标题文字同一条基线口径, 否则嵌进标题栏时页签比标题高
            // 半个 descent (见 `crate::widget::title_text_baseline`)。
            let baseline = texts.title_baseline_in(
                self.font_family,
                self.tab_bar_height,
                f32::from(self.font_size),
            );
            // origin.x 存标题起始 x (用于 paint 定位 icon 和文字)
            // size.width 存标题总宽 (用于指示线宽度计算)
            self.tab_areas[i] = Rect::new(Point::new(title_x, baseline), Size::new(title_w, 0.0));
            // icon 垂直居中于 tab 栏 (存储相对坐标，paint 时叠加 area.origin)
            if has_icon {
                let icon_y = (self.tab_bar_height - self.icon_size) / 2.0;
                self.icon_rects[i] = Some(Rect::new(
                    Point::new(title_x, icon_y),
                    Size::new(self.icon_size, self.icon_size),
                ));
            } else {
                self.icon_rects[i] = None;
            }
            // 点击热区：从 tab 左 padding 到标题右 + 右 padding
            self.hit_rects[i] = Rect::new(
                Point::new(x, 0.0),
                Size::new(title_w + tab_pad * 2.0, self.tab_bar_height),
            );
            // 下一个 tab 起始位置
            x = title_x + title_w + tab_pad;
        }
    }

    /// active 面板的绘制/事件区域（相对 area）：横向在页签栏下方，
    /// 纵向在页签条右侧（条宽 + 面板间距）。
    fn panel_rect(&self, area: Rect) -> Rect {
        if self.vertical {
            let bar_w = self
                .hit_rects
                .iter()
                .map(|r| r.size.width)
                .fold(0.0f32, f32::max);
            Rect::new(
                Point::new(area.origin.x + bar_w + self.panel_gap(), area.origin.y),
                self.active_size,
            )
        } else {
            Rect::new(
                Point::new(
                    area.origin.x,
                    area.origin.y + self.tab_bar_height + self.panel_gap(),
                ),
                self.active_size,
            )
        }
    }

    /// 将屏幕坐标转换为 tab 索引 (无命中返回 None)。
    fn hit_test(&self, pos: Point, area: Rect) -> Option<usize> {
        // 将屏幕坐标转换为 tab 栏相对坐标
        let rel = Point::new(pos.x - area.origin.x, pos.y - area.origin.y);
        for (i, hit) in self.hit_rects.iter().enumerate() {
            if hit.contains(rel) {
                return Some(i);
            }
        }
        None
    }
}

impl Default for Tabs {
    fn default() -> Self {
        // 默认主题：LightTheme
        Self::new(&crate::theme::LightTheme)
    }
}

impl Widget for Tabs {
    fn sync(&mut self, state: &dyn Any) {
        let prev_active = self.active;
        // sync 传播给全部子组件 (状态保鲜)
        for child in &mut self.children {
            child.sync(state);
        }
        // 读取绑定
        if let Some(binding) = &self.theme_binding {
            let c = binding(state);
            self.color_active = c.active;
            self.color_inactive = c.inactive;
            self.color_indicator = c.indicator;
            self.color_hover = c.hover;
            self.color_hover_fill = c.hover_fill;
            self.color_disabled = c.disabled;
        }
        if let Some(binding) = &self.binding {
            self.active = binding(state);
        }
        if let Some(binding) = &self.disabled_binding {
            self.disabled_mask = binding(state);
        }
        if self.hovered.is_some_and(|i| self.tab_disabled(i)) {
            self.hovered = None;
        }
        // 刷新角标显隐 (未绑定 = false, 零痕迹)。
        self.badges.clear();
        self.badges.resize(self.labels.len(), false);
        for (i, binding) in self.badge_bindings.iter().enumerate() {
            if let (Some(binding), Some(flag)) = (binding, self.badges.get_mut(i)) {
                *flag = binding(state);
            }
        }
        self.clamp_active();
        // 面板切换时重置旧面板焦点
        if self.active != prev_active {
            if let Some(old) = self.children.get_mut(prev_active) {
                old.reset_focus();
            }
        }
    }

    fn animate(&mut self, ctx: &AnimationCtx) {
        for child in &mut self.children {
            child.animate(ctx);
        }
    }

    fn layout(&mut self, constraints: Constraints, texts: &mut TextBatch) -> Size {
        self.clamp_active();
        // 契约: 要么纯页签条 (不挂面板), 要么页签数与面板数一一对应。
        // 少挂面板时面板会静默消失 (paint/event 按 active 取不到), 与「画错面板」
        // 相比更难察觉 —— 构建期就该拦下 (评审 O2, 2026-12-04)。
        debug_assert!(
            self.children.is_empty() || self.children.len() == self.labels.len(),
            "Tabs 页签数与面板数不一致: {} 页签 / {} 面板",
            self.labels.len(),
            self.children.len()
        );
        // 无 tab 时直接返回零尺寸
        if self.labels.is_empty() {
            self.tab_areas.clear();
            self.active_size = Size::ZERO;
            return Size::ZERO;
        }
        // 测量 tab 栏
        self.measure_tabs(texts, constraints.max().width);
        // 纵向：条目沿 Y 堆叠 —— 高度内容计（有面板时占满约束高），宽度内容计。
        if self.vertical {
            let bar_w = self
                .hit_rects
                .iter()
                .map(|r| r.size.width)
                .fold(0.0f32, f32::max);
            let content_h = self
                .hit_rects
                .last()
                .map(|r| r.origin.y + r.size.height)
                .unwrap_or(0.0);
            let total_h = if self.children.is_empty() {
                content_h.min(constraints.max().height)
            } else {
                constraints.max().height
            };
            let child_max_w = (constraints.max().width - bar_w - self.panel_gap()).max(0.0);
            let child_constraints = Constraints::loose(Size::new(child_max_w, total_h));
            self.active_size = match self.children.get_mut(self.active) {
                Some(child) => child.layout(child_constraints, texts),
                None => Size::ZERO,
            };
            let total_w = bar_w + self.panel_gap() + self.active_size.width;
            return constraints.constrain(Size::new(total_w, total_h));
        }
        // 横向：纯页签条按**内容宽**上报 (嵌进标题栏居中放置需要真实宽度);
        // 有面板时照旧占满约束宽。
        let total_w = if self.children.is_empty() {
            self.hit_rects
                .last()
                .map(|r| r.origin.x + r.size.width)
                .unwrap_or(0.0)
                .min(constraints.max().width)
        } else {
            constraints.max().width
        };
        // 布局 active 面板 (扣除 tab 栏高度 + 面板顶部间距)
        let child_max_h =
            (constraints.max().height - self.tab_bar_height - self.panel_gap()).max(0.0);
        let child_constraints = Constraints::loose(Size::new(total_w, child_max_h));
        match self.children.get_mut(self.active) {
            Some(child) => {
                self.active_size = child.layout(child_constraints, texts);
            }
            None => {
                self.active_size = Size::ZERO;
            }
        }
        let total_h = self.tab_bar_height + self.panel_gap() + self.active_size.height;
        constraints.constrain(Size::new(total_w, total_h))
    }

    fn paint(&self, area: Rect, rects: &mut RectBatch, texts: &mut TextBatch) {
        let n = self.labels.len();
        if n == 0 {
            return;
        }

        // ── tab 栏 ──
        for (i, label) in self.labels.iter().enumerate() {
            // 文字
            if let Some(text_info) = self.tab_areas.get(i) {
                // hover 底色: 画在文字之下、压在页签热区上 (四边内缩, 不与指示线抢位)。
                if self.hover_highlight
                    && self.hovered == Some(i)
                    && self.active != i
                    && !self.tab_disabled(i)
                    && let Some(hit) = self.hit_rects.get(i)
                {
                    // 侧栏导航（纵向 + 铺满）：左右不再内缩，底色平满侧栏宽。
                    let pad_x = if self.vertical && self.fill_width {
                        0.0
                    } else {
                        HOVER_FILL_PAD_X
                    };
                    rects.push_rect(
                        Rect::from_xywh(
                            area.origin.x + hit.origin.x + pad_x,
                            area.origin.y + hit.origin.y + HOVER_FILL_PAD_Y + HOVER_FILL_SHIFT_Y,
                            (hit.size.width - pad_x * 2.0).max(0.0),
                            (hit.size.height - HOVER_FILL_PAD_Y * 2.0).max(0.0),
                        ),
                        self.color_hover_fill,
                        self.hover_radius,
                    );
                }
                let has_icon = self.icons.get(i).and_then(|o| o.as_ref()).is_some();
                // 有 icon 时文字右移 icon_size + icon_gap
                let text_x = area.origin.x
                    + text_info.origin.x
                    + if has_icon {
                        self.icon_size + self.icon_gap
                    } else {
                        0.0
                    };
                let text_y = area.origin.y + text_info.origin.y;
                let color = if self.tab_disabled(i) {
                    self.color_disabled
                } else if self.active == i {
                    self.color_active
                } else if self.hovered == Some(i) {
                    self.color_hover
                } else {
                    self.color_inactive
                };
                // 矢量图标：与文字同色、同层（文本管线），在文字之前绘制。
                if let Some(TabIcon::Vector(kind)) = self.icons.get(i).and_then(|o| o.as_ref())
                    && let Some(rel_rect) = self.icon_rects.get(i).and_then(|r| *r)
                {
                    let dst = Rect::new(
                        Point::new(
                            area.origin.x + rel_rect.origin.x,
                            area.origin.y + rel_rect.origin.y,
                        ),
                        rel_rect.size,
                    );
                    push_icon_mask(texts, *kind, dst, color);
                }
                texts.push_text_in(
                    self.font_family,
                    label,
                    text_x,
                    text_y,
                    self.font_size,
                    color,
                );

                // 角标: D1 同参圆点锚标题右上 (顶齐平 baseline−ascent, 右缘外 2px) ——
                // 绝对定位零布局位移; 色与选中指示线同源 (theme.accent)。
                // 坐标一律「相对量 + area.origin」一次 (text_info.origin 即 baseline 点,
                // 2026-09-22 实机 bug: y 取已含 area.origin.y 的 text_y 再加一次 = 双加跌出面板)。
                if self.badges.get(i).copied().unwrap_or(false) {
                    let title_top = text_info.origin.y
                        - texts.ascent_in(self.font_family, f32::from(self.font_size));
                    let title_right = text_info.origin.x + text_info.size.width;
                    rects.push_rect(
                        Rect::from_xywh(
                            area.origin.x + title_right + BADGE_DOT_GAP,
                            area.origin.y + title_top,
                            BADGE_DOT_D,
                            BADGE_DOT_D,
                        ),
                        self.color_indicator,
                        BADGE_DOT_D / 2.0,
                    );
                }

                // 选中指示线：横向在条目底（以标题区域为基准居中），
                // 纵向旋转为条目左侧竖线（贴行左缘、行高贯通）。
                if self.active == i {
                    if self.vertical {
                        if let Some(hit) = self.hit_rects.get(i) {
                            rects.push_rect(
                                Rect::new(
                                    Point::new(
                                        area.origin.x + hit.origin.x,
                                        area.origin.y + hit.origin.y,
                                    ),
                                    Size::new(INDICATOR_H, hit.size.height),
                                ),
                                self.color_indicator,
                                1.0,
                            );
                        }
                    } else {
                        let indicator_w = text_info.size.width + INDICATOR_PAD * 2.0;
                        let indicator_x = area.origin.x + text_info.origin.x - INDICATOR_PAD;
                        let indicator_y = area.origin.y + self.tab_bar_height - INDICATOR_H;
                        rects.push_rect(
                            Rect::new(
                                Point::new(indicator_x, indicator_y),
                                Size::new(indicator_w, INDICATOR_H),
                            ),
                            self.color_indicator,
                            1.0,
                        );
                    }
                }
            }
        }

        // ── active 面板 ──
        let panel_area = self.panel_rect(area);
        if let Some(child) = self.children.get(self.active) {
            child.paint(panel_area, rects, texts);
        }
    }

    fn paint_image(&self, area: Rect, images: &mut crate::render::ImageBatch) {
        // ── tab 栏 icon ──
        for (i, icon_opt) in self.icons.iter().enumerate() {
            if let Some(TabIcon::Rgba(data, w, h)) = icon_opt {
                if let Some(rel_rect) = self.icon_rects.get(i).and_then(|r| *r) {
                    let dst = Rect::new(
                        Point::new(
                            area.origin.x + rel_rect.origin.x,
                            area.origin.y + rel_rect.origin.y,
                        ),
                        rel_rect.size,
                    );
                    images.push_image(data, *w, *h, dst);
                }
            }
        }
        // ── active 面板 ──
        let panel_area = self.panel_rect(area);
        if let Some(child) = self.children.get(self.active) {
            child.paint_image(panel_area, images);
        }
    }

    fn event(&mut self, event: &Event, area: Rect, msgs: &mut MsgQueue) -> EventResult {
        // 先处理 tab 栏交互
        match event {
            Event::CursorMoved(p) => {
                self.hovered = self
                    .hit_test(*p, area)
                    .filter(|idx| !self.tab_disabled(*idx));
                if self.hovered.is_some() {
                    return EventResult::Consumed;
                }
            }
            Event::CursorLeft => {
                self.hovered = None;
            }
            Event::MouseInput {
                button: MouseButton::Left,
                pressed: true,
                position,
            } => {
                if let Some(idx) = self.hit_test(*position, area) {
                    if self.tab_disabled(idx) {
                        self.hovered = None;
                        return EventResult::Consumed;
                    }
                    if idx != self.active {
                        self.active = idx;
                        self.clamp_active();
                        // 产出切换消息
                        if let Some(factory) = &self.on_change {
                            msgs.push(factory(idx));
                        }
                    }
                    return EventResult::Consumed;
                }
            }
            _ => {}
        }

        // 转发给 active 面板
        let panel_area = self.panel_rect(area);
        match self.children.get_mut(self.active) {
            Some(child) => child.event(event, panel_area, msgs),
            None => EventResult::Ignored,
        }
    }

    fn focusable(&self) -> bool {
        // tab 栏本身不可聚焦，但面板内容可能可聚焦
        false
    }

    fn children(&self) -> &[Node] {
        &self.children[self.active_range()]
    }

    fn children_mut(&mut self) -> &mut [Node] {
        let range = self.active_range();
        &mut self.children[range]
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Constraints;
    use crate::widget::Text;

    struct State {
        active: usize,
    }

    fn loose() -> Constraints {
        Constraints::loose(Size::new(400.0, 300.0))
    }

    #[test]
    fn empty_tabs_lays_out_to_zero() {
        let mut tabs = Tabs::default();
        let mut texts = TextBatch::default();
        let size = tabs.layout(loose(), &mut texts);
        assert_eq!(size, Size::ZERO);
        assert!(tabs.children().is_empty());
    }

    /// 纯页签条 (无面板) 的高度就是页签栏本身, 不含面板间距 —— 否则整条嵌进
    /// 标题栏时多出的间距把文字往上顶 (2026-12-04 围炉实机对齐 bug)。
    /// A/B: 把 panel_gap 改回 self.panel_pad 须精确红。
    #[test]
    fn bar_only_tabs_have_no_panel_gap() {
        let mut texts = TextBatch::default();
        let mut bar_only = Tabs::default().tab("聊天").tab("台账");
        let h = bar_only.layout(loose(), &mut texts).height;
        assert_eq!(h, bar_only.tab_bar_height, "纯页签条高度 = 页签栏高");

        let mut with_panel = Tabs::default()
            .tab("聊天")
            .tab("台账")
            .child(Text::new("panel a"))
            .child(Text::new("panel b"));
        let h2 = with_panel.layout(loose(), &mut texts).height;
        assert!(
            h2 > with_panel.tab_bar_height,
            "有面板时仍保留页签栏与面板之间的间距"
        );
    }

    #[test]
    fn out_of_range_active_clamps_to_last() {
        let mut tabs = Tabs::default()
            .tab("a")
            .tab("b")
            .child(Text::new("panel a"))
            .child(Text::new("panel b"))
            .active(9);
        let mut texts = TextBatch::default();
        tabs.layout(loose(), &mut texts);
        assert_eq!(tabs.active, 1, "active 应钳制到最后一个");
    }

    #[test]
    fn binding_drives_active() {
        let mut tabs = Tabs::default()
            .tab("a")
            .tab("b")
            .child(Text::new("panel a"))
            .child(Text::new("panel b"))
            .bind(|s: &State| s.active);

        let mut texts = TextBatch::default();
        tabs.sync(&State { active: 1 });
        tabs.layout(loose(), &mut texts);
        assert_eq!(tabs.active, 1);
        assert_eq!(tabs.children().len(), 1);
    }

    #[test]
    fn binding_clamps_on_sync() {
        let mut tabs = Tabs::default()
            .tab("a")
            .child(Text::new("panel a"))
            .bind(|s: &State| s.active);

        let mut texts = TextBatch::default();
        tabs.sync(&State { active: 42 });
        tabs.layout(loose(), &mut texts);
        assert_eq!(tabs.active, 0, "越界应钳制");
    }

    #[test]
    fn tab_count_matches_child_count() {
        let tabs = Tabs::default()
            .tab("a")
            .tab("b")
            .tab("c")
            .child(Text::new("1"))
            .child(Text::new("2"))
            .child(Text::new("3"));
        assert_eq!(tabs.labels.len(), tabs.children.len());
    }

    /// 统计角标圆点实例数 (radius 3.0 四角同值 = 正圆) —— 与指示线 (radius 1.0) 可辨。
    fn badge_dot_count(rects: &RectBatch) -> usize {
        badge_dots(rects).len()
    }

    /// sync + layout + paint 一遍, 返回 (rects, 尺寸, texts)。area 原点取 ZERO。
    fn paint_tabs(tabs: &mut Tabs) -> (RectBatch, Size, TextBatch) {
        paint_tabs_at(tabs, Point::ZERO)
    }

    /// 同 [`paint_tabs`] 但 area 原点可指定 (平移不变锁专用: ZERO 原点测不出坐标系双加)。
    fn paint_tabs_at(tabs: &mut Tabs, origin: Point) -> (RectBatch, Size, TextBatch) {
        let mut texts = TextBatch::default();
        let size = tabs.layout(loose(), &mut texts);
        let mut rects = RectBatch::default();
        tabs.paint(Rect::new(origin, size), &mut rects, &mut texts);
        (rects, size, texts)
    }

    /// 取角标圆点实例 (radius 3.0) 的矩形列表。
    fn badge_dots(rects: &RectBatch) -> Vec<Rect> {
        rects
            .instance_rects()
            .into_iter()
            .zip(rects.instance_radii())
            .filter(|(_, r)| *r == [3.0; 4])
            .map(|(rect, _)| rect)
            .collect()
    }

    /// 角标两态对拍 (SPEC-update-hint-ui 腿 A): 谓词 true 恰画一个圆点, false / 无绑定零痕迹。
    /// A/B: 摘掉 paint 里的角标 push 须精确红 (1 ≠ 0)。
    #[test]
    fn tab_badge_shows_dot_only_when_flagged() {
        let build = |predicate: bool| {
            let mut tabs = Tabs::default()
                .tab("常规")
                .tab("关于")
                .child(Text::new("a"))
                .child(Text::new("b"))
                .bind_tab_badge(1, move |_: &State| predicate);
            tabs.sync(&State { active: 0 });
            let (rects, _, _) = paint_tabs(&mut tabs);
            badge_dot_count(&rects)
        };
        assert_eq!(build(true), 1, "有角标恰画一个圆点");
        assert_eq!(build(false), 0, "无角标零痕迹");

        // 未绑定的 tab 永无角标 (谓词恒真也一样)。
        let mut none = Tabs::default()
            .tab("常规")
            .tab("关于")
            .child(Text::new("a"))
            .child(Text::new("b"));
        none.sync(&State { active: 0 });
        let (rects, _, _) = paint_tabs(&mut none);
        assert_eq!(badge_dot_count(&rects), 0, "无绑定零痕迹");
    }

    /// 几何 (D1 同参): 6px 圆点锚标题右上 —— 右缘外 2px, 顶与文字顶齐平 (baseline − ascent)。
    #[test]
    fn tab_badge_dot_sits_at_the_title_corner() {
        let mut tabs = Tabs::default()
            .tab("关于")
            .child(Text::new("a"))
            .bind_tab_badge(0, |_: &State| true);
        tabs.sync(&State { active: 0 });
        let (rects, _, texts) = paint_tabs(&mut tabs);
        let dots = badge_dots(&rects);
        assert_eq!(dots.len(), 1, "恰一个圆点");
        let title = tabs.tab_areas[0];
        let expected_x = title.origin.x + title.size.width + 2.0;
        let expected_y = title.origin.y - texts.ascent(f32::from(tabs.font_size));
        assert_eq!(dots[0].origin, Point::new(expected_x, expected_y));
        assert_eq!(dots[0].size, Size::new(6.0, 6.0));
    }

    /// 角标随 area 平移同量 (坐标系双加锁): paint 原点平移 (dx, dy) 后圆点坐标平移同量。
    /// 2026-09-22 实机 bug: y 用了已含 `area.origin.y` 的 `text_y` 又在 push 时再加一次,
    /// area 原点非零时圆点跌出面板 —— ZERO 原点的几何锁测不出, 本锁补盲区。
    /// A/B: 恢复双加须精确红 (y 偏大 dy)。
    #[test]
    fn tab_badge_dot_translates_with_area_origin() {
        let build = |origin: Point| {
            let mut tabs = Tabs::default()
                .tab("常规")
                .tab("关于")
                .child(Text::new("a"))
                .child(Text::new("b"))
                .bind_tab_badge(1, |_: &State| true);
            tabs.sync(&State { active: 0 });
            let (rects, _, _) = paint_tabs_at(&mut tabs, origin);
            let dots = badge_dots(&rects);
            assert_eq!(dots.len(), 1, "恰一个圆点");
            dots[0].origin
        };
        let base = build(Point::ZERO);
        let (dx, dy) = (40.0, 80.0);
        let moved = build(Point::new(dx, dy));
        assert_eq!(
            moved,
            Point::new(base.x + dx, base.y + dy),
            "角标必须随 area 平移同量 (相对定位, 不得双加 origin)"
        );
    }

    /// 越界绑定的边界语义 (评审 Required #3): **预约** (index 超当前 tab 数但低于上限)
    /// 合法 —— 后续 `.tab()` 补到即生效; **天文下标** (≥ [`BADGE_BIND_MAX_INDEX`]) 视为
    /// 笔误直接忽略 —— 零圆点、不 panic、不把 `badge_bindings` 撑爆。
    #[test]
    fn tab_badge_binding_out_of_range_is_ignored_not_fatal() {
        // 预约: bind 先于 .tab(), 补到即生效。
        let mut tabs = Tabs::default()
            .tab("常规")
            .bind_tab_badge(1, |_: &State| true)
            .tab("关于")
            .child(Text::new("a"))
            .child(Text::new("b"));
        tabs.sync(&State { active: 0 });
        let (rects, _, _) = paint_tabs(&mut tabs);
        assert_eq!(badge_dot_count(&rects), 1, "预约绑定补 tab 后生效");

        // 天文下标: 忽略 + 零痕迹 + 不 panic (修前: `while push(None)` 直到撑爆)。
        let mut tabs = Tabs::default()
            .tab("关于")
            .child(Text::new("a"))
            .bind_tab_badge(usize::MAX, |_: &State| true);
        tabs.sync(&State { active: 0 });
        let (rects, _, _) = paint_tabs(&mut tabs);
        assert_eq!(badge_dot_count(&rects), 0, "天文下标忽略, 零痕迹");
    }

    /// 空 label 页签上的角标 (评审 Nit): 圆点锚空标题右缘 (title_x + 0 + 2), 不炸不越界。
    #[test]
    fn tab_badge_on_empty_label_stays_harmless() {
        let mut tabs = Tabs::default()
            .tab("")
            .child(Text::new("a"))
            .bind_tab_badge(0, |_: &State| true);
        tabs.sync(&State { active: 0 });
        let (rects, _, _) = paint_tabs(&mut tabs);
        let dots = badge_dots(&rects);
        assert_eq!(dots.len(), 1, "空 label 也恰一圆点 (锚空标题右缘)");
    }

    /// 角标零布局位移: 显隐两态 layout 尺寸一致 (绝对定位, 不进 measure)。
    #[test]
    fn tab_badge_does_not_shift_layout() {
        let build = |flagged: bool| {
            let mut tabs = Tabs::default()
                .tab("常规")
                .tab("关于")
                .child(Text::new("a"))
                .child(Text::new("b"))
                .bind_tab_badge(1, move |_: &State| flagged);
            tabs.sync(&State { active: 0 });
            let (_, size, _) = paint_tabs(&mut tabs);
            size
        };
        assert_eq!(build(true), build(false), "角标显隐零布局位移");
    }

    #[test]
    fn paint_only_renders_active_panel() {
        // 用 log 验证 paint 只调用 active 面板
        let mut tabs = Tabs::default()
            .tab("a")
            .tab("b")
            .child(Text::new("hidden"))
            .child(Text::new("shown"))
            .active(1);
        let mut texts = TextBatch::default();
        let size = tabs.layout(loose(), &mut texts);
        let mut rects = RectBatch::default();
        tabs.paint(Rect::new(Point::ZERO, size), &mut rects, &mut texts);
        // paint 不 panic 即可 (Text 无 log, 但不调用 hidden 面板的 paint)
    }

    #[test]
    fn event_only_reaches_active_panel() {
        let mut tabs = Tabs::default()
            .tab("a")
            .tab("b")
            .child(Text::new("hidden"))
            .child(Text::new("shown"))
            .active(1);
        let mut texts = TextBatch::default();
        let size = tabs.layout(loose(), &mut texts);
        let mut msgs = MsgQueue::new();
        // 点击面板区域 (tab 栏下方) 不应触发 tab 切换
        let panel_click = Event::MouseInput {
            button: MouseButton::Left,
            pressed: true,
            position: Point::new(100.0, 50.0), // tab 栏下方
        };
        let _ = tabs.event(&panel_click, Rect::new(Point::ZERO, size), &mut msgs);
        assert_eq!(tabs.active, 1, "面板区域点击不应改变 active");
    }

    /// 纯页签条 (无面板子组件) 的选中态语义: 点击后 active 跟手, sync 也不会
    /// 被钳回 0。回归 2026-12-04 围炉实机 bug —— `clamp_active` 按 children 判界,
    /// 空 children 每帧把 active 重置为 0, 页面切了而高亮不动。
    /// A/B: 把判界改回 children.len() 须精确红。
    #[test]
    fn bar_only_tabs_keep_selection_after_click_and_sync() {
        let mut tabs = Tabs::default()
            .tab("聊天")
            .tab("台账")
            .tab("复盘")
            .tab("设置")
            .bind(|s: &State| s.active)
            .on_change(|idx| idx);
        let mut texts = TextBatch::default();
        tabs.sync(&State { active: 0 });
        let size = tabs.layout(loose(), &mut texts);

        let hit = tabs.hit_rects[2];
        let click = Event::MouseInput {
            button: MouseButton::Left,
            pressed: true,
            position: Point::new(hit.origin.x + hit.size.width / 2.0, hit.size.height / 2.0),
        };
        let mut msgs = MsgQueue::new();
        tabs.event(&click, Rect::new(Point::ZERO, size), &mut msgs);

        assert_eq!(tabs.active, 2, "点击后选中态必须落到被点的页签上");
        assert_eq!(msgs.len(), 1, "切换消息照发");
        assert_eq!(*msgs[0].downcast_ref::<usize>().unwrap(), 2);

        // 应用状态跟进后 sync 不得把 active 钳回 0。
        tabs.sync(&State { active: 2 });
        assert_eq!(tabs.active, 2, "纯页签条 sync 后选中态保持");
    }

    /// hover 高亮是 opt-in: 开启后悬停页签画一块 `surface_variant` 圆角底
    /// (只换文字色的色差太弱, 导航型页签看不出可点); 默认关零痕迹。
    #[test]
    fn hover_highlight_is_opt_in_and_uses_surface_variant() {
        let build = |enabled: bool| {
            let mut tabs = Tabs::default()
                .tab("聊天")
                .tab("台账")
                .child(Text::new("a"))
                .child(Text::new("b"));
            if enabled {
                tabs = tabs.hover_highlight();
            }
            tabs.sync(&State { active: 0 });
            let mut texts = TextBatch::default();
            let size = tabs.layout(loose(), &mut texts);
            let hit = tabs.hit_rects[1];
            let mut msgs = MsgQueue::new();
            tabs.event(
                &Event::CursorMoved(Point::new(
                    hit.origin.x + hit.size.width / 2.0,
                    hit.size.height / 2.0,
                )),
                Rect::new(Point::ZERO, size),
                &mut msgs,
            );
            let mut rects = RectBatch::default();
            tabs.paint(Rect::new(Point::ZERO, size), &mut rects, &mut texts);
            rects
        };
        let l = crate::render::LinearRgba::from(crate::LightTheme.surface_variant());
        let expected = [l.r, l.g, l.b, l.a];
        let with = build(true);
        assert_eq!(
            with.instance_colors()
                .iter()
                .filter(|c| **c == expected)
                .count(),
            1,
            "悬停页签应画一块 surface_variant 底色"
        );
        let without = build(false);
        assert!(
            !without.instance_colors().contains(&expected),
            "默认关闭时不得画 hover 底色"
        );
    }

    #[test]
    fn click_tab_switches_active() {
        let mut tabs = Tabs::default()
            .tab("a")
            .tab("b")
            .child(Text::new("panel a"))
            .child(Text::new("panel b"))
            .active(0);
        let mut texts = TextBatch::default();
        let size = tabs.layout(loose(), &mut texts);
        let mut msgs = MsgQueue::new();
        // 从左往右布局：点击第二个 tab 的热区中心
        let hit = tabs.hit_rects[1];
        let click = Event::MouseInput {
            button: MouseButton::Left,
            pressed: true,
            position: Point::new(
                hit.origin.x + hit.size.width / 2.0,
                hit.origin.y + hit.size.height / 2.0,
            ),
        };
        let _ = tabs.event(&click, Rect::new(Point::ZERO, size), &mut msgs);
        assert_eq!(tabs.active, 1, "点击 tab 应切换 active");
    }

    // ---- 禁用页签 ----

    fn click_tab_at(tabs: &mut Tabs, index: usize, size: Size, msgs: &mut MsgQueue) -> EventResult {
        let hit = tabs.hit_rects[index];
        let click = Event::MouseInput {
            button: MouseButton::Left,
            pressed: true,
            position: Point::new(
                hit.origin.x + hit.size.width / 2.0,
                hit.origin.y + hit.size.height / 2.0,
            ),
        };
        tabs.event(&click, Rect::new(Point::ZERO, size), msgs)
    }

    #[test]
    fn disabled_tab_click_does_not_change_active() {
        let mut tabs = Tabs::default()
            .tab("a")
            .tab("b")
            .child(Text::new("panel a"))
            .child(Text::new("panel b"))
            .active(0)
            .disabled_tab(1)
            .on_change(|idx| idx);
        let mut texts = TextBatch::default();
        let size = tabs.layout(loose(), &mut texts);
        let mut msgs = MsgQueue::new();

        assert_eq!(
            click_tab_at(&mut tabs, 1, size, &mut msgs),
            EventResult::Consumed
        );
        assert_eq!(tabs.active, 0, "禁用页签不得切换");
        assert!(msgs.is_empty(), "禁用页签不得产消息");
    }

    #[test]
    fn disabled_tab_does_not_enter_hover() {
        let mut tabs = Tabs::default()
            .tab("a")
            .tab("b")
            .child(Text::new("a"))
            .child(Text::new("b"))
            .disabled_tab(1);
        let mut texts = TextBatch::default();
        let size = tabs.layout(loose(), &mut texts);
        let hit = tabs.hit_rects[1];
        let mut msgs = MsgQueue::new();
        tabs.event(
            &Event::CursorMoved(Point::new(
                hit.origin.x + hit.size.width / 2.0,
                hit.origin.y + hit.size.height / 2.0,
            )),
            Rect::new(Point::ZERO, size),
            &mut msgs,
        );
        assert_eq!(tabs.hovered, None, "禁用页签不得进入 hover");
    }

    #[test]
    fn disabled_tab_paints_muted_label() {
        let mut tabs = Tabs::default().tab("a").tab("b").disabled_tab(1);
        let (_, _, texts) = paint_tabs(&mut tabs);
        let colors = texts.instance_colors();
        assert_eq!(colors.len(), 2, "纯页签条应只有两个标签实例");
        assert!(
            (colors[1].a - state::DISABLED_ALPHA).abs() < 1e-4,
            "禁用页签 alpha 应为 {}，实得 {}",
            state::DISABLED_ALPHA,
            colors[1].a
        );
    }

    #[test]
    fn bind_disabled_mask_follows_state() {
        struct DisabledState {
            mask: u64,
        }
        let mut tabs = Tabs::default()
            .tab("a")
            .tab("b")
            .child(Text::new("a"))
            .child(Text::new("b"))
            .bind_disabled_mask(|s: &DisabledState| s.mask);
        tabs.sync(&DisabledState { mask: 0b10 });
        assert!(tabs.tab_disabled(1));
        assert!(!tabs.tab_disabled(0));
        tabs.sync(&DisabledState { mask: 0 });
        assert!(!tabs.tab_disabled(1));
    }

    /// 统计选中指示线实例 (radius 1.0 四角同值) —— 与角标圆点 ([3.0;4])、
    /// hover 底 (radius_sm) 可辨。
    fn indicator_rects(rects: &RectBatch) -> Vec<Rect> {
        rects
            .instance_rects()
            .into_iter()
            .zip(rects.instance_radii())
            .filter(|(_, r)| *r == [1.0; 4])
            .map(|(rect, _)| rect)
            .collect()
    }

    /// 纵向纯页签条几何: 条目自上而下堆叠、行行紧贴、行宽统一 (侧栏热区/hover 底
    /// 成整齐一列), 上报尺寸 = 内容尺寸。
    /// A/B: 把 measure_tabs 纵向分支的行距改成 0.5× 行高须精确红。
    #[test]
    fn vertical_bar_only_stacks_rows_and_sizes_to_content() {
        let mut tabs = Tabs::default()
            .tab("外观")
            .tab("模型服务")
            .tab("数据与语料")
            .vertical();
        let mut texts = TextBatch::default();
        let size = tabs.layout(loose(), &mut texts);
        assert_eq!(
            size.height,
            tabs.tab_bar_height * 3.0,
            "纵向高度 = 行数 × 行高"
        );
        let widths: Vec<f32> = tabs.hit_rects.iter().map(|r| r.size.width).collect();
        assert!(
            widths.windows(2).all(|w| w[0] == w[1]),
            "纵向各行等宽 (最宽条目 + 左右 padding)"
        );
        assert_eq!(size.width, widths[0], "上报宽度 = 行宽");
        for w in tabs.hit_rects.windows(2) {
            assert_eq!(
                w[1].origin.y,
                w[0].origin.y + w[0].size.height,
                "行行紧贴无重叠"
            );
        }
    }

    /// 纵向纯页签条选中态语义 (镜像横向 bar-only 回归锁): 点击后 active 跟手、
    /// 消息照发, sync 不被钳回 0。clamp_active 坑纵向不得复发。
    /// A/B: 把 clamp_active 判界改回 children.len() 须精确红。
    #[test]
    fn vertical_bar_only_click_keeps_selection_and_emits_msg() {
        let mut tabs = Tabs::default()
            .tab("外观")
            .tab("模型服务")
            .tab("数据与语料")
            .vertical()
            .bind(|s: &State| s.active)
            .on_change(|idx| idx);
        let mut texts = TextBatch::default();
        tabs.sync(&State { active: 0 });
        let size = tabs.layout(loose(), &mut texts);

        let hit = tabs.hit_rects[2];
        let click = Event::MouseInput {
            button: MouseButton::Left,
            pressed: true,
            position: Point::new(
                hit.origin.x + hit.size.width / 2.0,
                hit.origin.y + hit.size.height / 2.0,
            ),
        };
        let mut msgs = MsgQueue::new();
        tabs.event(&click, Rect::new(Point::ZERO, size), &mut msgs);

        assert_eq!(tabs.active, 2, "点击后选中态必须落到被点的条目上");
        assert_eq!(msgs.len(), 1, "切换消息照发");
        assert_eq!(*msgs[0].downcast_ref::<usize>().unwrap(), 2);

        tabs.sync(&State { active: 2 });
        assert_eq!(tabs.active, 2, "纵向纯页签条 sync 后选中态保持");
    }

    /// 纵向选中指示线在条目左侧: 贴行左缘、行高贯通的 2px 竖线 (横向成法的旋转镜像)。
    /// A/B: 指示线改回底部横线须精确红 (宽高互换)。
    #[test]
    fn vertical_indicator_sits_left_of_active_row() {
        let mut tabs = Tabs::default()
            .tab("外观")
            .tab("模型服务")
            .vertical()
            .active(1);
        let (rects, _, _) = paint_tabs(&mut tabs);
        let inds = indicator_rects(&rects);
        assert_eq!(inds.len(), 1, "恰一条指示线");
        let hit = tabs.hit_rects[1];
        assert_eq!(
            inds[0].origin,
            Point::new(hit.origin.x, hit.origin.y),
            "指示线贴选中行左缘顶"
        );
        assert_eq!(
            inds[0].size,
            Size::new(INDICATOR_H, hit.size.height),
            "竖线宽 2px, 行高贯通"
        );
    }

    /// 纵向条目**文字/图标落点**必须逐行下移 (review Critical 回归锁):
    /// `tab_areas`/`icon_rects` 存的是条内坐标, 必须含行偏移, 否则 paint 后
    /// 五个标签叠印在第一行同一位置 —— 命中/指示线/hover 都吃 hit_rects(正确),
    /// 只有文字维度瞎, 所以必须有本条文字落点断言。
    /// A/B: 去掉 measure_tabs 纵向分支的行偏移须精确红 (基线数 < 行数)。
    #[test]
    fn vertical_labels_stack_row_by_row_not_overprinted() {
        let mut tabs = Tabs::default()
            .tab("外观")
            .icon(vec![0; 4], 1, 1)
            .tab("模型服务")
            .icon(vec![0; 4], 1, 1)
            .tab("数据与语料")
            .vertical();
        let (_rects, _size, texts) = paint_tabs(&mut tabs);
        // 文字: 按 y 聚类数恰为行数 (叠印会塌成一类), 类间距恰为行高。
        // 容差聚类而非精确去重: 字形 quad 顶随字形盒差 1px, 同行不共一个浮点值。
        let mut ys: Vec<f32> = texts.glyph_clips().map(|g| g.0[1]).collect();
        ys.sort_by(|a, b| a.partial_cmp(b).unwrap());
        let mut rows: Vec<f32> = Vec::new();
        for y in ys {
            match rows.last_mut() {
                Some(last) if y - *last < 4.0 => {}
                _ => rows.push(y),
            }
        }
        assert_eq!(rows.len(), 3, "三行应恰聚成三类 (叠印会只剩一类): {rows:?}");
        for w in rows.windows(2) {
            assert!(
                (w[1] - w[0] - tabs.tab_bar_height).abs() < 0.05,
                "行间距应为行高: {rows:?}"
            );
        }
        // 存储面: tab_areas / icon_rects 同样逐行下移 (paint 直接消费它们)。
        for i in 0..3 {
            let expect = tabs.tab_areas[0].origin.y + i as f32 * tabs.tab_bar_height;
            assert!(
                (tabs.tab_areas[i].origin.y - expect).abs() < 0.01,
                "tab_areas 行偏移"
            );
        }
        // 前两行带图标 (第三行无图标, 不进本断言): 相邻差一个行高。
        let a = tabs.icon_rects[0].unwrap();
        let b = tabs.icon_rects[1].unwrap();
        assert!(
            (b.origin.y - a.origin.y - tabs.tab_bar_height).abs() < 0.01,
            "icon_rects 行偏移"
        );
    }

    /// 纵向 hover 高亮沿用横向成法: 悬停行画一块 surface_variant 圆角底。
    /// 报修 6：侧栏导航行宽铺满父约束，hover 底色平满整条侧栏（不再只包住文字）。
    /// A/B：把 fill_width 分支摘掉须精确红（行宽回落到文字宽）。
    #[test]
    fn vertical_fill_width_rows_and_hover_span_the_bar() {
        let mut tabs = Tabs::default()
            .tab("陪谈")
            .tab("台账")
            .vertical()
            .fill_width()
            .hover_highlight();
        tabs.sync(&State { active: 0 });
        let mut texts = TextBatch::default();
        let size = tabs.layout(Constraints::loose(Size::new(208.0, 300.0)), &mut texts);
        assert_eq!(size.width, 208.0, "行宽应铺满父约束");
        assert!(
            tabs.hit_rects.iter().all(|r| r.size.width == 208.0),
            "每行热区都应平满侧栏: {:?}",
            tabs.hit_rects
        );
        let hit = tabs.hit_rects[1];
        let mut msgs = MsgQueue::new();
        tabs.event(
            &Event::CursorMoved(Point::new(100.0, hit.origin.y + hit.size.height * 0.5)),
            Rect::new(Point::ZERO, size),
            &mut msgs,
        );
        let mut rects = RectBatch::default();
        tabs.paint(Rect::new(Point::ZERO, size), &mut rects, &mut texts);
        let l = crate::render::LinearRgba::from(crate::LightTheme.surface_variant());
        let expected = [l.r, l.g, l.b, l.a];
        let fill = rects
            .instance_colors()
            .iter()
            .zip(rects.instance_rects())
            .find(|(c, _)| **c == expected)
            .map(|(_, r)| r)
            .expect("悬停行应画底色");
        assert_eq!(fill.size.width, 208.0, "hover 底色应平满侧栏宽度");
    }

    #[test]
    fn vertical_hover_highlight_marks_hovered_row() {
        let mut tabs = Tabs::default()
            .tab("外观")
            .tab("模型服务")
            .vertical()
            .hover_highlight();
        tabs.sync(&State { active: 0 });
        let mut texts = TextBatch::default();
        let size = tabs.layout(loose(), &mut texts);
        let hit = tabs.hit_rects[1];
        let mut msgs = MsgQueue::new();
        tabs.event(
            &Event::CursorMoved(Point::new(
                hit.origin.x + hit.size.width / 2.0,
                hit.origin.y + hit.size.height / 2.0,
            )),
            Rect::new(Point::ZERO, size),
            &mut msgs,
        );
        let mut rects = RectBatch::default();
        tabs.paint(Rect::new(Point::ZERO, size), &mut rects, &mut texts);
        let l = crate::render::LinearRgba::from(crate::LightTheme.surface_variant());
        let expected = [l.r, l.g, l.b, l.a];
        assert_eq!(
            rects
                .instance_colors()
                .iter()
                .filter(|c| **c == expected)
                .count(),
            1,
            "悬停行应画一块 surface_variant 底色"
        );
    }

    /// 纵向挂面板时面板在页签条**右侧** (镜像横向的「面板在下方」);
    /// 纯页签条 (面板交 MultiPanel 保活) 是主消费形态, 此锁防纵向几何长歪。
    #[test]
    fn vertical_with_children_places_panel_to_the_right() {
        let mut tabs = Tabs::default()
            .tab("a")
            .tab("b")
            .child(Text::new("panel a"))
            .child(Text::new("panel b"))
            .vertical();
        let mut texts = TextBatch::default();
        let size = tabs.layout(loose(), &mut texts);
        let bar_w = tabs.hit_rects[0].size.width;
        let panel = tabs.panel_rect(Rect::new(Point::ZERO, size));
        assert_eq!(
            panel.origin,
            Point::new(bar_w + tabs.panel_gap(), 0.0),
            "面板贴页签条右缘"
        );
        assert_eq!(panel.size, tabs.active_size);
        assert!(size.width > bar_w + tabs.panel_gap(), "面板宽度计入总宽");
    }

    /// 取矢量图标实例 (边长 == icon_size) 的 (rect, color)。
    fn icon_instances(tabs: &Tabs, texts: &TextBatch) -> Vec<(Rect, crate::render::LinearRgba)> {
        texts
            .instance_rects()
            .into_iter()
            .zip(texts.instance_colors())
            .filter(|(r, _)| (r.size.width - tabs.icon_size).abs() < 0.01)
            .collect()
    }

    #[test]
    fn vector_icon_grows_title_width() {
        let mut plain = Tabs::default().tab("陪谈");
        let mut with_icon = Tabs::default().tab("陪谈").tab_icon(IconKind::Chat);
        let mut texts = TextBatch::default();
        plain.layout(loose(), &mut texts);
        with_icon.layout(loose(), &mut texts);
        let extra = with_icon.icon_size + with_icon.icon_gap;
        assert!(
            (with_icon.hit_rects[0].size.width - plain.hit_rects[0].size.width - extra).abs()
                < 0.01,
            "矢量图标应计入标题宽: 期望多出 {extra}"
        );
    }

    #[test]
    fn later_icon_call_wins() {
        let tabs = Tabs::default()
            .tab("A")
            .icon(vec![0u8; 4], 1, 1)
            .tab_icon(IconKind::Chat);
        assert!(
            matches!(tabs.icons[0], Some(TabIcon::Vector(IconKind::Chat))),
            "后设的矢量图标应覆盖 RGBA"
        );
        let tabs = Tabs::default()
            .tab("A")
            .tab_icon(IconKind::Chat)
            .icon(vec![0u8; 4], 1, 1);
        assert!(
            matches!(tabs.icons[0], Some(TabIcon::Rgba(..))),
            "后设的 RGBA 图标应覆盖矢量"
        );
    }

    #[test]
    fn vector_icon_paints_with_tab_text_color() {
        let mut tabs = Tabs::default()
            .tab("A")
            .tab_icon(IconKind::Chat)
            .tab("B")
            .tab_icon(IconKind::List);
        let (_, _, texts) = paint_tabs(&mut tabs);
        let icons = icon_instances(&tabs, &texts);
        assert_eq!(icons.len(), 2, "两页签各一个矢量图标");
        assert_eq!(
            icons[0].1,
            crate::render::LinearRgba::from(tabs.color_active),
            "选中页签图标 = 选中文字色"
        );
        assert_eq!(
            icons[1].1,
            crate::render::LinearRgba::from(tabs.color_inactive),
            "未选中页签图标 = 未选中文字色"
        );
    }

    #[test]
    fn vector_icon_uses_disabled_color() {
        let mut tabs = Tabs::default()
            .tab("A")
            .tab_icon(IconKind::Chat)
            .disabled_tab(0);
        let (_, _, texts) = paint_tabs(&mut tabs);
        let icons = icon_instances(&tabs, &texts);
        assert_eq!(icons.len(), 1);
        assert_eq!(
            icons[0].1,
            crate::render::LinearRgba::from(tabs.color_disabled),
            "禁用页签图标 = 禁用文字色"
        );
    }

    #[test]
    fn rgba_icon_still_goes_through_image_batch() {
        let mut tabs = Tabs::default().tab("A").icon(vec![0u8; 16], 2, 2);
        let mut texts = TextBatch::default();
        let size = tabs.layout(loose(), &mut texts);
        let mut images = crate::render::ImageBatch::default();
        tabs.paint_image(Rect::new(Point::ZERO, size), &mut images);
        assert_eq!(images.len(), 1, "RGBA 图标仍走图片批");

        let mut rects = RectBatch::default();
        let mut texts = TextBatch::default();
        tabs.paint(Rect::new(Point::ZERO, size), &mut rects, &mut texts);
        assert!(
            icon_instances(&tabs, &texts).is_empty(),
            "RGBA 图标不得进文本批"
        );
    }

    #[test]
    fn vector_icon_vertical_mode_uses_row_offset() {
        let mut tabs = Tabs::default()
            .tab("A")
            .tab_icon(IconKind::Chat)
            .tab("B")
            .tab_icon(IconKind::List)
            .vertical();
        let (_, _, texts) = paint_tabs(&mut tabs);
        let icons = icon_instances(&tabs, &texts);
        assert_eq!(icons.len(), 2);
        assert!(
            (icons[1].0.origin.y - icons[0].0.origin.y - tabs.tab_bar_height).abs() < 0.01,
            "纵向第二行图标须含行偏移 (防叠印回归)"
        );
    }

    /// 族旋钮（SPEC-ui-type-hierarchy）：标签 measure 与 paint 同族；默认 Mono 不变。
    /// 字面身份借同批 UV 参考对照断言（图集键 = 族/字/号）。
    #[test]
    fn tabs_font_family_routes_label() {
        let mut tabs = Tabs::default().tab("W").font_family(FontFamily::Reading);
        let px = tabs.font_size;
        let mut texts = TextBatch::new();
        let mut rects = RectBatch::new();
        tabs.layout(Constraints::loose(Size::new(400.0, 200.0)), &mut texts);
        tabs.paint(
            Rect::from_xywh(0.0, 0.0, 400.0, 200.0),
            &mut rects,
            &mut texts,
        );
        texts.push_text_in(FontFamily::Reading, "W", 0.0, -50.0, px, Color::BLACK);
        texts.push_text_in(FontFamily::Mono, "W", 0.0, -50.0, px, Color::BLACK);
        let uvs = texts.instance_uv_rects();
        let (ref_read, ref_mono) = (uvs[uvs.len() - 2], uvs[uvs.len() - 1]);
        let painted = &uvs[..uvs.len() - 2];
        assert!(painted.contains(&ref_read), "标签字面应来自 Reading 脸");
        assert!(!painted.contains(&ref_mono), "不得是 Mono 脸");

        // 度量/绘制同族锁（review M5 变异捕获缺口）：tab 标题宽必须按族度量，
        // 否则热区/指示线几何与字面漂移。
        let mut tabs = Tabs::default().tab("W").font_family(FontFamily::Reading);
        let mut texts = TextBatch::new();
        let w_read = texts.measure_in(FontFamily::Reading, "W", px);
        let w_mono = texts.measure_in(FontFamily::Mono, "W", px);
        assert!((w_read - w_mono).abs() > 0.5, "前提: 两族 W 宽应不同");
        tabs.layout(Constraints::loose(Size::new(400.0, 200.0)), &mut texts);
        assert_eq!(
            tabs.tab_areas[0].size.width, w_read,
            "tab 标题宽必须按 Reading 度量（与绘制同族）"
        );
    }
}
