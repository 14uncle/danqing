# Spec: 矢量图标集与 Icon 组件 — V1

Status: **superseded by `SPEC-iconpark-2026-12-08.md`**（2026-12-08；手绘 `paint_icon` 后端已删除，图标改为 IconPark outline 掩码。本 spec 的 `Icon` API / `Theme::icon_size` / `IconKind::ALL` / 测试骨架仍有效。）
所属能力地图：`docs/specs/capability-map.md` → module `icon-set`
依据：用户 2026-12-08「danqing UI 界面太素了」+ 裁决「按钮/Tabs 导航支持 icon+文字」「图标手绘矢量扩充」
纪律：本 spec 批准后走 plan → build → review → code-simplify；本 spec 只覆盖 `icon-set`，不触碰按钮 / Tabs / 阴影 / 状态等其它模块。

> **2026-12-08 后端修订**：图标改为 IconPark outline 64×64 A8 掩码 + `TextBatch::push_icon`；手绘几何 match 已删除。下文关于手绘几何 / `paint_icon` / 25 种清单的段落作废，`Icon` API / 主题 token / `ALL` / 测试骨架保留。见 `SPEC-iconpark-2026-12-08.md`。

## 0. 先说假设（不认可请直接纠正）

1. **图标仍是手绘矢量**：只用 `push_rect` / `push_rounded_rect` / `push_rounded_border` / `push_diagonal`，不引入 SVG、图标字体或位图资产。
2. **现有 7 种保留语义，允许视觉优化**：`Copy` / `Retry` / `More` / `Send` / `Stop` / `Edit` / `Check` 的语义与 API 不变；几何可在本线内复核优化（用户 2026-12-08：「必要的话，现有图形也可优化，不够好看」），当前工作区未提交的线径微调作为起点，最终以 showcase 实机观感和用户确认为准。
3. **新增独立 `Icon` 组件**：`IconKind` + `paint_icon` 是绘制层；`Icon` 是能进 `Row` / `Button` 的叶子组件。两者都经 `widget/mod.rs` 导出（与 `Button` 同层，产品按 `danqing::widget::{Icon, IconKind}` 使用）。
4. **默认尺寸走主题 token**：`Theme::icon_size()` 默认 16px；`Icon::themed` 与 `IconButton::themed` 共用。
5. **默认颜色**：`Icon::themed` 取 `theme.text_secondary()`；`Icon::new` 取 `LightTheme.text_secondary()`，与框架既有 `new` = 浅色主题的约定一致。
6. **不新增依赖、不新增资源文件**。
7. **不碰 `RectInstance` 布局**；任何图标都不得依赖 `RectInstance.rotation`（该路径实测躺平）。

## Objective

把 danqing 的图标能力从「7 种、只能塞进固定方形 `IconButton`」升级为「约 25 种通用图标 + 可组合 `Icon` 组件」，让按钮、Tabs 导航、空状态、分段控件、上下文菜单都能做 icon+文字，而不引入字体 / 图片依赖。

**用户**：danqing 框架的所有产品（围炉是首个目标使用方）。
**成功观**：`Row` 里能并排 `Icon` + `Text`；25 种图标在 12–32px 都清晰且不越界；新增一种图标只改 `icon.rs` 一处；零外部资源。

## Tech Stack

- Rust stable（Windows gnu 工具链），danqing 纯逻辑 widget 层。
- 复用 `RectBatch` 与 `push_diagonal`（`crate::widget::push_diagonal`）。
- 不新增 crate 依赖。

## Commands

```bash
cargo fmt
cargo clippy -- -D warnings
cargo test --lib --tests
cargo run --example danqing-showcase
```

提交前三件套：`cargo fmt` + `cargo clippy -- -D warnings` + `cargo test --lib --tests` 全绿。

## Project Structure

```
src/widget/base/icon.rs     # IconKind 变体 + paint_icon + Icon 组件 + 单元测试
src/theme.rs                # 新增 Theme::icon_size() 默认 token
src/widget/base/mod.rs      # re-export Icon
src/widget/mod.rs           # re-export Icon（与 Button 同层）
examples/showcase.rs        # 新增图标集演示卡（必须）
```

测试写在 `icon.rs` 的 `#[cfg(test)]`；不新建集成测试文件（纯几何，无需 GPU）。

## API 契约

