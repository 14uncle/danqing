//! @author 十四叔
//! @date 2026/07/19

//! 自绘标题栏组件。
//!
//! 左侧显示窗口 LOGO 与标题，按钮布局由 `TitleBarStyle` 决定：
//! `Standard` 右侧提供最小化 / 最大化 / 关闭三个按钮 (Windows / Linux),
//! `TrafficLights` 左侧提供红绿灯按钮 (macOS)。
//! 阶段 1 按钮产出 `WindowAction` 消息，由 `window.rs` 的 `Handler` 调用 OS 窗口 API。

use std::any::Any;
use std::time::{Duration, Instant};

use crate::event::{Event, MouseButton};
use crate::render::{RectBatch, TextBatch};
use crate::text::FontFamily;
use crate::widget::base::push_icon_mask_centered;
use crate::widget::{EventResult, IconKind, MsgQueue, Node, Widget};
use crate::{Color, Constraints, LightTheme, Point, Rect, Size, Theme};

/// LOGO 变体 — 标题栏程序化绘制。
///
/// 每个应用有独立视觉标识，不强制共享母 logo 结构。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum LogoKind {
    /// 母 logo: 玉色圆角框 + 右下角朱砂圆点破框 ("破框朱砂")。
    #[default]
    Default,
    /// 番茄钟：玉色外环 (计时轨道) + 朱砂时针 / 分针 + 轴心。
    Pomodoro,
    /// 剪贴板：深色圆角矩形 + 青色夹子 + 青色横线。
    Clipboard,
    /// 日志：玉色宽幅视窗 (玻璃内填) + 四条水平日志行, 底部一条朱砂 = live tail。
    Log,
    /// 明见：玉色宽幅视窗 (查看器族剪影, 与 Log 同框) + 三条两段对齐数据行
    /// (列对齐表格, 断口对齐) + 左缘朱砂行号槽 (行数可信)。
    Plainsight,
    /// 暂存架：两条玉色层板 + 四块在架玉件 + 一件朱砂件挂出上层板右端且下沉
    /// (正在被拖走交付的那一件)。架无围框 —— 家族里唯一不带玻璃白的 logo。
    Dropshelf,
    /// 落版：玉色描边竖版纸张 (玻璃白内填, 与日志的横向视窗一眼区分) +
    /// 纸内三条排版行 + 右下角一枚朱砂印章 (白文) = 定稿盖印。
    Luoban,
    /// 围炉：玉色火塘圆框 + 玻璃白内填 + 三块围坐玉件 + 中心朱砂火点
    /// (一个烧着火、三面围坐的炉膛; 朱砂只做这一处点睛)。
    Weilu,
}

/// 内嵌槽的横向放置方式。
///
/// 两种放置下内嵌子件的命中/绘制矩形都按**子件自然宽**收窄 (2026-12-12
/// 围炉走查: 槽全宽会把子件拉成通栏绘制, 且整段吞按下——槽内空白既不能
/// 拖窗也不支持双击最大化)。子件想占满整槽就自报满宽 (如 danqing-log 的
/// 搜索条返回约束上限, 行为与收窄前一致)。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum EmbedAlign {
    /// 紧跟标题文字之后 (默认) —— 搜索框 / 过滤条这类从属控件。
    #[default]
    AfterTitle,
    /// 在「标题右缘 ~ 窗口三键左缘」的余宽里**水平居中** —— 导航页签条这类
    /// 应该站在窗口中央、而不是挂在标题尾巴上的控件。
    Center,
}

/// 标题栏按钮布局样式。
///
/// 默认值由 [`TitleBarStyle::platform_default`] 按平台解析，
/// 也可通过 [`TitleBar::style`] 显式指定 (如跨平台测试红绿灯布局)。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TitleBarStyle {
    /// 右侧最小化 / 最大化 / 关闭三键 (Windows / Linux 风格)。
    Standard,
    /// 左侧红绿灯按钮 (macOS 风格): 红 = 关闭，黄 = 最小化，绿 = 最大化。
    TrafficLights,
}

impl TitleBarStyle {
    /// 当前平台的默认样式：macOS 为红绿灯，其余平台为标准右侧三键。
    pub fn platform_default() -> Self {
        if cfg!(target_os = "macos") {
            Self::TrafficLights
        } else {
            Self::Standard
        }
    }

    /// 按钮角色从放置边缘起的排列顺序。
    fn placed_roles(self) -> [ButtonRole; 3] {
        match self {
            Self::Standard => [
                ButtonRole::Close,
                ButtonRole::Maximize,
                ButtonRole::Minimize,
            ],
            Self::TrafficLights => [
                ButtonRole::Close,
                ButtonRole::Minimize,
                ButtonRole::Maximize,
            ],
        }
    }
}

/// 标题栏按钮角色; 数组下标即角色序 (0= 关闭，1= 最大化，2= 最小化)。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ButtonRole {
    Close,
    Maximize,
    Minimize,
}

impl ButtonRole {
    /// 全部角色，下标与角色序一致。
    const ALL: [Self; 3] = [Self::Close, Self::Maximize, Self::Minimize];

    /// 角色对应的按钮数组下标。
    fn index(self) -> usize {
        self as usize
    }
}

/// 红绿灯 hover 符号颜色 (macOS 惯例：半透明深灰，不随主题变化)。
const TRAFFIC_GLYPH_COLOR: Color = Color::rgba(0.0, 0.0, 0.0, 0.55);
/// Standard 标题栏按钮图标相对 `button_icon_rect` 槽边长的占比。
const CAPTION_GLYPH_RATIO: f32 = 0.8;
/// 红绿灯 hover / pressed 符号相对圆直径的占比。
const TRAFFIC_GLYPH_RATIO: f32 = 0.75;
/// 红绿灯按下时圆形填充色 RGB 的加深系数。
const TRAFFIC_PRESSED_SCALE: f32 = 0.8;

/// 颜色 RGB 按比例缩放，alpha 保持不变（按钮按下加深同口径）。
fn scale_rgb(color: Color, scale: f32) -> Color {
    Color::rgba(color.r * scale, color.g * scale, color.b * scale, color.a)
}
/// 内嵌槽与标题文字、窗口按钮之间的水平留白。
const EMBED_SLOT_GAP: f32 = 8.0;

/// 标题栏按钮。
#[derive(Debug, Default, Clone, Copy)]
struct TitleButton {
    /// 鼠标是否悬停。
    hovered: bool,
    /// 鼠标是否按下。
    pressed: bool,
}

/// 窗口动作回调工厂。
type ActionFactory = Box<dyn Fn() -> Box<dyn Any>>;

/// 自绘标题栏组件。
pub struct TitleBar {
    /// 窗口标题。
    title: String,
    /// 按钮布局样式。
    style: TitleBarStyle,
    /// 栏高度。
    height: f32,
    /// 按钮尺寸。
    button_size: f32,
    /// 按钮间距。
    button_gap: f32,
    /// 左右边距。
    margin: f32,
    /// LOGO 尺寸。
    logo_size: f32,
    /// LOGO 与标题间距。
    logo_gap: f32,
    /// 背景色。
    bg: Color,
    /// 标题文字颜色。
    text_color: Color,
    /// 按钮正常色。
    button_color: Color,
    /// 按钮悬停色。
    button_hover_color: Color,
    /// 关闭按钮悬停色。
    close_hover_color: Color,
    /// 按钮背景悬停 / 按下色。
    button_bg_color: Color,
    /// LOGO 外框色。
    logo_frame_color: Color,
    /// LOGO 内部填充色。
    logo_fill_color: Color,
    /// LOGO 颜料点 / 弧段色。
    logo_dot_color: Color,
    /// LOGO 变体。
    logo_kind: LogoKind,
    /// 红绿灯关闭按钮色。
    traffic_close_color: Color,
    /// 红绿灯最小化按钮色。
    traffic_minimize_color: Color,
    /// 红绿灯最大化按钮色。
    traffic_maximize_color: Color,
    /// 红绿灯按钮直径。
    traffic_diameter: f32,
    /// 红绿灯按钮间距。
    traffic_gap: f32,
    /// 红绿灯组前导边距。
    traffic_leading: f32,
    /// 标题字号。
    font_size: u16,
    /// 标题字族（SPEC-ui-type-hierarchy：族由调用方指定）；默认 Mono。
    font_family: FontFamily,
    /// 三个按钮状态，按角色序索引 (0= 关闭，1= 最大化，2= 最小化)。
    buttons: [TitleButton; 3],
    /// 是否显示最小化按钮。
    show_minimize: bool,
    /// 是否显示最大化按钮。
    show_maximize: bool,
    /// 关闭按钮回调。
    on_close: Option<ActionFactory>,
    /// 最小化按钮回调。
    on_minimize: Option<ActionFactory>,
    /// 最大化 / 还原按钮回调。
    on_maximize: Option<ActionFactory>,
    /// 标题栏拖拽回调。
    on_drag: Option<ActionFactory>,
    /// 自身绝对矩形缓存。
    area: Rect,
    /// 上次在非按钮区按下左键的时间与位置，用于识别双击最大化。
    last_left_press: Option<(Instant, Point)>,
    /// 主题绑定：设置后每帧 sync 重取流动色 (场景色调流动)。
    theme_binding: Option<ThemeBinding>,
    /// 窗口当前是否最大化 (决定 Standard 最大化按钮画 Maximize 还是 Restore 掩码)。
    is_maximized: bool,
    /// 最大化状态绑定：每帧从应用状态读取，覆盖 `is_maximized`。
    maximized_binding: Option<MaximizedBinding>,
    /// 内嵌栏槽：在标题文字与窗口按钮之间托管一个子节点 (如搜索/过滤输入)，可选。
    /// 未设置时 TitleBar 保持叶子行为 (children 为空)，完全向后兼容。
    embed: Option<Node>,
    /// 内嵌槽横向放置方式 (默认紧跟标题)。
    embed_align: EmbedAlign,
    /// 指针是否在内嵌矩形内（悬停卫生）：移出矩形但仍在窗口内时，子件收不到
    /// 任何事件，hover/pressed 会残留——用这个边沿补发一次合成 `CursorLeft`
    /// （2026-12-12 围炉走查二修: 记一笔钮移开后背景色不回落）。
    embed_cursor_in: bool,
    /// 内嵌槽的布局区域 (layout 计算, paint/event 用; 无 embed 为默认)。
    /// 高度按子节点自身高度竖直居中于标题栏, 宽度取标题右三键左之间的余宽。
    embed_area: Rect,
}

/// 品牌朱砂红 (#E34234)：仅用于 LOGO 颜料滴的品牌资产色，不属于 theme token 体系。
const BRAND_CINNABAR: Color = Color::rgb(227.0 / 255.0, 66.0 / 255.0, 52.0 / 255.0);

/// 品牌玉色 (#0F766E)：LOGO 主体品牌资产色 (与任务栏 PNG/SVG 设计稿一致),
/// 不随产品主题 accent 流动 —— danqing-log 的 accent 是蓝, 直接走 token 会与
/// 任务栏图标颜色分裂。
const BRAND_JADE: Color = Color::rgb(15.0 / 255.0, 118.0 / 255.0, 110.0 / 255.0);

/// LOGO 玻璃内填 (白 0.85)：与 SVG/PNG 一致; 走 surface_input token 会在浅色
/// 底上几乎隐形 (6% 黑), 「玻璃」感丢失。
const LOGO_GLASS_FILL: Color = Color::rgba(1.0, 1.0, 1.0, 0.85);

/// LOGO 印章白文内块 (不透明白)：落版印章里的「白文」方块 —— SVG 用不透明白
/// (`fill="white"`), 与上面 0.85 的玻璃内填是两种白, 混用会透出底下朱砂。
const LOGO_SEAL_FILL: Color = Color::rgb(1.0, 1.0, 1.0);

/// 随主题流动的标题栏颜色子集 (构建后仍可经 [`TitleBar::bind_theme`] 每帧刷新)。
#[derive(Debug, Clone, Copy)]
struct FlowingColors {
    text_color: Color,
    button_color: Color,
    button_hover_color: Color,
    button_bg_color: Color,
    logo_frame_color: Color,
    logo_fill_color: Color,
}

impl FlowingColors {
    fn from_theme(theme: &impl Theme) -> Self {
        Self {
            text_color: theme.text_primary(),
            button_color: theme.text_secondary(),
            button_hover_color: theme.text_primary(),
            button_bg_color: theme.border(),
            logo_frame_color: theme.accent(),
            logo_fill_color: theme.surface_input(),
        }
    }
}

/// 主题绑定闭包：每帧从类型擦除的应用状态产出流动色 (与 `Button::bind_color` 同构)。
type ThemeBinding = std::boxed::Box<dyn Fn(&dyn Any) -> FlowingColors>;

/// 最大化状态绑定闭包：每帧从类型擦除的应用状态读取 `is_maximized`。
type MaximizedBinding = std::boxed::Box<dyn Fn(&dyn Any) -> bool>;

impl TitleBar {
    /// 创建标题栏，使用默认浅色主题。
    pub fn new(title: impl Into<String>) -> Self {
        Self::themed(&LightTheme, title)
    }

    /// 使用指定主题创建标题栏。
    pub fn themed(theme: &impl Theme, title: impl Into<String>) -> Self {
        let flowing = FlowingColors::from_theme(theme);
        Self {
            title: title.into(),
            style: TitleBarStyle::platform_default(),
            height: theme.spacing_xl() + theme.spacing_lg(),
            button_size: theme.spacing_lg() + theme.spacing_xs(),
            button_gap: 1.0,
            margin: theme.spacing_md(),
            logo_size: theme.spacing_xl(),
            logo_gap: theme.spacing_sm(),
            // 背景透明：窗口渐变背景贯通到顶，标题栏融入其中而非一条白带。
            bg: Color::TRANSPARENT,
            text_color: flowing.text_color,
            button_color: flowing.button_color,
            button_hover_color: flowing.button_hover_color,
            close_hover_color: theme.danger(),
            button_bg_color: flowing.button_bg_color,
            logo_frame_color: flowing.logo_frame_color,
            logo_fill_color: flowing.logo_fill_color,
            // 朱砂滴为品牌专属色，不随 theme token 变化。
            logo_dot_color: BRAND_CINNABAR,
            logo_kind: LogoKind::default(),
            traffic_close_color: theme.traffic_close(),
            traffic_minimize_color: theme.traffic_minimize(),
            traffic_maximize_color: theme.traffic_maximize(),
            // macOS 红绿灯规格：直径 12、间隙 8、前导边距 12, 取间距 token 近似值。
            traffic_diameter: theme.spacing_md(),
            traffic_gap: theme.spacing_sm(),
            traffic_leading: theme.spacing_md(),
            font_size: theme.font_size_body(),
            font_family: FontFamily::Mono,
            buttons: [TitleButton::default(); 3],
            show_minimize: true,
            show_maximize: true,
            on_close: None,
            on_minimize: None,
            on_maximize: None,
            on_drag: None,
            area: Rect::default(),
            last_left_press: None,
            theme_binding: None,
            is_maximized: false,
            maximized_binding: None,
            embed: None,
            embed_align: EmbedAlign::default(),
            embed_cursor_in: false,
            embed_area: Rect::default(),
        }
    }

