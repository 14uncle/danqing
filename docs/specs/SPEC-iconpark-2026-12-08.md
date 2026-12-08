# Spec Delta: 图标后端换为 IconPark（文本图集 alpha 掩码）

Status: **implemented**（2026-12-08 用户「go」批准；T1–T9 已落地：60 outline SVG + 64×64 A8 掩码 + `GlyphAtlas`/`TextBatch::push_icon` + `Icon`/`IconButton`/`Markdown` 接线；待用户最终视觉确认）
依据：用户 2026-12-08「我们的太难看了」+ 参考 View UI / Ant Design / IconPark；四问裁决——**IconPark**、**约 60 个核心**、**文本图集 alpha 掩码**、**掩码 + SVG 源都入仓**。
基线：`SPEC-icon-set.md`（已 implemented）。本 delta **只换绘制后端与图标源**，`Icon` / `Theme::icon_size()` / `IconKind::ALL` / 测试骨架 / showcase 全部保留。

## 0. 先说假设（不认可请直接纠正）

1. **图标源 = IconPark 官方 outline 主题**：Apache 2.0；按官方 `IconConverter` 的 outline 映射生成（`colors[0]` 描边、`colors[1]` 填充→none、`colors[2]` 内侧描边、`colors[3]` 内侧填充→none），不靠猜源 SVG 颜色。
2. **渲染 = 现有文本图集**：图标是 u8 alpha 掩码，进 `GlyphAtlas`，由 `TextBatch` 实例色 tint；**不走 image pass**（image pass 恒定画在所有 rect/text 之后，低层图标会盖住弹层）。
3. **单色 outline，不做双色/实心**：v1 只取 outline；two-tone / filled 留 v2。
4. **60 个核心图标**：清单见 §2；后续按需追加，追加成本 = 一个掩码 + 一个枚举项 + 一行映射。
5. **资产入仓**：60 个 outline SVG + 60 个 64×64 A8 掩码 + Apache 2.0 LICENSE + NOTICE + 生成脚本；不把 IconPark 全仓拷进来。
6. **手绘 `paint_icon` 删除**：25 个 match 分支与 `push_arc` 等绘制原语一并移除；`IconInput` 的私有 Magnifier/Eye 暂不动（不在本 delta）。
7. **零新增运行时依赖**：`resvg` 继续只作 dev-dependency，用于生成掩码；运行时只读 `include_bytes!` 的 A8。

## Current Behavior

- `IconKind` 25 种，`paint_icon` 用矩形/圆角/对角点队列手绘；观感达不到参考图完成度。
- `Icon` / `IconButton` / `Markdown` 复制钮 / 工具栏图标都走 `paint_icon`，绘制进 `RectBatch`。
- `TextBatch` 已持有 `GlyphAtlas`（1024²、u8 alpha、按 (char, px) 缓存），text shader 采样 R 通道并乘实例色——天然适合做单色图标掩码。

## New Behavior

### 1. 图标清单（60）

`IconKind` 新增 35 个变体，原有 25 个名字保留；每个变体映射到 IconPark 源文件：

| # | IconKind | IconPark 源 | # | IconKind | IconPark 源 |
|---|---|---|---|---|---|
| 1 | Copy | Edit/copy | 31 | Share | Base/share |
| 2 | Retry | Base/refresh | 32 | Download | Arrows/download |
| 3 | More | Base/more | 33 | Upload | Arrows/upload |
| 4 | Send | Arrows/send | 34 | Save | Base/save |
| 5 | Stop | Music/pause | 35 | Filter | Edit/filter |
| 6 | Edit | Edit/edit-one | 36 | Sort | Arrows/sort |
| 7 | Check | Character/check | 37 | ZoomIn | Base/zoom-in |
| 8 | Search | Base/search | 38 | ZoomOut | Base/zoom-out |
| 9 | Plus | Character/plus | 39 | Paperclip | Office/paperclip |
| 10 | Close | Character/close | 40 | Play | Music/play |
| 11 | ArrowLeft | Arrows/arrow-left | 41 | Volume | Music/volume-up |
| 12 | ArrowRight | Arrows/arrow-right | 42 | Microphone | Hardware/microphone |
| 13 | ArrowUp | Arrows/arrow-up | 43 | Sun | Weather/sun |
| 14 | ArrowDown | Arrows/arrow-down | 44 | Moon | Weather/moon |
| 15 | ChevronDown | Arrows/down | 45 | Monitor | Music/monitor |
| 16 | ChevronLeft | Arrows/left | 46 | User | Peoples/user |
| 17 | ChevronRight | Arrows/right | 47 | Lock | Edit/lock |
| 18 | Back | Edit/back | 48 | Key | Safe/key |
| 19 | Folder | Office/folder | 49 | Logout | Arrows/logout |
| 20 | File | Office/file-text | 50 | Help | Character/help |
| 21 | Settings | Base/setting | 51 | Error | Character/error |
| 22 | Calendar | Edit/calendar | 52 | Success | Character/success |
| 23 | Trash | Edit/delete | 53 | Loading | Base/loading |
| 24 | Link | Office/link | 54 | Star | Edit/star |
| 25 | Warning | Safe/caution | 55 | Bookmark | Base/bookmark |
| 26 | Info | Character/info | 56 | Tag | Base/tag |
| 27 | Chat | Communicate/message | 57 | Image | Base/pic |
| 28 | List | Components/checklist | 58 | Database | Datas/data-display |
| 29 | Home | Base/home | 59 | Topic | Communicate/topic |
| 30 | Menu | Base/hamburger-button | 60 | Tips | Base/tips |

