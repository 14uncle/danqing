# Spec: Button icon+文字（一等 API）— V1

Status: **implemented**（2026-12-08 用户 `go` 批准；`Button::icon` + 4 个构建器 + 布局/绘制叠加已落地；8 个新测试，918→926 lib 全绿；showcase 演示卡已上；未提交）
所属能力地图：`docs/specs/capability-map.md` → module `button`
依赖：`icon-set`（IconPark 掩码 + `Icon` 组件）已完成；`interaction-states`（disabled/loading 契约）已完成；`accent-foreground`（`Theme::on_accent`）已完成
纪律：本 spec 只覆盖 `Button` 的 icon+文字；不动 `IconButton`、`Tabs`、`context-menu` 的图标接线（各自模块）。

## 0. 先说假设（不认可请直接纠正）

1. **主线图标在前**：`Button::icon(IconKind)` 设一个**前置**图标；尾随图标（图标在文字右侧）V1 不做，留在 Deferred。
2. **图标参与布局**：按钮内容宽 = 图标边长 + 间距 + 标签宽，高度不变（仍 `control_height`）；图标与标签**垂直居中**。
3. **默认尺寸取 token**：图标边长 = `theme.icon_size()`（16），间距 = `theme.spacing_xs()`（4，与 showcase 现有 `icon_label` 的 4px 一致）。
4. **默认颜色取 `on_accent()`**：默认按钮是 accent 底，图标应与标签同色（浅色主题白、暗色主题页面墨）。ghost / 自定义底色按钮用 `.icon_color(...)` 覆盖。
5. **与 disabled / loading 正交叠加**：disabled 时图标照画在标签旁、一起被遮罩压淡；loading 时图标和标签都不画，只剩居中脉冲（宽度由布局保住，已由 interaction-states 契约保证）。
6. **图标色不随 hover/pressed 变化**：按压/悬停只调底色（现状），前景（文字和图标）不变色 —— 和文字当前行为一致。
7. **只加静态图标 + 颜色绑定**：`.icon_color` / `.bind_icon_color`。图标种类绑定（`.bind_icon`）V1 不做（无已证需求，见 Q3）。
8. **无图标时行为零变化**：不设 `.icon()` 的按钮布局、绘制、测试全部照旧。

## Objective

把「accent 按钮 + 图标 + 文字」从产品里的手工 `Row` 拼装（showcase `icon_label`、围炉各处）收成 `Button` 的一等能力：间距、尺寸、对齐、禁用/加载叠加都由框架保证。

**用户**：danqing 框架使用者（围炉等）；最终用户看到图标与文字对齐、间距一致的主按钮。
**成功观**：`Button::themed(t, Text::new("保存")).icon(IconKind::Save)` 一行得到图标+文字按钮；宽度 = 图标 + 间距 + 文字；禁用/加载表现与无图标按钮完全一致。

## Current Behavior

- `Button` 只有一个不透明子组件（通常 `Text`）；想加图标只能自己拼 `Row::new().gap(4).child(Icon...).child(Text...)`。
- 拼装方式各产品各写间距 / 尺寸，且 `Button` 的 vertical_pad 居中只对单个子组件成立，`Row` 内部图标与文字的对齐要自己保证。
- `Button` 已有 disabled / loading 契约（`widget/state.rs`），但加载时若内容是 `Row`，脉冲 icon 仍居中、宽度仍按 Row 测量 —— 可以工作，但产品要自己搭。

## New Behavior

### 1. `Button` 新增 API（`src/widget/base/button.rs`）

```rust
/// 设置前置图标（icon+文字按钮）。
pub fn icon(self, kind: IconKind) -> Self;
/// 设置图标颜色（默认 `theme.on_accent()`）。
pub fn icon_color(self, color: Color) -> Self;
/// 绑定图标颜色：每帧从应用状态读取（导航选中态等）。
pub fn bind_icon_color<S: 'static>(self, f: impl Fn(&S) -> Color + 'static) -> Self;
/// 设置图标边长（默认 `theme.icon_size()`）。
pub fn icon_size(self, size: f32) -> Self;
/// 设置图标与文字的间距（默认 `theme.spacing_xs()`）。
pub fn icon_gap(self, gap: f32) -> Self;
```

内部字段：`icon: Option<IconKind>`、`icon_size`、`icon_gap`、`icon_color`、`icon_color_binding`（`themed` 时取主题默认；`new` 取 `LightTheme`）。

### 2. 布局

- `layout`：`child_size` 照旧测量子组件；总宽 = `icon_size + icon_gap + child_size.width`（无图标时退回现状），高度仍 `control_height`。
- 子组件水平起点 = `padding.left + (有图标 ? icon_size + icon_gap : 0)`。
- 图标竖直居中：`y = (control_height - icon_size) / 2`（相对自身区域），不受 `vertical_pad` 影响。
- constraints 不足时由 `constraints.constrain` 收口（现状）。

### 3. 绘制

