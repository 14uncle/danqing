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
            // 交叠处不会互相盖住。占比/线径按 2026-12-07 用户「比元宝差很多」
            // 反馈整体加粗：图形不再缩在钮心（原 side 0.46 / 线径 0.06 太纤细）。
            let side = s * 0.56;
            let offset = s * 0.17;
            let thickness = (s * 0.075).max(1.2);
            let radius = s * 0.11;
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
            let ring = s * 0.66;
            let thickness = (s * 0.075).max(1.2);
            rects.push_rounded_border(
                Rect::from_xywh(cx - ring * 0.5, cy - ring * 0.5, ring, ring),
                color,
                ring * 0.5,
                thickness,
            );
            let tip_x = cx + ring * 0.36;
            let tip_y = cy - ring * 0.48;
            push_diagonal(
                rects,
                Point::new(tip_x - s * 0.21, tip_y - s * 0.01),
                Point::new(tip_x, tip_y),
                thickness,
                color,
            );
            push_diagonal(
                rects,
                Point::new(tip_x - s * 0.01, tip_y + s * 0.21),
                Point::new(tip_x, tip_y),
                thickness,
                color,
            );
        }
        IconKind::Edit => {
            // 铅笔：粗斜杆 + 左下笔尖短杆（细杆在小尺寸下会退化成一条线）。
            let thickness = s * 0.16;
            push_diagonal(
                rects,
                Point::new(cx - s * 0.26, cy + s * 0.26),
                Point::new(cx + s * 0.28, cy - s * 0.28),
                thickness,
                color,
            );
            push_diagonal(
                rects,
                Point::new(cx - s * 0.31, cy + s * 0.31),
                Point::new(cx - s * 0.15, cy + s * 0.22),
                thickness * 0.9,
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
