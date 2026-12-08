# TODO：图标后端换为 IconPark（文本图集 alpha 掩码）

Source spec: `docs/specs/SPEC-iconpark-2026-12-08.md` · Plan: `tasks/plan-iconpark.md`
状态：**待用户批准**（批准前不编码）

---

### T0 干净基线

**Description：** 工作区仍有另一会话的未提交改动（`src/app.rs`、`src/widget/base/markdown.rs`、`src/widget/layout/box_.rs`、`src/widget/view/scrollable.rs`、`src/window/handler.rs`）。T7 会改 `markdown.rs`，必须先由用户提交或 stash；随后跑三件套记录基线，不改代码。

**Acceptance：**
- [ ] 上述 5 个文件不再处于未提交状态（或用户明确授权处理方式）
- [ ] `cargo test --lib --tests` 基线结果记录
- [ ] `cargo clippy -- -D warnings` 基线结果记录

**状态：** 未开始
**Verification：** 上述命令原样执行
**Dependencies：** 无
**Files：** 无（只读）
**Scope：** XS

---

### T1 生成 60 个 outline SVG + manifest + LICENSE/NOTICE

**Description：** 从已克隆的 IconPark `8dc132d` 生成 60 个官方 outline 主题 SVG：写 `tools/gen_iconpark_svg.py`，读 `packages/svg/src/icons/<Pascal>.ts`，按官方 `IconConverter` 映射替换颜色（`colors[0]/[2]` → `#000`、`colors[1]/[3]` → `none`、strokeWidth → 4、linecap/linejoin → round），输出到 `assets/icons/iconpark/svg/<id>.svg`；写 `manifest.txt`（IconKind=id）与 LICENSE/NOTICE。

**Acceptance：**
- [x] 60 个 SVG 与 spec §1 清单一致，文件名 = IconPark id
- [x] 每个 SVG 可被 resvg 解析；fill-only 图标（More 等）仍有可见填充（T2 生成掩码时 60 个全部解析通过）
- [x] `manifest.txt` 60 行，IconKind 名与 spec 一致
- [x] `LICENSE`（Apache 2.0 全文）+ `NOTICE`（bytedance/iconpark 署名）入仓

**状态：** ✅ 生成完成（2026-12-08；60 SVG + manifest + LICENSE/NOTICE + 生成脚本；resvg 解析待 T2）
**Verification：** 运行脚本；`ls assets/icons/iconpark/svg | wc -l` = 60；抽 5 个 SVG 用 resvg 渲染不报错
**Dependencies：** T0
**Files：** `tools/gen_iconpark_svg.py`、`assets/icons/iconpark/manifest.txt`、`assets/icons/iconpark/svg/*.svg`、`assets/icons/iconpark/LICENSE`、`assets/icons/iconpark/NOTICE`
**Scope：** M

---

### T2 生成 60 个 64×64 A8 掩码 + 预览

**Description：** 写 `examples/gen_icon_masks.rs`（用 dev 依赖 `resvg`）：读 `assets/icons/iconpark/svg/`，64×64 渲染，取 alpha 写 `assets/icons/iconpark/masks/<id>.a8`；同时输出一张预览 PNG 供人工核对。

**Acceptance：**
- [x] 60 个 `.a8`，每个恰好 64×64 = 4096 字节
- [x] 每个掩码 alpha 非全零
- [x] 预览图上 60 个图标语义可辨，无空白/糊成一坨（`target/tmp/iconpark-preview.png` 人工确认）

**状态：** ✅ 完成（2026-12-08；`gen_icon_masks` 生成 60 掩码，`tests/iconpark_assets.rs` 2 测绿）
**Verification：** `cargo run --example gen_icon_masks`；检查文件数与预览图
**Dependencies：** T1
**Files：** `examples/gen_icon_masks.rs`、`assets/icons/iconpark/masks/*.a8`
**Scope：** M

---

## Checkpoint A（资产）

- [ ] 60 SVG + 60 A8 + manifest + LICENSE/NOTICE 齐全
- [ ] 预览人工过一遍，语义可辨
- [ ] 用户确认资产清单后进入引擎阶段

---

### T3 GlyphAtlas::get_or_insert_mask

**Description：** 在 `src/text/atlas.rs` 增加 `masks: HashMap<(u16, u16), GlyphInfo>` 与 `get_or_insert_mask(id, px, width, height, data)`；复用现有 bucket 分配器、1px 内边距、dirty 区域；`bearing_x/y = 0`、`advance = width`。

**Acceptance：**
- [x] 首次插入返回正确 UV/尺寸；二次同键命中缓存
- [x] 1px 内边距生效；dirty 区域覆盖整个图标 + 内边距
- [x] 图集满返回 `AtlasError::FullMask`，不 panic
- [x] 不破坏既有字形测试

**状态：** ✅ 完成（2026-12-08；`get_or_insert_mask` + `mask_count`，5 个掩码单测绿）
**Verification：** `cargo test --lib text::atlas`
**Dependencies：** T0
**Files：** `src/text/atlas.rs`
**Scope：** S

---

