# Spec: 交互状态（禁用 / 加载）— V1

Status: **approved**（2026-12-08 用户「go」；Q1–Q4 按推荐值定案：脉冲 `IconKind::Loading` / Button 背景遮罩 @0.55 / Tabs `u64` mask / Button loading 颜色默认白可覆盖；批准后走 plan → build）
所属能力地图：`docs/specs/capability-map.md` → module `interaction-states`
依据：能力地图批准（2026-12-08）+ 用户选择本模块；农场「交互反馈硬规则」——可交互元素必须有可见反馈，disabled / loading 是当前缺口。
纪律：本 spec 只覆盖 `interaction-states` 模块；不扩到表单控件 / 未建控件。

## 0. 先说假设（不认可请直接纠正）

1. **范围 = 已有控件**：`Button` / `IconButton` 支持 disabled + loading；`Tabs` 支持禁用页签（不加载）。`SegmentedControl` / `ContextMenu` 尚未建，留给各自模块消费本契约。
2. **加载视觉 = 脉冲 Loading 图标**：复用 `IconKind::Loading` 掩码，经 `TextBatch::push_icon` 绘制，alpha 按 `ctx.elapsed` 在 0.35–1.0 间呼吸（周期 1.2s）；不做旋转弧、不做额外动画系统。
3. **禁用视觉 = 整体压淡**：`Button` 在内容上盖一层页面背景色半透明遮罩（alpha 0.55）；`IconButton` / `Tabs` 直接把前景色乘 0.45，不额外盖遮罩。
4. **状态语义**：disabled 与 loading 都**拦截输入、跳过焦点**（`focusable() == false`）；loading 是「不可交互 + 正在处理」，disabled 是「不可交互 + 不可用」；两者同时为真时 disabled 胜出（不画脉冲）。
5. **宽度稳定**：loading 时仍按原内容测量布局，只是不画内容、改画居中 Loading 图标——按钮不得因 loading 变宽/变窄。
6. **颜色走 token**：禁用 alpha / 遮罩 alpha / 脉冲周期是 `widget/state.rs` 里的语义常量；颜色取 `Theme`（`background` / `text_secondary`），不写死色值。
7. **Adaptive 模式不额外接线**：OnDemand / Continuous 每帧 `animate` 推进脉冲；Adaptive 降帧时脉冲可能变慢，v1 接受，后续按需加 animation-request。

## Objective

给 danqing 的交互控件一套**统一的禁用 / 加载契约**：状态怎么声明、输入怎么拦、焦点怎么跳、视觉怎么画。产品只接线状态，不各写一套禁用色和加载动画；未建控件（分段控件、右键菜单）后续直接复用同一契约。

**用户**：danqing 框架的使用者（围炉等）；最终用户看到「不可点」和「正在处理」的明确反馈。
**成功观**：给任意 `Button` / `IconButton` 加 `.disabled(true)` 或 `.loading(true)`，行为与视觉一致；`Tabs` 禁用页签点了不切；showcase 一眼能看出四种状态。

## Current Behavior

- `Button` / `IconButton` 有 hover / pressed / focus；**没有** disabled / loading。
- `Tabs` 有 active / hover / 点击切换；**没有**禁用页签。
- 农场交互反馈硬规则要求可交互元素至少有 hover / pressed / focus / disabled / loading 之一；当前缺 disabled / loading。
- 框架没有共享的禁用色 / 加载脉冲辅助；若各控件各写一套，必然漂移。

## New Behavior

### 1. 共享辅助 `src/widget/state.rs`

```rust
//! @author 十四叔
//! @date 2026/12/08

/// 禁用前景 alpha 乘数。
pub(crate) const DISABLED_ALPHA: f32 = 0.45;
/// 禁用整体遮罩 alpha。
pub(crate) const DISABLED_SCRIM_ALPHA: f32 = 0.55;
/// 加载脉冲周期（秒）。
pub(crate) const LOADING_PERIOD: f32 = 1.2;
/// 加载脉冲最低 alpha。
pub(crate) const LOADING_MIN_ALPHA: f32 = 0.35;

/// 前景色乘禁用 alpha。
pub(crate) fn disabled_color(base: Color) -> Color;

/// 加载脉冲 alpha（0.35..=1.0，1.2s 正弦）。
pub(crate) fn loading_alpha(elapsed: Duration) -> f32;

/// 在矩形中心绘制脉冲 Loading 图标（复用 IconKind::Loading 掩码）。
pub(crate) fn paint_loading(
    rects: &mut RectBatch,
    texts: &mut TextBatch,
    area: Rect,
    px: f32,
    color: Color,
    alpha: f32,
);
```

- `paint_loading` 用 `IconKind::Loading.id()/mask()` + `TextBatch::push_icon`；`color.a * alpha` 作为 tint。
- `src/widget/base/mod.rs` 补 `pub(crate) use icon::MASK_SIZE;`，供 `state.rs` 使用。

