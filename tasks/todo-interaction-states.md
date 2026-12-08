# TODO：交互状态（禁用 / 加载）V1

Source spec: `docs/specs/SPEC-interaction-states-2026-12-08.md` · Plan: `tasks/plan-interaction-states.md`
状态：**待用户批准**（批准前不编码）

---

### T0 干净基线

**Description：** `src/theme.rs` 仍有另一会话的未提交 `surface_code` 改动（Markdown 代码块底色）。先由用户提交或 stash；随后跑三件套记录基线，不改代码。

**Acceptance：**
- [x] 用户在途 Markdown/Tabs 改动已提交（`9d6670b` / `a70f76d` / `7aa70a4`），工作区无源码脏改动
- [x] `cargo test --lib --tests` 基线：889 lib + 各集成套件全绿
- [x] `cargo clippy -- -D warnings` 基线：初红（`render_blocks` 8 参），用 `Widths` 收拢后零警告

**状态：** ✅ 完成（2026-12-08；基线三件套绿，`render_blocks` 参数降到 7）
**Verification：** 上述命令原样执行
**Dependencies：** 无
**Files：** 无（只读）
**Scope：** XS

---

### T1 state.rs 共享辅助

**Description：** 新建 `src/widget/state.rs`：`DISABLED_ALPHA`（0.45）、`DISABLED_SCRIM_ALPHA`（0.55）、`LOADING_PERIOD`（1.2s）、`LOADING_MIN_ALPHA`（0.35）；`disabled_color(base)` 乘 alpha；`loading_alpha(elapsed)` 正弦脉冲 0.35–1.0；`paint_loading(rects, texts, area, px, color, alpha)` 用 `IconKind::Loading` 掩码居中绘制。`widget/mod.rs` 声明 `mod state;`；`base/mod.rs` 补 `pub(crate) use icon::MASK_SIZE;`。

**Acceptance：**
- [x] `disabled_color` 只乘 alpha，不改 RGB
- [x] `loading_alpha` 始终在 0.35–1.0；1.2s 回到同值
- [x] `paint_loading` 在目标矩形中心 push 一个图标实例
- [x] `MASK_SIZE` 可从 `state.rs` 访问；无循环依赖

**状态：** ✅ 完成（2026-12-08；4 个 state 单测绿；`mod state` 暂带 `#[allow(dead_code)]`，T2–T4 接线后移除）
**Verification：** `cargo test --lib widget::state`
**Dependencies：** T0
**Files：** `src/widget/state.rs`、`src/widget/mod.rs`、`src/widget/base/mod.rs`
**Scope：** S

---

## Checkpoint A（辅助）

- [ ] `cargo test --lib widget::state` 绿
- [ ] `cargo clippy -- -D warnings` 绿

---

### T2 Button disabled / loading

**Description：** `src/widget/base/button.rs` 增加 `disabled` / `loading` / `bind_disabled` / `bind_loading` / `disabled_scrim` / `bind_disabled_scrim` / `loading_color`；`sync` 清 blocked 下的 hover/pressed/focused；`focusable() = !blocked`；`event` blocked 时指针内 Consumed 不产消息、键盘 Ignored、FocusOut 清状态；`animate` 推进 loading 脉冲；`paint` 三分支（正常 / 禁用遮罩 / 加载图标），loading 不画子组件但保留布局尺寸。

**Acceptance：**
- [x] disabled / loading 点击、Enter、Space 均不产消息
- [x] disabled / loading 时 `focusable() == false`
- [x] disabled paint 含遮罩矩形；loading paint 只画底色 + Loading 图标
- [x] loading 与正常 layout 尺寸一致
- [x] `bind_disabled` / `bind_loading` 每帧生效
- [x] 持焦时切 disabled：`focusable()` false 让 FocusManager 丢焦；`sync` 清 focused/hovered/pressed

**状态：** ✅ 完成（2026-12-08；9 个新增 Button 测试，全量 902 lib 绿）
**Verification：** `cargo test --lib widget::base::button`
**Dependencies：** T1
**Files：** `src/widget/base/button.rs`
**Scope：** M

---

### T3 IconButton disabled / loading

**Description：** `src/widget/base/icon_button.rs` 增加同套 API；disabled 时图标用 `state::disabled_color(icon_color)`、不画 hover 底色/焦点环、清 hover/pressed/focused；loading 时用脉冲 Loading 图标替换原图标；`focusable` / `event` / `animate` 语义同 Button。

**Acceptance：**
- [x] disabled / loading 点击不产消息、不进焦点链
- [x] disabled 图标 alpha ≈ 0.45；无 hover 底色
- [x] loading paint 一个 Loading 图标实例；布局尺寸不变
- [x] `bind_disabled` / `bind_loading` 生效

**状态：** ✅ 完成（2026-12-08；7 个新增 IconButton 测试，全量 910 lib 绿；state 模块临时 dead_code 豁免已移除）
**Verification：** `cargo test --lib widget::base::icon_button`
**Dependencies：** T1
**Files：** `src/widget/base/icon_button.rs`
**Scope：** M

---

### T4 Tabs 禁用页签

**Description：** `src/widget/view/tabs.rs` 增加 `disabled_mask: u64`、`.disabled_tab(index)`、`.bind_disabled_mask(f)`；`TabColors` 增加 `disabled`（`state::disabled_color(theme.text_secondary())`）；`paint` 对禁用页签用 disabled 色、不画 hover 底色；`event` 点击禁用页签 Consumed 不切换、不产消息；hover 不进入禁用页签。

