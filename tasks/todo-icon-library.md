# TODO：图标库补全与框架将就图标收编（icon-library）

Source spec: `docs/specs/SPEC-icon-library-2026-12-15.md` · Plan: `tasks/plan-icon-library.md`
所属能力地图：`docs/specs/capability-map-ui-enrich-v2-2026-12-15.md` → module `icon-library`
状态：**待用户批准**（批准前不编码）
五阶段：spec ✅（已批）→ **plan（本文件）→ build（TDD red→green）→ review（变异验证）→ code-simplify**

---

### T0 干净基线

**Description：** 只读确认工作树状态（当前既有：`Cargo.lock` 修改 + 若干未跟踪 docs；本线新增 spec/capability-map 未跟踪）。跑三件套记录基线，不改任何代码。

**Acceptance：**
- [x] `git status --short` 记录在案，确认无与本线冲突的未提交源码改动（既有 `Cargo.lock` 修改 + 既有未跟踪 docs；本线不 stage 这些文件）
- [x] `cargo fmt --check` 基线通过
- [x] `cargo clippy -- -D warnings` 基线零警告
- [x] `cargo test --lib --tests` 基线全绿（lib 1024 passed / 1 ignored；集成 9 套共 62 passed）

**状态：** ✅ 完成（2026-12-15；基线全绿，既有无关工作树改动原样保留）
**Verification：** 上述命令原样执行
**Dependencies：** 无
**Files：** 无（只读）
**Scope：** XS

---

### T1 新增 8 图标资产 + IconKind 68 + 计数测试

**Description：** 拉取 IconPark `8dc132d` 源到 `_iconpark_tmp/`（不入仓）；`manifest.txt` 末尾追加 8 行（Minimize=minus / Maximize=square / Restore=copy / Eye=preview-open / EyeClose=preview-close / Keyboard=keyboard / Merge=merge / Columns=column）；跑 `tools/gen_iconpark_svg.py` → 新增 7 个 SVG；`cargo run --example gen_icon_masks` → 新增 7 个 64×64 A8 掩码；`python tools/gen_icon_assets.py` 重生成 `icon_assets.rs`；`IconKind` 在 `Tips` 后追加 8 变体 + 中文文档注释，`ALL` 扩到 68；更新计数测试（`icon.rs` 60→68、`tests/iconpark_assets.rs` 60→68、测试名去 `sixty`）；`examples/showcase.rs` 24px 切分改 `[..34]` / `[34..]`；`examples/gen_icon_masks.rs` 注释去「60」硬写。

**Acceptance：**
- [x] `assets/icons/iconpark/svg/` 新增 `minus` `square` `preview-open` `preview-close` `keyboard` `merge` `column` 7 个 SVG；`copy.svg` 重生成零 diff
- [x] `assets/icons/iconpark/masks/` 新增对应 7 个 `.a8`（各 4096B、alpha 非全零）；既有 60 枚掩码零 diff（`git status` 可证；共 67 个唯一掩码，`copy` 共用）
- [x] `manifest.txt` 68 条，末尾 8 行与 spec §1 一致、顺序同 `IconKind::ALL`
- [x] `IconKind::ALL.len() == 68`；既有 60 项名 / 序 / id 不变；`Restore` 与 `Copy` 掩码字节一致
- [x] `icon_assets.rs` 68 项（`Restore` / `Copy` 同引 `copy.a8`）
- [x] `cargo test --lib --tests` 全绿（lib 1026 passed / 1 ignored；集成 62 passed）；`tests/iconpark_assets.rs` 68 断言 + 资产完整性通过
- [x] 预览图 `target/tmp/iconpark-preview.png` 人工看：7 个新掩码语义可辨（minus / square / copy / preview-open / preview-close / keyboard / merge / column 均可见）

**状态：** ✅ 完成（2026-12-15；IconPark `8dc132da4c85671ba6a5962c87aa2bdafbf158e9` 源拉取至 `_iconpark_tmp/`，生成 68 SVG / 67 唯一掩码，既有资产零 diff）
**Verification：** `python tools/gen_iconpark_svg.py _iconpark_tmp/iconpark-8dc132d` → `cargo run --example gen_icon_masks` → `python tools/gen_icon_assets.py` → `cargo test --lib --tests`；`git status --short assets/icons/iconpark`
**Dependencies：** T0
**Files：** `assets/icons/iconpark/manifest.txt`、`assets/icons/iconpark/svg/*.svg`、`assets/icons/iconpark/masks/*.a8`、`src/widget/base/icon.rs`、`src/widget/base/icon/icon_assets.rs`、`tests/iconpark_assets.rs`、`examples/showcase.rs`、`examples/gen_icon_masks.rs`
**Scope：** M

