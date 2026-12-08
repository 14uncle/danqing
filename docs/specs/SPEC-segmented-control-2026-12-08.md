# Spec: segmented-control 分段控件 — V1

Status: **implemented**（2026-12-08 用户 `go` 批准；`SegmentedControl` 胶囊分段 + 键盘导航 + 禁用段 + 段图标已落地；9 个新测试，964→973 lib 全绿；showcase 三行演示已上；未提交。**能力地图 8 模块全部完成。**）
所属能力地图：`docs/specs/capability-map.md` → module `segmented-control`（最后一块）
依赖：`interaction-states`（禁用契约）、`icon-set`（可选段图标）均已完成
纪律：本 spec 只覆盖 `SegmentedControl`；不做多选（Checkbox 组）、不做下拉替代（Dropdown）。

## 0. 先说假设（不认可请直接纠正）

1. **形态 = 单选分段控件**：横向等宽分段（2–6 段），同一时刻恰一段选中；语义 = 互斥模式切换（如 日/周/月、列表/网格）。API 形状对齐 `Tabs`：`.segment("日")` 追加段、`.active(i)` 初值、`.bind(..)` 每帧读选中、`.on_change(..)` 切换消息。
2. **视觉 = 胶囊容器 + accent 填充选中段**（Q1）：外层 `surface_variant` 圆角胶囊（radius 胶囊），选中段 accent 实底 + `on_accent` 文字（`Theme::on_accent` 刚落地的 token 正好消费）；hover 段 `surface` 提亮；段间 1px 留白（容器底色透出作分隔）。
3. **可选段图标**：`.segment_icon(IconKind)` 给最近段挂前置图标（`tab_icon` 同款配对规则，后设者覆盖）；图标颜色跟随段文字色（选中 on_accent / 其余 text_primary）。
4. **禁用段走 interaction-states 契约**：`disabled_segment(i)` + `bind_disabled_mask`（u64 位掩码，同 Tabs）；禁用段不 hover、点击不切换不产消息、文字 `state::disabled_color`。
5. **键盘导航**：控件 `focusable()`；`←/→` 在可点段间移动选中（跳过禁用，环绕）并产 `on_change` 消息（与点击同一消息通道）；焦点环 = 既有 dashed 边框成法（Button 同款）。
6. **高度取 `control_height`**，可用 `.height()` 覆盖（Button 同款）；段宽**等分**（总宽按最长段文字 + padding 测量后均分，段间对齐）。
7. **`bind_theme` 形状与 Tabs/Dropdown 一致**：每帧刷新随主题流动的颜色组。

## Objective

给「互斥模式切换」一个一等控件：等宽分段、选中 accent 填充、hover/禁用反馈齐全、键盘可达。产品不再拿 Tabs 冒充分段器或手拼 Row+Button。

**用户**：danqing 框架使用者（围炉视图切换、danqing-log 时间粒度等）；最终用户一眼看出「当前模式 + 可切换项」。
**成功观**：`SegmentedControl::themed(t).segment("日").segment("周").segment("月").active(0).on_change(...)` 一行得到分段器；禁用段压淡不可点；键盘 ←/→ 可走；showcase 四态可辨。

## Current Behavior

- 框架无分段控件；产品用 `Tabs`（无填充选中感）或 `Row + Button`（宽度不齐、无组语义）拼。
- `Theme::on_accent`（accent 填充段的前景）、`state::disabled_color`（禁用段）、`IconKind`（段图标）均就绪。

## New Behavior

### 1. `SegmentedControl`（`src/widget/form/segmented.rs`）

```rust
/// 分段控件：横向等宽分段单选（互斥模式切换）。
pub struct SegmentedControl { /* segments/active/disabled/colors/几何缓存 */ }

impl SegmentedControl {
    pub fn new() -> Self;                          // 默认浅色主题
    pub fn themed(theme: &impl Theme) -> Self;

    pub fn segment(self, label: impl Into<String>) -> Self;      // 追加段
    pub fn segment_icon(self, kind: IconKind) -> Self;           // 最近段挂图标（后设覆盖）
    pub fn active(self, index: usize) -> Self;                   // 初值
    pub fn height(self, height: f32) -> Self;                    // 默认 control_height
    pub fn disabled_segment(self, index: usize) -> Self;         // 置禁用位
    pub fn bind_disabled_mask<S: 'static>(self, f: impl Fn(&S) -> u64) -> Self;
    pub fn bind<S: 'static>(self, f: impl Fn(&S) -> usize) -> Self;      // 每帧读选中
    pub fn on_change<M: 'static>(self, f: impl Fn(usize) -> M) -> Self;  // 切换消息
    pub fn bind_theme<S: 'static, T: Theme + 'static>(self, f: impl Fn(&S) -> T) -> Self;
}
```

行为：