- 正常 / 禁用：先画图标（`TextBatch::push_icon`，颜色 = `icon_color`），再画标签；禁用仍在其后盖遮罩。
- 加载：不画图标、不画标签，**只**画居中脉冲（现状）。
- 焦点环：不变。

### 4. 不变量

- 无 `.icon()` 时行为与 V1 前逐像素一致（回归测试守住）。
- blocked（disabled/loading）语义不变：拦输入、跳焦点、不产消息。
- loading 宽度与正常态一致（含图标）。

## Commands

```bash
cargo fmt
cargo clippy -- -D warnings
cargo test --lib --tests
cargo run --example danqing-showcase
```

## Project Structure

```
src/widget/base/button.rs   # icon 字段 / 构建器 / 布局 / 绘制 / sync 绑定
examples/showcase.rs        # 「按钮 icon+文字」演示卡
```

## Code Style

```rust
// 产品侧目标写法：
Button::themed(t, Text::new("保存").color(t.on_accent()))
    .icon(IconKind::Save)
    .on_click(|| Msg::Save)
```

- 新增 API 中文文档注释；内部实现英文命名。
- 尺寸 / 间距只从 `Theme` 取默认，不写死。
- 测试名沿用现有 `widget::base::button` 风格（行为描述式）。

## Testing Strategy

`src/widget/base/button.rs` 单元测试：

- `icon_grows_layout_width_by_icon_plus_gap`：同标签，有/无图标宽度差 == `icon_size + icon_gap`。
- `icon_is_vertically_centered`：24px 控制高下的图标矩形 y == `(height - icon_size)/2`。
- `icon_paints_before_label`：TextBatch 中图标实例在标签之前且只有一个。
- `icon_color_binding_follows_state`：`bind_icon_color` 每帧生效。
- `icon_and_label_share_padding_offset`：图标起点 == 左 padding。
- `disabled_paints_icon_then_scrim`：禁用时 TextBatch 仍含图标+标签，RectBatch 末尾是遮罩。
- `loading_paints_only_pulse_with_icon_button`：加载时 TextBatch 只有 1 个实例（脉冲）。
- `layout_without_icon_is_unchanged`：无图标宽度与 V1 前一致（回归）。

人工验证：
- showcase 新卡：accent+图标+文字、ghost+图标+文字、disabled、loading 四态；宽度不跳、图标与文字垂直居中。

## Success Criteria（可测）

1. `Button::icon(IconKind)` + `.icon_color` / `.bind_icon_color` / `.icon_size` / `.icon_gap` 生效。
2. 布局宽度 = 图标 + 间距 + 标签；高度不变；图标垂直居中于控件高。
3. disabled 时图标与标签同被遮罩压淡；loading 时只剩脉冲图标；两者宽度稳定。
4. 不设图标的按钮行为与现状逐像素一致（回归测试）。
5. showcase 有 icon+文字演示卡，四态肉眼可辨。
6. `cargo fmt --check` + `cargo clippy -- -D warnings` + `cargo test --lib --tests` 全绿。

## Boundaries

- **Always**：
  - 图标必须参与布局测量（不能绝对定位压住文字）；
  - 颜色 / 尺寸默认走 `Theme` token；
  - 无图标路径零变化；
  - 新 API 有测试 + showcase 演示。
- **Ask first**：
  - 加尾随图标 / 图标位置枚举；
  - 改 `Button` 默认底色或标签默认色；
  - 加 `.bind_icon`（图标种类绑定）；
  - 让图标在 hover 时变色。
- **Never**：
  - 图标不参与布局（悬空定位）；
  - loading 时仍画图标或标签；
  - 写死颜色 / 尺寸；
  - 只做 API 不做可见反馈与测试。

## Out of Scope（Deferred）

- 尾随图标 / `IconPosition` 枚举。
- 图标种类绑定（`.bind_icon`）—— 无已证需求。
- 纯图标按钮新构造器（`IconButton` 已存在）。
- `Tabs` 的 icon+文字（`tabs` 模块）。
- `context-menu` 条目 icon（`context-menu` 模块）。
- `Dropdown` / `Menu` / `SegmentedControl` 的图标接线（各自模块）。
- 图标与文字基线的光学微调（如 CJK 视觉居中修正）——先按几何居中，实机不满意再单独做。

## Open Questions

- **Q1 图标默认色**：`theme.on_accent()`（推荐，默认 accent 底反白/反墨自适应）还是 `Color::WHITE`（与 loading 图标默认一致）还是要求显式传色？
- **Q2 图标间距默认**：`spacing_xs()` 4px（推荐，与 showcase 现有 icon_label 一致）还是 `spacing_sm()` 8px（Material 常见）？
- **Q3 是否 V1 就要 `.bind_icon`**：推荐不做（无已证需求，`Icon` 组件自身已支持绑定，产品可自拼）。
- **Q4 `.icon_size` / `.icon_gap` 是否 V1 必需**：推荐保留（低成本、ghost/小按钮会用），也可只留主题默认。