---

## Checkpoint A（图标库扩充完成）

- [x] 68 枚枚举 / manifest / ALL / icon_assets 四处顺序一致
- [x] 新增资产齐 + 既有资产零 diff
- [x] 三件套绿
- [x] 预览图人工确认 7 枚新图标语义

---

### T2 内部绘制 helper（`push_icon_mask`）

**Description：** 在 `src/widget/base/icon.rs` 增 crate 内部 helper：`pub(crate) fn push_icon_mask(texts: &mut TextBatch, kind: IconKind, rect: Rect, color: Color)`，内部调 `texts.push_icon(kind.id(), kind.mask(), MASK_SIZE, rect, color)`；经 `src/widget/base/mod.rs` `pub(crate)` 导出（供 `form` / `title_bar` 用）。`Icon::paint` 改走该 helper（行为逐值不变），补一条测试锁 helper 等价 `push_icon` 产出（图标实例落点 / 尺寸 / 颜色）。

**Acceptance：**
- [x] `push_icon_mask` 存在且 crate 内 `form` / `title_bar` 可访问，产品外部不可见（随 T3 首个使用方在 `base/mod.rs` 加 `pub(crate)` 导出；当下 `Icon::paint` 同模块调用）
- [x] `Icon::paint` 改走 helper 后 `widget::base::icon` 既有测试全绿（落点 / 尺寸 / 颜色不变）
- [x] 新增 helper 测试：给定 `IconKind::Check` + 16×16 rect，`TextBatch` 收到恰 1 个实例且矩形 / 颜色匹配

**状态：** ✅ 完成（2026-12-15；`push_icon_mask` 单点 helper + 红灯锁测试）
**Verification：** `cargo test --lib widget::base::icon` + 全量 `cargo test --lib --tests`
**Dependencies：** T1
**Files：** `src/widget/base/icon.rs`、`src/widget/base/mod.rs`
**Scope：** S

---

### T3 IconInput 收编

**Description：** `src/widget/form/icon_input.rs`：删私有 `enum IconKind { Magnifier, Eye }`、`paint_magnifier`、`paint_eye`、`MAG_RADIUS` / `MAG_THICKNESS` / `EYE_LENS_W` / `EYE_LENS_H` / `EYE_PUPIL_D` 与 `push_diagonal` 引用；字段 `icon_kind` 类型改为 `crate::widget::IconKind`（默认 `Search`，`.eye()` 置 `Eye`）；增纯函数 `glyph_kind(icon_kind, eye_open) -> IconKind`（`Search` 恒 `Search`；`Eye` → 睁 `Eye` / 闭 `EyeClose`）；`paint` 在 `icon_rect` 内居中画 16×16 槽（新常量 `ICON_GLYPH_SIZE = 16.0`），经 `push_icon_mask` + 既有颜色 / pressed 0.7 缩放；hover 底 / 焦点边框 / 裁剪 / 事件状态机不变。TDD：先改/加红测（`glyph_kind` 形态选择 + `paint` 产 1 个图标实例落点断言 + 旧 pupil 几何测试改写），实现后转绿。

**Acceptance：**
- [x] `icon_input.rs` 内无私有 `IconKind`、`paint_magnifier`、`paint_eye`、`MAG_*` / `EYE_*` 常量、`push_diagonal` 调用
- [x] 默认形态走 `Search`；`.eye()` + `eye_open` 真 → `Eye`，假 → `EyeClose`
- [x] `paint` 后 `TextBatch` 收到恰 1 个图标实例，rect = `icon_rect` 内居中 16×16；`RectBatch` 不再含放大镜/眼睛几何
- [x] 既有测试零回退：睁闭绑定、点击产消息、hover 底、pressed 缩放、焦点、裁剪、布局尺寸（`masked_passthrough` 过滤掉右侧图标实例，正文 2 掩码字形断言保留）
- [x] 新增/改写测试红→绿（红灯：`glyph_kind` 缺失 + 公开 `IconKind` 变体不可解析；绿：14 测全过）

**状态：** ✅ 完成（2026-12-15；`glyph_kind` 纯函数 + 16×16 掩码居中槽 `ICON_GLYPH_SIZE`；`push_icon_mask` 经 `base/mod.rs` pub(crate) 导出）
**Verification：** `cargo test --lib widget::form::icon_input`
**Dependencies：** T2
**Files：** `src/widget/form/icon_input.rs`
**Scope：** M

---

### T4 CloseButton 收编