### T4 TextBatch::push_icon

**Description：** 在 `src/render/text.rs` 增加 `push_icon(id, src, src_px, rect, color)`：逻辑 rect × scale → 物理；从 64px 掩码双线性缩放到目标物理 px；入图集/命中缓存；push `GlyphInstance`（落点吸附物理像素格、UV、线性色、裁剪、层标记）。缩放函数放 `text/atlas.rs` 并单测。

**Acceptance：**
- [x] 每次调用 push 一个图标实例，尺寸 = 逻辑尺寸 × scale
- [x] 颜色为线性空间且随实例色变化
- [x] UV 指向该图标在图集中的区域
- [x] `push_layer` 后图标属于当前层
- [x] 0/负尺寸 no-op；同 (id, px) 不重复插入图集

**状态：** ✅ 完成（2026-12-08；`resize_alpha` 4 测 + `push_icon` 5 测全绿）
**Verification：** `cargo test --lib render::text`
**Dependencies：** T0、T3
**Files：** `src/render/text.rs`、`src/text/atlas.rs`
**Scope：** M

---

## Checkpoint B（引擎）

- [ ] `cargo test --lib text::atlas` + `render::text` 全绿
- [ ] 层标记测试证明图标随文本层走，不跨层盖弹层

---

### T5 IconKind 60 + icon_assets 映射

**Description：** 把 `IconKind` 从 25 扩到 60（spec §1 清单），保留原有名字；生成 `src/widget/base/icon_assets.rs`（`MASK_SIZE = 64`、`kind → include_bytes!` 映射、`id()`）；`ALL` 长度 60；每个 kind 有非空掩码。

**Acceptance：**
- [x] `IconKind::ALL.len() == 60`，无重复
- [x] 每个 kind 的掩码存在、64×64、alpha 非全零
- [x] `id()` 稳定（= ALL 下标），`mask()` 返回 `&'static [u8]`
- [x] 原有 25 个名字全部保留

**状态：** ✅ 完成（2026-12-08；60 变体 + 生成 `icon_assets.rs`；`all_kinds_count_is_60` / `id_matches_all_index` / `every_kind_has_a_non_empty_64px_mask` + manifest 顺序测试）
**Verification：** `cargo test --lib widget::base::icon`
**Dependencies：** T2、T3、T4
**Files：** `src/widget/base/icon.rs`、`src/widget/base/icon_assets.rs`（生成）、`src/widget/base/mod.rs`
**Scope：** M

---

### T6 Icon 组件切后端 + 删手绘

**Description：** `Icon::paint` 从 `rects` 改调 `texts.push_icon(...)`；删除 `paint_icon`、`push_arc`、`stroke_width` 与 25 个手绘 match；更新 `Icon` 单测（布局/主题/绑定保留，绘制断言改为 TextBatch 实例）；`IconButton`/`Markdown` 的 `paint_icon` import 暂时保留到 T7。

**Acceptance：**
- [x] `Icon` 不再向 `RectBatch` 画任何东西
- [x] `paint_icon` / `push_arc` / `stroke_width` 从 `icon.rs` 删除
- [x] `Icon` 布局/主题/绑定测试全绿；绘制测试断言实例落点/尺寸/颜色
- [x] `IconButton` / `Markdown` 同批迁移（避免中间态编译失败）

**状态：** ✅ 完成（2026-12-08；`Icon::paint` 改走 `TextBatch::push_icon`，手绘后端整体删除）
**Verification：** `cargo test --lib widget::base::icon`
**Dependencies：** T5
**Files：** `src/widget/base/icon.rs`、`src/widget/base/mod.rs`、`src/widget/mod.rs`
**Scope：** M

**风险备注：** `paint_icon` 被 `IconButton` / `Markdown` 引用；T6 删除后必须同批改完这两个调用点，或先保留一个 `#[deprecated]` 转发。计划把 T6 与 T7 作为同一提交批次，避免中间态编译失败。

---

### T7 IconButton / Markdown 复制钮迁移

**Description：** `IconButton::paint` 与 `Markdown` 代码块复制钮改用 `texts.push_icon`；删除两处 `paint_icon` import；保持原几何（钮面/图标尺寸/悬停提示/焦点环不变）。

**Acceptance：**
- [x] `IconButton` 图标由 `push_icon` 绘制，悬停/按下/焦点反馈不变
- [x] `Markdown` 复制钮图标由 `push_icon` 绘制，位置/尺寸不变
- [x] 全仓 `paint_icon` 引用为 0（`IconInput` 私有函数除外）
- [x] 相关单测全绿

**状态：** ✅ 完成（2026-12-08；`IconButton` / `Markdown` 接线，`paint_icon` 引用清零）
**Verification：** `cargo test --lib widget::base::icon_button` + `widget::base::markdown`
**Dependencies：** T6
**Files：** `src/widget/base/icon_button.rs`、`src/widget/base/markdown.rs`
**Scope：** M

---

## Checkpoint C（接线）