```rust
//! @author 十四叔
//! @date 2026/12/08

/// 图标种类。新增时在 paint_icon 补一支，并把变体加进 ALL。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IconKind {
    // 既有 7 种（几何不变）
    Copy, Retry, More, Send, Stop, Edit, Check,
    // 新增 18 种
    Search, Plus, Close,
    ArrowLeft, ArrowRight, ArrowUp, ArrowDown, ChevronDown,
    Folder, File, Settings, Calendar, Trash, Link,
    Warning, Info, Chat, List,
}

impl IconKind {
    /// 全部变体（测试、图标选择器、showcase 用）。
    pub const ALL: [IconKind; 25];
}

/// 在给定方形区域内居中绘制图标（既有函数，扩展 match）。
pub fn paint_icon(rects: &mut RectBatch, kind: IconKind, area: Rect, color: Color);

/// 可组合的矢量图标叶子组件。
pub struct Icon { /* kind, kind_binding, color, color_binding, size, area */ }

impl Icon {
    /// 默认 16px + LightTheme.text_secondary()。
    pub fn new(kind: IconKind) -> Self;
    /// 尺寸取 theme.icon_size()，颜色取 theme.text_secondary()。
    pub fn themed(theme: &impl Theme, kind: IconKind) -> Self;
    /// 边长（正方形，逻辑像素）。
    pub fn size(self, size: f32) -> Self;
    /// 静态颜色。
    pub fn color(self, color: Color) -> Self;
    /// 每帧从应用状态读取颜色。
    pub fn bind_color<S: 'static>(self, f: impl Fn(&S) -> Color + 'static) -> Self;
    /// 每帧从应用状态读取图标种类（如 发送 ⇄ 停止）。
    pub fn bind_kind<S: 'static>(self, f: impl Fn(&S) -> IconKind + 'static) -> Self;
}

impl Widget for Icon {
    // layout: constraints.constrain(Size::new(size, size))
    // paint:  在 area 内居中调用 paint_icon
    // event:  Ignored（叶子，不交互）
    // hit_area: None
}
```

`Theme` 新增（带默认实现，非破坏性）：

```rust
/// 图标默认边长（逻辑像素）。默认 16。
fn icon_size(&self) -> f32 { 16.0 }
```

## 图标清单（25 种）

既有 7 种保留语义，几何允许优化（复核任务见 T4）：

| # | Kind | 语义 |
|---|---|---|
| 1 | `Copy` | 复制 |
| 2 | `Retry` | 重试 |
| 3 | `More` | 更多（横向三点） |
| 4 | `Send` | 发送 |
| 5 | `Stop` | 停止 |
| 6 | `Edit` | 编辑 |
| 7 | `Check` | 完成 |

新增 18 种（全部用统一线径基线 `(s * 0.08).max(1.4)`，除非另注）：

| # | Kind | 语义 | 画法要点 |
|---|---|---|---|
| 8 | `Search` | 搜索 | 圆环（`push_rounded_border` 半径取半）+ 右下 45° 手柄短斜杆 |
| 9 | `Plus` | 添加 | 一横一竖两根圆头短杆，长 0.62s |
| 10 | `Close` | 关闭 | 两条交叉斜杆（X），长 0.50s |
| 11 | `ArrowLeft` | 左箭头 / 返回 | 横杆 + 左端两根 45° 箭头短杆 |
| 12 | `ArrowRight` | 右箭头 / 前进 | 上述镜像 |
| 13 | `ArrowUp` | 上箭头 | 竖杆 + 上端两根箭头短杆 |
| 14 | `ArrowDown` | 下箭头 | 竖杆 + 下端两根箭头短杆 |
| 15 | `ChevronDown` | 展开 / 下拉 | 两根短斜杆拼成浅 V（无杆） |
| 16 | `Folder` | 文件夹 | 后层小圆角矩形（标签页）+ 前层圆角描边矩形 |
| 17 | `File` | 文件 | 圆角描边页 + 右上折角两短斜杆 + 两条短横线（内容） |
| 18 | `Settings` | 设置 | 三条横线 + 三个错位方形旋钮（滑杆范式，不画齿轮） |
| 19 | `Calendar` | 日历 / 复盘 | 圆角描边框 + 顶部横条 + 两个小方点 |
| 20 | `Trash` | 删除 | 盖沿横杆 + 提手 + 桶身描边 + 两条竖向槽 |
| 21 | `Link` | 链接 | 两个圆角描边环斜向交叠 + 一段连接斜杆（链条） |
| 22 | `Warning` | 警告 | 三条斜杆拼三角描边 + 竖杆与点组成感叹号 |
| 23 | `Info` | 信息 | 圆环 + 上方点 + 下方竖杆（i） |
| 24 | `Chat` | 陪谈 / 对话 | 圆角气泡矩形 + 左下两条短斜杆拼尾巴 |
| 25 | `List` | 台账 / 列表 | 三行「圆点 + 横杆」 |

**几何基线**：所有图形外缘控制在 `0.46s` 半径内（留抗锯齿余量）；线径统一，圆角统一；小尺寸不糊、大尺寸不散。

