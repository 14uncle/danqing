//! @author 十四叔
//! @date 2026/12/07
//! 矢量图标：不依赖字体字形，用矩形/圆点队列绘制。

use std::any::Any;

use crate::render::{RectBatch, TextBatch};
use crate::widget::{Widget, push_diagonal};
use crate::{Color, Constraints, LightTheme, Point, Rect, Size, Theme};

/// 图标种类（按产品场景取用；新增时在 [`paint_icon`] 补一支）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IconKind {
    /// 复制（两个叠放的圆角方框）。
    Copy,
    /// 重试（环形箭头）。
    Retry,
    /// 更多（三点）。
    More,
    /// 发送（向上箭头）。
    Send,
    /// 停止（圆角方块）。
    Stop,
    /// 编辑（铅笔斜杆）。
    Edit,
    /// 完成（对勾）。
    Check,
    /// 搜索（圆环 + 手柄）。
    Search,
    /// 添加（加号）。
    Plus,
    /// 关闭（叉）。
    Close,
    /// 左箭头 / 返回。
    ArrowLeft,
    /// 右箭头 / 前进。
    ArrowRight,
    /// 上箭头。
    ArrowUp,
    /// 下箭头。
    ArrowDown,
    /// 向下折角（展开 / 下拉）。
    ChevronDown,
    /// 文件夹。
    Folder,
    /// 文件。
    File,
    /// 设置（滑杆）。
    Settings,
    /// 日历。
    Calendar,
    /// 删除（垃圾桶）。
    Trash,
    /// 链接（链条）。
    Link,
    /// 警告。
    Warning,
    /// 信息。
    Info,
    /// 对话 / 陪谈。
    Chat,
    /// 列表 / 台账。
    List,
}

impl IconKind {
    /// 全部图标种类（测试、图标选择器、showcase 共用）。
    ///
    /// 新增变体时必须同步加入本表，否则遍历式测试会漏掉它。
    pub const ALL: [IconKind; 25] = [
        IconKind::Copy,
        IconKind::Retry,
        IconKind::More,
        IconKind::Send,
        IconKind::Stop,
        IconKind::Edit,
        IconKind::Check,
        IconKind::Search,
        IconKind::Plus,
        IconKind::Close,
        IconKind::ArrowLeft,
        IconKind::ArrowRight,
        IconKind::ArrowUp,
        IconKind::ArrowDown,
        IconKind::ChevronDown,
        IconKind::Folder,
        IconKind::File,
        IconKind::Settings,
        IconKind::Calendar,
        IconKind::Trash,
        IconKind::Link,
        IconKind::Warning,
        IconKind::Info,
        IconKind::Chat,
        IconKind::List,
    ];
}

/// 颜色绑定闭包：从类型擦除的应用状态产出颜色。
type ColorBinding = Box<dyn Fn(&dyn Any) -> Color>;
/// 图标种类绑定闭包。
type KindBinding = Box<dyn Fn(&dyn Any) -> IconKind>;

/// 可组合的矢量图标叶子组件。
///
/// 与 [`crate::widget::IconButton`] 的区别：只画图标，不带钮面、焦点与点击；
/// 可放进 [`crate::widget::Row`]、`Button` 等容器，与文字并排。
pub struct Icon {
    kind: IconKind,
    kind_binding: Option<KindBinding>,
    /// 边长（正方形，逻辑像素）。
    size: f32,
    color: Color,
    color_binding: Option<ColorBinding>,
}

impl Icon {
    /// 创建图标（尺寸取 `LightTheme::icon_size()`，颜色取次级文字色）。
    pub fn new(kind: IconKind) -> Self {
        Self {
            kind,
            kind_binding: None,
            size: LightTheme.icon_size(),
            color: LightTheme.text_secondary(),
            color_binding: None,
        }
    }

    /// 使用指定主题创建（尺寸取 `theme.icon_size()`，颜色取次级文字色）。
    pub fn themed(theme: &impl Theme, kind: IconKind) -> Self {
        Self::new(kind)
            .size(theme.icon_size())
            .color(theme.text_secondary())
    }

    /// 设置边长（正方形，逻辑像素）。
    pub fn size(mut self, size: f32) -> Self {
        self.size = size;
        self
    }

