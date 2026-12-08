# TODO：empty-state 空状态组件 V1

Source spec: `docs/specs/SPEC-empty-state-2026-12-08.md` · Plan: `tasks/plan-empty-state.md`
状态：**已批准**（2026-12-08 用户 `go`）

---

### T0 基线

**Description：** 确认工作区只有本 spec 范围内改动；跑三件套基线。

**Acceptance：**
- [x] `git status --porcelain` 中源码无脏改动
- [x] `cargo fmt --check` / `cargo clippy -- -D warnings` / `cargo test --lib --tests` 基线绿（957 lib + 9 集成套件）

**状态：** ✅ 完成（2026-12-08）
**Verification：** 上述命令原样执行
**Dependencies：** 无
**Files：** 无（只读）
**Scope：** XS

---

### T1 EmptyState 组件

**Description：** `src/widget/view/empty_state.rs`：API（new/themed/icon/icon_size/icon_color/description/action/action_elevated/bind_theme）+ 布局（填满父区域、内容测量）+ 绘制（双轴居中堆叠）+ 动作按钮转发 + 模块注册 re-export。测试先行。

**Acceptance：**
- [x] 三段（图标/标题/说明）+ 可选按钮，间距走 spacing token
- [x] 填满父区域、内容双轴居中
- [x] 无按钮零交互；有按钮 = 真实 Button 行为
- [x] action_elevated 铺 shadow_sm 投影
- [x] bind_theme 颜色跟随

**状态：** ✅ 完成（2026-12-08；7 测：居中/堆叠 token/只读惰性/按钮产消息/按钮对拍/elevated 阴影/bind_theme；实现中 clippy manual_map 已收）
**Verification：** `cargo test --lib widget::view::empty_state`
**Dependencies：** T0
**Files：** `src/widget/view/empty_state.rs`、`src/widget/view/mod.rs`、`src/widget/mod.rs`
**Scope：** M

---

## Checkpoint A

- [x] `cargo test --lib widget::view::empty_state` 绿（7 测）
- [x] `cargo clippy -- -D warnings` 绿

---

### T2 showcase 演示卡

**Description：** `examples/showcase.rs` 新增「空状态」卡：只读（Search + 没有结果）与带动作按钮（Inbox + 台账是空的 + 记一笔 + action_elevated）两演示；按钮回显状态。实机截图。

**Acceptance：**
- [x] 两种空态居中、层次可辨
- [x] 按钮可点有回显
- [x] 不破坏既有卡片

**状态：** ✅ 完成（2026-12-08；截图 `target/tmp/showcase-empty-5.png`——只读空态 + 带按钮空态 + 回显「动作已触发：记一笔」）
**Verification：** `cargo build --example danqing-showcase` + 截图
**Dependencies：** T1
**Files：** `examples/showcase.rs`
**Scope：** S

---

### T3 三件套 + review + 回填

**Description：** 三件套；review；spec 标 implemented；todo 回填。

**Acceptance：**
- [x] 三件套全绿（964 lib + 9 集成套件）
- [x] spec 成功判据 6 条逐条有归属（下表）
- [x] spec / todo 回填

**状态：** ✅ 完成（2026-12-08）；改动未提交（未获提交指示）

**成功判据 → 归属：**

| # | 判据 | 归属 |
|---|---|---|
| 1 | 四段齐全、双轴居中 | `layout_fills_parent_and_centers_content` / `icon_title_description_stack_with_tokens` |
| 2 | token 间距字号 + bind_theme | `icon_title_description_stack_with_tokens` / `icon_color_binding_follows_theme` |
| 3 | 无按钮零交互；按钮 = 真实 Button | `without_action_is_inert` / `action_button_emits_message` / `action_button_paints_same_as_bare_button` |
| 4 | action_elevated 投影 | `action_elevated_adds_shadow_layers` |
| 5 | showcase 两演示可辨 + 回显 | `empty_state_card` + 实机截图 |
| 6 | 三件套全绿 | 本次收口命令（964 lib + 集成套件） |

**Review 备注（FYI）：**
- 按钮对拍测试锁「EmptyState 内按钮与独立绘制逐实例一致」——按钮行为零漂移的回归保证。
- `action(Button)` 收现成按钮：ghost / IconButton 等变体产品可自换（IconButton 是 Widget，后续如需可放宽入参为 `impl Widget`，本轮按 spec 收 Button）。
- 实现期 clippy `manual_map` 已收（match → `as_mut().map`）。
- 无未决 Critical / Required。

**Verification：** 上述命令 + review
**Dependencies：** T2
**Files：** `docs/specs/SPEC-empty-state-2026-12-08.md`、`tasks/todo-empty-state.md`
**Scope：** S
