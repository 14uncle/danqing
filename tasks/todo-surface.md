# TODO：surface 阴影绘制原语（多层伪模糊）V1

Source spec: `docs/specs/SPEC-surface-2026-12-08.md` · Plan: `tasks/plan-surface.md`
状态：**已批准**（2026-12-08 用户 `go`）

---

### T0 基线

**Description：** 确认工作区只有本 spec 范围内改动；跑三件套基线。

**Acceptance：**
- [x] `git status --porcelain` 中源码无脏改动
- [x] `cargo fmt --check` / `cargo clippy -- -D warnings` / `cargo test --lib --tests` 基线绿（932 lib + 9 集成套件）

**状态：** ✅ 完成（2026-12-08）
**Verification：** 上述命令原样执行
**Dependencies：** 无
**Files：** 无（只读）
**Scope：** XS

---

### T1 push_soft_shadow 原语

**Description：** `src/render/rect.rs` 新增 `SOFT_SHADOW_LAYERS`（8）与 `RectBatch::push_soft_shadow(rect, radius, offset, blur, color)`：每层外扩 `blur * t`、圆角 `radius + blur * t`、alpha `color.a * (1-t) * w`，由外到内绘制；`blur <= 0` 退单层。测试先行。

**Acceptance：**
- [x] blur > 0 时矩形实例数 == 层数
- [x] 由内到外尺寸单调不减、alpha 单调不增（按绘制顺序）
- [x] 整体按 offset 平移
- [x] blur == 0 退单层
- [x] 不改层号（`push_layer` 语义不变）

**状态：** ✅ 完成（2026-12-08；5 个测试：`soft_shadow_emits_one_rect_per_layer` / `soft_shadow_layers_expand_and_fade_outward` / `soft_shadow_is_offset` / `soft_shadow_zero_blur_draws_single_hard_layer` / `soft_shadow_respects_layer_depth`）
**Verification：** `cargo test --lib render::rect`
**Dependencies：** T0
**Files：** `src/render/rect.rs`
**Scope：** M

---

## Checkpoint A

- [x] `cargo test --lib render::rect` 绿
- [x] `cargo clippy -- -D warnings` 绿

---

### T2 Dropdown 弹层接入

**Description：** `src/widget/form/dropdown.rs` 的 `DropdownColors` 增加 `shadow: Shadow`（`from_theme` 取 `theme.shadow_md()`）；`paint_popup` 在打底之前铺 `push_soft_shadow`。

**Acceptance：**
- [x] paint_popup 绘制顺序：阴影层 → 打底 → 表面 → 边框
- [x] `bind_theme` 刷新时阴影参数跟随主题
- [x] 既有 Dropdown 测试全绿

**状态：** ✅ 完成（2026-12-08；新增 `popup_paints_shadow_beneath_base`；`assert_popup_grounded` 索引随阴影前缀顺移，27 Dropdown 测全绿）
**Verification：** `cargo test --lib widget::form::dropdown`
**Dependencies：** T1
**Files：** `src/widget/form/dropdown.rs`
**Scope：** S

---

### T3 showcase 演示卡

**Description：** `examples/showcase.rs` 基础页新增「阴影 surface（shadow_sm / md / lg）」卡：三块浮卡剖面并排，各铺对应 token 阴影。实机截图。

**Acceptance：**
- [x] 三档阴影肉眼可分
- [x] Dropdown 弹层实机带柔和投影
- [x] 不破坏既有卡片

**状态：** ✅ 完成（2026-12-08；截图 `target/tmp/showcase-surface-1.png`（三档卡）+ `showcase-surface-4.png`（弹层带晕））
**Verification：** `cargo build --example danqing-showcase` + 截图
**Dependencies：** T2
**Files：** `examples/showcase.rs`
**Scope：** S

---

### T4 三件套 + review + 回填

**Description：** 三件套；review；spec 标 implemented；todo 回填。

**Acceptance：**
- [x] 三件套全绿（938 lib + 9 集成套件）
- [x] spec 成功判据 6 条逐条有归属（下表）
- [x] spec / todo 回填

**状态：** ✅ 完成（2026-12-08）；改动未提交（未获提交指示）

**成功判据 → 归属：**

| # | 判据 | 归属 |
|---|---|---|
| 1 | `push_soft_shadow` 按层数铺圆角矩形，blur==0 退单层 | `soft_shadow_emits_one_rect_per_layer` / `soft_shadow_zero_blur_draws_single_hard_layer` |
| 2 | 尺寸递增 / alpha 递减自内向外、按 offset 平移 | `soft_shadow_layers_expand_and_fade_outward` / `soft_shadow_is_offset` |
| 3 | 不改层号 / 不影响布局命中 | `soft_shadow_respects_layer_depth` + 全部既有测试 |
| 4 | Dropdown 绘制顺序 阴影→打底→表面→边框 | `popup_paints_shadow_beneath_base` + `assert_popup_grounded` 顺移 |
| 5 | showcase 三档 + 弹层实机 | `ShadowDemo` + 截图 ×2 |
| 6 | 三件套全绿 | 本次收口命令（938 lib + 集成套件） |

**Review 备注（FYI）：**
- `SOFT_SHADOW_WEIGHT = 2/n` 归一内缘总 alpha 到 token 值；调参以实机观感为准，结构由测试锁定。
- 阴影实例在 `push_clip` 下按裁剪交集出实例（既有语义），贴近裁剪边缘可能被截——弹层无裁剪场景不受影响。
- `assert_popup_grounded` 的基/面断言索引随阴影前缀（SOFT_SHADOW_LAYERS）顺移，语义未变。
- 无未决 Critical / Required。

**Verification：** 上述命令 + review
**Dependencies：** T3
**Files：** `docs/specs/SPEC-surface-2026-12-08.md`、`tasks/todo-surface.md`
**Scope：** S
