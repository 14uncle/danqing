# Spec Delta: 图标库补全与框架将就图标收编（icon-library） — 2026-12-15

Status: **implemented**（2026-12-15 五阶段全过：build T0–T4 → review（变异验证 + 掩码 id 断言补齐）→ code-simplify（居中槽 helper 收口）；三件套绿：lib 1031 passed / 1 ignored，集成 62 passed）
所属能力地图：`docs/specs/capability-map-ui-enrich-v2-2026-12-15.md` → module `icon-library`
继承：`SPEC-iconpark-2026-12-08.md`（IconPark outline 掩码后端、资产管线、`Icon` / `IconKind::ALL` / 测试骨架）。本 spec 只写增量。

## 0. 先说假设（不认可请直接纠正）

1. **IconPark 源 = commit `8dc132d`**（沿用既有 manifest 生成源）；8 枚新增图标已逐一在 IconPark 仓库树中核实存在（见 §1）。
2. **`Restore` 用框架自绘窗口图形**（2026-12-15 用户走查修订，详见 `SPEC-restore-icon-2026-12-15.md`）：原「复用 IconPark `copy`」假设废止；现为 `assets/icons/window/restore.svg` 自绘（前景矩形 `M6 14H34V42H6Z` + 后景上/右折线 `M14 6H42V27`，48 viewBox、stroke 4 round，与 `square` 同口径），manifest 记 `Restore=!window/restore`（`!` 前缀 = 自绘资产）。
3. **`IconInput` 与 `CloseButton` 并入本周收编**：`SPEC-iconpark-2026-12-08.md` 曾把二者列为 deferred；本轮用户指令「将就的图标按需换掉」，在此落地并删除手绘实现，不留双轨。
4. **窗口三键的绘制迁移归 `titlebar-caption` 模块**：本 spec 只保证 `Minimize / Maximize / Restore / Close` 四枚图标可用与可测；`TitleBar` 绘制本身下一模块实现。
5. 新增变体**一律追加到 `IconKind` 与 `ALL` 末尾**，既有 60 枚名字、顺序、id 不变；总数 60 → 68。
6. 零新增运行时依赖；`resvg` 继续只作 dev-dependency。资产增量约 7 张掩码 × 4096B ≈ 28KB + 7 张 SVG ≈ 5KB（`copy` 复用）。
7. 图标一律经内部单点 helper 绘制（`TextBatch::push_icon`），不新增第二套绘制路径。

## Objective

补齐框架图标库缺口并收编框架内最后两处手绘「将就图标」，让 `IconKind` 能覆盖窗口三键、密码框显隐、剪贴板页签、LogLens 合并/列按钮，框架内除 `TitleBar` 外不再有图标手绘几何。成功的样子：68 枚图标全部来自 IconPark outline 掩码管线；`IconInput` 放大镜/眼睛与 `CloseButton` × 用掩码绘制且视觉清晰；既有 API 与布局零变化。

## Current Behavior

- `IconKind` 60 枚，`IconKind::ALL` 长度 60；`assets/icons/iconpark/manifest.txt` 60 条。
- 测试写死 60：`src/widget/base/icon.rs` `all_kinds_count_is_60`；`tests/iconpark_assets.rs` `manifest_has_sixty_entries`。
- `IconInput`（`src/widget/form/icon_input.rs`）有私有 `enum IconKind { Magnifier, Eye }`（:31），手绘 `paint_magnifier`（:338，圆角描边圆环 + `push_diagonal` 手柄）与 `paint_eye`（:356，镜片圆角框 + 瞳孔圆点 / 斜杠），常量 `MAG_RADIUS / MAG_THICKNESS / EYE_LENS_W / EYE_LENS_H / EYE_PUPIL_D` 只为此服务。
- `CloseButton`（`src/widget/base/close_button.rs`）`paint_x`（:109）用两条 `push_diagonal` 画 ×。
- 现有图标：窗口控制只有 `Close`；无 Eye / EyeClose / Keyboard / Merge / Columns / Minimize / Maximize / Restore。