    /// 设置标题字族（SPEC-ui-type-hierarchy）：measure 与 paint 同族。
    /// 默认 [`FontFamily::Mono`]（行为不变）。
    pub fn font_family(mut self, family: FontFamily) -> Self {
        self.font_family = family;
        self
    }

    /// 绑定主题：每帧从应用状态重取主题，刷新随场景流动的颜色
    /// (标题文字 / 按钮符号 / LOGO 框与填充); 其余规格 (尺寸、间距、
    /// 品牌色、红绿灯色) 保持构建时的主题值。
    pub fn bind_theme<S: 'static, T: Theme + 'static>(
        mut self,
        f: impl Fn(&S) -> T + 'static,
    ) -> Self {
        self.theme_binding = Some(std::boxed::Box::new(move |state: &dyn Any| {
            let state = state
                .downcast_ref::<S>()
                .expect("TitleBar 主题绑定的状态类型不匹配");
            FlowingColors::from_theme(&f(state))
        }));
        self
    }

    /// 绑定最大化状态：每帧从应用状态读取 `is_maximized`, 决定最大化按钮
    /// 按 `Maximize` 还是 `Restore` 图标绘制（TrafficLights 恒为 `Plus`）。
    ///
    /// 未绑定时默认 `false`（Standard 显示最大化图标）。
    pub fn bind_maximized<S: 'static>(mut self, f: impl Fn(&S) -> bool + 'static) -> Self {
        self.maximized_binding = Some(std::boxed::Box::new(move |state: &dyn Any| {
            let state = state
                .downcast_ref::<S>()
                .expect("TitleBar 最大化状态绑定的状态类型不匹配");
            f(state)
        }));
        self
    }

    /// 直接设置最大化状态 (用于不需要绑定的场景，如测试)。
    pub fn set_maximized(&mut self, maximized: bool) {
        self.is_maximized = maximized;
    }

    /// 返回当前按钮图标对应的窗口状态。
    pub fn is_maximized(&self) -> bool {
        self.is_maximized
    }

    /// 设置按钮布局样式，覆盖平台默认值。
    pub fn style(mut self, style: TitleBarStyle) -> Self {
        self.style = style;
        self
    }

    /// 设置是否显示最小化按钮 (默认显示)。
    pub fn show_minimize(mut self, show: bool) -> Self {
        self.show_minimize = show;
        self
    }

    /// 设置是否显示最大化按钮 (默认显示)。
    pub fn show_maximize(mut self, show: bool) -> Self {
        self.show_maximize = show;
        self
    }

    /// 设置 LOGO 变体，覆盖默认母 logo。
    pub fn logo_kind(mut self, kind: LogoKind) -> Self {
        self.logo_kind = kind;
        self
    }

    /// 读取当前 LOGO 变体 —— 产品侧「视图树接线」的观测点:
    /// 提纯 `title_logo_kind()` 只能锁住变体选择，锁不住 `.logo_kind(...)` 那次接线;
    /// 断言本 getter 才能把接线钉死 (2026-10-13 评审 R2: 只锁纯函数 = 接线变异照样全绿)。
    ///
    /// 取名 `logo_variant` 而非 `logo_kind`: 后者已被同名 builder 占用 (Rust 无重载)。
    pub fn logo_variant(&self) -> LogoKind {
        self.logo_kind
    }

    /// 设置栏高 (默认 `spacing_xl + spacing_lg`)。
    ///
    /// 内部几何 (LOGO / 窗控按钮的竖向居中与按钮方框边长) 一律**按本值**算，
    /// 故改高后内容自然重新居中 —— 窄带场景 (托盘小窗) 不要靠父级夹高度:
    /// 父级夹出的高度与内部几何不一致，内容会整体偏下 (2026-10-13 评审 R1)。
    pub fn height(mut self, height: f32) -> Self {
        self.height = height;
        self
    }

    /// 设置内嵌栏槽：在标题文字与窗口按钮之间托管一个子节点 (如搜索/过滤输入)。
    ///
    /// 未设置时 TitleBar 保持叶子行为 (children 为空)，完全向后兼容。
    /// 单槽位：多个输入由产品包成一个子组件传入 (如一个含两个 TextInput 的条)。
    pub fn embed(mut self, widget: impl Widget + 'static) -> Self {
        self.embed = Some(Box::new(widget));
        self
    }

    /// 设置内嵌槽的横向放置方式 (默认 [`EmbedAlign::AfterTitle`])。
    pub fn embed_align(mut self, align: EmbedAlign) -> Self {
        self.embed_align = align;
        self
    }

    /// 位置是否落在内嵌槽内 (槽有正宽才转发, 否则视为无槽)。
    /// `area` 为组件绝对矩形, 槽须平移后与绝对 pointer 比较。
    fn in_embed(&self, area: Rect, pos: Point) -> bool {
        self.embed_area.size.width > 0.0 && self.embed_abs(area).contains(pos)
    }

    /// 把事件转发给内嵌子节点 (以槽的绝对矩形为其实 area), 返回其处理结果;
    /// 无 embed 返回 None。
    fn forward_embed(
        &mut self,
        event: &Event,
        area: Rect,
        msgs: &mut MsgQueue,
    ) -> Option<EventResult> {
        let abs = self.embed_abs(area);
        self.embed
            .as_mut()
            .map(|child| child.event(event, abs, msgs))
    }

    fn set_action<M: 'static>(slot: &mut Option<ActionFactory>, f: impl Fn() -> M + 'static) {
        *slot = Some(Box::new(move || Box::new(f()) as Box<dyn Any>));
    }

    /// 设置关闭按钮产出的消息。
    pub fn on_close<M: 'static>(mut self, f: impl Fn() -> M + 'static) -> Self {
        Self::set_action(&mut self.on_close, f);
        self
    }

    /// 设置最小化按钮产出的消息。
    pub fn on_minimize<M: 'static>(mut self, f: impl Fn() -> M + 'static) -> Self {
        Self::set_action(&mut self.on_minimize, f);
        self
    }

    /// 设置最大化 / 还原按钮产出的消息。
    pub fn on_maximize<M: 'static>(mut self, f: impl Fn() -> M + 'static) -> Self {
        Self::set_action(&mut self.on_maximize, f);
        self
    }

    /// 设置标题栏拖拽时产出的消息。
    pub fn on_drag<M: 'static>(mut self, f: impl Fn() -> M + 'static) -> Self {
        Self::set_action(&mut self.on_drag, f);
        self
    }

    /// 计算指定角色按钮的矩形 (Standard 为整高方形，红绿灯为圆形外接正方形)。
    fn button_rect(&self, area: Rect, role: ButtonRole) -> Rect {
        let placed = self.style.placed_roles();
        let pos = placed
            .iter()
            .position(|r| *r == role)
            .expect("placed_roles 覆盖全部角色");
        match self.style {
            TitleBarStyle::Standard => {
                let size = self.height;
                let right = area.origin.x + area.size.width;
                // 计算此按钮之前 (更靠右) 有多少可见按钮
                let visible_before = placed
                    .iter()
                    .take(pos)
                    .filter(|r| self.is_button_visible(**r))
                    .count();
                let x = right
                    - (visible_before as f32 + 1.0) * size
                    - visible_before as f32 * self.button_gap;
                Rect::from_xywh(x, area.origin.y, size, size)
            }
            TitleBarStyle::TrafficLights => {
                let d = self.traffic_diameter;
                // 计算此按钮之前有多少可见按钮
                let visible_before = placed
                    .iter()
                    .take(pos)
                    .filter(|r| self.is_button_visible(**r))
                    .count();
                let x = area.origin.x
                    + self.traffic_leading
                    + visible_before as f32 * (d + self.traffic_gap);
                let y = area.origin.y + (self.height - d) / 2.0;
                Rect::from_xywh(x, y, d, d)
            }
        }
    }

    /// 判断指定角色按钮是否应显示。
    fn is_button_visible(&self, role: ButtonRole) -> bool {
        match role {
            ButtonRole::Close => true,
            ButtonRole::Minimize => self.show_minimize,
            ButtonRole::Maximize => self.show_maximize,
        }
    }

    /// 计算第 i 个按钮图标矩形，在 hover 背景内居中。
    fn button_icon_rect(&self, bg: Rect) -> Rect {
        let size = self.button_size;
        let x = bg.origin.x + (bg.size.width - size) / 2.0;
        let y = bg.origin.y + (bg.size.height - size) / 2.0;
        Rect::from_xywh(x, y, size, size)
    }

    /// 指定角色按钮要绘制的图标掩码种类。
    ///
    /// Standard：关闭 / 最小化 / 最大化（最大化态切 `Restore`）；
    /// TrafficLights：关闭 / 最小化 / 最大化恒 `Plus`（+ 形，不受 `is_maximized` 影响）。
    fn button_icon_kind(&self, role: ButtonRole) -> IconKind {
        match role {
            ButtonRole::Close => IconKind::Close,
            ButtonRole::Minimize => IconKind::Minimize,
            ButtonRole::Maximize => match self.style {
                TitleBarStyle::TrafficLights => IconKind::Plus,
                TitleBarStyle::Standard if self.is_maximized => IconKind::Restore,
                TitleBarStyle::Standard => IconKind::Maximize,
            },
        }
    }

    /// 计算 LOGO 矩形。
    fn logo_rect(&self, area: Rect) -> Rect {
        let y = area.origin.y + (self.height - self.logo_size) / 2.0;
        let x = match self.style {
            TitleBarStyle::Standard => area.origin.x + self.margin,
            TitleBarStyle::TrafficLights => {
                // LOGO 顺排在红绿灯组之后。
                let buttons_end = area.origin.x
                    + self.traffic_leading
                    + 3.0 * self.traffic_diameter
                    + 2.0 * self.traffic_gap;
                buttons_end + self.logo_gap
            }
        };
        Rect::from_xywh(x, y, self.logo_size, self.logo_size)
    }

    /// 返回鼠标位置命中的按钮角色，无命中返回 `None`。
    fn hit_button(&self, area: Rect, position: Point) -> Option<ButtonRole> {
        ButtonRole::ALL
            .into_iter()
            .filter(|role| self.is_button_visible(*role))
            .find(|role| self.button_rect(area, *role).contains(position))
    }

    /// 内嵌槽右界: Standard 取最左窗口按钮左缘, TrafficLights 取窗口右缘边距。
    fn embed_slot_right(&self, area: Rect) -> f32 {
        match self.style {
            TitleBarStyle::Standard => self
                .style
                .placed_roles()
                .iter()
                .filter(|r| self.is_button_visible(**r))
                .map(|r| self.button_rect(area, *r).origin.x)
                .fold(area.origin.x + area.size.width, f32::min),
            TitleBarStyle::TrafficLights => area.origin.x + area.size.width - self.margin,
        }
    }

    /// 内嵌槽 x 范围: `[标题右缘 + 留白, 按钮区左缘]`。
    /// 标题碰到按钮区 (`x0 >= x1`) 时返回零宽 —— 槽消失, 不覆盖窗口按钮。
    fn embed_slot_span(&self, area: Rect, texts: &mut TextBatch) -> (f32, f32) {
        let logo_r = self.logo_rect(area);
        let title_w = texts.measure_in(self.font_family, &self.title, self.font_size);
        let x0 = logo_r.origin.x + logo_r.size.width + self.logo_gap + title_w + EMBED_SLOT_GAP;
        let x1 = self.embed_slot_right(area);
        if x0 >= x1 { (x0, x0) } else { (x0, x1) }
    }

    /// 内嵌槽的绝对矩形: 由 layout 的槽 (相对本组件原点 0) 平移组件实际原点。
    /// `area` 为 paint/event 收到的组件绝对矩形。
    fn embed_abs(&self, area: Rect) -> Rect {
        Rect::from_xywh(
            self.embed_area.origin.x + area.origin.x,
            self.embed_area.origin.y + area.origin.y,
            self.embed_area.size.width,
            self.embed_area.size.height,
        )
    }

    /// 指定角色按钮的图形符号颜色。
    fn button_symbol_color(&self, role: ButtonRole) -> Color {
        let is_close = role == ButtonRole::Close;
        let btn = &self.buttons[role.index()];
        if is_close && btn.hovered {
            // 关闭按钮 hover 时背景变 danger，符号反白。
            return Color::WHITE;
        }
        let base = if btn.hovered {
            self.button_hover_color
        } else {
            self.button_color
        };
        if btn.pressed {
            scale_rgb(base, 0.7)
        } else {
            base
        }
    }

    /// 指定角色按钮的背景颜色 (正常状态透明，悬停 / 按下时显示)。
    fn button_background_color(&self, role: ButtonRole) -> Option<Color> {
        let btn = &self.buttons[role.index()];
        let is_close = role == ButtonRole::Close;
        if btn.pressed {
            let base = if is_close && btn.hovered {
                self.close_hover_color
            } else {
                self.button_bg_color
            };
            Some(scale_rgb(base, 0.85))
        } else if btn.hovered {
            if is_close {
                Some(self.close_hover_color)
            } else {
                Some(self.button_bg_color)
            }
        } else {
            None
        }
    }

    /// 指定角色的红绿灯填充色 (来自主题 token)。
    fn traffic_color(&self, role: ButtonRole) -> Color {
        match role {
            ButtonRole::Close => self.traffic_close_color,
            ButtonRole::Minimize => self.traffic_minimize_color,
            ButtonRole::Maximize => self.traffic_maximize_color,
        }
    }

    /// 触发指定角色按钮的回调。
    fn emit_button_action(&self, role: ButtonRole, msgs: &mut MsgQueue) {
        let factory = match role {
            ButtonRole::Close => &self.on_close,
            ButtonRole::Maximize => &self.on_maximize,
            ButtonRole::Minimize => &self.on_minimize,
        };
        if let Some(factory) = factory {
            msgs.push(factory());
        }
    }

    /// 尝试触发拖拽或识别双击最大化。
    fn handle_drag_or_double_click(&mut self, position: Point, msgs: &mut MsgQueue) {
        const DOUBLE_CLICK_INTERVAL: Duration = Duration::from_millis(300);
        const DOUBLE_CLICK_DISTANCE: f32 = 4.0;

        if let Some((last_time, last_pos)) = self.last_left_press {
            let dt = Instant::now().duration_since(last_time);
            let dist = Point::new(position.x - last_pos.x, position.y - last_pos.y);
            if dt < DOUBLE_CLICK_INTERVAL
                && dist.x.abs() < DOUBLE_CLICK_DISTANCE
                && dist.y.abs() < DOUBLE_CLICK_DISTANCE
            {
                // 双击：最大化 / 还原
                if let Some(factory) = &self.on_maximize {
                    msgs.push(factory());
                }
                self.last_left_press = None;
                return;
            }
        }

        // 单击开始拖拽
        if let Some(factory) = &self.on_drag {
            msgs.push(factory());
        }
        self.last_left_press = Some((Instant::now(), position));
    }
}