**Acceptance：**
- [x] 禁用页签点击不改变 active、不发消息
- [x] 禁用页签不进入 hover 态、文字用 disabled 色
- [x] active 指示线不受禁用影响
- [x] `bind_disabled_mask` 每帧生效；>64 页签文档注明忽略
- [x] 既有 Tabs 测试不破

**状态：** ✅ 完成（2026-12-08；4 个新增 Tabs 测试，28 Tabs 测全绿；全量 914 lib 绿）
**Verification：** `cargo test --lib widget::view::tabs`
**Dependencies：** T1
**Files：** `src/widget/view/tabs.rs`
**Scope：** M

---

## Checkpoint B（控件）

- [ ] `cargo test --lib widget::base` + `widget::view::tabs` 全绿
- [ ] 拦截输入 / 跳焦点 / loading 宽度稳定 / 禁用与加载绘制均有单测

---

### T5 showcase「交互状态」卡片

**Description：** `examples/showcase.rs` 在基础页新增卡片：一行 Button（正常 / `.disabled(true)` / `.loading(true)`），一行 IconButton（正常 / disabled / loading），一行 Tabs（A/B/C，B 禁用）。loading 脉冲实机可见。

**Acceptance：**
- [x] 四种状态肉眼可辨：正常、禁用、加载、禁用页签
- [x] loading 按钮宽度不跳
- [x] 不破坏既有 showcase 卡片

**状态：** ✅ 完成（2026-12-08；实机截图 `target/tmp/showcase-interaction.png`）
**Verification：** `cargo build --example danqing-showcase` + 实机截图
**Dependencies：** T2、T3、T4
**Files：** `examples/showcase.rs`
**Scope：** S

---

### T6 三件套 + review + 回填

**Description：** `cargo fmt --check` + `cargo clippy -- -D warnings` + `cargo test --lib --tests`；执行 review 与 code-simplify；把 spec 成功判据 8 条逐条对应；spec 标 `implemented`，todo 收口。

**Acceptance：**
- [x] 三件套全绿（`cargo fmt --check` / `cargo clippy -- -D warnings` / `cargo test --lib --tests`：914 lib + 各集成套件全过）
- [x] review 无未决 Critical / Required（清理：`paint_loading` 删掉未用的 `rects` 参数）
- [x] spec 判据 8 条逐条有归属（下表）
- [x] spec / todo 回填
- [ ] 用户人工验收（showcase 四种状态；截图 `target/tmp/showcase-interaction.png`）

**状态：** ✅ 机器侧完成（2026-12-08），待用户视觉确认

**成功判据 → 归属：**

| # | 判据 | 归属 |
|---|---|---|
| 1 | Button / IconButton 的 disabled/loading + `bind_*` | `button` 9 测 + `icon_button` 7 测 |
| 2 | blocked 不产消息、不进焦点链 | `disabled_blocks_click_and_key` / `loading_blocks_click_and_key` / `*_are_not_focusable` |
| 3 | loading 布局稳定 + 脉冲图标；disabled 压淡 | `loading_keeps_layout_size` / `loading_paints_loading_icon` / `disabled_paints_background_and_scrim` + 截图 |
| 4 | Tabs 禁用页签 | `disabled_tab_click_does_not_change_active` / `disabled_tab_does_not_enter_hover` / `disabled_tab_paints_muted_label` / `bind_disabled_mask_follows_state` |
| 5 | hover/pressed/focus 抑制 | blocked 分支清状态 + `blocked_state_clears_focus_and_hover` |
| 6 | 共享 `state.rs` 复用 | Button / IconButton / Tabs 同一套 `disabled_color` / `loading_alpha` / `paint_loading` |
| 7 | showcase 四种状态 | `examples/showcase.rs` + 实机截图 |
| 8 | 三件套全绿 | 本次 T6 收口命令 |

**Review 备注（FYI）：**
- `Button` 禁用遮罩在 `themed` 时取 `theme.background()`；运行时切主题的产品需 `.bind_disabled_scrim`。
- `Button` loading 图标默认白；ghost 按钮用 `.loading_color` 覆盖。
- Adaptive 模式下降帧时脉冲可能变慢；v1 接受，未加 animation-request。
- `Tabs` 禁用 mask 上限 64；超出忽略。
- 无未决 Critical / Required。
**Verification：** 上述命令 + review
**Dependencies：** T5
**Files：** `docs/specs/SPEC-interaction-states-2026-12-08.md`、`tasks/todo-interaction-states.md`
**Scope：** S

---

## 风险备注

1. **T0 是硬前置**：`theme.rs` 有另一会话的 `surface_code` 未提交改动；不先提交/stash 会混线。
2. `Button` 的通用子组件不能单独改色，禁用遮罩是整块压淡；观感由 showcase 确认，必要时产品用 `.disabled_scrim` 覆盖。
3. loading 脉冲在 Adaptive 模式可能降帧；v1 不额外接线。
4. `Tabs` 禁用 mask 上限 64；超出忽略并在文档注明。
5. 新增 API 必须同步中文文档注释；新增文件头 `@author 十四叔` + `@date 2026/12/08`。
