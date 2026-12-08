# TODO：segmented-control 分段控件 V1

Source spec: `docs/specs/SPEC-segmented-control-2026-12-08.md` · Plan: `tasks/plan-segmented-control.md`
状态：**已批准**（2026-12-08 用户 `go`）

---

### T0 基线

**Description：** 确认工作区只有本 spec 范围内改动；跑三件套基线。

**Acceptance：**
- [x] `git status --porcelain` 中源码无脏改动
- [x] `cargo fmt --check` / `cargo clippy -- -D warnings` / `cargo test --lib --tests` 基线绿（964 lib + 9 集成套件）

**状态：** ✅ 完成（2026-12-08）
**Verification：** 上述命令原样执行
**Dependencies：** 无
**Files：** 无（只读）
**Scope：** XS

---

### T1 SegmentedControl 组件

**Description：** `src/widget/form/segmented.rs`：API（segment/segment_icon/active/height/disabled_segment/bind_disabled_mask/bind/on_change/bind_theme）+ 等宽布局 + 绘制（胶囊/选中填充/hover/禁用/图标/焦点环）+ 点击与键盘事件 + 钳制 + 模块注册。测试先行。

**Acceptance：**
- [x] 等宽分段 + 胶囊容器 + accent 填充选中段（on_accent 文字）
- [x] 点击切换产消息；同段点击不重发；禁用段不响应
- [x] 键盘 ←/→ 跳禁用环绕 + Enter/Space 重发，与点击同一通道
- [x] active 越界钳制；bind / bind_disabled_mask / bind_theme 每帧生效
- [x] 段图标可选、颜色跟随段文字态

**状态：** ✅ 完成（2026-12-08；9 测：等宽/点击/禁用/键盘环绕/Enter-Space 重发/钳制/选中色对拍/图标配对/绑定）
**Verification：** `cargo test --lib widget::form::segmented`
**Dependencies：** T0
**Files：** `src/widget/form/segmented.rs`、`src/widget/form/mod.rs`、`src/widget/mod.rs`
**Scope：** M

---

## Checkpoint A

- [x] `cargo test --lib widget::form::segmented` 绿（9 测）
- [x] `cargo clippy -- -D warnings` 绿

---

### T2 showcase 演示卡

**Description：** `examples/showcase.rs` 新增「分段控件」卡：①日/周/月（选中回显）②带图标段（列表/网格/日历）③中间段禁用。实机截图。

**Acceptance：**
- [x] 选中/hover/禁用态肉眼可辨
- [x] 回显正确
- [x] 不破坏既有卡片

**状态：** ✅ 完成（2026-12-08；截图 `target/tmp/showcase-seg-2.png` + 放大 `showcase-seg-zoom.png`——点击「月」选中胶囊移动、回显「选中段：2」、禁用段压淡）
**Verification：** `cargo build --example danqing-showcase` + 截图
**Dependencies：** T1
**Files：** `examples/showcase.rs`
**Scope：** S

---

### T3 三件套 + review + 回填

**Description：** 三件套；review；spec 标 implemented；todo 回填；能力地图收官。

**Acceptance：**
- [x] 三件套全绿（973 lib + 9 集成套件）
- [x] spec 成功判据 6 条逐条有归属（下表）
- [x] spec / todo 回填

**状态：** ✅ 完成（2026-12-08）；改动未提交（未获提交指示）；**能力地图 8 模块收官**

**成功判据 → 归属：**

| # | 判据 | 归属 |
|---|---|---|
| 1 | 等宽分段 + 胶囊 + accent 填充（on_accent） | `segments_have_equal_width_and_fitting_total` / `paint_selected_uses_accent_fill_and_on_accent_text` |
| 2 | 点击切换 + 消息；同段不重发 | `click_switches_active_and_emits_index` |
| 3 | 禁用段不 hover 不响应；键盘跳禁用环绕 | `disabled_segment_ignores_click` / `keyboard_arrows_move_selection` |
| 4 | 钳制 + bind 族每帧生效 | `active_clamps_to_last_segment` / `bind_follows_state` |
| 5 | 段图标跟随文字态 | `segment_icon_pairs_with_segment` + 涂色同一 `color` 变量 |
| 6 | showcase 四态 + 三件套绿 | `segmented_card` + 截图 + 本次收口命令 |

**Review 备注（FYI）：**
- 点击与键盘共用 `select()` 单一入口，消息通道不会分叉。
- `paint` 不缓存 area（`&self`）；命中缓存由 `event`/`layout` 写入。
- Enter/Space 对当前段**重发**消息（Q3 裁决：与 Button 键盘语义一致）。
- 无未决 Critical / Required。

**Verification：** 上述命令 + review
**Dependencies：** T2
**Files：** `docs/specs/SPEC-segmented-control-2026-12-08.md`、`tasks/todo-segmented-control.md`
**Scope：** S