- **layout**：测最长段（图标 + 文字 + padding）得段宽，总宽 = 段宽 × 段数，高 = 控件高；`constraints.constrain`。
- **paint**：胶囊容器底（`surface_variant`）→ 选中段 accent 圆角填充 → 各段图标 + 文字（选中 `on_accent`、普通 `text_primary`、禁用 `disabled_color`、hover 未选中段 `surface` 圆角底）→ 焦点环（dashed，Button 同款）。
- **点击**：命中段切换 active（同段点击不重发）并产 `on_change` 消息；禁用段 Consumed 不切换不产消息。
- **键盘**：`←/→` 移动选中（跳禁用、环绕）+ 产消息；`Enter/Space` 对当前段重发（可选，Q3）。
- **不变量**：active 越界钳到末段（Tabs 同款）；无段时零尺寸零交互；禁用全部段时键盘不动。

### 2. showcase

- 「分段控件」卡：①基础 日/周/月（选中态回显）；②带图标段（列表/网格/日历）；③禁用段演示（中间段禁用）；④键盘提示（Tab 聚焦后 ←/→）。

### 3. 不变量

- 段数 ≥ 2 才画胶囊容器（1 段无组语义，退化为普通文本？—— 不：1 段照画但无切换语义，选中即它自己；0 段零尺寸）。
- 禁用/加载视觉走 `state` 契约（无 loading——分段控件不做异步，同 Tabs）。
- 颜色/尺寸全走 Theme；不写死。

## Commands

```bash
cargo fmt
cargo clippy -- -D warnings
cargo test --lib --tests
cargo run --example danqing-showcase
```

## Project Structure

```
src/widget/form/segmented.rs   # SegmentedControl + 布局/绘制/事件/绑定
src/widget/form/mod.rs         # 模块注册
src/widget/mod.rs              # re-export
examples/showcase.rs           # 分段控件演示卡
```

## Code Style

```rust
// 产品侧目标写法：
SegmentedControl::themed(t)
    .segment("日")
    .segment("周")
    .segment("月")
    .active(0)
    .bind(|s: &App| s.view_mode)
    .on_change(|i| Msg::ViewMode(i))
```

- 新增公开 API 中文文档注释；文件头 `//! @author 十四叔` + `//! @date 2026/12/08`。
- 颜色/尺寸/间距只从 `Theme` / `state` 取。
- 禁用/绑定形状与 `Tabs` 保持同构（u64 mask、bind_theme）。

## Testing Strategy

`src/widget/form/segmented.rs` 单元测试：

- `segments_have_equal_width_and_fitting_total`：各段等宽；总宽 = 最长内容 + padding 后 × 段数。
- `click_switches_active_and_emits_index`：点段切 active + 产消息；点当前段不重发。
- `disabled_segment_ignores_click`：禁用段点击不切不产消息、不 hover。
- `keyboard_arrows_move_selection`：←/→ 移动 + 产消息 + 跳禁用 + 环绕。
- `active_clamps_to_last_segment`：越界 active 钳制（Tabs 同款）。
- `paint_selected_uses_accent_fill_and_on_accent_text`：选中段填充色 = accent、文字色 = `on_accent`。
- `segment_icon_pairs_with_segment`：`.segment_icon` 挂最近段；后设覆盖。
- `bind_follows_state`：`bind` / `bind_disabled_mask` 每帧生效。

人工验证：
- showcase 分段控件卡：四态（选中/hover/禁用/键盘）肉眼可辨、回显正确。

## Success Criteria（可测）

1. 等宽分段 + 胶囊容器 + accent 填充选中段（on_accent 文字）。
2. 点击切换 + `on_change` 消息；同段点击不重发。
3. 禁用段不 hover 不响应；键盘 ←/→ 跳禁用环绕并产消息。
4. active 越界钳制；`bind` / `bind_disabled_mask` / `bind_theme` 每帧生效。
5. 段图标可选且颜色跟随段文字态。
6. showcase 演示四态可辨；`cargo fmt --check` + `cargo clippy -- -D warnings` + `cargo test --lib --tests` 全绿。

## Boundaries

- **Always**：
  - 禁用/颜色走 `state` / `Theme`；选中前景用 `on_accent`；
  - 键盘与鼠标同一消息通道；
  - 新能力有测试 + showcase 演示。
- **Ask first**：
  - 多选模式（Checkbox 组）；
  - 段宽自适应（不等宽）；
  - 图标-only 段（无文字）；
  - 动画过渡（选中段滑动）。
- **Never**：
  - 禁用段仍可切换 / hover；
  - 硬编码颜色 / 尺寸；
  - 段数 0 时仍占空间；
  - 只做鼠标不做键盘。

## Out of Scope（Deferred）

- 多选 / Checkbox 组语义。
- 段宽自适应内容（不等宽）。
- 图标-only 段、段内徽标。
- 选中段滑动动画。
- 滚动溢出（>6 段省略）——V1 限 2–6 段。
- 产品侧接线（围炉/日志视图切换，后续 delta）。

## Open Questions

- **Q1 选中视觉**：accent 填充 + on_accent 文字（推荐，mode 切换器通行观感）还是 Tabs 式下划线（省填充但组感弱）？
- **Q2 段图标**：V1 就做 `.segment_icon`（推荐，icon-set 已备、成本低）还是留 delta？
- **Q3 Enter/Space 对当前段重发**：做（推荐，与 Button 键盘语义一致）还是只 ←/→？
- **Q4 段宽**：等分（推荐，模式切换器对齐观感）还是自适应内容（紧凑但参差）？
