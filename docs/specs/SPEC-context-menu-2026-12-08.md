# Spec: context-menu 右键上下文菜单 — V1

Status: **implemented**（2026-12-08 用户 `go` 批准；`ContextMenu`/`MenuItem` + `dispatch_popup_key` 键盘通道已落地；19 个新测试，938→957 lib 全绿；showcase 演示卡已上；未提交）
所属能力地图：`docs/specs/capability-map.md` → module `context-menu`
依赖：`icon-set`（IconKind / push_icon）、`interaction-states`（禁用契约）、`surface`（push_soft_shadow）均已完成
纪律：本 spec 只覆盖 `ContextMenu`；不做通用 Menu / Dropdown 选项图标 / 子菜单。

## 0. 先说假设（不认可请直接纠正）

1. **形态 = 包裹式注册组件**：`ContextMenu::new(child)` 包住一个注册区域（如聊天记录区）；区域内右键在**光标处**弹出菜单。菜单是弹层不是布局组件——走既有弹层通道（`popup_area` / `paint_popup` / `on_popup_dismiss` / `dispatch_popup_event` / `dismiss_popup_at`），与 `Dropdown` 同构。
2. **条目模型**：`MenuItem::new("复制").icon(IconKind::Copy).shortcut("Ctrl+C").disabled(true).on_click(|| Msg::Copy)`；`.separator()` 插分隔线。快捷键**只做显示**（右对齐灰字），不注册全局热键——实际绑定是产品的事。
3. **⚠ 键盘导航需要一次弹层通道小扩展（超出能力地图「事件层只补右键判定」的预估，特此声明）**：现状 `dispatch_popup_event` 只投递鼠标按下，键盘走焦点路由——而菜单条目不是真实焦点组件，键盘到不了菜单。方案：widget/mod.rs 新增 `dispatch_popup_key`（弹层展开期间 Key 事件直达最上层弹层持有者），handler 在 `app_key_filter` 之后、焦点路由之前调用；命中即拥有（Ignored 也不回落）。**不想动事件层的话选 Q2 降级版：仅鼠标交互。**
4. **视觉 = Dropdown 弹层同款 + surface 投影**：不透明打底 + 表面铺底 + 圆角边框 + `push_soft_shadow`（`shadow_md`）；条目 hover 用 `surface_variant`；禁用条目走 `state::disabled_color`（interaction-states 契约：不 hover、不产消息）。
5. **菜单内右键 = 无操作**；注册区右键（菜单外）= 收起旧菜单 + 在新光标处重开（标准行为，dismiss + 重开由事件顺序天然达成）。
6. **菜单几何在 layout 测量**（图标 + 文字 + 快捷键三段宽 + 内边距），`popup_area` 返回光标锚点矩形；**V1 不做贴边翻转**（见 Q1）。
7. **条目禁用 V1 静态**（`.disabled(true)` 构建时定）；动态禁用（bind）留 delta。

## Objective

在注册区域右键弹出上下文菜单：条目 icon+文字+快捷键+禁用+分隔线，支持鼠标点击与键盘导航（↑↓/Enter/Esc），点外收起。产品只声明条目，不自己搭弹层、命中与键盘逻辑。

**用户**：danqing 框架使用者（围炉聊天记录区、danqing-log 行右键等）；最终用户右键得到熟悉的菜单体验。
**成功观**：包一层 `ContextMenu` + 声明条目即得可用菜单；禁用条目压淡不可点；showcase 一眼看出交互反馈齐全（hover / 禁用 / 键盘可走）。

## Current Behavior

- 框架没有右键菜单组件；`Event::MouseInput { button: Right }` 派发到组件但无标准消费模式（各组件自行 Ignored）。
- 弹层通道已完备（Dropdown 是参考实现）：光标锚点 / 点外收起 / 优先投递 / 模态屏障收束都可复用。
- 键盘事件只走焦点路由（`dispatch_focused_event` → `event_at_path`）；菜单条目是 paint-only 虚拟行，不进焦点链——键盘导航无路可达（假设 3 的缺口）。
- surface 投影（`push_soft_shadow`）与交互状态契约（`widget/state.rs`）已就绪。

## New Behavior

### 1. `MenuItem`（`src/widget/view/context_menu.rs`）

