# TODO：accent 前景色 token（on_accent）V1

Source spec: `docs/specs/SPEC-accent-foreground-2026-12-08.md` · Plan: `tasks/plan-accent-foreground.md`
状态：**已批准**（2026-12-08 用户 `go`）

---

### T0 基线

**Description：** 确认工作区只有本 spec 范围内改动；跑三件套记录基线。

**Acceptance：**
- [x] `git status --porcelain` 中源码改动仅 `examples/showcase.rs`（在途白字修复，本任务将改为 token）
- [x] `cargo fmt --check` / `cargo clippy -- -D warnings` / `cargo test --lib --tests` 基线绿（914 lib + 9 个集成套件）

**状态：** ✅ 完成（2026-12-08）
**Verification：** 上述命令原样执行
**Dependencies：** 无
**Files：** 无（只读）
**Scope：** XS

---

### T1 Theme::on_accent + 回归测试

**Description：** `src/theme.rs` 的 `Theme` trait 在 `accent()` 后新增带默认实现的 `on_accent()`：`contrast_ratio(Color::WHITE, accent()) >= 4.5` 返回白，否则 `background()`。测试先行：4 个测试覆盖浅色=白、暗色=页面墨、内置主题 AA、alpha 不透明。

**Acceptance：**
- [x] `LightTheme.on_accent() == Color::WHITE` 且对 accent ≥ 4.5
- [x] `DarkTheme.on_accent() == background()` 且对 accent ≥ 4.5
- [x] `SceneTheme`（深/亮样例）对 accent ≥ 4.5
- [x] 返回值 alpha == 1.0
- [x] 内置主题不覆盖该方法

**状态：** ✅ 完成（2026-12-08；4 个新增测试：`light_theme_on_accent_is_white` / `dark_theme_on_accent_falls_back_to_page_ink` / `on_accent_clears_wcag_aa_for_builtin_themes` / `on_accent_is_opaque`）
**Verification：** `cargo test --lib on_accent`
**Dependencies：** T0
**Files：** `src/theme.rs`
**Scope：** S

---

## Checkpoint A

- [x] `cargo test --lib theme` 绿
- [x] `cargo clippy -- -D warnings` 绿

---

### T2 showcase 改用 token

**Description：** `examples/showcase.rs` 中压在 accent 上的按钮标签（counter / interaction / image / audio / anim / job / drag-drop / overlay / tod / firefly / flash / sidebar 选中态）`Color::WHITE` → `t.on_accent()`；白描边（layer demo）、焦点环色不动。

**Acceptance：**
- [x] 12 处 accent 前景全部走 token
- [x] 非 accent 用途的白（描边、焦点环）保持原样
- [x] 实机截图确认浅色主题观感与当前一致（白字玉底）

**状态：** ✅ 完成（2026-12-08；截图 `target/tmp/showcase-on-accent.png`，观感与改前一致）
**Verification：** `cargo build --example danqing-showcase` + 截图
**Dependencies：** T1
**Files：** `examples/showcase.rs`
**Scope：** S

---

### T3 三件套 + review + 回填

**Description：** `cargo fmt --check` + `cargo clippy -- -D warnings` + `cargo test --lib --tests`；review；spec 标 implemented；todo 收口；记录未提交状态。

**Acceptance：**
- [x] 三件套全绿（918 lib + 9 个集成套件；fmt / clippy 绿）
- [x] spec 成功判据 6 条逐条有归属（下表）
- [x] spec / todo 回填

**状态：** ✅ 完成（2026-12-08）；改动未提交（未获提交指示）

**成功判据 → 归属：**

| # | 判据 | 归属 |
|---|---|---|
| 1 | `Theme::on_accent()` 存在且带默认实现 | `src/theme.rs` trait 方法；内置主题不覆盖 |
| 2 | 浅色主题 == 白且 ≥ 4.5 | `light_theme_on_accent_is_white` + `on_accent_clears_wcag_aa_for_builtin_themes` |
| 3 | 暗色 / 场景主题对 accent ≥ 4.5 | `dark_theme_on_accent_falls_back_to_page_ink` + `on_accent_clears_wcag_aa_for_builtin_themes` |
| 4 | showcase 不再手写白作 accent 前景 | 12 处 `.color(t.on_accent())`；仅剩白描边 / 焦点环 |
| 5 | 三件套全绿 | 本次收口命令（918 lib + 集成套件） |
| 6 | 未改默认色 / 产品仓库 | 仅 `theme.rs` 与 `showcase.rs` 两文件 |

**Review 备注（FYI）：**
- 默认实现依赖 `background()` 不透明；带 alpha 的主题需覆盖（已写进方法文档）。
- 暗色主题 accent 亮玉底 → 近黑墨字（5.25 过 AA），与"白字"直觉不同，属 Q1 已裁决的对比度优先。
- 无未决 Critical / Required。

**Verification：** 上述命令 + review
**Dependencies：** T2
**Files：** `docs/specs/SPEC-accent-foreground-2026-12-08.md`、`tasks/todo-accent-foreground.md`
**Scope：** S
