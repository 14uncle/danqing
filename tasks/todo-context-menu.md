# TODO：context-menu 右键上下文菜单 V1

Source spec: `docs/specs/SPEC-context-menu-2026-12-08.md` · Plan: `tasks/plan-context-menu.md`
状态：**已批准**（2026-12-08 用户 `go`）

---

### T0 基线

**Description：** 确认工作区只有本 spec 范围内改动；跑三件套基线。

**Acceptance：**
- [x] `git status --porcelain` 中源码无脏改动
- [x] `cargo fmt --check` / `cargo clippy -- -D warnings` / `cargo test --lib --tests` 基线绿（938 lib + 9 集成套件）

**状态：** ✅ 完成（2026-12-08）
**Verification：** 上述命令原样执行
**Dependencies：** 无
**Files：** 无（只读）
**Scope：** XS

---

### T1 MenuItem / ContextMenu + 鼠标交互

**Description：** `src/widget/view/context_menu.rs`：`MenuItem`（label/icon/shortcut/disabled/on_click）+ `ContextMenu`（child + entries + 锚点 + 几何缓存 + MenuColors + bind_theme）；右键弹出、popup_area、paint_popup（两层铺底 + 边框 + shadow_md + 行 hover + 禁用压淡 + 分隔线）、鼠标点击条目、on_popup_dismiss；模块注册与 re-export。测试先行。

**Acceptance：**
- [x] 右键注册区内在光标处弹出；区外 / 空菜单（无条目或全分隔线）不弹出
- [x] 点条目产消息并收起；禁用条目不产消息、不 hover；分隔线不响应
- [x] 菜单内右键无操作；注册区右键（菜单外）重锚定
- [x] 阴影 → 打底 → 表面绘制顺序
- [x] 既有弹层 / Dropdown 测试全绿

**状态：** ✅ 完成（2026-12-08；12 个测试含右键弹出/空菜单/禁用/分隔线/重锚定/阴影层序/快捷键对齐；实机截图揪出图标坐标双加 bug 并加 `icon_instance_sits_inside_its_row_band` 回归锁）
**Verification：** `cargo test --lib widget::view::context_menu`
**Dependencies：** T0
**Files：** `src/widget/view/context_menu.rs`、`src/widget/view/mod.rs`、`src/widget/mod.rs`、`src/lib.rs`
**Scope：** M

---

## Checkpoint A

- [x] `cargo test --lib widget::view::context_menu` 绿（16 测）
- [x] `cargo clippy -- -D warnings` 绿

---

### T2 dispatch_popup_key + 键盘导航

**Description：** `src/widget/mod.rs` 新增 `dispatch_popup_key`（弹层展开期间 Key 直达最上层持有者，命中即拥有）；`handler::dispatch_focused_event` 在 app_key_filter 后接入；ContextMenu 键盘 ↑↓（跳过禁用/分隔）/ Enter/Space 触发 / Esc 收起。通道测试 3 个 + 菜单键盘测试。

**Acceptance：**
- [x] 弹层展开期间 Key 直达持有者；Ignored 不回落
- [x] 无弹层返回 None，既有键盘路径零变化
- [x] ↑↓ 在可点条目间移动；Enter/Space 触发并收起；Esc 收起无消息

**状态：** ✅ 完成（2026-12-08；通道 3 测 + 菜单键盘 4 测；`dispatch_focused_event` 在 app_key_filter 后接入）
**Verification：** `cargo test --lib dispatch_popup_key` + `cargo test --lib widget::view::context_menu`
**Dependencies：** T1
**Files：** `src/widget/mod.rs`、`src/window/handler.rs`、`src/widget/view/context_menu.rs`
**Scope：** M

---

### T3 showcase 演示卡

**Description：** `examples/showcase.rs` 新增右键菜单演示卡：注册区提示文案 + 复制/粘贴(禁用)/分隔/删除(禁用)/设置条目；实机右键截图。

**Acceptance：**
- [x] 右键弹出、hover 高亮、禁用压淡肉眼可辨
- [x] 键盘导航实机可走
- [x] 不破坏既有卡片

**状态：** ✅ 完成（2026-12-08；截图 `target/tmp/showcase-ctxmenu-7.png` + 放大 `showcase-ctxmenu-zoom2.png`）
**Verification：** `cargo build --example danqing-showcase` + 截图
**Dependencies：** T2
**Files：** `examples/showcase.rs`
**Scope：** S

---

### T4 三件套 + review + 回填

**Description：** 三件套；review；spec 标 implemented；todo 回填。

**Acceptance：**
- [x] 三件套全绿（957 lib + 9 集成套件）
- [x] spec 成功判据 6 条逐条有归属（下表）
- [x] spec / todo 回填

**状态：** ✅ 完成（2026-12-08）；改动未提交（未获提交指示）

**成功判据 → 归属：**

| # | 判据 | 归属 |
|---|---|---|
| 1 | 右键光标弹出；区外 / 空菜单不弹 | `right_click_opens_menu_at_cursor` / `right_click_outside_registration_is_ignored` / `empty_menu_does_not_open` |
| 2 | 三段布局；禁用压淡不 hover 不产消息；分隔线不交互 | `shortcut_right_aligned_label_left` / `disabled_item_ignores_click_and_hover` / `separator_is_inert` |
| 3 | 点条目产消息收起；点外（含右键）收起 / 重锚定 | `item_click_emits_message_and_collapses` / `right_click_on_registration_reanchors` / `right_click_inside_open_menu_is_noop` |
| 4 | 键盘 ↑↓/Enter/Esc；通道不破坏既有路由 | 通道 3 测 + `keyboard_*` 4 测 |
| 5 | 两层铺底 + 边框 + shadow_md + hover 反馈 | `popup_paints_shadow_then_grounded_layers` + 实机截图 |
| 6 | showcase 全交互可验 + 三件套绿 | 演示卡 + 截图 + 本次收口命令 |

**Review 备注（FYI）：**
- 实机截图揪出图标坐标双加 bug（tabs 2026-09-22 同类）：`paint_popup` 里 row 已含 origin 又加一次，图标被推出面板；已修 + 回归锁。
- `dispatch_popup_key`「命中即拥有」：菜单展开期间所有 Key 归菜单（含 Ignored 不回落）；弹层展开期间打字进不到底下输入框属预期模态语义。
- `hit_area() = None`：点注册区内菜单外 = 点外收起 + 事件照常透传 child（标准 UX）。
- 无未决 Critical / Required。

**Verification：** 上述命令 + review
**Dependencies：** T3
**Files：** `docs/specs/SPEC-context-menu-2026-12-08.md`、`tasks/todo-context-menu.md`
**Scope：** S