60 个源路径已逐一核实存在（IconPark commit `8dc132d`）。

### 2. 资产管线

```
assets/icons/iconpark/
  LICENSE                 # Apache 2.0 全文
  NOTICE                  # "Icons from IconPark (bytedance/iconpark), Apache-2.0"
  manifest.txt            # IconKind=iconpark-id（生成源）
  svg/<iconpark-id>.svg   # 官方 outline 主题（由生成组件提取，非手改）
  masks/<iconpark-id>.a8  # 64×64 单通道 alpha，行主序
tools/
  gen_iconpark_svg.py     # packages/svg/src/icons/<Pascal>.ts → outline SVG
examples/
  gen_icon_masks.rs       # 读 svg/ → resvg 渲染 → masks/*.a8（dev 依赖）
src/widget/base/
  icon_assets.rs          # 生成文件：include_bytes! 掩码 + kind→mask 映射
```

- **outline 提取**：读 IconPark 生成的 `packages/svg/src/icons/<Pascal>.ts`，把 `props.colors[0]/[2]` → `#000`、`props.colors[1]/[3]` → `none`、`props.strokeWidth` → `4`、linecap/linejoin → `round`、size → `48`；拼成 SVG。fill-only 图标（如 `more`）的 `colors[0]` 填充保留为 `#000`。
- **掩码生成**：resvg 以 64×64 渲染，取 alpha 通道写 `.a8`；生成后人工看一遍 60 个预览（showcase 卡片）。
- **许可证**：Apache 2.0 要求保留版权与 NOTICE；产品「关于」页与 README 增加 IconPark 署名。
- **可复现**：`manifest.txt` + 两个脚本 + 已提交的 SVG/掩码；重跑脚本可再生成。

### 3. 引擎改动

1. `GlyphAtlas`（`src/text/atlas.rs`）
   - 新增 `masks: HashMap<(u16, u16), GlyphInfo>`（键 = 图标 id + 物理 px）。
   - 新增 `get_or_insert_mask(id, px, width, height, data: &[u8]) -> Result<GlyphInfo, AtlasError>`：复用现有 bucket 分配器、1px 内边距、dirty 区域；`bearing_x/y = 0`、`advance = width`。
2. `TextBatch`（`src/render/text.rs`）
   - 新增 `push_icon(&mut self, id: u16, src: &'static [u8], src_px: u32, rect: Rect, color: Color)`：
     - 逻辑 rect × scale → 物理；物理边长 = `round(rect.width × scale)`。
     - 从 64px 掩码双线性缩放到目标物理 px（小函数，纯逻辑，单测）。
     - 入图集 / 命中缓存，push `GlyphInstance`（`dst_pos/dst_size/uv/color`，落点吸附物理像素格）。
   - 图集随 `set_scale_factor` 清空时，图标缓存一并清空（现有行为）。
3. `Icon`（`src/widget/base/icon.rs`）
   - `paint` 从 `rects` 改调 `texts.push_icon(self.kind.id(), self.kind.mask(), 64, area, self.color)`。
   - `IconKind::id()` 稳定数值（= `ALL` 下标）；`IconKind::mask()` 来自 `icon_assets.rs`。
   - 删除 `paint_icon`、`push_arc`、`stroke_width` 与 25 个手绘 match。
4. `IconButton` / `Markdown` 复制钮
   - 改为 `texts.push_icon(IconKind::X.id(), ...)`；`Markdown` 的复制钮在 `paint` 里已有 `texts`。