## New Behavior

### 1. 新增 8 个 `IconKind` 变体（追加在 `Tips` 之后，按此顺序）

| # | IconKind | IconPark id | 语义 | 首个使用方 |
|---|---|---|---|---|
| 61 | `Minimize` | `minus` | 最小化（横线） | `TitleBar` |
| 62 | `Maximize` | `square` | 最大化（方框） | `TitleBar` |
| 63 | `Restore` | `!window/restore`（自绘） | 还原（前景矩形 + 上/右折线） | `TitleBar` |
| 64 | `Eye` | `preview-open` | 睁眼（明文可见） | `IconInput::eye` |
| 65 | `EyeClose` | `preview-close` | 闭眼 / 隐藏 | `IconInput::eye` |
| 66 | `Keyboard` | `keyboard` | 键盘 | 剪贴板设置页签「快捷键」 |
| 67 | `Merge` | `merge` | 合并 | LogLens 底栏「合并…」 |
| 68 | `Columns` | `column` | 列（分栏方框） | LogLens 表头「列…」 |

- `IconKind::ALL: [IconKind; 68]`；`assets/icons/iconpark/manifest.txt` 末尾追加 8 行，顺序与 `ALL` 一致：
  `Minimize=minus` / `Maximize=square` / `Restore=!window/restore` / `Eye=preview-open` / `EyeClose=preview-close` / `Keyboard=keyboard` / `Merge=merge` / `Columns=column`。
- 每个变体写中文文档注释；`id()` 自动随判别值 60..67。

### 2. 资产生成（构建期拉源，源不入仓）

```bash
# IconPark 源（commit 8dc132d；本机 curl 需 --ssl-no-revoke，Windows schannel 吊销检查）
curl -L --ssl-no-revoke -o _iconpark_tmp/iconpark.tar.gz \
  https://github.com/bytedance/iconpark/archive/8dc132d.tar.gz
# 解包到 _iconpark_tmp/（gitignore / 删除，不进仓库）
python tools/gen_iconpark_svg.py _iconpark_tmp/iconpark-8dc132d
cargo run --example gen_icon_masks
python tools/gen_icon_assets.py
```

- 预期产物：`svg/` 与 `masks/` 新增 7 张：`minus`、`square`、`preview-open`、`preview-close`、`keyboard`、`merge`、`column`；`copy.*` 被同源重生成，git diff 必须为零；既有 60 枚其余资产零 diff。
- `src/widget/base/icon/icon_assets.rs` 由 `gen_icon_assets.py` 重生成（`MASKS` 68 项；`Restore` 与 `Copy` 同引 `masks/copy.a8`）。
- `examples/showcase.rs` 图标卡随 `ALL` 自动展示 68 枚；24px 两行切分改为 `[..34]` / `[34..]`；12 / 16px 行不动。
- `examples/gen_icon_masks.rs` 模块注释里「60 图标预览」改为数量中性表述。

### 3. 内部绘制单点 helper

- 在 `src/widget/base/icon.rs` 增 crate 内部 helper：给定 `IconKind` + 目标方形 `Rect` + 颜色，调用 `TextBatch::push_icon(kind.id(), kind.mask(), MASK_SIZE, rect, color)`（可见性 `pub(crate)`，经 `base/mod.rs` 暴露给 `form` / `title_bar` / 产品不可见）。
- `Icon::paint` 保持行为不变（可顺手改走 helper，或保留等价实现）。

### 4. `IconInput` 收编（`src/widget/form/icon_input.rs`）

