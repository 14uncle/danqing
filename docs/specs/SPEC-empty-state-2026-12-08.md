# Spec: empty-state 空状态组件 — V1

Status: **implemented**（2026-12-08 用户 `go` 批准；`EmptyState` 四段居中 + 复用 Button + action_elevated 投影已落地；7 个新测试，957→964 lib 全绿；showcase 两演示已上；未提交）
所属能力地图：`docs/specs/capability-map.md` → module `empty-state`
依赖：`icon-set`（IconKind / push_icon）、`button`（动作按钮，含 on_accent）、`surface`（可选阴影，见假设 5）均已完成
纪律：本 spec 只覆盖 `EmptyState`；不做 Skeleton / 加载占位 / 错误页模板。

## 0. 先说假设（不认可请直接纠正）

1. **形态 = 居中展示组件**：`EmptyState::themed(t, IconKind::Search).title(..).description(..)`，垂直堆叠 **图标 → 标题 → 说明 →（可选）动作按钮**，在自己分到的区域里**双轴居中**（默认占满父给的区域——空状态通常嵌在空列表/空面板正中）。
2. **默认只读**（能力地图已裁决）：不带动作按钮时组件自身零交互；`.action(button)` 是可选 builder，挂上即为真实 `Button`（hover/pressed/focus/disabled/loading 反馈全部随 Button 契约走，交互反馈硬规则不需另做）。
3. **文案三段**：`title` 必填（`font_size_heading` / `text_primary`）；`description` 可选（`font_size_small` / `text_secondary`，单行 or 折行由 Text 自带 wrap 决定，V1 默认单行）；图标可选（不设则纯文字）。
4. **图标规格**：默认边长 `theme.icon_size() * 3`（16→48px），颜色 `text_secondary`；`.icon_size` / `.icon_color` 可覆盖。图标**不画底盘**（V1 素图标）。
5. **surface 依赖的落点 = 动作按钮的可选投影**：`.action_elevated()` 给按钮铺 `shadow_sm`（`push_soft_shadow`），默认不开。空状态本体不画底/阴影（浮在页面底上）。
6. **布局宽度**：内容宽 = 各段自然宽的最大值，整体居中；`description` 长文案按 Text 默认单行测量（不做自动缩窄/居中折行，见 Q4）。
7. **间距 token**：图标↔标题 `spacing_md`、标题↔说明 `spacing_sm`、说明↔按钮 `spacing_lg`；全部走 Theme。

## Objective

给「空列表 / 空面板 / 无搜索结果」一个统一的占位组件：图标 + 标题 + 说明 + 可选动作按钮，双轴居中、token 驱动。产品不再各写一套空态排版。

**用户**：danqing 框架使用者（围炉台账空态、danqing-log 无结果等）；最终用户看到明确的「这里没有东西 + 下一步做什么」。
**成功观**：`EmptyState::themed(t, IconKind::Search).title("没有结果").description("换个关键词试试").action(...)` 一行得到居中空态；不带 `.action` 就是只读占位；showcase 一眼可辨。

## Current Behavior

- 框架没有空状态组件；产品各拼 `Center + Column + Icon + Text`，间距/字号/颜色各写各的。
- `Button::icon` / `on_accent` / `push_soft_shadow` 均已就绪但无空态消费者。
- 能力地图已裁决：默认只读、动作按钮可选 builder。

## New Behavior

### 1. `EmptyState`（`src/widget/view/empty_state.rs`）

```rust
/// 空状态：图标 + 标题 + 说明 + 可选动作按钮，双轴居中。
pub struct EmptyState { /* icon/title/description/action + 各 token 缓存 */ }

impl EmptyState {
    /// 创建空状态（默认浅色主题；标题必填）。
    pub fn new(title: impl Into<String>) -> Self;
    pub fn themed(theme: &impl Theme, title: impl Into<String>) -> Self;

    pub fn icon(self, kind: IconKind) -> Self;          // 可选；不设则纯文字
    pub fn icon_size(self, size: f32) -> Self;          // 默认 icon_size()*3
    pub fn icon_color(self, color: Color) -> Self;      // 默认 text_secondary
    pub fn description(self, text: impl Into<String>) -> Self; // 可选
    pub fn action(self, button: Button) -> Self;        // 可选；真实 Button 直接嵌
    pub fn action_elevated(self) -> Self;               // 给动作按钮铺 shadow_sm
    pub fn bind_theme<S: 'static, T: Theme + 'static>(self, f: impl Fn(&S) -> T) -> Self;
}
```

行为：

- **layout**：测量各段（图标恒定边长、文字 `measure`、按钮走其 layout），内容尺寸 = 宽取最大、高累加 + 间距；返回 `constraints.constrain(content)`——**默认填满父区域**（constrain 到 max），内容在 paint 时居中。
- **paint**：图标居中（`push_icon`）→ 标题 → 说明 → 按钮，全部按内容总高垂直居中；文字按水平中线对齐（measure 后居中放置）。
- **事件**：自身零处理，全部转发动作按钮（focusable 链上只有按钮）。
- **颜色**：标题 `text_primary` / 说明 `text_secondary` / 图标默认 `text_secondary`；`bind_theme` 每帧刷新（形状与 Tabs/Dropdown 一致）。
- **不变量**：无 `.action` 时组件不产消息、不进焦点链；有按钮时按钮按既有 Button 契约（点击产消息、键盘可达）。