impl Widget for TitleBar {
    fn sync(&mut self, state: &dyn Any) {
        if let Some(binding) = &self.theme_binding {
            let flowing = binding(state);
            self.text_color = flowing.text_color;
            self.button_color = flowing.button_color;
            self.button_hover_color = flowing.button_hover_color;
            self.button_bg_color = flowing.button_bg_color;
            self.logo_frame_color = flowing.logo_frame_color;
            self.logo_fill_color = flowing.logo_fill_color;
        }
        if let Some(binding) = &self.maximized_binding {
            self.is_maximized = binding(state);
        }
        if let Some(child) = &mut self.embed {
            child.sync(state);
        }
    }

    fn animate(&mut self, ctx: &crate::app::AnimationCtx) {
        if let Some(child) = &mut self.embed {
            child.animate(ctx);
        }
    }

    fn layout(&mut self, constraints: Constraints, texts: &mut TextBatch) -> Size {
        let size = constraints.constrain(Size::new(constraints.max_width, self.height));
        self.area = Rect::new(Point::ZERO, size);
        // 内嵌槽: 取标题右、三键左的余宽, 子节点按自然高度竖直居中于标题栏。
        // 标题碰到按钮区时槽零宽 (embed_area 为默认), 不覆盖按钮。
        if self.embed.is_some() {
            let (x0, x1) = self.embed_slot_span(self.area, texts);
            let slot_w = (x1 - x0).max(0.0);
            if slot_w > 0.0 {
                let slot = Rect::from_xywh(x0, self.area.origin.y, slot_w, size.height);
                if let Some(child) = &mut self.embed {
                    let child_size = child.layout(Constraints::loose(slot.size), texts);
                    let y = slot.origin.y + (slot.size.height - child_size.height).max(0.0) / 2.0;
                    // 居中模式: 槽宽按「标题右缘 ~ 三键左缘」的余宽, 子节点宽度取
                    // 自身自然宽, 水平居中放置 —— 其余空白留给拖窗 (点击不落槽)。
                    // AfterTitle 同样按子件自然宽收窄 (2026-12-12 围炉走查: 槽全宽
                    // 会把子件拉成通栏绘制, 且整段吞按下——槽内空白既不能拖窗也不
                    // 支持双击最大化; 收窄后空白区回归标题栏原生拖拽/双击最大化)。
                    let (x, w) = match self.embed_align {
                        EmbedAlign::AfterTitle => {
                            (slot.origin.x, child_size.width.min(slot.size.width))
                        }
                        EmbedAlign::Center => {
                            let w = child_size.width.min(slot.size.width);
                            (slot.origin.x + (slot.size.width - w) / 2.0, w)
                        }
                    };
                    self.embed_area = Rect::from_xywh(x, y, w, child_size.height);
                }
            } else {
                self.embed_area = Rect::default();
            }
        } else {
            self.embed_area = Rect::default();
        }
        size
    }

    fn paint(&self, area: Rect, rects: &mut RectBatch, texts: &mut TextBatch) {
        // 背景条 (透明时跳过，不浪费实例)。
        if self.bg.a > 0.0 {
            rects.push_rect(area, self.bg, 0.0);
        }

        // LOGO: 按变体分支绘制。
        let logo_rect = self.logo_rect(area);
        let logo_size = logo_rect.size.width;
        match self.logo_kind {
            LogoKind::Default => {
                // ── 母 logo: 破框朱砂 ──
                // 外框：accent 描边效果的圆角矩形。
                let outer_inset = logo_size * 0.164;
                let frame_rect = logo_rect.inset(outer_inset);
                let frame_radius = logo_size * 0.18;
                rects.push_rect(frame_rect, self.logo_frame_color, frame_radius);

                // 内部填充：白色半透明，形成”环 + 面”。
                let stroke = logo_size * 0.102;
                let fill_rect = frame_rect.inset(stroke);
                let fill_radius = (frame_radius - stroke).max(0.0);
                rects.push_rect(fill_rect, self.logo_fill_color, fill_radius);

                // 朱砂滴：实心圆，骑跨右下角框线。
                let dot_size = logo_size * 0.258;
                let dot_offset = logo_size * 0.781;
                let dot_cx = logo_rect.origin.x + dot_offset;
                let dot_cy = logo_rect.origin.y + dot_offset;
                rects.push_rect(
                    Rect::from_xywh(
                        dot_cx - dot_size / 2.0,
                        dot_cy - dot_size / 2.0,
                        dot_size,
                        dot_size,
                    ),
                    self.logo_dot_color,
                    dot_size / 2.0,
                );
            }
            LogoKind::Pomodoro => {
                // ── 番茄钟：外环 + 时针 / 分针 (轴心下移) ──
                let cx = logo_rect.origin.x + logo_size * 0.5;
                let cy = logo_rect.origin.y + logo_size * 0.5;

                // 玉色外环 (donut): 保持在几何中心。
                let ring_r = logo_size * 0.352; // 90/256
                let ring_half = logo_size * 0.039; // 10/256
                let ring_outer_r = ring_r + ring_half;
                let ring_inner_r = ring_r - ring_half;
                rects.push_rect(
                    Rect::from_xywh(
                        cx - ring_outer_r,
                        cy - ring_outer_r,
                        ring_outer_r * 2.0,
                        ring_outer_r * 2.0,
                    ),
                    self.logo_frame_color,
                    ring_outer_r,
                );
                rects.push_rect(
                    Rect::from_xywh(
                        cx - ring_inner_r,
                        cy - ring_inner_r,
                        ring_inner_r * 2.0,
                        ring_inner_r * 2.0,
                    ),
                    self.logo_fill_color,
                    ring_inner_r,
                );

                // 指针轴心下移 12/256 ≈ 4.7%。
                let py = cy + logo_size * 0.047;

                // 分针 (长细，3 点钟 = 15 分): 水平向右。
                let min_len = logo_size * 0.234; // 60/256, 与 SVG 对齐
                let min_thick = logo_size * 0.055; // dot-queue 最小可见粗度; 仍与环有间隙
                super::push_diagonal(
                    rects,
                    Point::new(cx, py),
                    Point::new(cx + min_len, py),
                    min_thick,
                    self.logo_dot_color,
                );

                // 时针 (短粗，11 点过 1/4 ≈ 22.5° 左偏); 对角线 dot-queue 比水平
                // 更容易锯齿，粗度需略大于 SVG 的 stroke-width=10 以保证可辨。
                let hour_len = logo_size * 0.195; // 50/256
                let hour_thick = logo_size * 0.07; // dot-queue 对角线最小可辨粗度
                super::push_diagonal(
                    rects,
                    Point::new(cx, py),
                    Point::new(cx - 0.383 * hour_len, py - 0.924 * hour_len),
                    hour_thick,
                    self.logo_dot_color,
                );

                // 轴心。
                let pivot_r = logo_size * 0.035; // 9/256
                rects.push_rect(
                    Rect::from_xywh(cx - pivot_r, py - pivot_r, pivot_r * 2.0, pivot_r * 2.0),
                    self.logo_dot_color,
                    pivot_r,
                );
            }
            LogoKind::Clipboard => {
                // ── 剪贴板：深色圆角矩形 + 青色夹子 + 青色横线 ──
                let x = logo_rect.origin.x;
                let y = logo_rect.origin.y;
                let s = logo_size;
                let accent = self.logo_frame_color;

                // 主体：用 text_secondary 做底色 (深色主题下是灰色,
                // 浅色主题下是深灰)，确保在两种背景上都可见。
                let body_inset = s * 0.12;
                let body_rect = logo_rect.inset(body_inset);
                let body_r = s * 0.14;
                rects.push_rect(body_rect, self.button_color, body_r);

                // 夹子：顶部居中圆角矩形
                let clip_w = s * 0.36;
                let clip_h = s * 0.22;
                let clip_x = x + (s - clip_w) / 2.0;
                let clip_y = y + s * 0.04;
                let clip_r = s * 0.08;
                rects.push_rect(
                    Rect::from_xywh(clip_x, clip_y, clip_w, clip_h),
                    accent,
                    clip_r,
                );
                // 夹子缺口 (与主体同色覆盖，形成 U 形)
                let notch_w = clip_w * 0.52;
                let notch_h = clip_h * 0.45;
                let notch_x = clip_x + (clip_w - notch_w) / 2.0;
                let notch_y = clip_y + clip_h - notch_h;
                rects.push_rect(
                    Rect::from_xywh(notch_x, notch_y, notch_w, notch_h),
                    self.button_color,
                    0.0,
                );

                // 三条横线 (文字行)
                let line_x = body_rect.origin.x + s * 0.16;
                let line_w = body_rect.size.width - s * 0.32;
                let line_h = s * 0.055;
                let line_r = line_h / 2.0;
                let line_gap = s * 0.105;
                let line_start_y = body_rect.origin.y + s * 0.32;
                for i in 0..3 {
                    let ly = line_start_y + i as f32 * line_gap;
                    rects.push_rect(Rect::from_xywh(line_x, ly, line_w, line_h), accent, line_r);
                }
            }
            LogoKind::Log => {
                // ── 日志：宽幅视窗 (玉色框 + 玻璃内填) + 四条日志行, 底部一条朱砂 ──
                // 框/行/内填用品牌资产色 (BRAND_JADE + LOGO_GLASS_FILL), 与任务栏
                // PNG/SVG 设计稿严格一致; 不走主题 token (danqing-log accent 是蓝,
                // surface_input 是 6% 透明黑, 走 token 会变色+内填隐形)。
                let x = logo_rect.origin.x;
                let y = logo_rect.origin.y;
                let s = logo_size;
                let jade = BRAND_JADE;

                // 外框窗口: 玉色圆角矩形, 几何居中 (SVG 28..228 / 48..208)。
                let wx0 = s * 0.109;
                let wy0 = s * 0.1875;
                let ww = s * 0.781;
                let wh = s * 0.625;
                let wr = s * 0.109;
                rects.push_rect(Rect::from_xywh(x + wx0, y + wy0, ww, wh), jade, wr);

                // 玻璃内填 (SVG inset 20/256): 形成描边环效果。
                let gi = s * 0.078;
                rects.push_rect(
                    Rect::from_xywh(x + wx0 + gi, y + wy0 + gi, ww - gi * 2.0, wh - gi * 2.0),
                    LOGO_GLASS_FILL,
                    (wr - gi).max(0.0),
                );

                // 四条日志行: 前三玉色, 底部一条朱砂 (live tail, 几何 62..200)。
                // 数组元素 = (版 y0, 版宽), 均为 256 设计空间值。
                let bx = x + s * (62.0 / 256.0);
                let bh = s * (16.0 / 256.0);
                let br = bh / 2.0;
                let rows: [(f32, f32, Color); 4] = [
                    (72.0, 120.0, jade),
                    (104.0, 82.0, jade),
                    (136.0, 130.0, jade),
                    (168.0, 138.0, self.logo_dot_color),
                ];
                for (y0, w0, color) in rows {
                    let by = y + s * (y0 / 256.0);
                    let bw = s * (w0 / 256.0);
                    rects.push_rect(Rect::from_xywh(bx, by, bw, bh), color, br);
                }
            }
            LogoKind::Plainsight => {
                // ── 明见：宽幅视窗 (与日志同框剪影) + 两段对齐数据行 + 左缘朱砂行号槽 ──
                // 几何与 danqing-plainsight `assets/logo/plainsight.svg` (256 设计空间)
                // 手工同步; 框/内填/行块用品牌资产色, 不走主题 token (同 Log 分支理由)。
                let x = logo_rect.origin.x;
                let y = logo_rect.origin.y;
                let s = logo_size;
                let jade = BRAND_JADE;
                let d = |v: f32| s * (v / 256.0);

                // 外框窗口: 玉色圆角矩形 (SVG 28..228 / 48..208, rx=28)。
                let wx0 = d(28.0);
                let wy0 = d(48.0);
                let ww = d(200.0);
                let wh = d(160.0);
                let wr = d(28.0);
                rects.push_rect(Rect::from_xywh(x + wx0, y + wy0, ww, wh), jade, wr);

                // 玻璃内填 (SVG stroke-width=20 → inset 20): 形成描边环效果。
                let gi = d(20.0);
                rects.push_rect(
                    Rect::from_xywh(x + wx0 + gi, y + wy0 + gi, ww - gi * 2.0, wh - gi * 2.0),
                    LOGO_GLASS_FILL,
                    (wr - gi).max(0.0),
                );

                // 行号槽: 朱砂左缘竖条 (SVG 62/84/18/86, rx=9) = 数得清的那一栏。
                rects.push_rect(
                    Rect::from_xywh(x + d(62.0), y + d(84.0), d(18.0), d(86.0)),
                    self.logo_dot_color,
                    d(9.0),
                );

                // 三条数据行, 每条两段 (SVG 六矩形, rx=9): 断口对齐 x=132/144 =
                // 列对齐网格; 第二段右端错落 (54/42/48) = 单元格长短不一。
                let segs: [(f32, f32, f32); 6] = [
                    (92.0, 84.0, 40.0),
                    (144.0, 84.0, 54.0),
                    (92.0, 118.0, 40.0),
                    (144.0, 118.0, 42.0),
                    (92.0, 152.0, 40.0),
                    (144.0, 152.0, 48.0),
                ];
                for (sx0, sy0, sw0) in segs {
                    rects.push_rect(
                        Rect::from_xywh(x + d(sx0), y + d(sy0), d(sw0), d(18.0)),
                        jade,
                        d(9.0),
                    );
                }
            }
            LogoKind::Dropshelf => {
                // ── 暂存架：两条玉色层板 + 四块在架玉件 + 一件朱砂挂出件 ──
                // 几何与 danqing-dropshelf `assets/logo/shelf.svg` (256 设计空间)
                // 手工同步; 用品牌资产色 + 朱砂点睛, 不走主题 token (同 Log 分支理由)。
                // **架无围框、无玻璃内填** —— 与 Log/Plainsight 的视窗剪影刻意不同:
                // 文件从任何地方来, 到任何地方去, 架是开放的。
                let x = logo_rect.origin.x;
                let y = logo_rect.origin.y;
                let s = logo_size;
                let jade = BRAND_JADE;
                let d = |v: f32| s * (v / 256.0);

                // 层板: 两条玉色圆角横板 (SVG 24,94 / 24,186; 168×14, rx=7)。
                for py in [94.0, 186.0] {
                    rects.push_rect(
                        Rect::from_xywh(x + d(24.0), y + d(py), d(168.0), d(14.0)),
                        jade,
                        d(7.0),
                    );
                }

                // 在架件: 四块玉色 (上二下二, 高低错落; SVG 44,58 / 94,70 / 44,152 / 100,160)。
                let blocks: [(f32, f32, f32, f32); 4] = [
                    (44.0, 58.0, 40.0, 36.0),
                    (94.0, 70.0, 34.0, 24.0),
                    (44.0, 152.0, 44.0, 34.0),
                    (100.0, 160.0, 34.0, 26.0),
                ];
                for (bx, by, bw, bh) in blocks {
                    rects.push_rect(
                        Rect::from_xywh(x + d(bx), y + d(by), d(bw), d(bh)),
                        jade,
                        d(6.0),
                    );
                }

                // 朱砂件: 挂出上层板右端 (16px 搭板边) 且整体下沉 = 正在翻下架交付。
                rects.push_rect(
                    Rect::from_xywh(x + d(176.0), y + d(92.0), d(44.0), d(42.0)),
                    self.logo_dot_color,
                    d(6.0),
                );
            }
            LogoKind::Weilu => {
                // ── 围炉：火塘 + 三块围坐玉件 + 朱砂火点 ──
                // 圆框火塘 (玉色) + 玻璃白内填; 三件围坐品按三角分布;
                // 火点在几何中心, 是全家唯一「中心朱砂」的变体。
                let x = logo_rect.origin.x;
                let y = logo_rect.origin.y;
                let s = logo_size;
                let px = |v: f32| x + s * (v / 256.0);
                let py = |v: f32| y + s * (v / 256.0);
                let u = |v: f32| s * (v / 256.0);

                // 火塘外框: 玉色近圆 (SVG 24,24,208,208)。
                rects.push_rect(
                    Rect::from_xywh(px(24.0), py(24.0), u(208.0), u(208.0)),
                    BRAND_JADE,
                    u(56.0),
                );
                // 玻璃白内填 (inset 20/256), 形成描边环。
                rects.push_rect(
                    Rect::from_xywh(px(44.0), py(44.0), u(168.0), u(168.0)),
                    LOGO_GLASS_FILL,
                    u(36.0),
                );
                // 三块围坐玉件 (36×36): 顶部与左右下各一, 围绕中心火点。
                let seats = [(110.0, 52.0), (62.0, 146.0), (158.0, 146.0)];
                for (sx, sy) in seats {
                    rects.push_rect(
                        Rect::from_xywh(px(sx), py(sy), u(36.0), u(36.0)),
                        BRAND_JADE,
                        u(12.0),
                    );
                }
                // 朱砂火点: 唯一朱砂, 正中心。
                rects.push_rect(
                    Rect::from_xywh(px(106.0), py(106.0), u(44.0), u(44.0)),
                    self.logo_dot_color,
                    u(22.0),
                );
            }
            LogoKind::Luoban => {
                // ── 落版：竖版纸张 (玉色描边 + 玻璃白内填) + 三排版行 + 朱砂印章 ──
                // 几何与 danqing-luoban `assets/logo/luoban.svg` (256 设计空间)
                // 手工同步; 竖版 = 公众号文章的阅读流, 剪影与日志的横向视窗一眼区分。
                let x = logo_rect.origin.x;
                let y = logo_rect.origin.y;
                let s = logo_size;
                let jade = BRAND_JADE;
                let d = |v: f32| s * (v / 256.0);

                // 纸张: 玉色圆角矩形 (SVG 48,24,160,208, rx=28) —— 描边环的底。
                let px0 = d(48.0);
                let py0 = d(24.0);
                let pw = d(160.0);
                let ph = d(208.0);
                let pr = d(28.0);
                rects.push_rect(Rect::from_xywh(x + px0, y + py0, pw, ph), jade, pr);

                // 玻璃白内填 (SVG stroke-width=20 → 代码取 inset 20/256, 同 Log 手法)。
                let gi = d(20.0);
                rects.push_rect(
                    Rect::from_xywh(x + px0 + gi, y + py0 + gi, pw - gi * 2.0, ph - gi * 2.0),
                    LOGO_GLASS_FILL,
                    (pr - gi).max(0.0),
                );

                // 排版行: 三条玉色 (SVG 82,60 / 82,92 / 82,124; h=16, rx=8, 长短错落)。
                let rows: [(f32, f32); 3] = [(60.0, 92.0), (92.0, 96.0), (124.0, 60.0)];
                for (ry0, rw0) in rows {
                    rects.push_rect(
                        Rect::from_xywh(x + d(82.0), y + d(ry0), d(rw0), d(16.0)),
                        jade,
                        d(8.0),
                    );
                }

                // 印章: 朱砂方印落纸内右下角 (SVG 136,160,44,44, rx=6) + 白文内块
                // (SVG 150,174,16,16, 直角) —— 「落版」的「落」: 定稿盖印。
                rects.push_rect(
                    Rect::from_xywh(x + d(136.0), y + d(160.0), d(44.0), d(44.0)),
                    self.logo_dot_color,
                    d(6.0),
                );
                rects.push_rect(
                    Rect::from_xywh(x + d(150.0), y + d(174.0), d(16.0), d(16.0)),
                    LOGO_SEAL_FILL,
                    0.0,
                );
            }
        }

        // 标题文字，垂直居中。
        let font_size = self.font_size;
        let baseline = area.origin.y
            + texts.title_baseline_in(self.font_family, area.size.height, f32::from(font_size));
        texts.push_text_in(
            self.font_family,
            &self.title,
            logo_rect.origin.x + logo_rect.size.width + self.logo_gap,
            baseline,
            font_size,
            self.text_color,
        );

        // 按钮绘制按样式分支。
        match self.style {
            TitleBarStyle::Standard => {
                // 正常仅显示图标符号，悬停 / 按下时出现矩形背景。
                // 背景一律直角：窗口圆角由 DWM 裁剪 (Windows) 或原生装饰
                // (其他平台) 处理，自绘圆角反而无法与真实窗体圆角 / 最大化
                // 直角状态保持一致。
                for role in self.style.placed_roles() {
                    if !self.is_button_visible(role) {
                        continue;
                    }
                    let bg = self.button_rect(area, role);
                    if let Some(bg_color) = self.button_background_color(role) {
                        rects.push_rect(bg, bg_color, 0.0);
                    }
                    let icon = self.button_icon_rect(bg);
                    push_icon_mask_centered(
                        texts,
                        self.button_icon_kind(role),
                        icon,
                        icon.size.width * CAPTION_GLYPH_RATIO,
                        self.button_symbol_color(role),
                    );
                }
            }
            TitleBarStyle::TrafficLights => {
                // 红绿灯：始终绘制主题色实心圆；pressed 时圆色加深；
                // hover 或 pressed 时叠加深色图标符号（图标走文本管线掩码）。
                for role in self.style.placed_roles() {
                    if !self.is_button_visible(role) {
                        continue;
                    }
                    let circle = self.button_rect(area, role);
                    let btn = &self.buttons[role.index()];
                    let base = self.traffic_color(role);
                    let fill = if btn.pressed {
                        scale_rgb(base, TRAFFIC_PRESSED_SCALE)
                    } else {
                        base
                    };
                    rects.push_rect(circle, fill, circle.size.width / 2.0);
                    if btn.hovered || btn.pressed {
                        push_icon_mask_centered(
                            texts,
                            self.button_icon_kind(role),
                            circle,
                            circle.size.width * TRAFFIC_GLYPH_RATIO,
                            TRAFFIC_GLYPH_COLOR,
                        );
                    }
                }
            }
        }

        // 内嵌槽子节点: 绘制在其布局区域 (标题右、按钮左), 须平移组件实际原点。
        if let Some(child) = &self.embed {
            if self.embed_area.size.width > 0.0 && self.embed_area.size.height > 0.0 {
                child.paint(self.embed_abs(area), rects, texts);
            }
        }
    }