- [ ] `cargo test --lib widget::base::icon` / `icon_button` / `markdown` 全绿
- [ ] 代码里不再有 `paint_icon` / `push_arc` / `stroke_width`
- [ ] 人工看一遍聊天页的复制/重试/更多/发送/停止

---

### T8 showcase 60 图标 + README/关于页署名

**Description：** showcase 图标卡改为 60 个，按 12/16/24px 三档铺开；底部 icon+文字样例保留。README 增加 IconPark 署名与 Apache 2.0 链接；产品「关于」页署名列为跨仓后续项（本仓只做 README）。

**Acceptance：**
- [x] showcase 显示 60 个图标，12/16/24px 三档
- [x] README 有 IconPark 署名 + LICENSE 链接
- [x] 与 IconPark 官网 outline 观感对照通过（人工；`target/tmp/showcase-iconpark.png` 截图）

**状态：** ✅ 完成（2026-12-08；showcase 四行 60 图标 + icon+文字，实机截图确认）
**Verification：** `cargo run --example danqing-showcase` + 截图
**Dependencies：** T7
**Files：** `examples/showcase.rs`、`README.md`
**Scope：** S

---

### T9 三件套 + review + 回填

**Description：** `cargo fmt --check` + `cargo clippy -- -D warnings` + `cargo test --lib --tests`；按农场纪律跑 `/agent-skills:code-review-and-quality`，随后 code-simplify；把 spec 成功判据 8 条逐条对应；回填 `SPEC-icon-set.md`（superseded）、`capability-map.md`、本 todo；delta spec 标 `implemented`。

**Acceptance：**
- [x] 三件套全绿（`cargo fmt --check` / `cargo clippy -- -D warnings` / `cargo test --lib --tests`：885 lib + 各集成套件全过）
- [x] code-review 通过，无未决 Critical / Required（热路径修复：`push_icon` 缓存命中不再缩放掩码）
- [x] spec 判据 8 条逐条有归属（下表）
- [x] 旧 spec / 能力地图 / 本 todo 已回填
- [x] 用户人工验收（2026-12-08 用户确认「效果还可以」；截图 `target/tmp/showcase-iconpark.png`）

**状态：** ✅ 完成（2026-12-08，用户视觉验收通过）

**成功判据 → 归属：**

| # | 判据 | 归属 |
|---|---|---|
| 1 | 60 图标从 IconPark outline 掩码渲染，16/24/32 观感一致 | `showcase` 实机截图 + `every_kind_has_a_non_empty_64px_mask` |
| 2 | `ALL` 60；掩码 64×64 非全零 | `all_kinds_count_is_60` / `id_matches_all_index` / `every_kind_has_a_non_empty_64px_mask` + `tests/iconpark_assets.rs` 3 测 |
| 3 | `Icon` / `IconButton` / `Markdown` 走 `push_icon`；`paint_icon` 删除 | 全仓 `grep paint_icon` = 0 + `paint_pushes_one_icon_instance` / `paint_draws_something_for_every_kind` |
| 4 | 实例色 tint；浅/深主题、DPI 正确 | `push_icon_emits_physical_instance_and_linear_tint` / `push_icon_scales_with_dpi` + 截图 |
| 5 | 层级正确（低层图标不盖弹层） | `push_icon_respects_layers` |
| 6 | 零新增运行时依赖；资产增量记录 | `Cargo.toml` 未改；60 掩码 ≈ 246KB + SVG ≈ 30KB |
| 7 | Apache 2.0 LICENSE + NOTICE + 署名 | `assets/icons/iconpark/LICENSE` / `NOTICE` + `README.md` |
| 8 | 三件套全绿 | 本次 T9 收口命令 |

**Review 备注（FYI）：**
- 已修：`push_icon` 先查图集缓存再缩放，命中时不再做 64px→目标 px 的双线性缩放（每帧每图标热路径）。
- 跨仓后续：产品「关于」页的 IconPark 署名在 danqing-weilu，不在本仓；本仓已有 README + LICENSE/NOTICE。
- 图集容量：1024² 在 16–24px 常用档充足；若产品用 >64px 逻辑尺寸 + 高 DPI，图集可能满，`FullMask` 记录日志并跳过（不 panic）。
- `Stop` 按 spec 用 IconPark `pause`；若要实心方块停止，需另找源。
**Verification：** 上述命令 + review
**Dependencies：** T8
**Files：** `docs/specs/SPEC-icon-set.md`、`docs/specs/capability-map.md`、`docs/specs/SPEC-iconpark-2026-12-08.md`、`tasks/todo-iconpark.md`
**Scope：** S

---

## 风险备注

1. **T0 是硬前置**：`markdown.rs` 有另一会话的未提交改动，T7 会同文件修改；不先提交/stash 会混线。
2. **T6/T7 同批**：删除 `paint_icon` 会让 `IconButton`/`Markdown` 立刻编译失败；两项必须同一提交批次落地。
3. **手绘几何测试作废**：`every_kind_paints_within_bounds_at_every_size` 等基于 RectBatch 的断言要改成掩码/实例断言。
4. **图标清单以 spec §1 为准**；新增/替换必须同时改 manifest、`IconKind`、`ALL`、showcase。