```rust
/// 右键菜单条目。
pub struct MenuItem { /* label, icon: Option<IconKind>, shortcut: Option<String>,
                        disabled: bool, on_click: Option<MsgFactory> */ }

impl MenuItem {
    pub fn new(label: impl Into<String>) -> Self;
    pub fn icon(self, kind: IconKind) -> Self;          // 前置图标（可选）
    pub fn shortcut(self, keys: impl Into<String>) -> Self; // 显示用快捷键（右对齐）
    pub fn disabled(self, disabled: bool) -> Self;
    pub fn on_click<M: 'static>(self, f: impl Fn() -> M + 'static) -> Self;
}
```

### 2. `ContextMenu`

```rust
/// 右键上下文菜单：包裹注册区域，区域内右键在光标处弹出。
pub struct ContextMenu { /* child, items: Vec<MenuEntry>, ... */ }

/// 条目或分隔线。
enum MenuEntry { Item(MenuItem), Separator }

impl ContextMenu {
    pub fn new(child: impl Widget + 'static) -> Self;
    pub fn themed(theme: &impl Theme, child: impl Widget + 'static) -> Self;
    pub fn item(self, item: MenuItem) -> Self;
    pub fn separator(self) -> Self;
    pub fn bind_theme<S: 'static, T: Theme + 'static>(self, f: impl Fn(&S) -> T) -> Self; // DropdownColors 同形状
}
```

行为：

- **弹出**：注册区内 `MouseInput { button: Right, pressed: true }` → 记录光标锚点、展开；`popup_area()` = 锚点矩形（窗口绝对坐标）。
- **条目行**：`[icon 16] [4] [label] …… [shortcut 灰字右对齐]`，行高 `control_height`；hover 行画 `surface_variant` 圆角底（hover 属交互反馈硬规则必做）。
- **禁用条目**：文字用 `state::disabled_color(text_primary)`、不进 hover、点击 Consumed 不产消息（interaction-states 契约）。
- **分隔线**：`divider()` 色细横线，不参与 hover / 命中 / 键盘导航。
- **鼠标**：点条目 → 产 `on_click` 消息 + 收起；点菜单外 → 既有 `dismiss_popup_at` 收起（含右键点外）。
- **键盘**（依赖假设 3 的通道扩展）：`↑/↓` 在**可点条目**间移动高亮（跳过禁用与分隔线）、`Enter/Space` 触发高亮条目、`Esc` 收起（Consumed，不再清焦点）。
- **焦点**：菜单不要求焦点（键盘经弹层通道直达）；`focusable() == false`，不进 Tab 链。

### 3. 弹层通道扩展（`src/widget/mod.rs` + `src/window/handler.rs`）

```rust
/// 弹层展开期间 Key 事件直达最上层弹层持有者（命中即拥有，Ignored 不回落）。
pub(crate) fn dispatch_popup_key(root: &mut Node, event: &Event, msgs: &mut MsgQueue)
    -> Option<EventResult>;
```

- 只处理 `Event::Key { pressed: true }`；其余返回 `None`。
- 作用域与 `dispatch_popup_event` 同（`popup_scope` 模态收束）。
- handler 的 `dispatch_focused_event` 中插在 `app_key_filter` 之后、焦点路由之前。
- `Dropdown` 同时受益（弹层展开期间键盘不再依赖持焦）；既有行为不破。

### 4. 不变量

- 注册区左键 / 滚轮 / 拖拽行为零变化（右键之外的事件原样透传 child）。
- 菜单未展开时 `popup_area() == None`，不进弹层通道。
- 无条目或全分隔线时右键**不弹出**（空菜单无意义）。
- 既有弹层测试 / Dropdown 测试全绿。

## Commands

```bash
cargo fmt
cargo clippy -- -D warnings
cargo test --lib --tests
cargo run --example danqing-showcase
```

## Project Structure

```
src/widget/view/context_menu.rs   # MenuItem / ContextMenu / 菜单几何与绘制
src/widget/mod.rs                 # 模块声明 + dispatch_popup_key + 测试
src/window/handler.rs             # dispatch_focused_event 插入弹层 Key 投递
examples/showcase.rs              # 右键菜单演示卡
```

## Code Style

```rust
// 产品侧目标写法：
ContextMenu::new(message_list)
    .item(MenuItem::new("复制").icon(IconKind::Copy).shortcut("Ctrl+C")
        .on_click(|| Msg::Copy))
    .separator()
    .item(MenuItem::new("删除").icon(IconKind::Trash).disabled(true))
```

- 新增公开 API 中文文档注释；文件头 `//! @author 十四叔` + `//! @date 2026/12/08`。
- 颜色 / 尺寸只从 `Theme` / `state` 取，不写死。
- 弹层视觉成法与 `Dropdown::paint_popup` 保持同构（两层铺底 + 边框 + 阴影）。

