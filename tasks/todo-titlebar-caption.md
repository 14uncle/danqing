# TODO：标题栏三键图标化（titlebar-caption）

Source spec: `docs/specs/SPEC-titlebar-caption-2026-12-15.md` · Plan: `tasks/plan-titlebar-caption.md`
所属能力地图：`docs/specs/capability-map-ui-enrich-v2-2026-12-15.md` → module `titlebar-caption`
状态：**待批准**（批准前不编码）
五阶段：spec ✅（已批）→ **plan（本文件）→ build（TDD red→green）→ review（变异验证）→ code-simplify**

---

### T0 干净基线

**Description：** 只读确认工作树状态并跑三件套记录基线；不触碰既有无关改动（`Cargo.lock` / 既有未跟踪 docs）。

**Acceptance：**
- [x] `git status --short` 记录在案（既有 `Cargo.lock` 修改 + 既有未跟踪 docs；本线仅 spec/plan/todo 新文件；不触碰既有改动）
- [x] `cargo fmt --check` 通过
- [x] `cargo clippy -- -D warnings` 零警告
- [x] `cargo test --lib --tests` 全绿（lib 1031 passed / 1 ignored；集成 62 passed）

**状态：** ✅ 完成（2026-12-15；基线全绿）
**Verification：** 上述命令原样执行
**Dependencies：** 无
**Files：** 无（只读）
**Scope：** XS

---

### T1 `button_icon_kind` + Standard 三键切掩码

**Description：** `src/widget/title_bar.rs`：新增常量 `CAPTION_GLYPH_RATIO: f32 = 0.8`（本任务先启用它；Traffic 常量 T2 加）；新增 `TitleBar::button_icon_kind(&self, role: ButtonRole) -> IconKind`（Close→Close、Minimize→Minimize、Maximize→`is_maximized ? Restore : Maximize`）；Standard 分支 `paint` 改 `push_icon_mask_centered(texts, self.button_icon_kind(role), icon, icon.size.width * CAPTION_GLYPH_RATIO, self.button_symbol_color(role))`（`icon = button_icon_rect(bg)`）；导入 `crate::widget::base::push_icon_mask_centered`。TDD：先新增映射测试 `button_icon_kind_maps_style_and_role` + 改写 `default_maximize_shows_single_square` / `maximized_shows_restore_icon` 为掩码 id + 16×16 落点断言 → 红；再实现 → 绿。`paint_button_symbol` 此任务保留（TrafficLights 仍用）。

**Acceptance：**
- [x] `button_icon_kind` 映射与 spec §1 一致（Standard 常态 Maximize、最大化 Restore；TrafficLights Maximize 恒 Plus）
- [x] Standard 默认三键 `TextBatch::icon_mask_ids()` = `[Close, Minimize, Maximize]` id 升序集合；`set_maximized(true)` 后 = `[Close, Minimize, Restore]`（Maximize id 消失、Restore 出现）
- [x] 图标实例落点 = 各 button 中心居中 `button_size × 0.8`（默认 16×16）方形；`RectBatch` 不再含 Standard 符号手绘矩形
- [x] 既有测试零回退（hover / click / 拖拽 / 双击 / embed / LOGO；`embedded_tab_text_shares_title_baseline` 过滤掉右侧三键图标实例后的文字基线断言仍精确）
- [x] 测试红→绿记录（红灯：`button_icon_kind` / `CAPTION_GLYPH_RATIO` / `IconKind` 缺失 + 旧手绘断言；绿：title_bar 42 测全过）
- 注：旧手绘几何 helper `count_hollow_square_rects_at` / `maximize_symbol_rects` 随测试改写在本任务一并删除

**状态：** ✅ 完成（2026-12-15；Standard 三键改 `push_icon_mask_centered`，默认 16×16 居中图标；`paint_button_symbol` 暂留给 TrafficLights）
**Verification：** `cargo test --lib widget::title_bar`
**Dependencies：** T0
**Files：** `src/widget/title_bar.rs`
**Scope：** M

---

## Checkpoint A

- [x] Standard 三键掩码 id / 落点测试通过
- [x] `cargo test --lib widget::title_bar` 全绿（42 测）
- [x] 三件套绿（lib 1032 passed / 1 ignored；集成 62 passed）

---

### T2 TrafficLights 切掩码 + pressed 反馈 + 删手绘

**Description：** `src/widget/title_bar.rs`：新增常量 `TRAFFIC_GLYPH_RATIO: f32 = 0.75`、`TRAFFIC_PRESSED_SCALE: f32 = 0.8`；TrafficLights 分支 `paint`：圆填充色按下时 RGB × 0.8（alpha 不变）、否则 `traffic_color(role)`；`hovered || pressed` 时用 `push_icon_mask_centered(texts, self.button_icon_kind(role), circle, circle.size.width * TRAFFIC_GLYPH_RATIO, TRAFFIC_GLYPH_COLOR)` 画符号；删除 `paint_button_symbol`、`paint_hollow_square` 及测试 helper `count_hollow_square_rects_at` / `maximize_symbol_rects`；同步字段注释（`is_maximized` 决定 □/□□ → Maximize/Restore 掩码）。TDD：先改写 3 个 traffic 测试 + 新增 `traffic_lights_pressed_darkens_circle_and_keeps_glyph` → 红；再实现 → 绿。