### 2. `Button`（`src/widget/base/button.rs`）

新增 API：

```rust
pub fn disabled(self, disabled: bool) -> Self;
pub fn loading(self, loading: bool) -> Self;
pub fn bind_disabled<S: 'static>(self, f: impl Fn(&S) -> bool + 'static) -> Self;
pub fn bind_loading<S: 'static>(self, f: impl Fn(&S) -> bool + 'static) -> Self;
pub fn disabled_scrim(self, color: Color) -> Self;       // 默认 themed 取 theme.background()@0.55
pub fn bind_disabled_scrim<S: 'static>(self, f: impl Fn(&S) -> Color + 'static) -> Self;
pub fn loading_color(self, color: Color) -> Self;         // 默认 Color::WHITE
```

行为：
- `sync`：读 binding；`disabled || loading` 时清 `hovered` / `pressed` / `focused`。
- `focusable()`：`!disabled && !loading`；焦点管理器重建时自动丢焦（`is_valid_path` 读 `focusable()`）。
- `event`：blocked 时指针落在控件内 → `Consumed` 但不产消息；键盘 / FocusIn → `Ignored`；FocusOut → 清状态并 `Consumed`。
- `animate`：`loading && !disabled` 时更新 `loading_alpha = state::loading_alpha(ctx.elapsed)`，再转发子组件。
- `paint`：
  - 正常：底色 + 焦点环 + 子组件（现状）。
  - disabled：底色 → 子组件 → 盖 `disabled_scrim`（页面背景半透明），不画焦点环。
  - loading：底色 → **不画子组件** → 居中画 `state::paint_loading`（尺寸 = `theme.icon_size()`，颜色 = `loading_color`，alpha = 脉冲），不画焦点环。
- 布局不因 loading 改变：`layout` 仍测量子组件，宽度稳定。

### 3. `IconButton`（`src/widget/base/icon_button.rs`）

API 同 `Button`（`disabled` / `loading` / `bind_*`），颜色直接用现有 `icon_color`：
- disabled：不画 hover 底色 / 焦点环；图标用 `state::disabled_color(self.icon_color)`；清 `hovered` / `pressed` / `focused`。
- loading：底色照常；图标换成 `state::paint_loading`（尺寸 = 原图标边长，颜色 = `icon_color`，alpha = 脉冲）。
- `focusable()` / `event` 语义同 `Button`；`animate` 推进脉冲。

### 4. `Tabs`（`src/widget/view/tabs.rs`）

新增 API：

```rust
pub fn disabled_tab(self, index: usize) -> Self;                 // 置位
pub fn bind_disabled_mask<S: 'static>(self, f: impl Fn(&S) -> u64 + 'static) -> Self;
```

- `disabled_mask: u64`（最多 64 个页签；超出部分忽略并文档注明）。
- `TabColors` 增加 `disabled`（= `state::disabled_color(theme.text_secondary())`）。
- `sync` 读 binding。
- `paint`：禁用页签文字用 `color_disabled`；不画 hover 底色 / hover 文字色；active 指示线不受影响（产品不应把 active 设成禁用页签，但设了也保留指示）。
- `event`：点击禁用页签 → `Consumed`，不切 active、不发消息；hover 禁用页签不进入 hover 态。
- 无 loading（页签不做异步）。

### 5. 不变量

- blocked（disabled / loading）控件**永不**产出应用消息。
- blocked 控件**永不**进入焦点链；若状态切换时正持焦，`FocusManager::rebuild` 会丢焦并派发 `FocusOut`。
- loading 控件宽度 / 高度与正常态一致（布局仍测原内容）。
- disabled / loading 不改变控件在布局中的尺寸。

## Commands

```bash
cargo fmt
cargo clippy -- -D warnings
cargo test --lib --tests
cargo run --example danqing-showcase
```

## Project Structure

```
src/widget/state.rs                 # 共享常量/禁用色/脉冲/加载图标绘制
src/widget/base/button.rs           # disabled/loading 字段、绑定、事件、绘制
src/widget/base/icon_button.rs      # 同上
src/widget/view/tabs.rs             # 禁用页签 mask、颜色、点击拦截
src/widget/base/mod.rs              # 导出 MASK_SIZE
src/widget/mod.rs                   # 声明 state 模块
examples/showcase.rs                # 新增「交互状态」演示卡
```

## Code Style

- 新增文件头 `//! @author 十四叔` + `//! @date 2026/12/08`。
- 公开 API 中文文档注释；内部实现英文命名。
- 颜色只从 `Theme` / `state` 常量取，不写死色值。
- 示例：