## Testing Strategy

`src/widget/view/context_menu.rs` 单元测试：

- `right_click_opens_menu_at_cursor`：右键后 `popup_area()` == 光标锚点矩形。
- `right_click_outside_registration_is_ignored`：注册区外右键不弹出。
- `item_click_emits_message_and_collapses`：点条目产消息 + 收起。
- `disabled_item_ignores_click_and_hover`：禁用条目点击不产消息、hover 不高亮。
- `separator_skipped_by_keyboard_and_click`：分隔线不响应点击、↑↓ 跳过。
- `keyboard_arrow_navigation_skips_disabled`：↑↓ 在可点条目间移动。
- `enter_activates_highlighted_item` / `escape_collapses_without_msg`。
- `empty_menu_does_not_open`：无条目 / 全分隔线不弹出。
- `shortcut_right_aligned_label_left`：paint 后条目实例几何（图标-文字-快捷键三段）。
- `popup_paints_shadow_beneath_base`：阴影 → 打底 → 表面顺序（Dropdown 同款断言）。

`src/widget/mod.rs`（通道扩展）：

- `dispatch_popup_key_delivers_to_popup_owner`：弹层展开期间 Key 直达持有者。
- `dispatch_popup_key_ignored_is_swallowed`：Ignored 不回落焦点路由。
- `dispatch_popup_key_none_without_popup`：无弹层返回 None（既有焦点路由不受影响）。

人工验证：
- showcase 演示卡：注册区右键弹菜单（icon+文字+快捷键+禁用+分隔线）、hover 高亮、↑↓/Enter/Esc、点外收起；截图。

## Success Criteria（可测）

1. 注册区右键在光标处弹出；区外右键 / 空菜单不弹出。
2. 条目 icon+文字+快捷键三段布局；禁用条目压淡且不 hover 不产消息；分隔线不参与交互。
3. 鼠标点击条目产消息并收起；点外（含右键）收起。
4. 键盘 ↑↓/Enter/Esc 生效，跳过禁用与分隔线；弹层展开期间 Key 投递不破坏无弹层时的既有焦点路由。
5. 菜单视觉 = 两层铺底 + 边框 + shadow_md 投影 + hover 反馈（交互反馈硬规则）。
6. showcase 演示卡肉眼可验全交互；`cargo fmt --check` + `cargo clippy -- -D warnings` + `cargo test --lib --tests` 全绿。

## Boundaries

- **Always**：
  - 右键之外的事件原样透传注册区 child；
  - 禁用 / hover 视觉走 `state` / `Theme`，不写死；
  - 空菜单不弹出；
  - 新能力有测试 + showcase 演示。
- **Ask first**：
  - 贴边翻转 / 自适应定位（Q1）；
  - 条目动态禁用绑定；
  - 子菜单 / 多级菜单；
  - 改 `dispatch_popup_key` 的「命中即拥有」语义；
  - 快捷键实际注册（全局热键）。
- **Never**：
  - 右键之外的事件被菜单拦截；
  - 禁用条目仍可点击 / hover / 键盘选中；
  - 硬编码颜色 / 尺寸；
  - 只做鼠标不做可见反馈。

## Out of Scope（Deferred）

- 贴边翻转 / 窗口边界自适应（需要窗口尺寸来源，后续 delta）。
- 子菜单 / 多级展开。
- 条目动态禁用（bind_disabled_mask 式）。
- 快捷键实际生效（注册热键 / 加速键匹配）。
- 图标位置枚举（尾随图标）、勾选项 / 单选组条目。
- 通用 Menu 组件（能力地图本轮明确不做）。
- Dropdown 选项图标（能力地图本轮明确不做）。
- 围炉 / danqing-log 产品侧接线（后续 delta）。

## Open Questions

- **Q1 贴边翻转**：V1 不做（推荐，菜单锚定光标、超出不翻）还是本版就做「贴注册区右/下缘时翻转」？
- **Q2 键盘通道扩展**：做 `dispatch_popup_key`（推荐，菜单全键盘可用、Dropdown 同受益）还是降级「仅鼠标交互、暂不做键盘导航」（完全不动事件层）？
- **Q3 菜单内右键**：无操作（推荐）/ 重新锚定到光标 / 当作点击条目？
- **Q4 高亮初值**：弹出时无高亮（推荐，↑↓ 或 hover 才有）还是默认高亮第一条可点条目？