5. `IconInput` 私有 Magnifier/Eye、`Tabs` 的 RGBA 图标本轮不动；后续 `tabs` 模块再切。

### 4. 测试

- `text/atlas.rs`：`insert_mask` 的 UV/尺寸/1px 内边距/脏区/缓存命中/图集满错误。
- `render/text.rs`：`push_icon` 的实例数、物理尺寸、颜色（线性空间）、UV、DPI 缩放、层标记。
- `icon.rs`：
  - `IconKind::ALL.len() == 60`、无重复、每个 kind 有非空 64×64 掩码。
  - 每个掩码 alpha 非全零（防止空资产）。
  - `Icon` 布局/主题/绑定测试保留；`paint` 改为断言 `TextBatch` 收到一个图标实例（落点/尺寸/颜色）。
  - 删除手绘几何的「不越界」测试（掩码是位图，不再适用）。
- showcase：图标卡改为 60 个，12/16/24px 三档；人工看一遍，和 IconPark 官网对照。
- 许可证检查：`assets/icons/iconpark/LICENSE` 与 `NOTICE` 存在（人工清单项）。

## Success Criteria（可测）

1. 60 个图标全部从 IconPark outline 掩码渲染；16/24/32px 观感与 IconPark 官方一致（人工对照）。
2. `IconKind::ALL` 60 项；每个 kind 的掩码存在、64×64、alpha 非全零。
3. `Icon` / `IconButton` / `Markdown` 复制钮全部走 `TextBatch::push_icon`；`paint_icon` 手绘 match 已删除。
4. 实例色 tint 生效；浅/深主题、DPI 缩放正确（物理像素对齐）。
5. 层级正确：低层图标不会盖住弹层（文本层标记测试）。
6. 零新增运行时依赖；`resvg` 仍只在 dev-dependencies；二进制增量记录（掩码 + SVG 总量）。
7. Apache 2.0 LICENSE + NOTICE 入仓；产品关于页/README 有署名。
8. `cargo fmt --check` + `cargo clippy -- -D warnings` + `cargo test --lib --tests` 全绿。

## Boundaries

- **Always**：
  - 只从官方 outline 主题提取，不手改图标几何；
  - 掩码 + SVG 源 + 许可证 + 生成脚本一起入仓；
  - 新增图标必须进 `manifest.txt`、`IconKind`、`ALL`、showcase；
  - 提交前三件套全绿。
- **Ask first**：
  - 增加第 61 个及以后图标；
  - 改 `IconKind` 现有名字 / 语义；
  - 引入 two-tone / filled 主题；
  - 迁移 `IconInput` 私有图标或 `Tabs` RGBA 图标；
  - 改 `GlyphAtlas` 的图集尺寸 / 驱逐策略。
- **Never**：
  - 把 IconPark 全仓（2658 个）拷进仓库；
  - 用多色 flatten 成剪影冒充 outline；
  - 新增运行时 SVG 栅格化依赖；
  - 删除许可证 / NOTICE。

## Out of Scope（Deferred）

- two-tone / filled / 多色图标。
- 图标选择器 UI。
- `IconInput` 的 Magnifier/Eye、`Tabs` 的 RGBA 图标迁移。
- 动画图标（loading 旋转）。
- 超过 60 个的图标扩展。

## Open Questions

- **Q1 清单**：60 个是否合适？可删/补，请在批准时一并裁决。→ ✅ 2026-12-08「go」按 60 个批准。
- **Q2 `Stop` 语义**：IconPark 无独立 stop，暂用 `Music/pause`；若想要「实心方块停止」，需要另找源或保留一个手绘变体。→ ✅ 按 `Music/pause` 批准。
- **Q3 二进制预算**：60 × 64×64 A8 ≈ 245KB + SVG ≈ 60KB；是否可接受（对比当前手绘 0 资产）。→ ✅ 接受。
- **Q4 署名位置**：产品「关于」页 + README；是否还要在设置页放第三方许可列表？→ ✅ 关于页 + README；设置页不做。

## 交付后回填

- `SPEC-icon-set.md`：状态改为 `superseded by SPEC-iconpark-2026-12-08.md`；保留 `Icon` API / 主题 token / ALL / 测试骨架章节，删除手绘几何描述。
- `docs/specs/capability-map.md`：`icon-set` 模块职责改为「IconPark 掩码 + 文本图集」。
- 本 delta 落地后标 `Status: implemented`。