**Acceptance：**
- [x] `paint_button_symbol` / `paint_hollow_square` / `count_hollow_square_rects_at` / `maximize_symbol_rects` 已删（后两者 T1 随测试改写删）
- [x] TrafficLights resting：三圆主题色不变；`icon_mask_ids()` 为空；`RectBatch` 无符号矩形
- [x] TrafficLights hover：`icon_mask_ids()` 恰为该键映射 id；图标 9×9 居中于圆（落点吸附像素格，测试 helper 同口径 `.round()`）
- [x] TrafficLights pressed：该圆颜色 = 主题色 RGB × 0.8（alpha 不变），其余两圆不变；符号仍显示（`hovered || pressed`，含 hover 丢失子断言）
- [x] `traffic_lights_unaffected_by_is_maximized` 改写后仍锁「TrafficLights 最大化恒 Plus，不受 `is_maximized` 影响」
- [x] 测试红→绿记录（红灯：常量缺失；实现后 `traffic_lights_hover_shows_glyph` 因像素吸附 13.5→14 / 15.5→16 暴露测试 helper 未按 `push_icon` 吸附口径计算 → helper 加 `snapped_icon_rect` 后绿）

**状态：** ✅ 完成（2026-12-15；TrafficLights 符号掩码化 + pressed 圆色 × 0.8 / `hovered || pressed` 显符号；手绘函数清零）
**Verification：** `cargo test --lib widget::title_bar`
**Dependencies：** T1
**Files：** `src/widget/title_bar.rs`
**Scope：** M

---

## Checkpoint B

- [x] `grep -n "paint_button_symbol\|paint_hollow_square" src/widget/title_bar.rs` 无命中
- [x] 三件套绿（`fmt --check` + `clippy -D warnings` + `test --lib --tests`：lib 1033 passed / 1 ignored；集成 62 passed）
- [x] 既有行为测试零回退

---

### T3 收口（showcase + review + code-simplify + 回填）

**Description：** `cargo build --example danqing-showcase`；按 `/agent-skills:code-review-and-quality` 评审并做变异验证（至少：Maximize/Restore 互换、TrafficLights pressed 不加深、TrafficLights hover 不画图标、Standard 画错图标各应红）；code-simplify 收尾；回填 spec `Status: implemented` + 成功判据 1–8 + todo 全勾。

**Acceptance：**
- [x] `cargo build --example danqing-showcase` 通过（实机视觉走查归用户 W1–W2）
- [x] `cargo fmt --check` + `cargo clippy -- -D warnings` + `cargo test --lib --tests` 全绿（lib 1033 passed / 1 ignored；集成 62 passed）
- [x] 变异验证记录（4 组全部抓红：A Maximize↔Restore 互换；B TrafficLights pressed 不加深；C hover 丢符号；D Standard 画错图标）
- [x] code-simplify 记录（行为零变化）——`scale_rgb` 收口 0.7 / 0.85 / TRAFFIC_PRESSED_SCALE 三处 RGB 缩放
- [x] spec `Status: implemented` + 判据回填；todo 全部勾选

**状态：** ✅ 完成（2026-12-15；review 变异验证全捕获 + simplify + spec/todo 回填；W1–W2 实机观感待用户走查）
**Verification：** 三件套 + showcase 编译；`git status --short`
**Dependencies：** T1 / T2
**Files：** `docs/specs/SPEC-titlebar-caption-2026-12-15.md`、`tasks/todo-titlebar-caption.md`、`tasks/plan-titlebar-caption.md`
**Scope：** S

---

## Checkpoint C：完成

- [x] spec 成功判据 1–8 逐条有归属且勾选（第 8 条机器侧通过，实机观感归 W1–W2）
- [x] 标题栏手绘符号清零（`paint_button_symbol` / `paint_hollow_square` 删除）
- [x] 三件套绿 + review / code-simplify 收口
- [x] 下一步：进入产品模块 `clipboard-adoption` / `loglens-adoption` / `weilu-adoption`（先写 spec）

## 人工走查（用户执行，可在 T3 后）

- [ ] W1 Standard 标题栏：三键图标清晰（最小化 —、最大化 □、还原 □□、关闭 ×）；hover 底色/关闭反白、按下状态正常；浅/深主题各一次
- [ ] W2 TrafficLights（macOS 样式走查可用测试样式）：三色圆常态、hover 显符号、按下圆加深且符号可见