    /// 设置静态颜色。
    pub fn color(mut self, color: Color) -> Self {
        self.color = color;
        self
    }

    /// 绑定颜色：每帧从应用状态读取。
    pub fn bind_color<S: 'static>(mut self, f: impl Fn(&S) -> Color + 'static) -> Self {
        self.color_binding = Some(Box::new(move |state: &dyn Any| {
            f(state
                .downcast_ref::<S>()
                .expect("Icon 颜色绑定的状态类型不匹配"))
        }));
        self
    }

    /// 绑定图标种类：每帧从应用状态读取（如 发送 ⇄ 停止）。
    pub fn bind_kind<S: 'static>(mut self, f: impl Fn(&S) -> IconKind + 'static) -> Self {
        self.kind_binding = Some(Box::new(move |state: &dyn Any| {
            f(state
                .downcast_ref::<S>()
                .expect("Icon 种类绑定的状态类型不匹配"))
        }));
        self
    }

    /// 当前图标种类（测试与调试用）。
    pub fn kind(&self) -> IconKind {
        self.kind
    }
}

impl Widget for Icon {
    fn sync(&mut self, state: &dyn Any) {
        if let Some(bind) = &self.kind_binding {
            self.kind = bind(state);
        }
        if let Some(bind) = &self.color_binding {
            self.color = bind(state);
        }
    }

    fn layout(&mut self, constraints: Constraints, _texts: &mut TextBatch) -> Size {
        constraints.constrain(Size::new(self.size, self.size))
    }

    fn paint(&self, area: Rect, rects: &mut RectBatch, _texts: &mut TextBatch) {
        // 不被父容器撑大：图标恒为 size × size，在分到的区域内居中。
        let side = self
            .size
            .min(area.size.width)
            .min(area.size.height)
            .max(0.0);
        let square = Rect::from_xywh(
            area.origin.x + (area.size.width - side) * 0.5,
            area.origin.y + (area.size.height - side) * 0.5,
            side,
            side,
        );
        paint_icon(rects, self.kind, square, self.color);
    }
}

#[cfg(test)]
impl Icon {
    /// 当前尺寸（测试用）。
    pub(crate) fn size_value(&self) -> f32 {
        self.size
    }

    /// 当前颜色（测试用）。
    pub(crate) fn color_value(&self) -> Color {
        self.color
    }
}

/// 统一线径基线：0.08s，下限 1.4px。
fn stroke_width(s: f32) -> f32 {
    (s * 0.08).max(1.4)
}

/// 顺时针圆弧（屏幕坐标 y 向下，角度增大为顺时针）。
///
/// 用圆点队列逼近，与 [`push_diagonal`] 同一手法；`start` / `end` 为弧度。
/// 用于「刷新」这类需要缺口圆环的图标——`push_rounded_border` 只能画整圈。
fn push_arc(
    rects: &mut RectBatch,
    center: Point,
    radius: f32,
    start: f32,
    end: f32,
    thickness: f32,
    color: Color,
) {
    if radius <= 0.0 || thickness <= 0.0 || end <= start {
        return;
    }
    let step = (thickness * 0.4 / radius).max(0.05);
    let half = thickness * 0.5;
    let mut a = start;
    while a < end {
        let (sin, cos) = a.sin_cos();
        rects.push_rect(
            Rect::from_xywh(
                center.x + radius * cos - half,
                center.y + radius * sin - half,
                thickness,
                thickness,
            ),
            color,
            half,
        );
        a += step;
    }
    // 收尾点（步长未必正好落在 end）。
    let (sin, cos) = end.sin_cos();
    rects.push_rect(
        Rect::from_xywh(
            center.x + radius * cos - half,
            center.y + radius * sin - half,
            thickness,
            thickness,
        ),
        color,
        half,
    );
}