## Code Style

- 文件头 `//! @author 十四叔` + `//! @date 2026/12/08`。
- 公开类型 / 函数写中文文档注释；内部实现英文命名。
- 颜色只从调用方传入或主题 token 取，不在图标里写死颜色。
- 示例：

```rust
/// 搜索图标：圆环 + 右下斜手柄。
IconKind::Search => {
    let ring = s * 0.52;
    let thickness = (s * 0.08).max(1.4);
    rects.push_rounded_border(
        Rect::from_xywh(cx - ring * 0.5, cy - ring * 0.5, ring, ring),
        color,
        ring * 0.5,
        thickness,
    );
    push_diagonal(rects, /* ... */, thickness, color);
}
```

## Testing Strategy

单元测试（`icon.rs`）：

1. **变体完备**：`IconKind::ALL` 长度 25，且每个变体都在 `paint_icon` 下至少产出一个图元。
2. **不越界**：25 种 × 尺寸 {12, 16, 24, 32}，所有图元矩形落在图标方形内（容差 0.75px）。
3. **颜色不串**：传入颜色后，批次里所有图元颜色均等于该颜色（线性空间比较，复用 `LinearRgba`）。
4. **尺寸退化**：`paint_icon` 传入 0 或负尺寸不产出图元。
5. **Icon 布局**：loose 约束返回精确 `size × size`；tight 约束下被夹取不溢出。
6. **主题默认**：`Icon::themed` 颜色 = `theme.text_secondary()`、尺寸 = `theme.icon_size()`。
7. **绑定**：`bind_color` / `bind_kind` 在 `sync` 后生效。
8. **现有回归**：`icon_button.rs` 的「每种图标都画得出」测试改为遍历 `IconKind::ALL`，不再手写 7 项。

人工验证：

- `cargo run --example danqing-showcase` 新增「图标集」演示卡：25 种图标按 16px 与 24px 两行铺开，并附一个 `Row(Icon + Text)` 的按钮示例。

## Boundaries

- **Always（必须）**：
  - 只用矩形 / 圆角 / 对角点队列原语；不依赖 rotation；
  - 新增 kind 必须同时进 `IconKind::ALL` 与 showcase；
  - 提交前三件套全绿；中文文档注释。
- **Ask first（先问）**：
  - 新增依赖、图标字体、SVG / 位图资产；
  - 修改既有 7 种图标的语义（几何优化属于本线范围，但需 showcase 实机确认）；
  - 改 `RectInstance` 布局或 `RectBatch` 公共 API；
  - 给 `IconKind` 加 `#[non_exhaustive]`（会影响下游 match）。
- **Never（永不做）**：
  - 图标字体 / 字形依赖 / 外部图片；
  - 用 `RectInstance.rotation` 画斜线；
  - 在图标内部写死主题色。

## Success Criteria（可测）

1. `IconKind::ALL` 恰好 25 项，覆盖本 spec 清单。
2. 25 种 × 4 种尺寸：每种至少画出一个图元，且全部不越界。
3. `Icon` 能放进 `Row` 与 `Text` 并排；loose 约束下尺寸精确。
4. `Icon::themed` 使用 `theme.icon_size()` 与 `text_secondary()`。
5. 零新增依赖、零新增资源文件、零字体依赖。
6. showcase 有图标集演示卡，肉眼可见 12/16/24px 观感。
7. 既有 7 种完成视觉复核；必要项已优化，观感不低于当前工作区版本，且与新增 18 种线径/圆角风格统一（用户确认）。
8. `cargo fmt` + `cargo clippy -- -D warnings` + `cargo test --lib --tests` 全绿。

## Out of Scope（Deferred）

- 围炉等产品实际替换导航 / 按钮图标（后续 adoption delta）。
- 加载 / 旋转图标（归 `interaction-states` 模块）。
- 多色图标、双色 / 填充模式、SVG、图标字体。
- 通用 Menu / Dropdown 选项图标 / 右键菜单（分别归 `context-menu` 等模块）。
- 25 种之外的图标（按需追加，追加成本 = 一个 match 分支 + ALL + 测试）。
- 主题里的图标尺寸多档 token（v1 只有一个 `icon_size` 默认值）。

## Open Questions

- **Q1 清单**：25 种是否合适？可删（如 `Link` / `List`）或补（如 `Pause` / `Sun` / `Moon`），请在批准时一并裁决。
- **Q2 命名**：`Link` 当前语义是「链条」，若更想要「外链箭头」请改名 `ExternalLink`，语义与画法一起调。
- **Q3 默认尺寸**：`Theme::icon_size()` 默认 16px（与 Tabs 现有 `icon_size` 默认一致）；如需 18px 请现在说。
