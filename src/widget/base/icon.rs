//! @author 十四叔
//! @date 2026/12/07
//! 矢量图标：不依赖字体字形，用矩形/圆点队列绘制。

use crate::render::RectBatch;
use crate::widget::push_diagonal;
use crate::{Color, Point, Rect};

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
            // 交叠处不会互相盖住。2026-12-08 条 2：线径统一到 ~1.5px
            //（随钮面缩放），边长/偏移收一点，轮廓不再糊成一坨。
            let side = s * 0.50;
            let offset = s * 0.16;
            let thickness = (s * 0.08).max(1.4);
            let radius = s * 0.12;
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
            // 圆环 + 右上开口处的箭头（两段斜杆拼 V，指向右上）。
            let ring = s * 0.62;
            let thickness = (s * 0.08).max(1.4);
            rects.push_rounded_border(
                Rect::from_xywh(cx - ring * 0.5, cy - ring * 0.5, ring, ring),
                color,
                ring * 0.5,
                thickness,
            );
            // 箭头锚在环的右上一点上（臂长略收），指向顺时针外侧。
            let rr = ring * 0.5;
            let tip_x = cx + rr * std::f32::consts::FRAC_1_SQRT_2;
            let tip_y = cy - rr * std::f32::consts::FRAC_1_SQRT_2;
            push_diagonal(
                rects,
                Point::new(tip_x - s * 0.20, tip_y + s * 0.01),
                Point::new(tip_x, tip_y),
                thickness,
                color,
            );
            push_diagonal(
                rects,
                Point::new(tip_x - s * 0.01, tip_y + s * 0.20),
                Point::new(tip_x, tip_y),
                thickness,
                color,
            );
        }
        IconKind::Edit => {
            // 铅笔（2026-12-08 条 2）：细笔身 + 左下加粗笔尖 + 笔尾横档，
            // 三笔都取同一线径基线，小尺寸下轮廓清楚（旧版一根粗斜杆像一个斜杠）。
            let thickness = (s * 0.08).max(1.4);
            let tail = Point::new(cx + s * 0.30, cy - s * 0.26);
            let head = Point::new(cx - s * 0.22, cy + s * 0.26);
            push_diagonal(rects, tail, head, thickness, color);
            // 笔尖：左下方向加粗短段。
            push_diagonal(
                rects,
                Point::new(cx - s * 0.34, cy + s * 0.38),
                head,
                thickness * 1.6,
                color,
            );
            // 笔尾横档：与笔身垂直的短横（橡皮头分界）。
            push_diagonal(
                rects,
                Point::new(tail.x - s * 0.07, tail.y - s * 0.07),
                Point::new(tail.x + s * 0.07, tail.y + s * 0.07),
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
    }
}
