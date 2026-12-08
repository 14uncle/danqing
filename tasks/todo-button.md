# TODO：Button icon+文字（一等 API）V1

Source spec: `docs/specs/SPEC-button-2026-12-08.md` · Plan: `tasks/plan-button.md`
状态：**已批准**（2026-12-08 用户 `go`）

---

### T0 基线

**Description：** 确认工作区只有本 spec 范围内改动；跑三件套记录基线。

**Acceptance：**
- [x] `git status --porcelain` 中源码无脏改动
- [x] `cargo fmt --check` / `cargo clippy -- -D warnings` / `cargo test --lib --tests` 基线绿（918 lib + 9 集成套件）

**状态：** ✅ 完成（2026-12-08）
**Verification：** 上述命令原样执行
**Dependencies：** 无
**Files：** 无（只读）
**Scope：** XS

---

### T1 icon API + 布局

**Description：** `src/widget/base/button.rs` 增加 `icon` / `icon_size` / `icon_gap` / `icon_color` 字段（`themed` 取主题默认）与构建器；`layout` 宽度加「图标 + 间距」、子组件水平起点右移；`sync` 应用 `bind_icon_color`。测试先行。

**Acceptance：**
- [x] 默认无图标，`icon_size` / `icon_gap` / `icon_color` 取 `Theme`
- [x] 有图标宽度 = 无图标宽度 + icon_size + icon_gap
- [x] 子组件起点右移 icon_size + icon_gap
- [x] `bind_icon_color` 每帧生效
- [x] 无图标路径既有测试全绿

**状态：** ✅ 完成（2026-12-08；`default_button_has_no_icon_and_theme_defaults` / `icon_grows_layout_width_by_icon_plus_gap` / `icon_builders_override_size_and_gap` / `icon_color_binding_follows_state` 4 测）
**Verification：** `cargo test --lib widget::base::button`
**Dependencies：** T0
**Files：** `src/widget/base/button.rs`
**Scope：** M

---

### T2 绘制：图标 / 禁用 / 加载

**Description：** `paint` 正常与禁用分支先画图标（`push_icon`，`icon_color`）再画标签；loading 分支只画脉冲；图标垂直居中于控件高、水平起点 = 左 padding。

**Acceptance：**
- [x] 正常：图标实例在标签之前，尺寸 = icon_size，垂直居中
- [x] 禁用：图标 + 标签照画，遮罩仍最后
- [x] 加载：只剩 1 个脉冲实例
- [x] 图标水平起点 = 左 padding

**状态：** ✅ 完成（2026-12-08；`icon_is_vertically_centered_and_starts_at_left_padding` / `icon_paints_before_label` / `disabled_keeps_icon_under_scrim` / `loading_with_icon_paints_only_pulse` 4 测）
**Verification：** `cargo test --lib widget::base::button`
**Dependencies：** T1
**Files：** `src/widget/base/button.rs`
**Scope：** S

---

## Checkpoint A

- [x] `cargo test --lib widget::base::button` 绿（25 测）
- [x] `cargo clippy -- -D warnings` 绿

---

### T3 showcase 演示卡

**Description：** `examples/showcase.rs` 基础页新增「按钮 icon+文字」卡：accent+图标、ghost+图标、disabled、loading 四态。

**Acceptance：**
- [x] 四态肉眼可辨
- [x] loading 宽度不跳
- [x] 不破坏既有卡片

**状态：** ✅ 完成（2026-12-08；截图 `target/tmp/showcase-button-icon.png`）
**Verification：** `cargo build --example danqing-showcase` + 截图
**Dependencies：** T2
**Files：** `examples/showcase.rs`
**Scope：** S

---

### T4 三件套 + review + 回填

**Description：** 三件套；review；spec 标 implemented；todo 收口。

**Acceptance：**
- [x] 三件套全绿（926 lib + 9 集成套件）
- [x] spec 成功判据 6 条逐条有归属（下表）
- [x] spec / todo 回填

**状态：** ✅ 完成（2026-12-08）；改动未提交（未获提交指示）

**成功判据 → 归属：**

| # | 判据 | 归属 |
|---|---|---|
| 1 | `.icon` / `.icon_color` / `.bind_icon_color` / `.icon_size` / `.icon_gap` 生效 | T1 4 测 + `icon_builders_override_size_and_gap` |
| 2 | 宽 = 图标+间距+标签；高不变；垂直居中 | `icon_grows_layout_width_by_icon_plus_gap` / `icon_is_vertically_centered_and_starts_at_left_padding` |
| 3 | disabled 遮罩压图标；loading 只留脉冲；宽度稳定 | `disabled_keeps_icon_under_scrim` / `loading_with_icon_paints_only_pulse` + 截图 |
| 4 | 无图标零变化 | `default_button_has_no_icon_and_theme_defaults` + 全部既有 Button 测试 |
| 5 | showcase 四态 | `icon_text_button_card` + 截图 |
| 6 | 三件套全绿 | 本次收口命令（926 lib + 集成套件） |

**Review 备注（FYI）：**
- 图标默认色 `on_accent()`：ghost/自定义底色产品需 `.icon_color` 覆盖（与文字色同源）。
- 约窄约束下图标不挤压文字（图标宽恒占位）；极端窄容器仍是原有截断行为，未新增省略逻辑。
- 无未决 Critical / Required。

**Verification：** 上述命令 + review
**Dependencies：** T3
**Files：** `docs/specs/SPEC-button-2026-12-08.md`、`tasks/todo-button.md`
**Scope：** S