    fn event(&mut self, event: &Event, area: Rect, msgs: &mut MsgQueue) -> EventResult {
        self.area = area;
        match event {
            Event::CursorMoved(p) => {
                let hit = self.hit_button(area, *p);
                for role in ButtonRole::ALL {
                    self.buttons[role.index()].hovered = hit == Some(role);
                }
                let in_embed = self.in_embed(area, *p);
                // 悬停卫生（2026-12-12 围炉走查二修）: 指针移出内嵌矩形但仍在
                // 窗口内时, 子件收不到任何事件, hover/pressed 会残留——补发一次
                // 合成 CursorLeft 清状态（旧的槽全宽语义靠整段转发歪打正着,
                // 收窄后必须显式补）。
                if self.embed_cursor_in && !in_embed {
                    self.forward_embed(&Event::CursorLeft, area, msgs);
                }
                self.embed_cursor_in = in_embed;
                if hit.is_some() {
                    EventResult::Consumed
                } else if in_embed {
                    // 槽内悬停: 转发给内嵌子节点 (如输入框 hover/指针状态)。
                    self.forward_embed(event, area, msgs)
                        .unwrap_or(EventResult::Ignored)
                } else {
                    EventResult::Ignored
                }
            }
            Event::CursorLeft => {
                for btn in &mut self.buttons {
                    btn.hovered = false;
                    btn.pressed = false;
                }
                self.last_left_press = None;
                // 子节点仍在: 补发 CursorLeft 复位其 hover 状态。
                self.forward_embed(event, area, msgs);
                self.embed_cursor_in = false;
                EventResult::Ignored
            }
            Event::MouseInput {
                button: MouseButton::Left,
                pressed: true,
                position,
            } => {
                let hit = self.hit_button(area, *position);
                if let Some(role) = hit {
                    for r in ButtonRole::ALL {
                        self.buttons[r.index()].pressed = r == role;
                    }
                    EventResult::Consumed
                } else if self.in_embed(area, *position) {
                    // 槽内按下: 转发给子节点 (输入框落焦/光标定位), 不触发拖拽。
                    self.forward_embed(event, area, msgs)
                        .unwrap_or(EventResult::Consumed)
                } else {
                    // 非按钮、非槽 (标题/logo 区): 拖拽或双击最大化
                    self.handle_drag_or_double_click(*position, msgs);
                    EventResult::Consumed
                }
            }
            Event::MouseInput {
                button: MouseButton::Left,
                pressed: false,
                position,
            } => {
                let hit = self.hit_button(area, *position);
                let mut triggered = [false; 3];
                for role in ButtonRole::ALL {
                    let btn = &mut self.buttons[role.index()];
                    if btn.pressed && hit == Some(role) {
                        triggered[role.index()] = true;
                    }
                    btn.pressed = false;
                }
                for role in ButtonRole::ALL {
                    if triggered[role.index()] {
                        self.emit_button_action(role, msgs);
                    }
                }
                if hit.is_some() {
                    EventResult::Consumed
                } else if self.in_embed(area, *position) {
                    // 槽内松开: 转发给子节点 (文本选区收尾)。
                    self.forward_embed(event, area, msgs)
                        .unwrap_or(EventResult::Consumed)
                } else {
                    EventResult::Consumed
                }
            }
            _ => EventResult::Ignored,
        }
    }

    fn hit_area(&self) -> Option<Rect> {
        Some(self.area)
    }

    fn children(&self) -> &[Node] {
        match &self.embed {
            Some(child) => std::slice::from_ref(child),
            None => &[],
        }
    }

    fn children_mut(&mut self) -> &mut [Node] {
        match &mut self.embed {
            Some(child) => std::slice::from_mut(child),
            None => &mut [],
        }
    }
}

#[cfg(test)]
impl TitleBar {
    /// 指定按钮是否悬停 (测试用，0= 关闭，1= 最大化，2= 最小化)。
    pub(crate) fn button_hovered(&self, index: usize) -> bool {
        self.buttons[index].hovered
    }

    /// 指定按钮是否按下 (测试用)。
    pub(crate) fn button_pressed(&self, index: usize) -> bool {
        self.buttons[index].pressed
    }

