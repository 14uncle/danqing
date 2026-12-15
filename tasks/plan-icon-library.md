# Implementation Plan: 图标库补全与框架将就图标收编（icon-library）

Source spec: `docs/specs/SPEC-icon-library-2026-12-15.md`
所属能力地图：`docs/specs/capability-map-ui-enrich-v2-2026-12-15.md` → module `icon-library`
状态：**待用户批准**（批准前不编码）

## Overview

把 `IconKind` 从 60 扩到 68（Minimize / Maximize / Restore / Eye / EyeClose / Keyboard / Merge / Columns，全部来自 IconPark `8dc132d` outline 源），并把框架内最后两处手绘「将就图标」——`IconInput` 私有放大镜/眼睛、`CloseButton` 的 × ——收编到 `TextBatch::push_icon` 掩码管线。既有 60 枚名字 / 顺序 / id / 掩码零变化，公开 API 与布局零变化。

## Architecture Decisions

- **资产管线不换**：沿用 `manifest.txt → tools/gen_iconpark_svg.py → examples/gen_icon_masks → tools/gen_icon_assets.py → IconKind::ALL`。`Restore=copy` 与 `Copy=copy` 共用同源 SVG / 掩码文件，不新增 `copy` 资产、不手改几何。
- **新增变体追加末尾**：判别值即 id，追加在 `Tips` 之后（60..67），不扰动既有 `MASKS` 下标与图集缓存键。
- **内部绘制单点**：在 `src/widget/base/icon.rs` 增 crate 内部 helper（`push_icon_mask(texts, kind, rect, color)`，经 `base/mod.rs` `pub(crate)` 暴露），`IconInput` / `CloseButton`（以及后续 `TitleBar`）都走它，避免各处重复 `kind.id()/mask()/MASK_SIZE`。
- **不保留双轨**：`IconInput` 私有 `IconKind`、`paint_magnifier`、`paint_eye`、几何常量与 `CloseButton::paint_x` 一并删除；测试同步改写为掩码实例断言。
- **ICON 占幅**：`IconInput` 图标槽与 `CloseButton` 图标均为 16×16 居中方形（与旧手绘占幅近似，实机走查可微调）；颜色 / pressed 缩放 / hover 底 / 焦点环口径不变。

## 依赖图

```
T0 基线（只读）
  └── T1 资产 8 枚 + IconKind 68 + 测试计数（一个可编译绿的纵切）
        ├── T2 内部绘制 helper（Icon 改走 helper，行为不变）
        │     ├── T3 IconInput 收编（删手绘 → 掩码 + 测试改写）
        │     └── T4 CloseButton 收编（删 paint_x → 掩码 + 测试改写）
        └── T5 收口（showcase 人工看一眼 + 三件套 + review + code-simplify + 回填）
```

**并行机会**：T3 与 T4 互不依赖，可并行；单 agent 串行执行。

## Task List

### Phase 0：基线

- [ ] **T0 干净基线**（只读；记录三件套基线；核对工作树只含既有无关改动）
- [ ] **T1 新增 8 图标资产 + IconKind 68 + 计数测试**（拉 IconPark 源 → manifest 追加 → 生成 SVG / 掩码 → `icon_assets.rs` 重生成 → 枚举 / `ALL` → 测试 / showcase 切分）
- [ ] **T2 内部绘制 helper**（`push_icon_mask`；`Icon::paint` 改走 helper，行为不变）

### Checkpoint A（图标库扩充完成）

- [ ] `IconKind::ALL` 68、manifest 68 条、SVG/掩码 7 新增 + 既有 60 零 diff
- [ ] `cargo test --lib --tests` 全绿；`tests/iconpark_assets.rs` 68 断言通过
- [ ] 人工看预览图：8 枚新图标语义可辨（minus / square / copy / preview-open / preview-close / keyboard / merge / column）

### Phase 2：框架将就图标收编

- [ ] **T3 IconInput 收编**（删私有枚举与手绘；`glyph_kind` 纯函数；16×16 掩码绘制；测试改写红→绿）
- [ ] **T4 CloseButton 收编**（删 `paint_x`；`IconKind::Close` 掩码；`RectBatch` 不再含符号几何；测试红→绿）

### Checkpoint B（框架内将就图标清零）

- [ ] `IconInput` 无 `paint_magnifier` / `paint_eye` / 私有 `IconKind` / `push_diagonal`
- [ ] `CloseButton` 无 `paint_x` / `push_diagonal`
- [ ] `cargo test --lib --tests` 全绿（既有 hover / focus / pressed / 绑定测试零回退）

### Phase 3：收口

- [ ] **T5 展示 + 三件套 + review + code-simplify + 回填**
  - [ ] showcase 68 枚三档 + IconInput 搜索/密码框 + CloseButton 实机看一眼
  - [ ] `cargo fmt --check` + `cargo clippy -- -D warnings` + `cargo test --lib --tests`
  - [ ] `/agent-skills:code-review-and-quality`（含变异验证）
  - [ ] code-simplify 收尾
  - [ ] spec `Status` 回填 + todo 逐条勾 + 删除 `_iconpark_tmp/`（不入仓）

### Checkpoint C：完成

- [ ] spec 成功判据 1–8 逐条勾
- [ ] 工作树只含本模块改动（`_iconpark_tmp/` 已删；资产 + 源码 + 测试 + showcase + spec/plan/todo）
- [ ] 用户批准后可进入 `titlebar-caption` spec

## Risks and Mitigations

| 风险 | 影响 | 缓解 |
|---|---|---|
| IconPark 源拉取失败 / 目录名不符 | 中 | 用 `curl --ssl-no-revoke` 直接拉 commit tarball；解包后核对 `packages/svg/src/icons/<Pascal>.ts` 存在；解包目录名以实际为准（`iconpark-8dc132d`） |
| `gen_icon_masks` 重写全部掩码导致既有 60 漂移 | 中 | 生成后 `git status --short assets/icons/iconpark/masks` 核对只多 7 个新文件、旧文件零改动；若漂移则回退旧掩码并记录原因 |
| `Restore=copy` 共用资产引发误解 / 测试重复 | 低 | `gen_iconpark_svg.py` 同文件重写幂等；`icon_assets.rs` 两项都引 `copy.a8`；测试断言 Restore 与 Copy 掩码字节一致 |
| IconInput 既有测试绑定手绘矩形（pupil 3×3 / 斜杠笔画数） | 中 | T3 改写为 `glyph_kind` 纯函数测试 + `TextBatch` 图标实例断言；既有 hover/pressed 状态测试保留 |
| IconInput 图标 16×16 在 32 宽槽内观感偏大/偏小 | 低 | showcase / 真机走查；常量单点可调 |
| `Cargo.lock` 既有改动混入 | 低 | T0 记录；本线不改依赖，不碰 `Cargo.lock` |

## Open Questions

- 无（spec 已获 2026-12-15「go」批准；`Restore` 复用 `copy` 源按 spec §0 假设 2 执行）。
