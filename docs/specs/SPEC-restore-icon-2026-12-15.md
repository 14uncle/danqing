# Spec Delta: 还原（Restore）图标改自绘窗口图形 — 2026-12-15

Status: **implemented**（2026-12-15 用户走查纠正：还原应为「一个矩形 + 上边/右边折线」，不是两枚叠放矩形）
归属：`docs/specs/capability-map-ui-enrich-v2-2026-12-15.md` → module `icon-library`（图标资产修订）；`titlebar-caption` 使用方零代码改动（仍调 `IconKind::Restore`）。
修订对象：`SPEC-icon-library-2026-12-15.md` §0 假设 2 / §1 表 Perst #63 / §2 资产管线。

## Objective

用户反馈：`IconKind::Restore` 复用 IconPark `copy`（两枚叠放圆角方框）在 UI 视觉上不是「还原」——Windows 还原图形应为**前景一个矩形 + 后景上边/右边折线**。本 delta 把 `Restore` 改为框架自绘的独立窗口控制 SVG 掩码，不再与 `Copy` 共用资产。

## Current Behavior

- `manifest.txt`：`Restore=copy`；`IconKind::Restore.mask()` == `IconKind::Copy.mask()`（两枚叠放圆角方框）。
- `tools/gen_iconpark_svg.py` / `tools/gen_icon_assets.py` / `examples/gen_icon_masks.rs` 只处理 `assets/icons/iconpark/`（IconPark 源）。
- `icon.rs` 测试 `restore_shares_copy_mask` 锁共用。

## New Behavior

1. **自绘资产**：新增 `assets/icons/window/restore.svg`（48×48 viewBox，`stroke-width=4`、round cap/join，与 IconPark 口径一致）：
   - 前景矩形：`M6 14H34V42H6Z`（28×28，左下）；
   - 后景折线：`M14 6H42V33`（上边从 x=14 到 x=42、右边从 y=6 到 y=33；V27→V33 为 bb24885 两轮视觉微调后的定稿）；
   - 整体外框 6..42 与 `Maximize(square)` 一致；`assets/icons/window/NOTICE` 记「框架原创、非 IconPark」。
2. **资产管线支持自绘条目**：`manifest.txt` 约定 `!` 前缀 = 自绘资产（路径相对 `assets/icons/`）。`Restore=!window/restore`。
   - `tools/gen_iconpark_svg.py`：跳过 `!` 条目（不从 IconPark 提取、不覆盖自绘 SVG）；
   - `tools/gen_icon_assets.py`：`!` 条目 `include_bytes!("../../../../assets/icons/<rel>.a8")`；
   - `examples/gen_icon_masks.rs`：同时栅格化 `assets/icons/iconpark/svg/` → `masks/` 与 `assets/icons/window/*.svg` → `assets/icons/window/*.a8`（同一 64×64 A8 口径 + 预览图）；
   - `tests/iconpark_assets.rs`：资产存在性检查按 `!` 分支解析自绘 SVG / A8 路径（仍校验 64×64、alpha 非全零）。
3. **测试改写**：`icon.rs` `restore_shares_copy_mask` → `restore_is_custom_window_glyph_not_copy`（`Restore.mask() != Copy.mask()` 且非空）；其余 68 计数 / 顺序 / id / 掩码测试不变。
4. **使用方零改动**：`TitleBar::button_icon_kind` 仍返回 `IconKind::Restore`；`titlebar-caption` 代码与测试不改（只换掩码资产）。

## Success Criteria（可测）

1. `Restore.mask() != Copy.mask()` 且非空；`window/restore.a8` 恰 4096 字节。
2. `window/restore.svg` 可被 resvg 渲染；预览图可见「矩形 + 上/右折线」图形。
3. manifest 68 条、与 `IconKind::ALL` 顺序一致；`tests/iconpark_assets.rs` 自绘条目校验通过；既有 67 个 IconPark 掩码零 diff。
4. `gen_iconpark_svg.py` 跳过 `!` 条目、`gen_icon_assets.py` / `gen_icon_masks.rs` 正确处理自绘条目。
5. `cargo fmt --check` + `cargo clippy -- -D warnings` + `cargo test --lib --tests` 全绿；showcase 编译通过；`titlebar-caption` 既有测试零回退。

## Boundaries

- **Always**：自绘图标仅限窗口控制（本次 `Restore`）；文件 + NOTICE + 生成管线可复现；图标资产 64×64 A8 与 IconPark 同口径。
- **Never**：改 `Copy` 图标或其掩码；把自绘 SVG 混进 IconPark 目录 / 声称来自 IconPark；改 `titlebar-caption` 使用方代码。

## Out of Scope

- `Minimize`（minus）/ `Maximize`（square）/ `Close`（close）/ `Plus` 的视觉修订（用户本次只指出还原）。
- 产品侧 adoption 模块。
