//! @author 十四叔
//! @date 2026/12/08

//! 交互状态共享辅助：禁用色 / 遮罩 / 加载脉冲 / 加载图标绘制。

use std::time::Duration;

use crate::render::TextBatch;
use crate::widget::base::{IconKind, MASK_SIZE};
use crate::{Color, Rect, Theme};

/// 禁用前景 alpha 乘数。
pub(crate) const DISABLED_ALPHA: f32 = 0.45;
/// 禁用整体遮罩 alpha。
pub(crate) const DISABLED_SCRIM_ALPHA: f32 = 0.55;
/// 加载脉冲周期（秒）。
pub(crate) const LOADING_PERIOD: f32 = 1.2;
/// 加载脉冲最低 alpha。
pub(crate) const LOADING_MIN_ALPHA: f32 = 0.35;

/// 前景色乘禁用 alpha（RGB 不变）。
pub(crate) fn disabled_color(base: Color) -> Color {
    Color::rgba(base.r, base.g, base.b, base.a * DISABLED_ALPHA)
}

/// 禁用整体遮罩色：页面背景 + 遮罩 alpha。
pub(crate) fn disabled_scrim(theme: &impl Theme) -> Color {
    let bg = theme.background();
    Color::rgba(bg.r, bg.g, bg.b, DISABLED_SCRIM_ALPHA)
}

/// 加载脉冲 alpha（0.35..=1.0，1.2s 正弦）。
pub(crate) fn loading_alpha(elapsed: Duration) -> f32 {
    let seconds = elapsed.as_secs_f32();
    let wave = 0.5 + 0.5 * (std::f32::consts::TAU * seconds / LOADING_PERIOD).sin();
    LOADING_MIN_ALPHA + (1.0 - LOADING_MIN_ALPHA) * wave
}

/// 环形查找下一个满足谓词的下标（键盘导航共用内核）。
///
/// `dir >= 0` 向前、`< 0` 向后；从 `start` 的**相邻**位置起绕一圈，
/// 谓词全不满足或 `len == 0` 返回 `None`。`start` 用 -1 表示「从头
/// 向前找」的哨兵（向前首查 0）。
pub(crate) fn ring_next(
    len: usize,
    start: i32,
    dir: i32,
    ok: impl Fn(usize) -> bool,
) -> Option<usize> {
    if len == 0 {
        return None;
    }
    let n = len as i32;
    let step = if dir >= 0 { 1 } else { n - 1 };
    let mut idx = start;
    for _ in 0..len {
        idx = (idx + step).rem_euclid(n);
        let i = idx as usize;
        if ok(i) {
            return Some(i);
        }
    }
    None
}

/// 在矩形中心绘制脉冲 Loading 图标。
pub(crate) fn paint_loading(texts: &mut TextBatch, area: Rect, px: f32, color: Color, alpha: f32) {
    let side = px.min(area.size.width).min(area.size.height).max(0.0);
    if side <= 0.0 {
        return;
    }
    let square = Rect::from_xywh(
        area.origin.x + (area.size.width - side) * 0.5,
        area.origin.y + (area.size.height - side) * 0.5,
        side,
        side,
    );
    let tint = Color::rgba(color.r, color.g, color.b, color.a * alpha);
    texts.push_icon(
        IconKind::Loading.id(),
        IconKind::Loading.mask(),
        MASK_SIZE,
        square,
        tint,
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn disabled_color_multiplies_alpha_only() {
        let base = Color::rgba(0.2, 0.4, 0.6, 0.8);
        let disabled = disabled_color(base);
        assert_eq!((disabled.r, disabled.g, disabled.b), (0.2, 0.4, 0.6));
        assert!((disabled.a - 0.8 * DISABLED_ALPHA).abs() < 1e-6);
    }

    #[test]
    fn disabled_scrim_uses_background_at_scrim_alpha() {
        let theme = crate::LightTheme;
        let scrim = disabled_scrim(&theme);
        let bg = theme.background();
        assert_eq!((scrim.r, scrim.g, scrim.b), (bg.r, bg.g, bg.b));
        assert!((scrim.a - DISABLED_SCRIM_ALPHA).abs() < 1e-6);
    }

    #[test]
    fn loading_alpha_stays_in_range_and_repeats() {
        for step in 0..120 {
            let elapsed = Duration::from_secs_f32(step as f32 * 0.01);
            let alpha = loading_alpha(elapsed);
            assert!(
                (LOADING_MIN_ALPHA..=1.0).contains(&alpha),
                "alpha {alpha} 越界"
            );
        }
        let start = loading_alpha(Duration::ZERO);
        let one_period = loading_alpha(Duration::from_secs_f32(LOADING_PERIOD));
        assert!(
            (start - one_period).abs() < 1e-4,
            "1.2s 后应回到同值：{start} vs {one_period}"
        );
    }

    #[test]
    fn paint_loading_pushes_one_centered_icon_instance() {
        let mut texts = TextBatch::new();
        let area = Rect::from_xywh(0.0, 0.0, 40.0, 40.0);
        paint_loading(&mut texts, area, 16.0, Color::WHITE, 0.5);
        assert_eq!(texts.len(), 1);
        assert_eq!(
            texts.instance_rects()[0],
            Rect::from_xywh(12.0, 12.0, 16.0, 16.0)
        );
    }

    #[test]
    fn ring_next_skips_and_wraps() {
        let ok = |i: usize| i != 1; // 1 不可点
        assert_eq!(ring_next(3, -1, 1, ok), Some(0), "哨兵 -1 向前首查 0");
        assert_eq!(ring_next(3, 0, 1, ok), Some(2), "跳过 1");
        assert_eq!(ring_next(3, 2, 1, ok), Some(0), "向前环绕");
        assert_eq!(ring_next(3, 0, -1, ok), Some(2), "向后环绕");
        assert_eq!(ring_next(0, 0, 1, ok), None, "空集");
        assert_eq!(ring_next(2, 0, 1, |_| false), None, "谓词全不满足");
    }
}