```rust
fn paint(&self, area: Rect, rects: &mut RectBatch, texts: &mut TextBatch) {
    rects.push_rect(area, self.effective_color(), self.radius);
    if self.disabled {
        self.paint_child(area, rects, texts);
        rects.push_rect(area, self.disabled_scrim, self.radius);
        return;
    }
    if self.loading {
        state::paint_loading(
            rects, texts, area, self.loading_icon_size,
            self.loading_color, self.loading_alpha,
        );
        return;
    }
    // ...正常：焦点环 + 子组件
}
```

## Testing Strategy

单元测试（各控件模块内）：

- **Button**
  - `disabled_blocks_click_and_key`：点击 / Enter / Space 不产消息。
  - `disabled_is_not_focusable`：`focusable() == false`；FocusIn 不置 focused。
  - `disabled_paints_scrim`：paint 后 RectBatch 含遮罩矩形（颜色 = themed scrim）。
  - `loading_blocks_click_and_key` / `loading_is_not_focusable`。
  - `loading_paints_loading_icon`：paint 后 TextBatch 有 1 个实例，RectBatch 无子组件文本。
  - `loading_keeps_layout_size`：正常 / loading 两次 layout 同尺寸。
  - `bind_disabled_follows_state` / `bind_loading_follows_state`。
- **IconButton**
  - `disabled_blocks_click` / `disabled_is_not_focusable` / `disabled_icon_is_muted`。
  - `loading_paints_loading_icon` / `loading_keeps_layout_size`。
- **Tabs**
  - `disabled_tab_click_does_not_change_active`。
  - `disabled_tab_does_not_enter_hover`。
  - `bind_disabled_mask_follows_state`。
- **state**
  - `loading_alpha_stays_in_range_and_periodic`（0.35..=1.0，1.2s 回到同值）。
  - `disabled_color_multiplies_alpha`。

人工验证：
- showcase 新增「交互状态」卡片：正常 / disabled / loading 的 Button、IconButton，以及一个禁用页签的 Tabs；肉眼确认反馈可见、宽度不跳。

## Success Criteria（可测）

1. `Button` / `IconButton` 的 `.disabled(true)` / `.loading(true)` 及 `bind_*` 生效。
2. disabled / loading 控件不产消息、不进入焦点链；持焦时切状态会丢焦。
3. loading 保持布局尺寸不变，并显示脉冲 Loading 图标；disabled 显示压淡视觉。
4. `Tabs` 禁用页签点击不切换、不 hover、文字压淡；active 指示不受影响。
5. disabled / loading 下 hover / pressed / focus 视觉全部抑制。
6. 共享 `state.rs` 被 Button / IconButton / Tabs 复用；无重复的禁用 alpha / 脉冲实现。
7. showcase 有交互状态演示卡，四种状态肉眼可辨。
8. `cargo fmt --check` + `cargo clippy -- -D warnings` + `cargo test --lib --tests` 全绿。

## Boundaries

- **Always**：
  - blocked 控件不产消息、不进焦点链；
  - loading 布局稳定；
  - 颜色走 `Theme` / `state` 常量；
  - 新增状态必须有测试与 showcase 演示。
- **Ask first**：
  - 把 disabled/loading 扩到表单控件（TextInput / Checkbox / Switch / Dropdown）；
  - 改 `Button` / `IconButton` 现有默认颜色；
  - 为 Adaptive 帧率加 animation-request；
  - 改 `IconKind::Loading` 的语义 / 图标。
- **Never**：
  - disabled / loading 仍产出点击或键盘消息；
  - loading 时仍允许输入；
  - 写死色值 / 复制一套禁用色；
  - 只做逻辑不做可见反馈。

## Out of Scope（Deferred）

- 表单控件的 disabled / loading。
- `SegmentedControl` / `ContextMenu` / `EmptyState` 的状态接线（后续模块消费本契约）。
- 屏幕阅读器 / ARIA / 平台无障碍层。
- Adaptive 模式的加载脉冲帧率保障。
- 按钮 icon+文字（`button` 模块）。
- Tabs 导航 icon+文字（`tabs` 模块）。
- 旋转弧 / 多段 spinner / 进度百分比。

## Open Questions

- **Q1 加载视觉**：脉冲 `IconKind::Loading`（推荐）是否可接受？还是想要旋转弧 / 三点脉冲？→ ✅ 脉冲 `Loading` 图标。
- **Q2 Button 禁用遮罩**：页面背景 @0.55（推荐）是否合适？还是用 `surface_variant` 铺底？→ ✅ 页面背景 @0.55。
- **Q3 Tabs 禁用声明**：`u64` mask + `bind_disabled_mask`（推荐）是否够用？还是每页签闭包？→ ✅ `u64` mask。
- **Q4 loading 颜色**：`Button` 默认白、产品可 `.loading_color` 覆盖（推荐）是否够？还是要自动按底色对比度选黑/白？→ ✅ 默认白 + `.loading_color` 覆盖。