- 删除私有 `enum IconKind`、`paint_magnifier`、`paint_eye` 及 `MAG_RADIUS / MAG_THICKNESS / EYE_LENS_W / EYE_LENS_H / EYE_PUPIL_D` 常量。
- 字段改为 `icon_kind: crate::widget::IconKind`，默认 `IconKind::Search`；`IconInput::eye()` 置 `IconKind::Eye`（公开 API 名称、语义不变）。
- 有效图标纯函数：`fn glyph_kind(icon_kind, eye_open) -> IconKind` —— `Search` 恒 `Search`；`Eye` 按 `eye_open` 取 `Eye`（睁）或 `EyeClose`（闭）。
- `paint`：在 `icon_rect` 内居中画 16×16 方形图标槽（新常量 `ICON_GLYPH_SIZE = 16.0`，与旧手绘占幅近似；颜色仍走 `icon_color` + pressed 0.7 缩放；hover 底色、focus 边框、裁剪逻辑不变）。
- 公开行为约束：`.eye()` 的睁/闭语义、`on_icon_click`、hover/pressed 反馈、布局尺寸全部与改前一致；闭眼态取 eye-slash 通行视觉。

### 5. `CloseButton` 收编（`src/widget/base/close_button.rs`）

- 删除 `paint_x` 与 `push_diagonal` 依赖；`paint` 用 helper 在 `area` 内居中画 16×16 的 `IconKind::Close`（`4` 个头文件注释/文档提到「与 TitleBar 同算法」处同步改写为掩码表述）。
- 颜色口径不变：`symbol_color × (pressed ? 0.7 : 1.0)`；hover 底色、焦点环、pressed / focus 状态机全部不变；`CloseButton` 不再往 `RectBatch` 推符号图元（只留 hover 底与焦点环）。
- `TitleBar` 的关闭按钮不在本模块改（归 `titlebar-caption`）。

## Commands

```bash
cargo fmt
cargo clippy -- -D warnings
cargo test --lib --tests
cargo run --example gen_icon_masks   # 仅资产生成时需要
cargo run --example danqing-showcase
```

提交前三件套：`cargo fmt` + `cargo clippy -- -D warnings` + `cargo test --lib --tests` 全绿。

## Project Structure

```
assets/icons/iconpark/manifest.txt        # 追加 8 行
assets/icons/iconpark/svg/                # 新增 7 个 outline SVG（copy.svg 重生成零 diff）
assets/icons/iconpark/masks/              # 新增 7 个 64×64 A8 掩码
src/widget/base/icon.rs                   # +8 变体、ALL 68、内部绘制 helper、测试更新
src/widget/base/icon/icon_assets.rs       # 生成文件重生成（68 项）
src/widget/base/mod.rs                    # 按需重新导出 helper / MASK_SIZE
src/widget/form/icon_input.rs             # 收编：删私绘、切掩码、测试改写
src/widget/base/close_button.rs           # 收编：删 paint_x、切掩码、增测试
tests/iconpark_assets.rs                  # 60 → 68 断言
examples/showcase.rs                      # 图标卡切分 34/34
examples/gen_icon_masks.rs                # 注释去「60」硬写
```

## Code Style

- 新增变体 / 函数写中文文档注释；内部实现英文命名。
- 图标颜色只从调用方 / 主题传入，不在图标代码里写死。
- 示例（`IconInput::paint` 核心）：

```rust
let kind = Self::glyph_kind(self.icon_kind, self.eye_open);
let glyph = Rect::from_xywh(
    icon_rect.origin.x + (icon_rect.size.width - ICON_GLYPH_SIZE) / 2.0,
    icon_rect.origin.y + (icon_rect.size.height - ICON_GLYPH_SIZE) / 2.0,
    ICON_GLYPH_SIZE,
    ICON_GLYPH_SIZE,
);
super::base::push_icon_mask(texts, kind, glyph, color);
```

## Testing Strategy

单元测试（随所属模块 `#[cfg(test)]`）：