### 2. showcase

- 新增「空状态 empty-state」卡：两种演示并排/上下——①只读（Search 图标 + 没有结果 + 换个关键词）；②带动作按钮（Inbox 图标 + 台账是空的 + 记一笔按钮 + `action_elevated`）。
- 点动作按钮 → 状态区回显「动作已触发」。

### 3. 不变量

- 无 `.action` 时零交互、零消息、`focusable` 链不含本组件。
- 有 `.action` 时按钮行为与独立 `Button` 逐像素一致（测试对拍）。
- 所有尺寸/间距/颜色走 `Theme`；不写死色值。

## Commands

```bash
cargo fmt
cargo clippy -- -D warnings
cargo test --lib --tests
cargo run --example danqing-showcase
```

## Project Structure

```
src/widget/view/empty_state.rs  # EmptyState + 布局/绘制/绑定
src/widget/view/mod.rs          # 模块注册
src/widget/mod.rs               # re-export
examples/showcase.rs            # 空状态演示卡
```

## Code Style

```rust
// 产品侧目标写法：
EmptyState::themed(t, "没有结果")
    .icon(IconKind::Search)
    .description("换个关键词试试")
    .action(
        Button::themed(t, Text::new("清空筛选").color(t.on_accent()))
            .on_click(|| Msg::ClearFilter),
    )
```

- 新增公开 API 中文文档注释；文件头 `//! @author 十四叔` + `//! @date 2026/12/08`。
- 颜色/尺寸/间距只从 `Theme` 取。
- 图标绘制复用 `TextBatch::push_icon`（与 Button/Tabs 同一管线）。

## Testing Strategy

`src/widget/view/empty_state.rs` 单元测试：

- `layout_fills_parent_and_centers_content`：返回尺寸 = constraints max；内容块在 paint 时几何居中。
- `icon_title_description_stack_with_tokens`：三段垂直位置差 == 对应 spacing token。
- `without_action_is_inert`：无按钮时 children 空、点击无消息、focusable 链无本组件。
- `action_button_emits_message`：点击动作按钮产消息。
- `action_button_paints_same_as_bare_button`：同构造按钮在 EmptyState 内与独立 paint 的实例序列一致（对拍）。
- `action_elevated_adds_shadow_layers`：开 `action_elevated` 后按钮区域多了 `SOFT_SHADOW_LAYERS` 层外扩矩形。
- `icon_color_binding_follows_theme`：`bind_theme` 刷新颜色。

人工验证：
- showcase 两种空态（只读 / 带按钮）居中、层次清晰、按钮可点有回显。

## Success Criteria（可测）

1. `EmptyState` 图标/标题/说明/动作四段齐全（图标与说明可选）；双轴居中。
2. 间距与字号走 token；`bind_theme` 颜色跟随。
3. 无按钮零交互；有按钮 = 真实 Button 行为（消息 / 键盘 / 反馈全契约）。
4. `action_elevated` 可选投影走 `push_soft_shadow`。
5. showcase 两种演示肉眼可辨、按钮回显。
6. `cargo fmt --check` + `cargo clippy -- -D warnings` + `cargo test --lib --tests` 全绿。

## Boundaries

- **Always**：
  - 尺寸/间距/颜色走 Theme token；
  - 无按钮时零交互；
  - 按钮复用 Button（不重造按钮）；
  - 新能力有测试 + showcase 演示。
- **Ask first**：
  - 多动作按钮 / 页脚链接样式；
  - description 自动折行居中（Q4）；
  - 图标底盘（圆形色块）；
  - 错误态变体（danger 色图标/标题）。
- **Never**：
  - 空状态自行实现按钮（必须复用 Button）；
  - 硬编码颜色/尺寸；
  - 无按钮时拦截输入；
  - 只做排版不做可见反馈验证。

## Out of Scope（Deferred）

- Skeleton / 骨架屏 / 加载占位。
- 错误页 / 网络异常模板（danger 变体）。
- description 宽度自适应折行（自动按约束缩宽居中多行）。
- 图标底盘 / 插画式空态（自定义图形区域）。
- 多动作行（主次按钮组）。
- 产品侧接线（围炉台账空态等，后续 delta）。

## Open Questions

- **Q1 图标默认色**：`text_secondary`（推荐，中性、错误/空态通用）还是 `accent`（品牌感更强）？
- **Q2 `action` 入参**：收现成 `Button`（推荐，最大灵活——产品可换 IconButton/ghost）还是 `.action_label(text, msg)` 便捷构造？
- **Q3 填满父区域还是内容自适**：双轴填满 + 内容居中（推荐，空态嵌空面板）还是只报内容尺寸让父容器摆位？
- **Q4 description 长文案**：V1 单行（推荐，简单可测）还是自动折行居中（需 Text wrap + 居中断行）？