/// 在给定方形区域内居中绘制图标（不涉及布局；自绘面板可直接复用）。
///
/// `area` 通常取钮面区域；图形按 `min(w,h)` 等比缩放，边缘全部走
/// SDF/圆点队列（`push_diagonal`），不依赖 `RectInstance.rotation`（该路径
/// 实测躺平，见 `tasks/todo-dropdown.md` T7）。
pub fn paint_icon(rects: &mut RectBatch, kind: IconKind, area: Rect, color: Color) {
    let s = area.size.width.min(area.size.height);
    if s <= 0.0 {
        return;
    }
    let cx = area.origin.x + area.size.width * 0.5;
    let cy = area.origin.y + area.size.height * 0.5;
    match kind {
        IconKind::More => {
            let r = s * 0.085;
            for offset in [-s * 0.19, 0.0, s * 0.19] {
                rects.push_rect(
                    Rect::from_xywh(cx + offset - r, cy - r, r * 2.0, r * 2.0),
                    color,
                    r,
                );
            }
        }
        IconKind::Stop => {
            let side = s * 0.42;
            rects.push_rect(
                Rect::from_xywh(cx - side * 0.5, cy - side * 0.5, side, side),
                color,
                s * 0.09,
            );
        }
        IconKind::Send => {
            let stroke = s * 0.105;
            // 竖杆。
            rects.push_rect(
                Rect::from_xywh(cx - stroke * 0.5, cy - s * 0.11, stroke, s * 0.40),
                color,
                stroke * 0.5,
            );
            // 箭头：两根圆头斜杆（圆点队列）。
            push_diagonal(
                rects,
                Point::new(cx, cy - s * 0.33),
                Point::new(cx - s * 0.21, cy - s * 0.11),
                stroke,
                color,
            );
            push_diagonal(
                rects,
                Point::new(cx, cy - s * 0.33),
                Point::new(cx + s * 0.21, cy - s * 0.11),
                stroke,
                color,
            );
        }
        IconKind::Copy => {
            // 后面一页（右上）+ 前面一页（左下），细线描边不填充——两框
            // 交叠处不会互相盖住。2026-12-08 视觉复核：拉开两页偏移、缩小
            // 单页边长，16px 下不再像两个套叠方块。
            let side = s * 0.46;
            let offset = s * 0.18;
            let thickness = (s * 0.08).max(1.4);
            let radius = s * 0.10;
            rects.push_rounded_border(
                Rect::from_xywh(
                    cx - side * 0.5 + offset,
                    cy - side * 0.5 - offset,
                    side,
                    side,
                ),
                color,
                radius,
                thickness,
            );
            rects.push_rounded_border(
                Rect::from_xywh(
                    cx - side * 0.5 - offset,
                    cy - side * 0.5 + offset,
                    side,
                    side,
                ),
                color,
                radius,
                thickness,
            );
        }
        IconKind::Retry => {
            // 缺口圆弧 + 外侧箭头。2026-12-08 视觉复核：旧的整圈 + 圈内 V
            // 在 16px 下糊成「带点的圆」，看不出刷新；改为 300° 圆弧，缺口
            // 留在右上，箭头接在弧末端沿顺时针切线。
            let thickness = (s * 0.09).max(1.4);
            let radius = s * 0.25;
            let deg = std::f32::consts::PI / 180.0;
            let start = -15.0 * deg;
            let end = start + 300.0 * deg;
            push_arc(
                rects,
                Point::new(cx, cy),
                radius,
                start,
                end,
                thickness,
                color,
            );

            // 端点 + 顺时针切线（屏幕坐标 y 向下）。
            let (end_sin, end_cos) = end.sin_cos();
            let end_p = Point::new(cx + radius * end_cos, cy + radius * end_sin);
            let tangent = Point::new(-end_sin, end_cos);
            let normal = Point::new(-tangent.y, tangent.x);
            let tip = Point::new(
                end_p.x + tangent.x * s * 0.16,
                end_p.y + tangent.y * s * 0.16,
            );
            let back = Point::new(tip.x - tangent.x * s * 0.16, tip.y - tangent.y * s * 0.16);
            push_diagonal(
                rects,
                Point::new(back.x + normal.x * s * 0.12, back.y + normal.y * s * 0.12),
                tip,
                thickness,
                color,
            );
            push_diagonal(
                rects,
                Point::new(back.x - normal.x * s * 0.12, back.y - normal.y * s * 0.12),
                tip,
                thickness,
                color,
            );
        }
        IconKind::Edit => {
            // 铅笔（2026-12-08 视觉复核）：16px 下旧版仍像一根斜杠；加粗笔身、
            // 加长笔尖、放大笔尾横档，让「笔」的轮廓在小尺寸立得住。
            let thickness = (s * 0.10).max(1.5);
            let tail = Point::new(cx + s * 0.28, cy - s * 0.28);
            let head = Point::new(cx - s * 0.20, cy + s * 0.20);
            push_diagonal(rects, tail, head, thickness, color);
            // 笔尖：左下方向加粗短段。
            push_diagonal(
                rects,
                Point::new(cx - s * 0.34, cy + s * 0.34),
                head,
                thickness * 1.6,
                color,
            );
            // 笔尾横档：与笔身垂直的短横（橡皮头分界）。
            push_diagonal(
                rects,
                Point::new(tail.x - s * 0.09, tail.y - s * 0.09),
                Point::new(tail.x + s * 0.09, tail.y + s * 0.09),
                thickness,
                color,
            );
        }
        IconKind::Check => {
            let thickness = s * 0.12;
            push_diagonal(
                rects,
                Point::new(cx - s * 0.25, cy + s * 0.02),
                Point::new(cx - s * 0.07, cy + s * 0.20),
                thickness,
                color,
            );
            push_diagonal(
                rects,
                Point::new(cx - s * 0.07, cy + s * 0.20),
                Point::new(cx + s * 0.27, cy - s * 0.20),
                thickness,
                color,
            );
        }
        IconKind::Search => {
            let t = stroke_width(s);
            let ring = s * 0.50;
            rects.push_rounded_border(
                Rect::from_xywh(cx - ring * 0.5, cy - ring * 0.5, ring, ring),
                color,
                ring * 0.5,
                t,
            );
            // 手柄从圆环右下 45° 处向外。
            let inner = ring * 0.5 * std::f32::consts::FRAC_1_SQRT_2;
            push_diagonal(
                rects,
                Point::new(cx + inner, cy + inner),
                Point::new(cx + s * 0.38, cy + s * 0.38),
                t,
                color,
            );
        }
        IconKind::Plus => {
            let t = stroke_width(s);
            let len = s * 0.62;
            rects.push_rect(
                Rect::from_xywh(cx - len * 0.5, cy - t * 0.5, len, t),
                color,
                t * 0.5,
            );
            rects.push_rect(
                Rect::from_xywh(cx - t * 0.5, cy - len * 0.5, t, len),
                color,
                t * 0.5,
            );
        }
        IconKind::Close => {
            let t = stroke_width(s);
            let d = s * 0.22;
            push_diagonal(
                rects,
                Point::new(cx - d, cy - d),
                Point::new(cx + d, cy + d),
                t,
                color,
            );
            push_diagonal(
                rects,
                Point::new(cx - d, cy + d),
                Point::new(cx + d, cy - d),
                t,
                color,
            );
        }
        IconKind::ArrowLeft => {
            let t = stroke_width(s);
            let tip = Point::new(cx - s * 0.30, cy);
            push_diagonal(rects, tip, Point::new(cx + s * 0.30, cy), t, color);
            push_diagonal(
                rects,
                tip,
                Point::new(cx - s * 0.10, cy - s * 0.16),
                t,
                color,
            );
            push_diagonal(
                rects,
                tip,
                Point::new(cx - s * 0.10, cy + s * 0.16),
                t,
                color,
            );
        }
        IconKind::ArrowRight => {
            let t = stroke_width(s);
            let tip = Point::new(cx + s * 0.30, cy);
            push_diagonal(rects, tip, Point::new(cx - s * 0.30, cy), t, color);
            push_diagonal(
                rects,
                tip,
                Point::new(cx + s * 0.10, cy - s * 0.16),
                t,
                color,
            );
            push_diagonal(
                rects,
                tip,
                Point::new(cx + s * 0.10, cy + s * 0.16),
                t,
                color,
            );
        }
        IconKind::ArrowUp => {
            let t = stroke_width(s);
            let tip = Point::new(cx, cy - s * 0.30);
            push_diagonal(rects, tip, Point::new(cx, cy + s * 0.30), t, color);
            push_diagonal(
                rects,
                tip,
                Point::new(cx - s * 0.16, cy - s * 0.10),
                t,
                color,
            );
            push_diagonal(
                rects,
                tip,
                Point::new(cx + s * 0.16, cy - s * 0.10),
                t,
                color,
            );
        }
        IconKind::ArrowDown => {
            let t = stroke_width(s);
            let tip = Point::new(cx, cy + s * 0.30);
            push_diagonal(rects, tip, Point::new(cx, cy - s * 0.30), t, color);
            push_diagonal(
                rects,
                tip,
                Point::new(cx - s * 0.16, cy + s * 0.10),
                t,
                color,
            );
            push_diagonal(
                rects,
                tip,
                Point::new(cx + s * 0.16, cy + s * 0.10),
                t,
                color,
            );
        }
        IconKind::ChevronDown => {
            let t = (s * 0.10).max(1.4);
            let mid = Point::new(cx, cy + s * 0.12);
            push_diagonal(
                rects,
                Point::new(cx - s * 0.22, cy - s * 0.10),
                mid,
                t,
                color,
            );
            push_diagonal(
                rects,
                mid,
                Point::new(cx + s * 0.22, cy - s * 0.10),
                t,
                color,
            );
        }
        IconKind::Folder => {
            let t = stroke_width(s);
            let body_w = s * 0.62;
            let body_h = s * 0.44;
            let body_x = cx - body_w * 0.5;
            let body_y = cy - s * 0.14;
            // 标签页（实心）+ 主体（描边）。
            rects.push_rect(
                Rect::from_xywh(body_x, body_y - s * 0.11, s * 0.30, s * 0.16),
                color,
                s * 0.04,
            );
            rects.push_rounded_border(
                Rect::from_xywh(body_x, body_y, body_w, body_h),
                color,
                s * 0.06,
                t,
            );
        }
        IconKind::File => {
            let t = stroke_width(s);
            let w = s * 0.44;
            let h = s * 0.58;
            let x = cx - w * 0.5;
            let y = cy - h * 0.5;
            rects.push_rounded_border(Rect::from_xywh(x, y, w, h), color, s * 0.05, t);
            // 右上折角。
            let fold = s * 0.14;
            push_diagonal(
                rects,
                Point::new(x + w - fold, y),
                Point::new(x + w, y + fold),
                t,
                color,
            );
            // 两条内容线。
            let line = s * 0.24;
            for dy in [s * 0.02, s * 0.14] {
                rects.push_rect(
                    Rect::from_xywh(cx - line * 0.5, cy + dy, line, t),
                    color,
                    t * 0.5,
                );
            }
        }
        IconKind::Settings => {
            let t = stroke_width(s);
            let w = s * 0.62;
            let x = cx - w * 0.5;
            let knob = s * 0.13;
            for (y, kx) in [
                (cy - s * 0.18, -0.14f32),
                (cy, 0.10),
                (cy + s * 0.18, -0.03),
            ] {
                rects.push_rect(Rect::from_xywh(x, y - t * 0.5, w, t), color, t * 0.5);
                rects.push_rect(
                    Rect::from_xywh(cx + kx * s - knob * 0.5, y - knob * 0.5, knob, knob),
                    color,
                    knob * 0.5,
                );
            }
        }
        IconKind::Calendar => {
            let t = stroke_width(s);
            let w = s * 0.60;
            let h = s * 0.54;
            let x = cx - w * 0.5;
            let y = cy - h * 0.5;
            rects.push_rounded_border(Rect::from_xywh(x, y, w, h), color, s * 0.06, t);
            // 顶部横条（极小尺寸下宽度可能被线径吃光，跳过而不是画负宽矩形）。
            let header_h = s * 0.11;
            let header_w = (w - t * 2.0).max(0.0);
            if header_w > 0.0 {
                rects.push_rect(
                    Rect::from_xywh(x + t, y + t, header_w, header_h),
                    color,
                    s * 0.03,
                );
            }
            // 两个挂环。
            let ring = s * 0.07;
            for rx in [-0.14f32, 0.14] {
                rects.push_rect(
                    Rect::from_xywh(cx + rx * s - ring * 0.5, y - ring * 0.7, ring, ring * 1.6),
                    color,
                    ring * 0.5,
                );
            }
        }
        IconKind::Trash => {
            let t = stroke_width(s);
            // 盖沿 + 提手。
            let lid_w = s * 0.56;
            rects.push_rect(
                Rect::from_xywh(cx - lid_w * 0.5, cy - s * 0.22, lid_w, t),
                color,
                t * 0.5,
            );
            let handle_w = s * 0.20;
            rects.push_rect(
                Rect::from_xywh(cx - handle_w * 0.5, cy - s * 0.29, handle_w, t),
                color,
                t * 0.5,
            );
            // 桶身。
            let body_w = s * 0.42;
            let body_h = s * 0.40;
            rects.push_rounded_border(
                Rect::from_xywh(cx - body_w * 0.5, cy - s * 0.14, body_w, body_h),
                color,
                s * 0.05,
                t,
            );
            // 两条竖槽。
            for dx in [-0.09f32, 0.09] {
                rects.push_rect(
                    Rect::from_xywh(cx + dx * s - t * 0.5, cy - s * 0.06, t, s * 0.22),
                    color,
                    t * 0.5,
                );
            }
        }
        IconKind::Link => {
            let t = stroke_width(s);
            let ring = s * 0.30;
            let offset = s * 0.13;
            for sign in [-1.0f32, 1.0] {
                let rx = cx + sign * offset;
                let ry = cy - sign * offset;
                rects.push_rounded_border(
                    Rect::from_xywh(rx - ring * 0.5, ry - ring * 0.5, ring, ring),
                    color,
                    ring * 0.5,
                    t,
                );
            }
        }
        IconKind::Warning => {
            let t = stroke_width(s);
            let top = Point::new(cx, cy - s * 0.30);
            let bl = Point::new(cx - s * 0.32, cy + s * 0.26);
            let br = Point::new(cx + s * 0.32, cy + s * 0.26);
            push_diagonal(rects, top, bl, t, color);
            push_diagonal(rects, bl, br, t, color);
            push_diagonal(rects, br, top, t, color);
            // 感叹号。
            rects.push_rect(
                Rect::from_xywh(cx - t * 0.5, cy - s * 0.10, t, s * 0.20),
                color,
                t * 0.5,
            );
            let dot = t * 1.1;
            rects.push_rect(
                Rect::from_xywh(cx - dot * 0.5, cy + s * 0.16, dot, dot),
                color,
                dot * 0.5,
            );
        }
        IconKind::Info => {
            let t = stroke_width(s);
            let ring = s * 0.62;
            rects.push_rounded_border(
                Rect::from_xywh(cx - ring * 0.5, cy - ring * 0.5, ring, ring),
                color,
                ring * 0.5,
                t,
            );
            // i：上方点 + 下方竖杆。
            let dot = t * 1.1;
            rects.push_rect(
                Rect::from_xywh(cx - dot * 0.5, cy - s * 0.17, dot, dot),
                color,
                dot * 0.5,
            );
            rects.push_rect(
                Rect::from_xywh(cx - t * 0.5, cy - s * 0.04, t, s * 0.22),
                color,
                t * 0.5,
            );
        }
        IconKind::Chat => {
            let t = stroke_width(s);
            let w = s * 0.60;
            let h = s * 0.44;
            let x = cx - w * 0.5;
            let y = cy - s * 0.26;
            rects.push_rounded_border(Rect::from_xywh(x, y, w, h), color, s * 0.12, t);
            // 左下尾巴（三角形描边，底边与气泡底边重合）。
            let a = Point::new(cx - s * 0.22, y + h);
            let b = Point::new(cx - s * 0.30, cy + s * 0.32);
            let c = Point::new(cx - s * 0.06, y + h);
            push_diagonal(rects, a, b, t, color);
            push_diagonal(rects, b, c, t, color);
        }
        IconKind::List => {
            let t = stroke_width(s);
            let dot = t * 1.1;
            for y in [cy - s * 0.18, cy, cy + s * 0.18] {
                rects.push_rect(
                    Rect::from_xywh(cx - s * 0.26 - dot * 0.5, y - dot * 0.5, dot, dot),
                    color,
                    dot * 0.5,
                );
                rects.push_rect(
                    Rect::from_xywh(cx - s * 0.14, y - t * 0.5, s * 0.40, t),
                    color,
                    t * 0.5,
                );
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::widget::{Row, Text, Widget, node};
    use crate::{Constraints, LightTheme, Size, TextBatch, Theme};

    #[test]
    fn layout_returns_requested_size_under_loose_constraints() {
        let mut icon = Icon::new(IconKind::Retry).size(20.0);
        let mut texts = TextBatch::new();
        let size = icon.layout(Constraints::loose(Size::new(200.0, 200.0)), &mut texts);
        assert_eq!(size, Size::new(20.0, 20.0));
    }

    #[test]
    fn layout_respects_tight_constraints() {
        let mut icon = Icon::new(IconKind::Retry).size(20.0);
        let mut texts = TextBatch::new();
        let size = icon.layout(Constraints::tight(Size::new(10.0, 10.0)), &mut texts);
        assert_eq!(size, Size::new(10.0, 10.0));
    }

    #[test]
    fn themed_uses_icon_size_and_secondary_color() {
        let icon = Icon::themed(&LightTheme, IconKind::Edit);
        assert_eq!(icon.size_value(), LightTheme.icon_size());
        assert_eq!(icon.color_value(), LightTheme.text_secondary());
    }

    #[test]
    fn bind_color_follows_state() {
        struct State {
            hot: bool,
        }
        let mut icon = Icon::new(IconKind::Copy)
            .bind_color(|s: &State| if s.hot { Color::WHITE } else { Color::BLACK });
        icon.sync(&State { hot: true });
        assert_eq!(icon.color_value(), Color::WHITE);
        icon.sync(&State { hot: false });
        assert_eq!(icon.color_value(), Color::BLACK);
    }

    #[test]
    fn bind_kind_follows_state() {
        struct State {
            playing: bool,
        }
        let mut icon = Icon::new(IconKind::Send).bind_kind(|s: &State| {
            if s.playing {
                IconKind::Stop
            } else {
                IconKind::Send
            }
        });
        icon.sync(&State { playing: true });
        assert_eq!(icon.kind(), IconKind::Stop);
        icon.sync(&State { playing: false });
        assert_eq!(icon.kind(), IconKind::Send);
    }

    #[test]
    fn paint_draws_inside_the_given_area() {
        let icon = Icon::new(IconKind::Check).size(16.0).color(Color::BLACK);
        let area = Rect::from_xywh(10.0, 20.0, 16.0, 16.0);
        let mut rects = RectBatch::new();
        let mut texts = TextBatch::new();
        icon.paint(area, &mut rects, &mut texts);

        assert!(!rects.is_empty(), "图标应至少画出一个图元");
        for r in rects.instance_rects() {
            assert!(
                r.origin.x >= area.origin.x - 0.75
                    && r.origin.y >= area.origin.y - 0.75
                    && r.origin.x + r.size.width <= area.origin.x + area.size.width + 0.75
                    && r.origin.y + r.size.height <= area.origin.y + area.size.height + 0.75,
                "图元 {r:?} 越出图标区域 {area:?}"
            );
        }
    }

    #[test]
    fn paint_centers_icon_in_a_larger_area() {
        // 父容器把图标放进比自身更大的槽位时，图标不得被撑大，应居中。
        let icon = Icon::new(IconKind::Check).size(16.0).color(Color::BLACK);
        let area = Rect::from_xywh(0.0, 0.0, 40.0, 40.0);
        let mut rects = RectBatch::new();
        let mut texts = TextBatch::new();
        icon.paint(area, &mut rects, &mut texts);

        assert!(!rects.is_empty());
        for r in rects.instance_rects() {
            assert!(
                r.origin.x >= 12.0 - 0.75
                    && r.origin.y >= 12.0 - 0.75
                    && r.origin.x + r.size.width <= 28.0 + 0.75
                    && r.origin.y + r.size.height <= 28.0 + 0.75,
                "图标应居中在 16×16 的槽内, 实际图元 {r:?}"
            );
        }
    }

    #[test]
    fn composes_with_text_in_a_row() {
        let icon = Icon::themed(&LightTheme, IconKind::Check).size(16.0);
        let row = Row::new().gap(8.0).child(icon).child(Text::new("文件"));
        let mut root = node(row);
        let mut texts = TextBatch::new();
        let size = root.layout(Constraints::loose(Size::new(400.0, 100.0)), &mut texts);
        assert!(
            size.width >= 16.0 + 8.0,
            "宽度应含图标与间距, 实际 {size:?}"
        );
        assert!(size.height >= 16.0, "高度应至少容纳图标, 实际 {size:?}");
    }

    /// 图标测试尺寸档：小、默认、中、大。
    const SIZES: [f32; 4] = [12.0, 16.0, 24.0, 32.0];

    fn paint_at(kind: IconKind, size: f32, color: Color) -> RectBatch {
        let mut rects = RectBatch::new();
        paint_icon(
            &mut rects,
            kind,
            Rect::from_xywh(0.0, 0.0, size, size),
            color,
        );
        rects
    }

    #[test]
    fn all_kinds_count_is_25() {
        assert_eq!(IconKind::ALL.len(), 25, "图标集应为 25 种");
    }

    #[test]
    fn all_kinds_are_unique() {
        for (i, a) in IconKind::ALL.iter().enumerate() {
            for b in &IconKind::ALL[i + 1..] {
                assert_ne!(a, b, "IconKind::ALL 存在重复项");
            }
        }
    }

    #[test]
    fn every_kind_paints_within_bounds_at_every_size() {
        for kind in IconKind::ALL {
            for size in SIZES {
                let rects = paint_at(kind, size, Color::BLACK);
                assert!(!rects.is_empty(), "{kind:?} @ {size}px 未绘制任何图元");
                for r in rects.instance_rects() {
                    assert!(
                        r.origin.x >= -0.75
                            && r.origin.y >= -0.75
                            && r.origin.x + r.size.width <= size + 0.75
                            && r.origin.y + r.size.height <= size + 0.75,
                        "{kind:?} @ {size}px 图元越界: {r:?}"
                    );
                }
            }
        }
    }

    #[test]
    fn every_kind_paints_with_the_given_color() {
        let color = Color::from_srgb8(10, 20, 30);
        let l = crate::render::LinearRgba::from(color);
        let expected = [l.r, l.g, l.b, l.a];
        for kind in IconKind::ALL {
            let rects = paint_at(kind, 24.0, color);
            assert!(!rects.instance_colors().is_empty(), "{kind:?} 未绘制");
            for c in rects.instance_colors() {
                assert_eq!(c, expected, "{kind:?} 图元颜色与传入颜色不一致");
            }
        }
    }

    #[test]
    fn zero_size_paints_nothing() {
        let rects = paint_at(IconKind::Check, 0.0, Color::BLACK);
        assert!(rects.is_empty(), "0 尺寸不应产出图元");
    }

    #[test]
    fn status_communication_group_is_in_all_and_paints() {
        let kinds = [
            IconKind::Warning,
            IconKind::Info,
            IconKind::Chat,
            IconKind::List,
        ];
        for kind in kinds {
            assert!(IconKind::ALL.contains(&kind), "{kind:?} 未进 IconKind::ALL");
            for size in SIZES {
                assert!(
                    !paint_at(kind, size, Color::BLACK).is_empty(),
                    "{kind:?} @ {size}px 未绘制任何图元"
                );
            }
        }
    }

    #[test]
    fn object_group_is_in_all_and_paints() {
        let kinds = [
            IconKind::Folder,
            IconKind::File,
            IconKind::Settings,
            IconKind::Calendar,
            IconKind::Trash,
            IconKind::Link,
        ];
        for kind in kinds {
            assert!(IconKind::ALL.contains(&kind), "{kind:?} 未进 IconKind::ALL");
            for size in SIZES {
                assert!(
                    !paint_at(kind, size, Color::BLACK).is_empty(),
                    "{kind:?} @ {size}px 未绘制任何图元"
                );
            }
        }
    }

    #[test]
    fn arrow_action_group_is_in_all_and_paints() {
        let kinds = [
            IconKind::Search,
            IconKind::Plus,
            IconKind::Close,
            IconKind::ArrowLeft,
            IconKind::ArrowRight,
            IconKind::ArrowUp,
            IconKind::ArrowDown,
            IconKind::ChevronDown,
        ];
        for kind in kinds {
            assert!(IconKind::ALL.contains(&kind), "{kind:?} 未进 IconKind::ALL");
            for size in SIZES {
                assert!(
                    !paint_at(kind, size, Color::BLACK).is_empty(),
                    "{kind:?} @ {size}px 未绘制任何图元"
                );
            }
        }
    }
}