**Description：** `src/widget/base/close_button.rs`：删 `paint_x` 与 `push_diagonal` 引用；`paint` 用 `push_icon_mask` 在 `area` 内居中画 16×16 `IconKind::Close`（新常量 `CLOSE_GLYPH_SIZE = 16.0`）；注释同步改掩码表述；`paint` 签名用 `texts`（原 `_texts` 更名）。颜色口径 `symbol_color × (pressed ? 0.7 : 1.0)`、hover 底、焦点环、事件状态机不变。TDD：先加红测（paint 后 `TextBatch` 恰 1 个图标实例 16×16 居中 + resting `RectBatch.len()==0`），实现后转绿。

**Acceptance：**
- [x] `close_button.rs` 内无 `paint_x` / `push_diagonal`
- [x] `paint` 后 `TextBatch` 恰收到 1 个 `Close` 图标实例（16×16 居中）
- [x] resting 态 `RectBatch.len() == 0`（符号不再进矩形批）；hover / focus 仍画对应矩形，`focused_close_button_paints_an_extra_stroke` 仍绿
- [x] 颜色绑定 / pressed / 点击 / 键盘 / 离窗既有测试零回退
- [x] 新增测试红→绿（红灯：`texts.len() == 0` vs 1；绿：11 测全过）

**状态：** ✅ 完成（2026-12-15；`CLOSE_GLYPH_SIZE = 16` 居中掩码，颜色 / pressed 0.7 缩放 / 焦点环不变）
**Verification：** `cargo test --lib widget::base::close_button`
**Dependencies：** T2
**Files：** `src/widget/base/close_button.rs`
**Scope：** S

---

## Checkpoint B（框架内将就图标清零）

- [x] `grep -rn "paint_magnifier\|paint_eye\|paint_x" src/` 无命中（或仅测试注释以外无实现）
- [x] 三件套绿（`fmt --check` + `clippy -D warnings` + `test --lib --tests`：lib 1030 passed / 1 ignored；集成 62 passed）
- [x] `IconInput` / `CloseButton` 既有行为测试零回退

---

### T5 展示 + 三件套 + review + code-simplify + 回填

**Description：** `cargo run --example danqing-showcase` 人工看一眼图标卡 68 枚（12/16/24px）、`IconInput` 搜索框与密码框睁闭两态、`CloseButton` 悬停/按下/持焦；跑三件套；按 `/agent-skills:code-review-and-quality` 评审（含变异验证：至少证明「Restore 改回不共享 / 图标形态选择退 Search / CloseButton 退手绘」会被测试抓到）；code-simplify 收尾；删除 `_iconpark_tmp/`；回填 spec `Status: implemented`、success criteria 逐条勾、todo 状态与完成日期。

**Acceptance：**
- [x] showcase 实机三项（图标卡 / IconInput / CloseButton）无异常——机器侧 `cargo build --example danqing-showcase` 通过；实机观感归人工走查 W1–W3（待用户）
- [x] `cargo fmt --check` + `cargo clippy -- -D warnings` + `cargo test --lib --tests` 全绿（lib 1031 passed / 1 ignored；集成 62 passed）
- [x] code review 记录（含变异验证结论与修复项）——变异 A/B/C/D 均红；补 `TextBatch::icon_mask_ids` 断言锁掩码 id（变异 A 原缺口已闭）
- [x] code-simplify 记录（行为零变化）——抽 `push_icon_mask_centered` 收口三处夹取+居中几何；补 helper 单测
- [x] `_iconpark_tmp/` 已删；工作树只含本模块改动
- [x] spec `Status: implemented` + 判据回填；todo 全部勾选

**状态：** ✅ 完成（2026-12-15；review 变异验证 + simplify + spec/todo 回填；W1–W3 实机观感待用户走查）
**Verification：** 三件套 + showcase 实机；`git status --short`
**Dependencies：** T1 / T2 / T3 / T4
**Files：** `docs/specs/SPEC-icon-library-2026-12-15.md`、`tasks/todo-icon-library.md`、`tasks/plan-icon-library.md`
**Scope：** S

---

## Checkpoint C：完成

- [x] spec 成功判据 1–8 逐条有归属且勾选（第 8 条机器侧 showcase 编译通过，实机观感归 W1–W3）
- [x] 两处框架将就图标（IconInput / CloseButton）已清零手绘
- [x] 三件套绿 + review / code-simplify 收口
- [x] 下一步：用户批准后写 `titlebar-caption` spec

## 人工走查（用户执行，可在 T5 后）

- [ ] W1 showcase 图标卡 68 枚 12/16/24px 观感：新 8 枚清晰不糊
- [ ] W2 IconInput 搜索框放大镜、密码框睁/闭眼两态一眼可辨
- [ ] W3 CloseButton 悬停底、按下变暗、持焦焦点环正常，× 线条清晰
