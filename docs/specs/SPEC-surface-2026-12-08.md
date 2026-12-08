# Spec: surface 阴影绘制原语（多层伪模糊）— V1

Status: **implemented**（2026-12-08 用户 `go` 批准；`RectBatch::push_soft_shadow` 8 层伪模糊 + Dropdown 弹层接入已落地；6 个新测试，932→938 lib 全绿；showcase 三档演示卡已上；未提交）
所属能力地图：`docs/specs/capability-map.md` → module `surface`
依赖：无（只用现有 `RectBatch` / `Theme::shadow_sm|md|lg`）
纪律：本 spec 只覆盖阴影原语与弹层接入；不动 `RectInstance` 结构、不改任何主题的 `shadow_*` 取值；卡片按需接入留给后续模块。

## 0. 先说假设（不认可请直接纠正）

1. **零新 shader、零新实例类型**：多层伪模糊 = 同一张圆角矩形实例铺 N 层（默认 8 层），外层更大更淡、内层更小更实，叠出近似高斯晕；不改 `RectInstance` 布局与管线。
2. **原语放在 `RectBatch`**：`push_soft_shadow(rect, radius, offset, blur, color)`；参数是纯几何/颜色，`render` 不依赖 `theme`（保持现有依赖方向）。
3. **主题 token 原样使用**：调用方传 `theme.shadow_sm()/md()/lg()` 的 offset / blur / color；本 spec 不动 token 值。
4. **首个消费者 = Dropdown 弹层**：`paint_popup` 在打底之前铺 `shadow_md`；`Shadow` 纳入 `DropdownColors`，`bind_theme` 每帧跟随主题。
5. **卡片 / 浮卡 V1 不自动加阴影**：showcase 的 `card()` 保持无阴影（视觉变化太大且各产品观感不同）；产品需要时自行调原语或在后续模块接入 `empty-state` / `context-menu`。
6. **Overlay 内容卡 V1 不接**：`Overlay` 不知道内容卡的矩形与圆角（内容是不透明子组件），硬接会画错轮廓；留 Deferred。
7. **阴影画在实体之前、同一渲染层内**：不改层号，不引入新 `push_layer` 配对。

## Objective

把 `Theme` 里已有但从未被绘制的 `shadow_sm / shadow_md / shadow_lg` token 变成可用的绘制能力：弹层 / 浮卡 / 右键菜单有层次感，不再是「平贴一张纸」。

**用户**：danqing 框架使用者；最终用户看到下拉弹层悬浮于页面之上，有柔和投影。
**成功观**：`rects.push_soft_shadow(rect, radius, s.offset, s.blur_radius, s.color)` 一行得到柔和阴影；Dropdown 弹层打开即可见；三档 token 视觉可分。

## Current Behavior

- `Theme` 定义 `shadow_sm / shadow_md / shadow_lg`（offset + blur + color），但**全仓没有一处绘制阴影** —— token 是死值。
- 弹层（Dropdown popup）、浮层（Overlay）都是平贴矩形 + 边框，无投影。
- `RectBatch` 只有 `push_rect / push_rounded_rect / push_dashed_border / push_rounded_border` 等实边绘制，没有柔和扩散能力。

## New Behavior

### 1. 原语（`src/render/rect.rs`）

```rust
/// 伪模糊阴影层数（多层圆角矩形叠加近似高斯晕）。
pub(crate) const SOFT_SHADOW_LAYERS: u32 = 8;

impl RectBatch {
    /// 在 `rect + radius` 的实体轮廓外铺多层递减 alpha 的圆角矩形。
    ///
    /// 每层：外扩 `blur * t`、圆角 `radius + blur * t`、alpha `color.a * (1-t) * w`，
    /// `t ∈ [0,1]`，由外到内绘制（外层先画）。整体平移 `offset`。
    /// `blur <= 0` 时只画一层（硬投影）。
    pub fn push_soft_shadow(
        &mut self,
        rect: Rect,
        radius: f32,
        offset: Point,
        blur: f32,
        color: Color,
    );
}
```

- 层数常量留在 `rect.rs`；调参（权重 `w`）以实现期实机观感为准，spec 只锁结构不锁常数。
- rect 外扩用现有 `Rect::inset(-spread)`；圆角同步加 `spread`。
- 不 `push_layer`：阴影与实体同层，靠绘制顺序（阴影先、实体后）。

### 2. Dropdown 弹层接入（`src/widget/form/dropdown.rs`）

- `DropdownColors` 增加 `shadow: Shadow`（`from_theme` 取 `theme.shadow_md()`）。
- `paint_popup`：在打底色之前
  `rects.push_soft_shadow(area, self.radius, shadow.offset, shadow.blur_radius, shadow.color)`。
- `bind_theme` 照旧整包刷新（`Shadow` 随包流动）。

### 3. showcase

