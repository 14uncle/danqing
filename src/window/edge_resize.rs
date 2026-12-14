//! @author 十四叔
//! @date 2026/12/14
//!
//! 无边框窗口的边缘缩放命中 (SPEC-window-resize D1): 光标位置 → 缩放方向的纯函数。
//! 6px 边条带 + 角落 8×8 斜向优先; 最大化 / 未开启 / 窗口外恒 None; 极小窗口不 panic。
//! 判定只住这里 —— `update_cursor` (光标反馈, 交互反馈硬规则) 与按下拦截
//! (`drag_resize_window`) 两处共用同一答案, 不许各推一遍。

use winit::window::ResizeDirection;

use crate::Point;

/// 边条带宽度 (逻辑 px): 四边命中区。**对外导出** (`danqing::EDGE_RESIZE_BAND`)
/// —— 产品需要据此给可交互内容留空 (如贴右缘的滚动条必须内缩, review F1)。
pub const EDGE_RESIZE_BAND: f32 = 6.0;
/// 角落命中区边长 (逻辑 px): 优先于边条带 (给出斜向方向)。
const CORNER_PX: f32 = 8.0;

/// 光标 (逻辑 px, 窗口客户区坐标) → 缩放方向。
///
/// - `enabled` = `WindowConfig::edge_resize`; `maximized` = 窗口最大化态
///   (最大化时整层禁用 —— 与原生标题栏窗口「最大化后拖边先还原」的形态不同,
///   该形态见 spec §8 不做)。
/// - 边界语义: 条带为半开区间 `[0, EDGE_RESIZE_BAND)` / `[size−EDGE_RESIZE_BAND, size)`;
///   角落为 `[0, CORNER_PX)` 两轴交叠四块, **先于**边条带判定。
/// - 极小窗口 (尺寸小于条带/角落) 方向会退化 (西→东→北→南的固定序), 但不 panic;
///   拖拽本体由 OS 缩放循环接管, 退化方向无实际危害。
pub(crate) fn edge_direction(
    cursor: Point,
    width: f32,
    height: f32,
    maximized: bool,
    enabled: bool,
) -> Option<ResizeDirection> {
    if !enabled || maximized || width <= 0.0 || height <= 0.0 {
        return None;
    }
    let (x, y) = (cursor.x, cursor.y);
    if x < 0.0 || y < 0.0 || x >= width || y >= height {
        return None; // 窗口外 (拖拽越界/幻影坐标) 不判
    }
    // 角落优先 (斜向)。
    let north_c = y < CORNER_PX;
    let south_c = y >= height - CORNER_PX;
    let west_c = x < CORNER_PX;
    let east_c = x >= width - CORNER_PX;
    if north_c && west_c {
        return Some(ResizeDirection::NorthWest);
    }
    if north_c && east_c {
        return Some(ResizeDirection::NorthEast);
    }
    if south_c && west_c {
        return Some(ResizeDirection::SouthWest);
    }
    if south_c && east_c {
        return Some(ResizeDirection::SouthEast);
    }
    // 四边条带 (西/东先于北/南 —— 极小窗口重叠时的固定退化序)。
    if x < EDGE_RESIZE_BAND {
        return Some(ResizeDirection::West);
    }
    if x >= width - EDGE_RESIZE_BAND {
        return Some(ResizeDirection::East);
    }
    if y < EDGE_RESIZE_BAND {
        return Some(ResizeDirection::North);
    }
    if y >= height - EDGE_RESIZE_BAND {
        return Some(ResizeDirection::South);
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dir(x: f32, y: f32) -> Option<ResizeDirection> {
        edge_direction(Point::new(x, y), 800.0, 600.0, false, true)
    }

    /// 9 区矩阵: 四边 / 四角 / 内部 (表驱动)。
    #[test]
    fn zone_matrix_cover_all_nine_regions() {
        let table = [
            ((2.0, 300.0), Some(ResizeDirection::West)),
            ((798.0, 300.0), Some(ResizeDirection::East)),
            ((400.0, 2.0), Some(ResizeDirection::North)),
            ((400.0, 598.0), Some(ResizeDirection::South)),
            ((2.0, 2.0), Some(ResizeDirection::NorthWest)),
            ((798.0, 2.0), Some(ResizeDirection::NorthEast)),
            ((2.0, 598.0), Some(ResizeDirection::SouthWest)),
            ((798.0, 598.0), Some(ResizeDirection::SouthEast)),
            ((400.0, 300.0), None),
        ];
        for ((x, y), want) in table {
            assert_eq!(dir(x, y), want, "({x},{y})");
        }
    }

    /// 边界值精确: 条带半开 —— 恰在边界值不算; 东/南条带含 `size−EDGE_RESIZE_BAND`。
    #[test]
    fn band_boundary_is_half_open() {
        assert_eq!(dir(5.999, 300.0), Some(ResizeDirection::West));
        assert_eq!(dir(6.0, 300.0), None, "恰在边界值不算");
        assert_eq!(dir(794.0, 300.0), Some(ResizeDirection::East), "含 w−6");
        assert_eq!(dir(793.999, 300.0), None);
        assert_eq!(dir(400.0, 5.999), Some(ResizeDirection::North));
        assert_eq!(dir(400.0, 594.0), Some(ResizeDirection::South), "含 h−6");
    }

    /// 角落 8×8 优先斜向: (7,7) 在两条带内但属角落区 → NW; (8,8) 出角出带 → 内部;
    /// (7,300) 在角落**列**宽内但不在角行、又出边条带 (x≥6) → 内部 (None);
    /// y 侧边界: 北角开区间 (y=8 出角), 南角闭区间 (y=h−8 仍属角) —— review N3。
    #[test]
    fn corner_wins_over_bands() {
        assert_eq!(dir(7.0, 7.0), Some(ResizeDirection::NorthWest));
        assert_eq!(dir(5.0, 300.0), Some(ResizeDirection::West), "非角边条带");
        assert_eq!(dir(7.0, 300.0), None, "角列宽外的中部是内部");
        assert_eq!(dir(8.0, 8.0), None, "8 出角且出条带 → 内部");
        assert_eq!(
            dir(5.0, 8.0),
            Some(ResizeDirection::West),
            "y=8 出北角 (开区)"
        );
        assert_eq!(
            dir(5.0, 592.0),
            Some(ResizeDirection::SouthWest),
            "y=h−8 仍在南角 (闭区)"
        );
    }

    /// review N2: 配置默认 false —— 存量产品 (pomodoro 等) 的边缘拖拽零开启,
    /// 这是「默认零回归」承诺的机器锚。
    #[test]
    fn window_config_defaults_edge_resize_off() {
        assert!(
            !crate::window::WindowConfig::default().edge_resize,
            "edge_resize 默认必须 false"
        );
    }

    /// 门禁: 未开启 / 最大化 / 窗口外 / 零尺寸 → None。
    #[test]
    fn gates_return_none() {
        let p = Point::new(2.0, 2.0);
        assert_eq!(
            edge_direction(p, 800.0, 600.0, false, false),
            None,
            "未开启"
        );
        assert_eq!(edge_direction(p, 800.0, 600.0, true, true), None, "最大化");
        assert_eq!(dir(-1.0, 300.0), None, "窗口外 (西)");
        assert_eq!(dir(800.0, 300.0), None, "窗口外 (东, 半开)");
        assert_eq!(edge_direction(p, 0.0, 600.0, false, true), None, "零尺寸");
    }

    /// 极小窗口不 panic, 方向允许退化。
    #[test]
    fn tiny_windows_do_not_panic() {
        for (w, h) in [(10.0f32, 10.0f32), (3.0, 3.0), (1.0, 1.0)] {
            for x in [0.0, 0.5, w / 2.0, w - 0.5] {
                for y in [0.0, 0.5, h / 2.0, h - 0.5] {
                    let _ = edge_direction(Point::new(x, y), w, h, false, true);
                }
            }
        }
    }
}