1. **图标数**：`IconKind::ALL.len() == 68`（`icon.rs`）；`manifest` 68 条并与 `ALL` 顺序一致（`tests/iconpark_assets.rs`）。
2. **资产完整**：既有循环自动覆盖 8 枚——SVG 存在、掩码 64×64、alpha 非全零；`Restore` 与 `Copy` 掩码字节一致（锁共用 `copy` 源）。
3. **IconInput 形态选择**：纯函数 `glyph_kind`——默认 → `Search`；`.eye()` + `eye_open=true` → `Eye`；`eye_open=false` → `EyeClose`。
4. **IconInput 绘制**：`paint` 后 `TextBatch` 恰收到 1 个图标实例，落点为 `icon_rect` 内居中的 16×16 槽；睁/闭两态走不同 `IconKind`（经 `glyph_kind` 锁）；既有 hover 底色 / pressed 缩放 / 边框焦点 / 裁剪测试零回退。
5. **CloseButton 绘制**：`paint` 后 `TextBatch` 恰收到 1 个 `Close` 图标实例（16×16 居中）；resting 态 `RectBatch` 无符号几何（`len() == 0`），hover / focus 仍画对应矩形；焦点环、颜色绑定、点击产消息等既有测试零回退。
6. **兼容性**：既有 `Icon` / `IconButton` / `Markdown` 复制钮 / showcase 编译与测试全绿；`IconButton` 遍历 `ALL` 的测试自动覆盖 68 枚。

人工验证：`cargo run --example danqing-showcase` 图标卡 68 枚三档观感；`IconInput` 搜索框 / 密码框睁闭两态、`CloseButton` 悬停/按下/持焦特写。

## Success Criteria（可测）

1. `IconKind::ALL` 恰 68 项，新增 8 项按 §1 顺序与 IconPark id 映射；既有 60 项名 / 序 / id 零变化。
2. `manifest.txt` / `IconKind` / `ALL` / `icon_assets.rs` 四处顺序一致；`tests/iconpark_assets.rs` 与 `icon.rs` 计数测试更新为 68 且全绿。
3. 新增 7 张 SVG + 7 张掩码入仓；既有资产（含 `copy.*`）重生成零 diff（git diff 可证）。
4. `IconInput` 不再含私有 `IconKind` / `paint_magnifier` / `paint_eye` / `push_diagonal`；搜索框放大镜与密码框睁闭眼由掩码绘制。
5. `CloseButton` 不再含 `paint_x` / `push_diagonal`；× 由 `IconKind::Close` 掩码绘制。
6. 所有既有公开 API 签名与行为语义不变；`TextBatch` 图标层、DPI、tint 走既有文本管线。
7. 新增测试锁（形态选择 / 绘制实例 / RectBatch 不再含符号几何）红→绿；三件套全绿。
8. showcase 可见 68 枚图标与 `IconInput`/`CloseButton` 实机观感无异常。

## Boundaries

- **Always（必须）**：
  - 新图标只从 IconPark 官方 outline（commit `8dc132d`）提取；掩码 + SVG 源一起入仓；
  - 新变体追加末尾并同步 manifest / `ALL` / 生成脚本产物 / 测试 / showcase；
  - 提交前三件套全绿；中文文档注释。
- **Ask first（先问）**：
  - 增加第 69 枚及以后图标或调整清单；
  - 改 `IconKind` 既有名字 / 顺序 / 语义；
  - 改 `IconInput` / `CloseButton` 公开 API 语义或布局尺寸口径；
  - 新增运行时依赖或引入第二套图标源。
- **Never（永不做）**：
  - 手绘图标几何（矩形 / 对角点 / 扫描线）；
  - 把 IconPark 源仓或 `_iconpark_tmp/` 提交进仓库；
  - 删除 / 改动 IconPark LICENSE、NOTICE；
  - 改动既有 60 枚掩码（除查明生成器漂移并获准重生成）。

## Out of Scope（Deferred）

- `TitleBar` 标准三键与红绿灯符号切掩码、TrafficLights pressed 反馈 → `titlebar-caption` 模块。
- 三产品图标替换与反馈补齐 → `clipboard-adoption` / `loglens-adoption` / `weilu-adoption`。
- 剪贴板收藏星是否换 `Star` 描边掩码（实心态取舍）→ `clipboard-adoption` 内裁决。
- two-tone / filled 主题、图标选择器 UI、加载动画图标。

## Open Questions

- 无（新增清单与 IconPark 来源已由用户 2026-12-15「其他按你建议」批准；`Restore` 源已按用户走查改为自绘，见 `SPEC-restore-icon-2026-12-15.md`）。