- 基础页新增「阴影 surface（shadow_sm / md / lg）」卡：三块浮卡剖面并排，各自铺对应 token 的阴影（radius 与卡片一致），肉眼可分档。
- 表单页 Dropdown 演示弹层自动带阴影（无需改演示代码）。

### 4. 不变量

- `RectInstance` 结构、shader、管线零改动；不新增 draw call 类型。
- 无阴影调用方（所有既有代码）绘制结果逐像素不变。
- 阴影不影响布局 / 命中 / 事件。

## Commands

```bash
cargo fmt
cargo clippy -- -D warnings
cargo test --lib --tests
cargo run --example danqing-showcase
```

## Project Structure

```
src/render/rect.rs              # push_soft_shadow + 层数常量 + 单测
src/widget/form/dropdown.rs     # DropdownColors.shadow + paint_popup 接入
examples/showcase.rs            # 「阴影 surface」演示卡
```

## Code Style

```rust
// 产品侧目标写法（弹层绘制前）：
let s = theme.shadow_md();
rects.push_soft_shadow(area, radius, s.offset, s.blur_radius, s.color);
rects.push_rect(area, bg, radius);
```

- 原语中文文档注释说明「伪模糊」与层数语义；内部实现英文命名。
- 不写死颜色；offset / blur / color 全部来自 `Theme`。

## Testing Strategy

`src/render/rect.rs` 单元测试：

- `soft_shadow_emits_one_rect_per_layer`：blur > 0 时矩形实例数 == `SOFT_SHADOW_LAYERS`。
- `soft_shadow_layers_expand_and_fade_outward`：从内到外尺寸单调不减、alpha 单调不增（按绘制顺序断言）。
- `soft_shadow_is_offset`：每层 origin 与实体 origin 的差 ≈ token offset（外扩量对称，x 差 = offset.x）。
- `soft_shadow_zero_blur_draws_single_hard_layer`：blur == 0 → 1 层。
- `soft_shadow_respects_layer_depth`：`push_layer` 前后调用落入不同层号（既有层测试同款断言）。

`src/widget/form/dropdown.rs` 测试：

- `popup_paints_shadow_beneath_base`：展开后 paint_popup，前 `SOFT_SHADOW_LAYERS` 个矩形是阴影（外扩且有 alpha），随后才是满面积的打底层。

人工验证：
- showcase「阴影 surface」卡三档可分；Dropdown 弹层实机有柔和投影，暗色主题同样成立。

## Success Criteria（可测）

1. `RectBatch::push_soft_shadow` 存在，按层数铺圆角矩形，blur==0 退单层。
2. 阴影层自内向外尺寸递增 / alpha 递减，整体按 offset 平移。
3. 阴影不改变层号语义、不影响布局与命中（回归测试）。
4. Dropdown 弹层绘制顺序：阴影 → 打底 → 表面 → 边框。
5. showcase 三档阴影卡 + Dropdown 实机弹层；肉眼可分。
6. `cargo fmt --check` + `cargo clippy -- -D warnings` + `cargo test --lib --tests` 全绿。

## Boundaries

- **Always**：
  - 阴影先于实体绘制、同层；
  - 参数全部来自 `Theme` token；
  - 无阴影路径零变化；
  - 新能力有测试 + showcase 演示。
- **Ask first**：
  - 改 `shadow_*` token 取值或新增档位；
  - 给所有 `card()` 自动加阴影；
  - 把阴影扩到 `Overlay` / `TitleBar` / 其它组件；
  - 用真实高斯（新 shader / 后处理）。
- **Never**：
  - 为阴影新增渲染管线或实例类型；
  - 阴影 `push_layer` 打乱既有层语义；
  - 硬编码 offset / blur / 颜色；
  - 只做视觉不做结构测试。

## Out of Scope（Deferred）

- 真实高斯模糊（shader / 两趟后处理）。
- `card()` / 通用卡片自动阴影。
- `Overlay` 内容卡阴影（需要内容暴露矩形 + 圆角，另立契约）。
- `TitleBar` / Tooltip / 侧栏浮层的阴影接入。
- `context-menu` / `empty-state` 的阴影接线（各自模块消费本原语）。
- 阴影性能优化（实例合批 / 缓存）；8 层/次对小弹层可忽略。
- 暗色主题阴影重校准（当前 token 对暗底观感实机确认）。

## Open Questions

- **Q1 层数**：8 层（推荐；性能与质感折中）还是 6 / 10？
- **Q2 权重公式**：alpha ∝ `(1-t)` 线性（推荐，实现简单）还是 `(1-t)²`（外侧更淡）？
- **Q3 首个消费者**：仅 Dropdown（推荐）还是同时给 showcase `card()` 可选阴影开关？
- **Q4 原语位置**：`RectBatch` 方法（推荐，与 `push_rect` 同族）还是独立 `widget/surface.rs` helper？
