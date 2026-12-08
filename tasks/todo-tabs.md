# TODO：Tabs 导航 icon+文字（IconKind）V1

Source spec: `docs/specs/SPEC-tabs-2026-12-08.md` · Plan: `tasks/plan-tabs-icon.md`
状态：**已批准**（2026-12-08 用户 `go`）

---

### T0 基线

**Description：** 确认工作区只有本 spec 范围内改动；跑三件套基线。

**Acceptance：**
- [x] `git status --porcelain` 中源码无脏改动
- [x] `cargo fmt --check` / `cargo clippy -- -D warnings` / `cargo test --lib --tests` 基线绿（926 lib + 9 集成套件）

**状态：** ✅ 完成（2026-12-08）
**Verification：** 上述命令原样执行
**Dependencies：** 无
**Files：** 无（只读）
**Scope：** XS

---

### T1 TabIcon 枚举 + .tab_icon

**Description：** `src/widget/view/tabs.rs` 把 `icons` 改为 `Vec<Option<TabIcon>>`；新增 `.tab_icon(IconKind)`（补齐/覆盖规则同 `.icon`）；`paint_image` 改为只处理 `Rgba`。测试先行：宽度增量、后设者覆盖。

**Acceptance：**
- [x] `.tab_icon` 生效且计入标题宽（icon_size + icon_gap）
- [x] 同页签后设者覆盖
- [x] RGBA `.icon` 编译与行为不变

**状态：** ✅ 完成（2026-12-08；`vector_icon_grows_title_width` / `later_icon_call_wins` 2 测）
**Verification：** `cargo test --lib widget::view::tabs`
**Dependencies：** T0
**Files：** `src/widget/view/tabs.rs`
**Scope：** M

---

### T2 矢量图标绘制与四态颜色

**Description：** `paint` 在 hover 底色后、文字前画矢量图标，颜色按页签态（禁用 / 选中 / hover / 其余）与文字同源；纵向行偏移由 `icon_rects` 保证。补测试：四态取色、禁用、纵向第二行、RGBA 回归。

**Acceptance：**
- [x] 矢量图标实例在 TextBatch，颜色 == 对应 `color_*`
- [x] 禁用页签图标用 `color_disabled`
- [x] 纵向第二行图标 y 含行偏移
- [x] RGBA 图标仍只出现在 ImageBatch

**状态：** ✅ 完成（2026-12-08；`vector_icon_paints_with_tab_text_color` / `vector_icon_uses_disabled_color` / `vector_icon_vertical_mode_uses_row_offset` / `rgba_icon_still_goes_through_image_batch` 4 测）
**Verification：** `cargo test --lib widget::view::tabs`
**Dependencies：** T1
**Files：** `src/widget/view/tabs.rs`
**Scope：** S

---

## Checkpoint A

- [x] `cargo test --lib widget::view::tabs` 绿（34 测）
- [x] `cargo clippy -- -D warnings` 绿

---

### T3 showcase 导航演示

**Description：** `examples/showcase.rs` 导航页新增/改造一个 4 项 icon+文字 Tabs（陪谈/台账/复盘/设置），选中 / hover / 禁用可见。

**Acceptance：**
- [x] icon+文字四态肉眼可辨（禁用至少一项）
- [x] 不破坏既有 Tabs 卡

**状态：** ✅ 完成（2026-12-08；截图 `target/tmp/showcase-tabs-icon.png`，导航页）
**Verification：** `cargo build --example danqing-showcase` + 截图
**Dependencies：** T2
**Files：** `examples/showcase.rs`
**Scope：** S

---

### T4 三件套 + review + 回填

**Description：** 三件套；review；spec 标 implemented；todo 回填。

**Acceptance：**
- [x] 三件套全绿（932 lib + 9 集成套件）
- [x] spec 成功判据 6 条逐条有归属（下表）
- [x] spec / todo 回填

**状态：** ✅ 完成（2026-12-08）；改动未提交（未获提交指示）

**成功判据 → 归属：**

| # | 判据 | 归属 |
|---|---|---|
| 1 | `.tab_icon` 生效且配对规则同 `.icon` | `later_icon_call_wins` + `set_icon` 共用槽位 |
| 2 | 矢量图标计入布局（横向/纵向一致） | `vector_icon_grows_title_width` + `vector_icon_vertical_mode_uses_row_offset` |
| 3 | 四态颜色与文字同源、禁用压淡 | `vector_icon_paints_with_tab_text_color` / `vector_icon_uses_disabled_color` |
| 4 | RGBA 路径零变化 | `rgba_icon_still_goes_through_image_batch` + 全部既有 Tabs 测试 |
| 5 | showcase 演示三态 | `tabs_icon_card` + 截图 |
| 6 | 三件套全绿 | 本次收口命令（932 lib + 集成套件） |

**Review 备注（FYI）：**
- 矢量图标进文本层：与文字同层，弹层遮挡语义优于 image 层（副作用，已在此注明）。
- 同页签 `.icon` 与 `.tab_icon` 后设者覆盖；两入口共用 `set_icon`。
- 无未决 Critical / Required。

**Verification：** 上述命令 + review
**Dependencies：** T3
**Files：** `docs/specs/SPEC-tabs-2026-12-08.md`、`tasks/todo-tabs.md`
**Scope：** S