## 交付回填（2026-12-15）

- **提交**：`041f4e6`（spec/plan/todo + 能力地图）→ `ad7ac5b`（T1 图标 60→68）→ `919b70d`（T2 helper）→ `2ceac69`（T3 IconInput）→ `9e3a8dd`（T4 CloseButton）→ T5 收口提交（review 断言 + simplify + 回填）。
- **成功判据**：
  1. ✅ `IconKind::ALL` 68 项，新增 8 项按 §1 顺序与 IconPark id 映射；既有 60 项名 / 序 / id 零变化。
  2. ✅ manifest / `IconKind` / `ALL` / `icon_assets.rs` 四处顺序一致；两处计数测试更新为 68 且全绿。
  3. ✅ 新增 7 SVG + 7 掩码（67 个唯一掩码，`copy.*` 共用）；既有资产（含 `copy.*`）重生成零 diff（`git status` 可证）。
  4. ✅ `IconInput` 无私有 `IconKind` / `paint_magnifier` / `paint_eye` / `MAG_*` / `EYE_*` / `push_diagonal`；搜索框放大镜与密码框睁闭眼由掩码绘制。
  5. ✅ `CloseButton` 无 `paint_x` / `push_diagonal`；× 由 `IconKind::Close` 掩码绘制。
  6. ✅ 公开 API 签名与行为语义不变；图标走 `TextBatch::push_icon` 文本管线（层 / DPI / tint 同源）。
  7. ✅ 新增测试红→绿：T1 计数/资产；T3 `glyph_kind` + 居中图标实例 + 无手绘矩形；T4 掩码实例 + `RectBatch` 无符号；review 补 `TextBatch::icon_mask_ids` 观测面锁「画出的确实是哪枚掩码」。
  8. ✅ 机器侧：showcase 编译通过（`cargo build --example danqing-showcase`）；实机视觉观感归人工走查 W1–W3（待用户执行，不阻塞机器侧收口）。
- **Review（含变异验证）**：
  - 变异 A：`CloseButton` 改画 `IconKind::Copy` → 原测试仍绿（**缺口**）→ 补 `icon_mask_ids` 断言后红（`[0]` vs `[9]`）；
  - 变异 B：`glyph_kind` 取反 `eye_open` 条件 → `glyph_kind_maps_search_and_eye_states` 红；
  - 变异 C：`IconInput::paint` 忽略 `glyph_kind` 恒画 `Search` → 睁眼掩码断言红（`[7]` vs `[63]`）；
  - 变异 D：`Restore` 掩码改指 `close.a8` → `restore_shares_copy_mask` 红；
  - 修复：新增 `TextBatch::icon_mask_ids`（`#[doc(hidden)]`，观测面先例同 `glyph_clips`）/ `GlyphAtlas::mask_ids`，CloseButton 与 IconInput 测试改为锁具体掩码 id；修正 `IconInput` 文档重复「经」字。
- **code-simplify**：抽出 `push_icon_mask_centered(texts, kind, area, size, color)` 收口 `Icon` / `IconInput` / `CloseButton` 三处重复的「夹取 + 居中」几何；新增 helper 单测（居中 / 夹取 / 零面积）；行为零变化。
- **备注**：`IconInput` 既有 `masked_passthrough_shows_dots_in_inner_input` 过滤掉右侧图标槽实例（x≥168）后保持「正文恰 2 个掩码字形」原断言；`IconInput` 仍保留 `push_diagonal` 零引用（已清）；图标槽 16×16 实机观感待 W1–W3 走查。
- **修订（2026-12-15）**：`Restore` 不再复用 IconPark `copy`（两枚叠放矩形）；按用户走查改为自绘 `assets/icons/window/restore.svg`（前景矩形 + 后景上/右折线），manifest `Restore=!window/restore`，管线支持 `!` 自绘条目；详见 delta `SPEC-restore-icon-2026-12-15.md`。`icon.rs` 测试改为 `restore_is_custom_window_glyph_not_copy`。