    /// 指定按钮中心 (测试用，角色序：0= 关闭，1= 最大化，2= 最小化)。
    pub(crate) fn button_center(&self, area: Rect, index: usize) -> Point {
        let r = self.button_rect(area, ButtonRole::ALL[index]);
        Point::new(
            r.origin.x + r.size.width / 2.0,
            r.origin.y + r.size.height / 2.0,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::event::WindowAction;
    use crate::widget::Tabs;

    /// 主题 token 在**实例里**的表示 —— 与 `RectBatch::instance_colors` 同一表示。
    ///
    /// 实例里存的是**线性空间**值 (GPU 边界做 sRGB→linear, 见 `render/linear.rs`),
    /// 所以这里必须同样解码。拿 token 的原始 sRGB 分量去比, 断言的是修好双重
    /// gamma **之前**的旧行为。
    fn rgba_of(c: Color) -> [f32; 4] {
        let l = crate::render::LinearRgba::from(c);
        [l.r, l.g, l.b, l.a]
    }

    fn title_bar_area() -> Rect {
        Rect::from_xywh(0.0, 0.0, 400.0, 40.0)
    }

    #[test]
    fn default_style_is_platform_default() {
        let bar = TitleBar::new("丹青");
        assert_eq!(bar.style, TitleBarStyle::platform_default());
    }

    #[test]
    fn platform_default_matches_host_os() {
        let expected = if cfg!(target_os = "macos") {
            TitleBarStyle::TrafficLights
        } else {
            TitleBarStyle::Standard
        };
        assert_eq!(TitleBarStyle::platform_default(), expected);
    }

    #[test]
    fn traffic_colors_come_from_theme_tokens() {
        let bar = TitleBar::themed(&LightTheme, "丹青");
        assert_eq!(bar.traffic_close_color, LightTheme.traffic_close());
        assert_eq!(bar.traffic_minimize_color, LightTheme.traffic_minimize());
        assert_eq!(bar.traffic_maximize_color, LightTheme.traffic_maximize());
    }

    #[test]
    fn traffic_lights_buttons_are_left_ordered_and_centered() {
        let bar = TitleBar::new("丹青").style(TitleBarStyle::TrafficLights);
        let area = title_bar_area();

        let close = bar.button_rect(area, ButtonRole::Close);
        let minimize = bar.button_rect(area, ButtonRole::Minimize);
        let maximize = bar.button_rect(area, ButtonRole::Maximize);

        // 左置：整组位于左半区，顺序 关闭 → 最小化 → 最大化。
        assert!(close.origin.x >= area.origin.x);
        assert!(close.origin.x < minimize.origin.x);
        assert!(minimize.origin.x < maximize.origin.x);
        assert!(maximize.origin.x + maximize.size.width < area.size.width / 2.0);
        // 圆形 (外接矩形为正方形) 且垂直居中。
        for r in [close, minimize, maximize] {
            assert_eq!(r.size.width, r.size.height);
            let expected_y = area.origin.y + (bar.height - r.size.height) / 2.0;
            assert!((r.origin.y - expected_y).abs() < f32::EPSILON);
        }
    }

    #[test]
    fn standard_and_traffic_lights_hit_areas_do_not_cross() {
        let area = title_bar_area();
        let standard = TitleBar::new("丹青").style(TitleBarStyle::Standard);
        let traffic = TitleBar::new("丹青").style(TitleBarStyle::TrafficLights);
        let center_of = |r: Rect| {
            Point::new(
                r.origin.x + r.size.width / 2.0,
                r.origin.y + r.size.height / 2.0,
            )
        };

        // 红绿灯关闭按钮中心，在 Standard 布局下不命中任何按钮。
        let p = center_of(traffic.button_rect(area, ButtonRole::Close));
        assert_eq!(standard.hit_button(area, p), None);
        assert_eq!(traffic.hit_button(area, p), Some(ButtonRole::Close));

        // Standard 关闭按钮中心，在红绿灯布局下不命中任何按钮。
        let p = center_of(standard.button_rect(area, ButtonRole::Close));
        assert_eq!(traffic.hit_button(area, p), None);
        assert_eq!(standard.hit_button(area, p), Some(ButtonRole::Close));
    }

    #[test]
    fn transparent_bg_emits_no_invisible_rect() {
        let mut bar = TitleBar::new("丹青");
        let area = title_bar_area();
        let mut texts = TextBatch::new();
        bar.layout(Constraints::tight(area.size), &mut texts);

        let mut rects = RectBatch::new();
        texts.clear();
        bar.paint(area, &mut rects, &mut texts);

        assert!(
            rects.instance_colors().iter().all(|c| c[3] > 0.0),
            "透明背景不应产生不可见矩形"
        );
    }

    #[test]
    fn traffic_lights_paint_circles_with_theme_colors() {
        let mut bar = TitleBar::themed(&LightTheme, "丹青").style(TitleBarStyle::TrafficLights);
        let area = title_bar_area();
        let mut texts = TextBatch::new();
        bar.layout(Constraints::tight(area.size), &mut texts);

        let mut rects = RectBatch::new();
        texts.clear();
        bar.paint(area, &mut rects, &mut texts);

        let d = bar.traffic_diameter;
        let circles: Vec<_> = rects
            .instance_rects()
            .iter()
            .zip(rects.instance_radii())
            .zip(rects.instance_colors())
            .filter(|((r, radii), _)| r.size == Size::new(d, d) && *radii == [d / 2.0; 4])
            .map(|(_, c)| c)
            .collect();
        assert_eq!(circles.len(), 3, "应恰好绘制三个红绿灯圆形按钮");
        for color in [
            LightTheme.traffic_close(),
            LightTheme.traffic_minimize(),
            LightTheme.traffic_maximize(),
        ] {
            let expected = rgba_of(color);
            assert!(
                circles.contains(&expected),
                "缺少主题色圆形按钮：{expected:?}"
            );
        }
        // 非 hover/pressed: 不绘制任何图标符号。
        assert!(
            texts.icon_mask_ids().is_empty(),
            "非 hover/pressed 的红绿灯不画图标掩码"
        );
    }

    /// 红绿灯符号预期矩形：圆内居中、边长 = 直径 × TRAFFIC_GLYPH_RATIO（落点吸附像素格）。
    fn traffic_glyph_rect(bar: &TitleBar, area: Rect, role: ButtonRole) -> Rect {
        let circle = bar.button_rect(area, role);
        let side = circle.size.width * TRAFFIC_GLYPH_RATIO;
        snapped_icon_rect(
            circle.origin.x + (circle.size.width - side) * 0.5,
            circle.origin.y + (circle.size.height - side) * 0.5,
            side,
        )
    }

    #[test]
    fn traffic_lights_hover_shows_glyph() {
        let mut bar = TitleBar::themed(&LightTheme, "丹青").style(TitleBarStyle::TrafficLights);
        let area = title_bar_area();
        let mut texts = TextBatch::new();
        bar.layout(Constraints::tight(area.size), &mut texts);

        let center = bar.button_center(area, ButtonRole::Close.index());
        let mut msgs = MsgQueue::new();
        bar.event(&Event::CursorMoved(center), area, &mut msgs);

        let mut rects = RectBatch::new();
        texts.clear();
        bar.paint(area, &mut rects, &mut texts);

        assert_eq!(
            texts.icon_mask_ids(),
            vec![IconKind::Close.id()],
            "hover 关闭按钮应绘制 Close 掩码"
        );
        let expected = traffic_glyph_rect(&bar, area, ButtonRole::Close);
        assert!(
            texts.instance_rects().contains(&expected),
            "hover 符号应为圆内居中的 9×9 图标：{expected:?}"
        );
        let painted = texts.instance_rects();
        assert!(
            painted.iter().any(|r| r.size == Size::new(9.0, 9.0)),
            "TrafficLights 符号边长必须为 spec 字面 9×9（不只是与比例常量同源）"
        );
    }

    #[test]
    fn traffic_lights_pressed_darkens_circle_and_keeps_glyph() {
        let mut bar = TitleBar::themed(&LightTheme, "丹青").style(TitleBarStyle::TrafficLights);
        let area = title_bar_area();
        let mut texts = TextBatch::new();
        bar.layout(Constraints::tight(area.size), &mut texts);

        let center = bar.button_center(area, ButtonRole::Close.index());
        let mut msgs = MsgQueue::new();
        bar.event(&Event::CursorMoved(center), area, &mut msgs);
        bar.event(
            &Event::MouseInput {
                button: MouseButton::Left,
                pressed: true,
                position: center,
            },
            area,
            &mut msgs,
        );

        let mut rects = RectBatch::new();
        texts.clear();
        bar.paint(area, &mut rects, &mut texts);

        let d = bar.traffic_diameter;
        let circles: Vec<_> = rects
            .instance_rects()
            .iter()
            .zip(rects.instance_radii())
            .zip(rects.instance_colors())
            .filter(|((r, radii), _)| r.size == Size::new(d, d) && *radii == [d / 2.0; 4])
            .map(|(_, c)| c)
            .collect();
        let close = LightTheme.traffic_close();
        let pressed_close = Color::rgba(
            close.r * TRAFFIC_PRESSED_SCALE,
            close.g * TRAFFIC_PRESSED_SCALE,
            close.b * TRAFFIC_PRESSED_SCALE,
            close.a,
        );
        assert!(
            circles.contains(&rgba_of(pressed_close)),
            "pressed 关闭圆应加深为 RGB × {TRAFFIC_PRESSED_SCALE}"
        );
        assert!(
            circles.contains(&rgba_of(LightTheme.traffic_minimize()))
                && circles.contains(&rgba_of(LightTheme.traffic_maximize())),
            "其余两圆保持主题色"
        );
        assert_eq!(
            texts.icon_mask_ids(),
            vec![IconKind::Close.id()],
            "pressed 态符号仍显示 Close 掩码"
        );

        // 即使 hover 丢失，pressed 仍驱动符号可见。
        bar.buttons[ButtonRole::Close.index()].hovered = false;
        let mut texts_pressed = TextBatch::new();
        let mut rects_pressed = RectBatch::new();
        bar.paint(area, &mut rects_pressed, &mut texts_pressed);
        assert_eq!(
            texts_pressed.icon_mask_ids(),
            vec![IconKind::Close.id()],
            "hover 丢失时 pressed 仍显示符号"
        );
    }

    #[test]
    fn traffic_lights_maximize_button_emits_registered_message() {
        let mut bar = TitleBar::new("丹青")
            .style(TitleBarStyle::TrafficLights)
            .on_maximize(|| WindowAction::MaximizeOrRestore);
        let area = title_bar_area();
        let center = bar.button_center(area, ButtonRole::Maximize.index());
        let mut msgs = MsgQueue::new();

        bar.event(&Event::CursorMoved(center), area, &mut msgs);
        bar.event(
            &Event::MouseInput {
                button: MouseButton::Left,
                pressed: true,
                position: center,
            },
            area,
            &mut msgs,
        );
        bar.event(
            &Event::MouseInput {
                button: MouseButton::Left,
                pressed: false,
                position: center,
            },
            area,
            &mut msgs,
        );

        assert_eq!(msgs.len(), 1);
        let action = msgs[0].downcast_ref::<WindowAction>().unwrap();
        assert_eq!(*action, WindowAction::MaximizeOrRestore);
    }

    #[test]
    fn style_builder_overrides_platform_default() {
        let bar = TitleBar::new("丹青").style(TitleBarStyle::TrafficLights);
        assert_eq!(bar.style, TitleBarStyle::TrafficLights);
    }

    #[test]
    fn title_bar_uses_theme_defaults() {
        let bar = TitleBar::new("丹青");
        assert_eq!(
            bar.height,
            LightTheme.spacing_xl() + LightTheme.spacing_lg()
        );
        assert_eq!(
            bar.button_size,
            LightTheme.spacing_lg() + LightTheme.spacing_xs()
        );
        assert!((bar.button_gap - 1.0).abs() < f32::EPSILON);
        assert_eq!(bar.margin, LightTheme.spacing_md());
        assert_eq!(bar.logo_size, LightTheme.spacing_xl());
        assert_eq!(bar.bg, Color::TRANSPARENT);
        assert_eq!(bar.logo_frame_color, LightTheme.accent());
        assert_eq!(bar.logo_fill_color, LightTheme.surface_input());
        assert_eq!(bar.logo_dot_color, BRAND_CINNABAR);
    }

    #[test]
    fn bound_theme_refreshes_flowing_colors_each_sync() {
        // 场景色调流动：标题栏构建于场景 0 的主题，但每帧 sync 应随
        // 应用状态重取主题色 (否则亮场景下标题文字/按钮符号发虚)。
        struct AppState {
            alt: bool,
        }
        let alt_theme = |alt: bool| {
            if alt {
                crate::SceneTheme::new(crate::ScenePalette {
                    base: Color::from_srgb8(0x10, 0x10, 0x10),
                    accent: Color::from_srgb8(0x20, 0x20, 0x20),
                    text_primary: Color::from_srgb8(0x30, 0x30, 0x30),
                    text_secondary: Color::from_srgb8(0x40, 0x40, 0x40),
                    surface: Color::from_srgb8(0x50, 0x50, 0x50),
                    surface_input: Color::from_srgb8(0x60, 0x60, 0x60),
                    backdrop_light: Color::from_srgb8(0x70, 0x70, 0x70),
                    backdrop_dark: Color::from_srgb8(0x80, 0x80, 0x80),
                })
            } else {
                crate::SceneTheme::new(crate::ScenePalette {
                    base: Color::from_srgb8(0x90, 0x90, 0x90),
                    accent: Color::from_srgb8(0xA0, 0xA0, 0xA0),
                    text_primary: Color::from_srgb8(0xB0, 0xB0, 0xB0),
                    text_secondary: Color::from_srgb8(0xC0, 0xC0, 0xC0),
                    surface: Color::from_srgb8(0xD0, 0xD0, 0xD0),
                    surface_input: Color::from_srgb8(0xE0, 0xE0, 0xE0),
                    backdrop_light: Color::from_srgb8(0xF0, 0xF0, 0xF0),
                    backdrop_dark: Color::from_srgb8(0x08, 0x08, 0x08),
                })
            }
        };
        let mut bar =
            TitleBar::themed(&LightTheme, "丹青").bind_theme(move |s: &AppState| alt_theme(s.alt));

        bar.sync(&AppState { alt: false });
        assert_eq!(bar.text_color, Color::from_srgb8(0xB0, 0xB0, 0xB0));
        assert_eq!(bar.button_color, Color::from_srgb8(0xC0, 0xC0, 0xC0));
        assert_eq!(bar.logo_frame_color, Color::from_srgb8(0xA0, 0xA0, 0xA0));
        assert_eq!(bar.logo_fill_color, Color::from_srgb8(0xE0, 0xE0, 0xE0));

        bar.sync(&AppState { alt: true });
        assert_eq!(bar.text_color, Color::from_srgb8(0x30, 0x30, 0x30));
        assert_eq!(bar.button_color, Color::from_srgb8(0x40, 0x40, 0x40));
        assert_eq!(bar.logo_frame_color, Color::from_srgb8(0x20, 0x20, 0x20));
        assert_eq!(bar.logo_fill_color, Color::from_srgb8(0x60, 0x60, 0x60));
    }

    #[test]
    fn cursor_over_close_button_hovers_only_close() {
        let mut bar = TitleBar::new("丹青");
        let area = title_bar_area();
        let close_center = bar.button_center(area, 0);
        let mut msgs = MsgQueue::new();

        bar.event(&Event::CursorMoved(close_center), area, &mut msgs);

        assert!(bar.button_hovered(0));
        assert!(!bar.button_hovered(1));
        assert!(!bar.button_hovered(2));
    }

    #[test]
    fn mouse_press_on_button_sets_pressed() {
        let mut bar = TitleBar::new("丹青");
        let area = title_bar_area();
        let close_center = bar.button_center(area, 0);
        let mut msgs = MsgQueue::new();

        bar.event(&Event::CursorMoved(close_center), area, &mut msgs);
        bar.event(
            &Event::MouseInput {
                button: MouseButton::Left,
                pressed: true,
                position: close_center,
            },
            area,
            &mut msgs,
        );

        assert!(bar.button_pressed(0));
        assert!(!bar.button_pressed(1));
        assert!(!bar.button_pressed(2));
    }

    #[test]
    fn cursor_left_clears_hover_and_pressed() {
        let mut bar = TitleBar::new("丹青");
        let area = title_bar_area();
        let close_center = bar.button_center(area, 0);
        let mut msgs = MsgQueue::new();

        bar.event(&Event::CursorMoved(close_center), area, &mut msgs);
        bar.event(
            &Event::MouseInput {
                button: MouseButton::Left,
                pressed: true,
                position: close_center,
            },
            area,
            &mut msgs,
        );
        bar.event(&Event::CursorLeft, area, &mut msgs);

        assert!(!bar.button_hovered(0));
        assert!(!bar.button_pressed(0));
    }

    #[test]
    fn button_outside_area_is_ignored() {
        let mut bar = TitleBar::new("丹青");
        let area = title_bar_area();
        let mut msgs = MsgQueue::new();

        let result = bar.event(&Event::CursorMoved(Point::new(10.0, 10.0)), area, &mut msgs);

        assert_eq!(result, EventResult::Ignored);
        assert!(!bar.button_hovered(0));
    }

    #[test]
    fn close_button_emits_message_on_click() {
        let mut bar = TitleBar::new("丹青").on_close(|| WindowAction::Close);
        let area = title_bar_area();
        let close_center = bar.button_center(area, 0);
        let mut msgs = MsgQueue::new();

        bar.event(&Event::CursorMoved(close_center), area, &mut msgs);
        bar.event(
            &Event::MouseInput {
                button: MouseButton::Left,
                pressed: true,
                position: close_center,
            },
            area,
            &mut msgs,
        );
        bar.event(
            &Event::MouseInput {
                button: MouseButton::Left,
                pressed: false,
                position: close_center,
            },
            area,
            &mut msgs,
        );

        assert_eq!(msgs.len(), 1);
        let action = msgs[0].downcast_ref::<WindowAction>().unwrap();
        assert_eq!(*action, WindowAction::Close);
    }

    #[test]
    fn drag_area_emits_drag_message() {
        let mut bar = TitleBar::new("丹青").on_drag(|| WindowAction::Drag);
        let area = title_bar_area();
        let mut msgs = MsgQueue::new();

        bar.event(
            &Event::MouseInput {
                button: MouseButton::Left,
                pressed: true,
                position: Point::new(50.0, 20.0),
            },
            area,
            &mut msgs,
        );

        assert_eq!(msgs.len(), 1);
        let action = msgs[0].downcast_ref::<WindowAction>().unwrap();
        assert_eq!(*action, WindowAction::Drag);
    }

    #[test]
    fn close_hover_background_is_rightmost_sharp_rect() {
        let mut bar = TitleBar::themed(&LightTheme, "丹青");
        let area = title_bar_area();
        let mut texts = TextBatch::new();
        bar.layout(Constraints::tight(area.size), &mut texts);

        let center = bar.button_center(area, 0);
        let mut msgs = MsgQueue::new();
        bar.event(&Event::CursorMoved(center), area, &mut msgs);

        let mut rects = RectBatch::new();
        texts.clear();
        bar.paint(area, &mut rects, &mut texts);

        // hover 背景为直角矩形，右上角由 DWM 窗体圆角裁剪适配。
        let height = bar.height;
        let matches: Vec<_> = rects
            .instance_rects()
            .iter()
            .zip(rects.instance_radii())
            .filter(|(r, radii)| r.size == Size::new(height, height) && radii == &[0.0; 4])
            .map(|(r, _)| *r)
            .collect();
        assert_eq!(matches.len(), 1, "应恰好找到关闭按钮 hover 背景");
        let bg = matches[0];
        assert_eq!(bg.origin.x + bg.size.width, area.origin.x + area.size.width);
        assert_eq!(bg.origin.y, area.origin.y);
    }

    #[test]
    fn maximize_hover_background_is_sharp_rectangle() {
        let mut bar = TitleBar::themed(&LightTheme, "丹青");
        let area = title_bar_area();
        let mut texts = TextBatch::new();
        bar.layout(Constraints::tight(area.size), &mut texts);

        let center = bar.button_center(area, 1);
        let mut msgs = MsgQueue::new();
        bar.event(&Event::CursorMoved(center), area, &mut msgs);

        let mut rects = RectBatch::new();
        texts.clear();
        bar.paint(area, &mut rects, &mut texts);

        let height = bar.height;
        let matches: Vec<_> = rects
            .instance_rects()
            .iter()
            .zip(rects.instance_radii())
            .filter(|(r, radii)| r.size == Size::new(height, height) && radii == &[0.0; 4])
            .map(|(r, radii)| (*r, radii))
            .collect();
        assert!(!matches.is_empty(), "应找到最大化按钮 hover 背景");
    }

    // ── 内嵌槽对齐 (2026-12-04 围炉实机: 页签文字比标题高 · 页签挂在标题尾巴上) ──

    /// 嵌进标题栏的页签文字必须与标题文字**同一条基线**。
    ///
    /// 用同一个字符串分别作标题与页签，两组字形 quad 的 y 必须逐值相等 ——
    /// 换口径 (如退回 `vcenter_baseline`) 会差半个 descent，此断言精确红。
    #[test]
    fn embedded_tab_text_shares_title_baseline() {
        let theme = LightTheme;
        let mut bar =
            TitleBar::themed(&theme, "测试").embed(Tabs::new(&theme).tab("测试").hover_highlight());
        let area = Rect::from_xywh(0.0, 0.0, 900.0, bar.height);
        let mut texts = TextBatch::new();
        bar.layout(Constraints::tight(area.size), &mut texts);
        let mut rects = RectBatch::new();
        texts.clear();
        bar.paint(area, &mut rects, &mut texts);

        let embed_x = bar.embed_area.origin.x;
        // 图标实例与文字同走 TextBatch：标题栏右侧三键图标不参与「文字共基线」判定。
        let buttons_left = area.origin.x + area.size.width - 3.0 * bar.height;
        let glyphs = texts.instance_rects();
        let title_ys: Vec<f32> = glyphs
            .iter()
            .filter(|r| r.origin.x < embed_x)
            .map(|r| r.origin.y)
            .collect();
        let tab_ys: Vec<f32> = glyphs
            .iter()
            .filter(|r| r.origin.x >= embed_x && r.origin.x < buttons_left)
            .map(|r| r.origin.y)
            .collect();
        assert!(
            !title_ys.is_empty() && !tab_ys.is_empty(),
            "两段文字都应画出来"
        );
        let title_top = title_ys.iter().cloned().fold(f32::INFINITY, f32::min);
        let tab_top = tab_ys.iter().cloned().fold(f32::INFINITY, f32::min);
        assert!(
            (title_top - tab_top).abs() < 0.01,
            "页签文字须与标题文字共基线: 标题 {title_top}, 页签 {tab_top}"
        );
    }

    /// 居中放置: 内嵌槽中心落在「标题右缘 ~ 三键左缘」的中点, 槽宽取子节点自然宽。
    #[test]
    fn embed_align_center_puts_child_in_the_middle_of_free_span() {
        let theme = LightTheme;
        let mut bar = TitleBar::themed(&theme, "围炉 Weilu")
            .embed_align(EmbedAlign::Center)
            .embed(
                Tabs::new(&theme)
                    .tab("聊天")
                    .tab("台账")
                    .tab("复盘")
                    .tab("设置"),
            );
        let area = Rect::from_xywh(0.0, 0.0, 1100.0, bar.height);
        let mut texts = TextBatch::new();
        bar.layout(Constraints::tight(area.size), &mut texts);

        let left = bar.logo_rect(area).origin.x
            + bar.logo_size
            + bar.logo_gap
            + texts.measure("围炉 Weilu", bar.font_size)
            + EMBED_SLOT_GAP;
        let right = bar.embed_slot_right(area);
        let embed = bar.embed_area;
        let center = embed.origin.x + embed.size.width / 2.0;
        assert!(
            (center - (left + right) / 2.0).abs() < 0.01,
            "内嵌槽应水平居中于余宽: 实际中心 {center}, 期望 {}",
            (left + right) / 2.0
        );
        assert!(
            embed.size.width < (right - left) - 1.0,
            "槽宽必须取子节点自然宽、明显窄于余宽 —— 退化成整槽宽时中心同样落在中点, \
             只断言居中测不出实现坏掉 (变异探针实测)"
        );
    }

    // ── 最大化 / 还原图标区分 ──

    /// 图标实例落点（`TextBatch::push_icon` 会吸附物理像素格）。
    fn snapped_icon_rect(origin_x: f32, origin_y: f32, side: f32) -> Rect {
        Rect::from_xywh(
            origin_x.round(),
            origin_y.round(),
            side.round(),
            side.round(),
        )
    }

    /// Standard 三个按钮的预期图标矩形（各 button 中心、边长 = button_size × 0.8）。
    fn standard_caption_icon_rects(bar: &TitleBar, area: Rect) -> Vec<Rect> {
        ButtonRole::ALL
            .iter()
            .map(|role| {
                let icon = bar.button_icon_rect(bar.button_rect(area, *role));
                let side = icon.size.width * CAPTION_GLYPH_RATIO;
                snapped_icon_rect(
                    icon.origin.x + (icon.size.width - side) * 0.5,
                    icon.origin.y + (icon.size.height - side) * 0.5,
                    side,
                )
            })
            .collect()
    }

    fn sorted_unique(mut ids: Vec<u16>) -> Vec<u16> {
        ids.sort_unstable();
        ids.dedup();
        ids
    }

    #[test]
    fn button_icon_kind_maps_style_and_role() {
        let mut bar = TitleBar::themed(&LightTheme, "丹青");
        assert_eq!(bar.button_icon_kind(ButtonRole::Close), IconKind::Close);
        assert_eq!(
            bar.button_icon_kind(ButtonRole::Minimize),
            IconKind::Minimize
        );
        assert_eq!(
            bar.button_icon_kind(ButtonRole::Maximize),
            IconKind::Maximize,
            "Standard 常态最大化按 Maximize 图标"
        );
        bar.set_maximized(true);
        assert_eq!(
            bar.button_icon_kind(ButtonRole::Maximize),
            IconKind::Restore,
            "Standard 最大化态按 Restore 图标"
        );

        let mut traffic = TitleBar::themed(&LightTheme, "丹青").style(TitleBarStyle::TrafficLights);
        assert_eq!(traffic.button_icon_kind(ButtonRole::Close), IconKind::Close);
        assert_eq!(
            traffic.button_icon_kind(ButtonRole::Minimize),
            IconKind::Minimize
        );
        assert_eq!(
            traffic.button_icon_kind(ButtonRole::Maximize),
            IconKind::Plus,
            "TrafficLights 最大化恒为 + 形"
        );
        traffic.set_maximized(true);
        assert_eq!(
            traffic.button_icon_kind(ButtonRole::Maximize),
            IconKind::Plus,
            "TrafficLights 不受 is_maximized 影响"
        );
    }

    #[test]
    fn default_maximize_shows_single_square() {
        let mut bar = TitleBar::themed(&LightTheme, "丹青");
        let area = title_bar_area();
        let mut texts = TextBatch::new();
        bar.layout(Constraints::tight(area.size), &mut texts);
        assert!(!bar.is_maximized());

        let mut rects = RectBatch::new();
        texts.clear();
        bar.paint(area, &mut rects, &mut texts);

        let expected = sorted_unique(vec![
            IconKind::Close.id(),
            IconKind::Minimize.id(),
            IconKind::Maximize.id(),
        ]);
        assert_eq!(
            texts.icon_mask_ids(),
            expected,
            "Standard 默认三键应画 Close / Minimize / Maximize 掩码"
        );
        let painted = texts.instance_rects();
        for rect in standard_caption_icon_rects(&bar, area) {
            assert!(painted.contains(&rect), "缺少图标矩形 {rect:?}");
        }
        assert!(
            painted.iter().any(|r| r.size == Size::new(16.0, 16.0)),
            "Standard 图标边长必须为 spec 字面 16×16（不只是与比例常量同源）"
        );
    }

    #[test]
    fn maximized_shows_restore_icon() {
        let mut bar = TitleBar::themed(&LightTheme, "丹青");
        let area = title_bar_area();
        let mut texts = TextBatch::new();
        bar.layout(Constraints::tight(area.size), &mut texts);
        bar.set_maximized(true);
        assert!(bar.is_maximized());

        let mut rects = RectBatch::new();
        texts.clear();
        bar.paint(area, &mut rects, &mut texts);

        let expected = sorted_unique(vec![
            IconKind::Close.id(),
            IconKind::Minimize.id(),
            IconKind::Restore.id(),
        ]);
        assert_eq!(
            texts.icon_mask_ids(),
            expected,
            "最大化态应画 Restore 掩码（不再画 Maximize）"
        );
        assert!(
            !texts.icon_mask_ids().contains(&IconKind::Maximize.id()),
            "最大化态不得残留 Maximize 掩码"
        );
        let painted = texts.instance_rects();
        for rect in standard_caption_icon_rects(&bar, area) {
            assert!(painted.contains(&rect), "缺少图标矩形 {rect:?}");
        }
    }

    #[test]
    fn bind_maximized_reads_from_app_state() {
        struct AppState {
            maximized: bool,
        }
        let mut bar =
            TitleBar::themed(&LightTheme, "丹青").bind_maximized(|s: &AppState| s.maximized);

        bar.sync(&AppState { maximized: false });
        assert!(!bar.is_maximized());

        bar.sync(&AppState { maximized: true });
        assert!(bar.is_maximized());
    }

    #[test]
    fn traffic_lights_unaffected_by_is_maximized() {
        // 红绿灯最大化按钮始终绘制 + 形，不受 is_maximized 影响。
        let mut bar = TitleBar::themed(&LightTheme, "丹青").style(TitleBarStyle::TrafficLights);
        let area = title_bar_area();
        let mut texts = TextBatch::new();
        bar.layout(Constraints::tight(area.size), &mut texts);

        // 触发 hover 使符号可见。
        let center = bar.button_center(area, ButtonRole::Maximize.index());
        let mut msgs = MsgQueue::new();
        bar.event(&Event::CursorMoved(center), area, &mut msgs);

        let icon_ids = |bar: &TitleBar| -> Vec<u16> {
            let mut rects = RectBatch::new();
            let mut texts_batch = TextBatch::new();
            bar.paint(area, &mut rects, &mut texts_batch);
            texts_batch.icon_mask_ids()
        };

        let normal = icon_ids(&bar);
        assert_eq!(
            normal,
            vec![IconKind::Plus.id()],
            "hover 最大化应画 + 形掩码"
        );
        bar.set_maximized(true);
        let maximized = icon_ids(&bar);
        assert_eq!(maximized, normal, "红绿灯 + 形掩码不受 is_maximized 影响");
    }

    // ── embed 内嵌栏槽 (titlebar-embed) ──

    #[test]
    fn embed_default_has_no_child() {
        let bar = TitleBar::new("丹青");
        assert!(bar.children().is_empty(), "未 embed 时 children 应为空");
        let mut bar = TitleBar::new("丹青");
        assert!(
            bar.children_mut().is_empty(),
            "未 embed 时 children_mut 应为空"
        );
    }

    #[test]
    fn embed_gains_exactly_one_child() {
        let bar = TitleBar::new("丹青").embed(crate::widget::Text::new("x"));
        assert_eq!(bar.children().len(), 1, "embed 后应恰好一个子节点");
        let mut bar = TitleBar::new("丹青").embed(crate::widget::Text::new("x"));
        assert_eq!(
            bar.children_mut().len(),
            1,
            "children_mut 应同样含一个子节点"
        );
    }

    // ── embed 槽布局 (T2) ──

    #[test]
    fn embed_slot_lies_between_title_and_buttons() {
        let mut bar =
            TitleBar::themed(&LightTheme, "丹青日志 POC").embed(crate::widget::Text::new("x"));
        let mut texts = TextBatch::new();
        let area = Rect::from_xywh(0.0, 0.0, 400.0, bar.height);
        bar.layout(Constraints::tight(area.size), &mut texts);

        let slot = bar.embed_area;
        assert!(slot.size.width > 0.0, "槽应有正宽: {slot:?}");
        // 槽左缘在 logo + 标题 之后 (不覆盖标题)
        let logo_r = bar.logo_rect(area);
        let title_w = texts.measure(&bar.title, bar.font_size);
        assert!(
            slot.origin.x >= logo_r.origin.x + logo_r.size.width + bar.logo_gap + title_w,
            "槽左缘应越过标题: slot={slot:?} title_end={:.1}",
            logo_r.origin.x + logo_r.size.width + bar.logo_gap + title_w
        );
        // 槽右缘不越过最左窗口按钮左缘 (三者皆可见时 = 最小化按钮)
        let min_btn_x = bar.button_rect(area, ButtonRole::Minimize).origin.x;
        assert!(
            slot.origin.x + slot.size.width <= min_btn_x + f32::EPSILON,
            "槽右缘应止于按钮区左: slot={slot:?} btn_left={min_btn_x:.1}"
        );
    }

    /// AfterTitle 内嵌矩形按子件自然宽收窄 (2026-12-12 围炉走查: 槽全宽会把
    /// 子件拉成通栏绘制)。Text("x") 自然宽很小, 命中矩形不得铺满整段余宽。
    #[test]
    fn after_title_embed_hugs_child_natural_width() {
        let mut bar =
            TitleBar::themed(&LightTheme, "丹青日志 POC").embed(crate::widget::Text::new("x"));
        let mut texts = TextBatch::new();
        let area = Rect::from_xywh(0.0, 0.0, 400.0, bar.height);
        bar.layout(Constraints::tight(area.size), &mut texts);
        let slot = bar.embed_area;
        assert!(
            slot.size.width > 0.0 && slot.size.width < 32.0,
            "内嵌矩形应按子件自然宽收窄: {slot:?}"
        );
    }

    /// 槽内空白回归标题栏原生行为 (2026-12-12 围炉走查): 内嵌子件右侧空白
    /// 单击 = 拖窗, 300ms 内再按 = 双击最大化/还原——不得被内嵌槽整段吞掉。
    #[test]
    fn press_beyond_after_title_embed_drags_then_double_click_maximizes() {
        let got = std::rc::Rc::new(std::cell::Cell::new(0));
        let mut bar = TitleBar::themed(&LightTheme, "丹青日志 POC")
            .embed(MouseRecorder {
                got,
                pressed_center: std::rc::Rc::new(std::cell::Cell::new(false)),
            })
            .on_drag(|| WindowAction::Drag)
            .on_maximize(|| WindowAction::MaximizeOrRestore);
        let mut texts = TextBatch::new();
        let area = Rect::from_xywh(0.0, 0.0, 400.0, bar.height);
        bar.layout(Constraints::tight(area.size), &mut texts);
        // 取点: 内嵌矩形右缘之外、最左窗口按钮之左的空白中点。
        let gap_left = bar.embed_area.origin.x + bar.embed_area.size.width;
        let min_btn_x = bar.button_rect(area, ButtonRole::Minimize).origin.x;
        let p = Point::new((gap_left + min_btn_x) * 0.5, area.size.height * 0.5);
        assert!(
            p.x > gap_left && p.x < min_btn_x,
            "取点应落在槽内空白: p={p:?} gap={gap_left:.1} btn={min_btn_x:.1}"
        );
        let mut msgs = MsgQueue::new();
        for _ in 0..2 {
            for pressed in [true, false] {
                bar.event(
                    &Event::MouseInput {
                        button: MouseButton::Left,
                        pressed,
                        position: p,
                    },
                    area,
                    &mut msgs,
                );
            }
        }
        let actions: Vec<std::boxed::Box<dyn std::any::Any>> = std::mem::take(&mut msgs);
        assert!(
            actions
                .iter()
                .any(|m| m.downcast_ref::<WindowAction>() == Some(&WindowAction::Drag)),
            "空白单击应发起拖窗"
        );
        assert!(
            actions
                .iter()
                .any(|m| m.downcast_ref::<WindowAction>() == Some(&WindowAction::MaximizeOrRestore)),
            "空白双击应最大化/还原"
        );
    }

    /// 悬停卫生（2026-12-12 围炉走查二修）：指针移出内嵌矩形（仍在窗口内）时
    /// 必须给子件补发一次合成 `CursorLeft`——否则子件 hover/pressed 残留
    /// （记一笔钮移开后背景色不回落的根因）。
    #[test]
    fn leaving_embed_rect_synthesizes_cursor_left_for_child() {
        struct LeaveProbe {
            leaves: std::rc::Rc<std::cell::Cell<usize>>,
        }
        impl Widget for LeaveProbe {
            fn sync(&mut self, _: &dyn Any) {}
            fn layout(&mut self, c: Constraints, _: &mut TextBatch) -> Size {
                c.constrain(Size::new(120.0, 32.0))
            }
            fn paint(&self, _: Rect, _: &mut RectBatch, _: &mut TextBatch) {}
            fn event(&mut self, event: &Event, _: Rect, _: &mut MsgQueue) -> EventResult {
                if matches!(event, Event::CursorLeft) {
                    self.leaves.set(self.leaves.get() + 1);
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

        let leaves = std::rc::Rc::new(std::cell::Cell::new(0));
        let mut bar = TitleBar::themed(&LightTheme, "丹青日志 POC").embed(LeaveProbe {
            leaves: std::rc::Rc::clone(&leaves),
        });
        let mut texts = TextBatch::new();
        let area = Rect::from_xywh(0.0, 0.0, 400.0, bar.height);
        bar.layout(Constraints::tight(area.size), &mut texts);
        let inside = Point::new(
            bar.embed_area.origin.x + bar.embed_area.size.width * 0.5,
            bar.embed_area.origin.y + bar.embed_area.size.height * 0.5,
        );
        let gap_left = bar.embed_area.origin.x + bar.embed_area.size.width;
        let min_btn_x = bar.button_rect(area, ButtonRole::Minimize).origin.x;
        let outside = Point::new((gap_left + min_btn_x) * 0.5, area.size.height * 0.5);
        let mut msgs = MsgQueue::new();

        bar.event(&Event::CursorMoved(inside), area, &mut msgs);
        assert_eq!(leaves.get(), 0, "移入内嵌矩形不产 CursorLeft");
        bar.event(&Event::CursorMoved(outside), area, &mut msgs);
        assert_eq!(leaves.get(), 1, "移出内嵌矩形应补发一次合成 CursorLeft");
        bar.event(&Event::CursorMoved(outside), area, &mut msgs);
        assert_eq!(leaves.get(), 1, "矩形外持续移动不重复补发");
        bar.event(&Event::CursorMoved(inside), area, &mut msgs);
        bar.event(&Event::CursorMoved(outside), area, &mut msgs);
        assert_eq!(leaves.get(), 2, "再进出一轮应再补发一次");
    }

    // ── embed 槽鼠标转发 (T3) ──

    /// 记录收到的鼠标事件 (供 embed 转发测试)。
    struct MouseRecorder {
        got: std::rc::Rc<std::cell::Cell<usize>>,
        pressed_center: std::rc::Rc<std::cell::Cell<bool>>,
    }

    impl Widget for MouseRecorder {
        fn sync(&mut self, _: &dyn Any) {}
        fn layout(&mut self, c: Constraints, _: &mut TextBatch) -> Size {
            c.constrain(Size::new(120.0, 32.0))
        }
        fn paint(&self, _: Rect, _: &mut RectBatch, _: &mut TextBatch) {}
        fn event(&mut self, event: &Event, _: Rect, _: &mut MsgQueue) -> EventResult {
            self.got.set(self.got.get() + 1);
            if let Event::MouseInput { pressed: true, .. } = event {
                self.pressed_center.set(true);
            }
            EventResult::Consumed
        }
        fn children(&self) -> &[Node] {
            &[]
        }
        fn children_mut(&mut self) -> &mut [Node] {
            &mut []
        }
    }

    fn recorder_bar(got: std::rc::Rc<std::cell::Cell<usize>>) -> (TitleBar, Rect) {
        let mut bar = TitleBar::themed(&LightTheme, "丹青日志 POC").embed(MouseRecorder {
            got,
            pressed_center: std::rc::Rc::new(std::cell::Cell::new(false)),
        });
        let mut texts = TextBatch::new();
        let area = Rect::from_xywh(0.0, 0.0, 400.0, bar.height);
        bar.layout(Constraints::tight(area.size), &mut texts);
        (bar, area)
    }

    #[test]
    fn embed_forwards_mouse_press_inside_slot() {
        let got = std::rc::Rc::new(std::cell::Cell::new(0));
        let (mut bar, area) = recorder_bar(std::rc::Rc::clone(&got));
        let slot = bar.embed_area;
        let center = Point::new(
            slot.origin.x + slot.size.width / 2.0,
            slot.origin.y + slot.size.height / 2.0,
        );
        let mut msgs = MsgQueue::new();
        let result = bar.event(
            &Event::MouseInput {
                button: MouseButton::Left,
                pressed: true,
                position: center,
            },
            area,
            &mut msgs,
        );
        assert!(got.get() > 0, "槽内按下应转发到子节点");
        assert_eq!(
            result,
            EventResult::Consumed,
            "子节点消费则 TitleBar 应消费"
        );
    }

    #[test]
    fn embed_does_not_forward_button_or_title_press() {
        let got = std::rc::Rc::new(std::cell::Cell::new(0));
        let (mut bar, area) = recorder_bar(std::rc::Rc::clone(&got));

        // 最小化按钮中心: 不转发到子节点
        let btn = bar.button_rect(area, ButtonRole::Minimize);
        let btn_center = Point::new(
            btn.origin.x + btn.size.width / 2.0,
            btn.origin.y + btn.size.height / 2.0,
        );
        let mut msgs = MsgQueue::new();
        bar.event(
            &Event::MouseInput {
                button: MouseButton::Left,
                pressed: true,
                position: btn_center,
            },
            area,
            &mut msgs,
        );
        assert_eq!(got.get(), 0, "按钮按下不应转发到子节点");

        // 标题区 (logo 右侧、槽左侧): 不转发到子节点
        let logo_r = bar.logo_rect(area);
        let title_pt = Point::new(
            logo_r.origin.x + logo_r.size.width + 4.0,
            logo_r.origin.y + logo_r.size.height / 2.0,
        );
        let mut msgs2 = MsgQueue::new();
        bar.event(
            &Event::MouseInput {
                button: MouseButton::Left,
                pressed: true,
                position: title_pt,
            },
            area,
            &mut msgs2,
        );
        assert_eq!(got.get(), 0, "标题区按下不应转发到子节点");
    }

    #[test]
    fn embed_forwards_on_non_zero_origin() {
        // C1 回归: TitleBar 在非零原点 (经 Padding/Column 嵌套), 槽内按下应命中子节点。
        let got = std::rc::Rc::new(std::cell::Cell::new(0));
        let (mut bar, _) = recorder_bar(std::rc::Rc::clone(&got));
        // layout 时槽为相对 (原点 0); 事件区给非零 origin。
        let origin_area = Rect::from_xywh(120.0, 60.0, 400.0, bar.height);
        let slot = bar.embed_area;
        let abs_center = Point::new(
            origin_area.origin.x + slot.origin.x + slot.size.width / 2.0,
            origin_area.origin.y + slot.origin.y + slot.size.height / 2.0,
        );
        let mut msgs = MsgQueue::new();
        bar.event(
            &Event::MouseInput {
                button: MouseButton::Left,
                pressed: true,
                position: abs_center,
            },
            origin_area,
            &mut msgs,
        );
        assert!(got.get() > 0, "非零原点下槽内按下应命中子节点");
    }

    #[test]
    fn embed_slot_zero_width_when_title_overlaps_buttons() {
        // I1 回归: 长标题 + 窄窗, 标题碰到按钮区 → 槽零宽, 不覆盖按钮。
        let mut bar = TitleBar::themed(
            &LightTheme,
            "一个非常非常长的窗口标题会一路延伸到碰到按钮才停",
        )
        .embed(crate::widget::Text::new("x"));
        let mut texts = TextBatch::new();
        let area = Rect::from_xywh(0.0, 0.0, 200.0, bar.height);
        bar.layout(Constraints::tight(area.size), &mut texts);
        assert!(
            bar.embed_area.size.width <= 0.0,
            "标题碰按钮时应零宽槽: {:?}",
            bar.embed_area
        );
    }

    /// 栏高 builder 重居中锁 (2026-10-13 评审 R1): 改高后 LOGO 与窗控按钮按
    /// **新高度**竖向居中 —— 靠父级夹高度会让内部几何停在自然高，内容整体偏下
    /// (dropshelf 28px 窄带实测偏下约 6px)。
    #[test]
    fn explicit_height_recenters_logo_and_buttons() {
        let bar = TitleBar::themed(&LightTheme, "x").height(28.0);
        let area = Rect::from_xywh(0.0, 0.0, 360.0, 28.0);

        // LOGO 方框 (24×24) 竖向居中于 28px 带 → 上下各 2px。
        let l = bar.logo_rect(area);
        assert_eq!(l.size.height, 24.0);
        assert_eq!(l.origin.y, 2.0, "LOGO 应居中于 28px 带");
        assert_eq!(l.origin.y + l.size.height / 2.0, 14.0);

        // 窗控按钮方框边长 = 栏高 (竖向铺满且不溢出带外)。
        let b = bar.button_rect(area, ButtonRole::Close);
        assert_eq!(b.size.height, 28.0, "按钮方框应随栏高");
        assert_eq!(b.origin.y, 0.0);
    }

    /// 明见 logo 几何锁: 与 danqing-plainsight `assets/logo/plainsight.svg`
    /// (256 设计空间) 手工同步 —— 朱砂行号槽贴左缘恰一条、数据行六段分两列
    /// 对齐、玻璃内填在位。2026-10-13 明见标题栏误用母 logo (`LogoKind::Default`)
    /// 事故补锁: 变体画错/画空由此逮。
    #[test]
    fn plainsight_logo_paints_gutter_and_aligned_segments() {
        let mut bar = TitleBar::themed(&LightTheme, "明见").logo_kind(LogoKind::Plainsight);
        let area = title_bar_area();
        let mut texts = TextBatch::new();
        bar.layout(Constraints::tight(area.size), &mut texts);

        let mut rects = RectBatch::new();
        texts.clear();
        bar.paint(area, &mut rects, &mut texts);

        let logo_r = bar.logo_rect(area);
        let s = logo_r.size.width;
        // 容差 = 半个设计单位 ("+ s / 256.0 * 0.5 +"): logo 方框仅 24px, 1 单位 = 0.094px,
        // 取半像素(0.5px)会吞掉 5 单位以内的坐标走样 —— 评审 R2 收紧。
        let close = |a: f32, b: f32| (a - b).abs() < s / 256.0 * 0.5;

        // 行号槽: 唯一朱砂矩形 (SVG x=62, y=84, w=18, h=86)。
        let cin = rgba_of(BRAND_CINNABAR);
        let gutters: Vec<_> = rects
            .instance_rects()
            .iter()
            .zip(rects.instance_colors())
            .filter(|(_, c)| *c == cin)
            .map(|(r, _)| *r)
            .collect();
        assert_eq!(gutters.len(), 1, "朱砂行号槽应恰有一条: {gutters:?}");
        let g = gutters[0];
        assert!(close(g.origin.x, logo_r.origin.x + s * (62.0 / 256.0)));
        assert!(close(g.size.height, s * (86.0 / 256.0)));

        // 数据行: 六段玉色行块 (行高 18/256, 不含外框), 左段齐 x=92、
        // 右段齐 x=144 (断口对齐 = 列对齐网格)。
        let jade = rgba_of(BRAND_JADE);
        let seg_h = s * (18.0 / 256.0);
        let segs: Vec<_> = rects
            .instance_rects()
            .iter()
            .zip(rects.instance_colors())
            .filter(|(r, c)| *c == jade && close(r.size.height, seg_h))
            .map(|(r, _)| *r)
            .collect();
        assert_eq!(segs.len(), 6, "三条数据行各两段, 共六块: {segs:?}");
        let col1 = logo_r.origin.x + s * (92.0 / 256.0);
        let col2 = logo_r.origin.x + s * (144.0 / 256.0);
        assert_eq!(segs.iter().filter(|r| close(r.origin.x, col1)).count(), 3);
        assert_eq!(segs.iter().filter(|r| close(r.origin.x, col2)).count(), 3);

        // 玻璃内填在位 (查看器族剪影的玻璃白)。
        let glass = rgba_of(LOGO_GLASS_FILL);
        assert!(rects.instance_colors().contains(&glass), "缺玻璃白内填");
    }

    /// 暂存架 logo 几何锁: 与 danqing-dropshelf `assets/logo/shelf.svg` (256 设计空间)
    /// 手工同步 —— 两条玉色层板承载四块玉色在架件, 一件朱砂件挂出上层板右端且下沉
    /// (正在被拖走交付的那一件)。**架无围框、无玻璃内填** —— 与 Log/Plainsight 的
    /// 视窗剪影刻意不同 (文件从任何地方来, 到任何地方去, 架是开放的)。
    #[test]
    fn dropshelf_logo_paints_open_shelf_with_dangling_item() {
        let mut bar = TitleBar::themed(&LightTheme, "暂存架").logo_kind(LogoKind::Dropshelf);
        let area = title_bar_area();
        let mut texts = TextBatch::new();
        bar.layout(Constraints::tight(area.size), &mut texts);

        let mut rects = RectBatch::new();
        texts.clear();
        bar.paint(area, &mut rects, &mut texts);

        let logo_r = bar.logo_rect(area);
        let s = logo_r.size.width;
        let close = |a: f32, b: f32| (a - b).abs() < s / 256.0 * 0.5;
        let px = |v: f32| logo_r.origin.x + s * (v / 256.0);

        let jade = rgba_of(BRAND_JADE);
        let cin = rgba_of(BRAND_CINNABAR);
        let items: Vec<_> = rects
            .instance_rects()
            .iter()
            .zip(rects.instance_colors())
            .map(|(r, c)| (c, *r))
            .collect();

        // 层板: 恰两条玉色横板 (SVG h=14, 宽 168)。
        let plate_h = s * (14.0 / 256.0);
        let plates: Vec<_> = items
            .iter()
            .filter(|(c, r)| *c == jade && close(r.size.height, plate_h))
            .map(|(_, r)| *r)
            .collect();
        assert_eq!(plates.len(), 2, "玉色层板应恰两条: {plates:?}");
        assert!(
            plates
                .iter()
                .all(|r| close(r.size.width, s * (168.0 / 256.0))),
            "层板全宽应为 168/256"
        );

        // 在架玉色件: 四块 (上二下二, 高低错落)。
        let blocks = items
            .iter()
            .filter(|(c, r)| *c == jade && !close(r.size.height, plate_h))
            .count();
        assert_eq!(blocks, 4, "在架玉色件应四块");

        // 朱砂件: 唯一朱砂矩形, 挂出上层板右端 (右缘越过板右缘 x=192) 且下沉。
        let cin_rects: Vec<_> = items
            .iter()
            .filter(|(c, _)| *c == cin)
            .map(|(_, r)| *r)
            .collect();
        assert_eq!(cin_rects.len(), 1, "朱砂件应恰一件: {cin_rects:?}");
        let dangling = cin_rects[0];
        assert!(close(dangling.origin.x, px(176.0)));
        assert!(close(dangling.size.height, s * (42.0 / 256.0)));
        assert!(
            dangling.origin.x + dangling.size.width > px(24.0 + 168.0),
            "朱砂件须挂出上层板右端 (板右缘 {:?})",
            px(24.0 + 168.0)
        );

        // 架无围框无玻璃内填 —— 家族里唯一不带玻璃白的 logo。
        assert!(
            !rects.instance_colors().contains(&rgba_of(LOGO_GLASS_FILL)),
            "暂存架无围框, 不应有玻璃内填"
        );
    }

    /// 落版 logo 几何锁: 与 danqing-luoban `assets/logo/luoban.svg` (256 设计空间)
    /// 手工同步 —— 竖版纸张 (玉色描边 + 玻璃白内填, 与日志的横向视窗一眼区分) +
    /// 纸内三条玉色排版行 (左缘齐 x=82) + 右下角一枚朱砂印章 (内含白文内块)。
    #[test]
    fn luoban_logo_paints_portrait_page_with_seal() {
        let mut bar = TitleBar::themed(&LightTheme, "落版").logo_kind(LogoKind::Luoban);
        let area = title_bar_area();
        let mut texts = TextBatch::new();
        bar.layout(Constraints::tight(area.size), &mut texts);

        let mut rects = RectBatch::new();
        texts.clear();
        bar.paint(area, &mut rects, &mut texts);

        let logo_r = bar.logo_rect(area);
        let s = logo_r.size.width;
        let close = |a: f32, b: f32| (a - b).abs() < s / 256.0 * 0.5;
        let px = |v: f32| logo_r.origin.x + s * (v / 256.0);
        let py = |v: f32| logo_r.origin.y + s * (v / 256.0);

        let jade = rgba_of(BRAND_JADE);
        let cin = rgba_of(BRAND_CINNABAR);
        let items: Vec<_> = rects
            .instance_rects()
            .iter()
            .zip(rects.instance_colors())
            .map(|(r, c)| (c, *r))
            .collect();

        // 纸张外框: 玉色竖版 (SVG 48,24,160,208; 高 > 宽 = 竖版阅读流)。
        let page_h = s * (208.0 / 256.0);
        let pages: Vec<_> = items
            .iter()
            .filter(|(c, r)| *c == jade && close(r.size.height, page_h))
            .map(|(_, r)| *r)
            .collect();
        assert_eq!(pages.len(), 1, "玉色纸张外框应恰一块: {pages:?}");
        assert!(pages[0].size.height > pages[0].size.width, "纸张应为竖版");

        // 玻璃白内填: 恰一块, inset 20/256 (描边手法同 Log)。
        let glass = rgba_of(LOGO_GLASS_FILL);
        let fills: Vec<_> = items
            .iter()
            .filter(|(c, _)| *c == glass)
            .map(|(_, r)| *r)
            .collect();
        assert_eq!(fills.len(), 1, "玻璃内填应恰一块: {fills:?}");
        assert!(close(fills[0].origin.x, px(68.0)), "内填 inset 应为 20/256");

        // 排版行: 三条玉色 (h=16), 左缘齐 x=82 (SVG 82,60/92/124)。
        let rows: Vec<_> = items
            .iter()
            .filter(|(c, r)| *c == jade && close(r.size.height, s * (16.0 / 256.0)))
            .map(|(_, r)| *r)
            .collect();
        assert_eq!(rows.len(), 3, "排版行应恰三条: {rows:?}");
        assert!(
            rows.iter().all(|r| close(r.origin.x, px(82.0))),
            "排版行左缘须齐 x=82/256"
        );

        // 印章: 唯一朱砂, 落在纸内右下角 (SVG 136,160,44,44; 右/下缘不出纸)。
        let seals: Vec<_> = items
            .iter()
            .filter(|(c, _)| *c == cin)
            .map(|(_, r)| *r)
            .collect();
        assert_eq!(seals.len(), 1, "朱砂印章应恰一枚: {seals:?}");
        let seal = seals[0];
        assert!(close(seal.origin.x, px(136.0)) && close(seal.origin.y, py(160.0)));
        assert!(
            seal.origin.x + seal.size.width < px(208.0),
            "印章须落在纸内"
        );
        assert!(
            seal.origin.y + seal.size.height < py(232.0),
            "印章须落在纸内"
        );

        // 白文内块: 印章里的白方块 (SVG 150,174,16,16), 不透明白一处。
        let seal_white = rgba_of(LOGO_SEAL_FILL);
        let whites = items.iter().filter(|(c, _)| *c == seal_white).count();
        assert_eq!(whites, 1, "印章白文内块应恰一块");
    }

    /// 围炉 logo 几何锁: 玉色火塘圆框 + 玻璃白内填 + 三块围坐玉件 +
    /// 中心朱砂火点 (256 设计空间; 朱砂是全 logo 唯一且居中)。
    #[test]
    fn weilu_logo_paints_hearth_seats_and_fire() {
        let mut bar = TitleBar::themed(&LightTheme, "围炉").logo_kind(LogoKind::Weilu);
        assert_eq!(bar.logo_variant(), LogoKind::Weilu);
        let area = title_bar_area();
        let mut texts = TextBatch::new();
        bar.layout(Constraints::tight(area.size), &mut texts);

        let mut rects = RectBatch::new();
        texts.clear();
        bar.paint(area, &mut rects, &mut texts);

        let logo_r = bar.logo_rect(area);
        let s = logo_r.size.width;
        let close = |a: f32, b: f32| (a - b).abs() < s / 256.0 * 0.5;
        let px = |v: f32| logo_r.origin.x + s * (v / 256.0);
        let py = |v: f32| logo_r.origin.y + s * (v / 256.0);

        let jade = rgba_of(BRAND_JADE);
        let cin = rgba_of(BRAND_CINNABAR);
        let items: Vec<_> = rects
            .instance_rects()
            .iter()
            .zip(rects.instance_colors())
            .map(|(r, c)| (c, *r))
            .collect();

        // 玉色件: 1 个火塘框 (208) + 3 块围坐玉件 (36) = 4。
        let jades: Vec<_> = items
            .iter()
            .filter(|(c, _)| *c == jade)
            .map(|(_, r)| *r)
            .collect();
        assert_eq!(jades.len(), 4, "玉色件应恰四块 (框+三座): {jades:?}");
        assert!(
            jades
                .iter()
                .any(|r| close(r.size.width, s * (208.0 / 256.0))),
            "须有 208/256 的火塘外框"
        );
        let seats: Vec<_> = jades
            .iter()
            .filter(|r| close(r.size.width, s * (36.0 / 256.0)))
            .collect();
        assert_eq!(seats.len(), 3, "围坐玉件应恰三块: {seats:?}");
        assert!(
            seats
                .iter()
                .any(|r| close(r.origin.x, px(110.0)) && close(r.origin.y, py(52.0))),
            "顶部围坐件应在 (110,52)/256"
        );

        // 玻璃白内填: 恰一块, inset 20/256。
        let glass = rgba_of(LOGO_GLASS_FILL);
        let fills: Vec<_> = items
            .iter()
            .filter(|(c, _)| *c == glass)
            .map(|(_, r)| *r)
            .collect();
        assert_eq!(fills.len(), 1, "玻璃内填应恰一块: {fills:?}");
        assert!(close(fills[0].origin.x, px(44.0)) && close(fills[0].origin.y, py(44.0)));

        // 朱砂火点: 唯一, 几何居中 (106,106,44,44)。
        let fires: Vec<_> = items
            .iter()
            .filter(|(c, _)| *c == cin)
            .map(|(_, r)| *r)
            .collect();
        assert_eq!(fires.len(), 1, "朱砂火点应恰一处: {fires:?}");
        assert!(close(fires[0].origin.x, px(106.0)) && close(fires[0].origin.y, py(106.0)));
        let center = fires[0].origin.x + fires[0].size.width / 2.0;
        assert!(close(center, px(128.0)), "火点须在 logo 中心");
    }

    /// 族旋钮（SPEC-ui-type-hierarchy）：标题 measure 与 paint 同族；默认 Mono 不变。
    /// 字面身份借同批 UV 参考对照断言（图集键 = 族/字/号；logo 等图标实例不参与比对）。
    #[test]
    fn title_bar_font_family_routes_title() {
        let mut bar = TitleBar::new("W").font_family(FontFamily::Reading);
        let px = bar.font_size;
        let area = title_bar_area();
        let mut texts = TextBatch::new();
        let mut rects = RectBatch::new();
        bar.layout(
            Constraints::loose(Size::new(area.size.width, area.size.height)),
            &mut texts,
        );
        bar.paint(area, &mut rects, &mut texts);
        texts.push_text_in(FontFamily::Reading, "W", 0.0, -50.0, px, Color::BLACK);
        texts.push_text_in(FontFamily::Mono, "W", 0.0, -50.0, px, Color::BLACK);
        let uvs = texts.instance_uv_rects();
        let (ref_read, ref_mono) = (uvs[uvs.len() - 2], uvs[uvs.len() - 1]);
        let painted = &uvs[..uvs.len() - 2];
        assert!(painted.contains(&ref_read), "标题字面应来自 Reading 脸");
        assert!(!painted.contains(&ref_mono), "不得是 Mono 脸");
    }
}
