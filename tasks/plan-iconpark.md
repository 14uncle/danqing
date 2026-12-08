# 实施计划：图标后端换为 IconPark（文本图集 alpha 掩码）

Source spec: `docs/specs/SPEC-iconpark-2026-12-08.md`
基线：`SPEC-icon-set.md`（已 implemented；本线只换绘制后端与图标源）
状态：**待用户批准**（批准前不编码）

## Overview

把 25 个手绘矢量图标换成 IconPark 官方 outline 主题的 60 个专业图标；图标以 64×64 A8 掩码入仓，运行时缩放后插入现有 `GlyphAtlas`，由 `TextBatch` 实例色 tint。保留 `Icon` 组件 API、`Theme::icon_size`、`IconKind::ALL`、测试骨架与 showcase；删除手绘 `paint_icon` 后端。

## 架构决策

- **走文本图集，不走 image pass**：文本管线已有层标记、alpha 掩码、实例色 tint、DPI 缩放；image pass 恒定画在所有 rect/text 之后，低层图标会盖住弹层。
- **outline 主题以官方 `IconConverter` 为准**：从 IconPark 生成组件提取（`colors[0]/[2]` 描边、`colors[1]/[3]`→none），不猜源 SVG 颜色。
- **资产三层入仓**：outline SVG（可读/可重生成）+ 64×64 A8 掩码（运行时直接 include_bytes） + LICENSE/NOTICE。
- **`IconKind` 名字保留**：原有 25 个名字不变，新增 35 个；映射到 IconPark id。
- **手绘后端整体删除**：`paint_icon`、`push_arc`、`stroke_width` 与 25 个 match 分支移除；`IconInput` 私有图标本轮不动。
- **零新增运行时依赖**：`resvg` 继续只在 dev-dependencies，用于生成掩码。

## 依赖图

```
T0 干净基线（处理并发未提交改动）
    ├── T1 IconPark 60 个 outline SVG + LICENSE/NOTICE + manifest
    │       └── T2 60 个 64×64 A8 掩码（resvg dev 工具）
    ├── T3 GlyphAtlas::get_or_insert_mask
    └── T4 TextBatch::push_icon
            └── T5 IconKind 60 + icon_assets 映射（需 T2/T3/T4）
                    └── T6 Icon 组件切后端 + 删手绘
                            └── T7 IconButton / Markdown 复制钮迁移
                                    └── T8 showcase 60 图标 + README 署名
                                            └── T9 三件套 + review + 回填
```

**并行机会**：T1/T2（资产）与 T3/T4（引擎）互不依赖，可并行；单 agent 串行执行。T5 是三者的汇合点。

## Task List

### Phase 0：基线

- [ ] T0 干净基线：把另一会话的未提交改动（`app.rs` / `markdown.rs` / `box_.rs` / `scrollable.rs` / `handler.rs`）提交或 stash；跑三件套记录基线。**T7 会改 `markdown.rs`，这一步是硬前置。**

### Phase 1：资产

- [ ] T1 生成 60 个 outline SVG + manifest + LICENSE/NOTICE（`tools/gen_iconpark_svg.py`）
- [ ] T2 生成 60 个 64×64 A8 掩码 + 预览（`examples/gen_icon_masks.rs`）

### Checkpoint A（资产）

- [ ] 60 个 SVG 可被 resvg 解析；60 个掩码 64×64、alpha 非全零
- [ ] 预览图上 60 个图标语义可辨；LICENSE/NOTICE 入仓

### Phase 2：引擎

- [ ] T3 `GlyphAtlas::get_or_insert_mask`（缓存/UV/内边距/脏区/图集满）
- [ ] T4 `TextBatch::push_icon`（缩放/物理像素/颜色/UV/层标记）

### Checkpoint B（引擎）

- [ ] `cargo test --lib text::atlas` + `render::text` 全绿
- [ ] 层标记测试证明图标随文本层走，不跨层盖弹层

### Phase 3：接线

- [ ] T5 `IconKind` 60 + `icon_assets.rs` 映射 + `ALL`
- [ ] T6 `Icon` 切 `push_icon`，删手绘 match/`push_arc`/`stroke_width`
- [ ] T7 `IconButton` + `Markdown` 复制钮迁移

### Checkpoint C（接线）

- [ ] `cargo test --lib widget::base::icon` / `icon_button` / `markdown` 全绿
- [ ] 代码里不再有 `paint_icon` / `push_arc` / `stroke_width`

### Phase 4：展示与收口

- [ ] T8 showcase 60 图标 12/16/24px + README/关于页署名
- [ ] T9 三件套 + `/agent-skills:code-review-and-quality` + code-simplify + spec 回填

### Checkpoint D（完成）

- [ ] spec 成功判据 8 条逐条有归属
- [ ] 人工对照 IconPark 官网看 16/24/32px
- [ ] 用户验收

## Risks and Mitigations

| 风险 | 影响 | 缓解 |
|---|---|---|
| 并发未提交改动（尤其 `markdown.rs`） | 高 | T0 必须先提交/stash；本线只 stage 自己文件 |
| outline 提取错（fill-only 图标消失/颜色错） | 中 | 以生成组件的 `colors[]` 为准；60 个逐一看预览；必要时换源 |
| 高 DPI 下 60 个图标撑满 1024² 图集 | 中 | 产品主用 16–24px；图集满时记录日志并跳过；必要时扩到 2048² |
| 掩码缩放发虚 | 中 | 64px 源 + 双线性；落点吸附物理像素；showcase 三档实看 |
| Apache 2.0 署名遗漏 | 中 | LICENSE/NOTICE 入仓 + README/关于页署名列入验收 |
| `markdown.rs` 复制钮几何变化 | 低 | T7 保持原几何，只换绘制调用 |

## Open Questions

- 无（spec Q1–Q4 已随 2026-12-08「go」按推荐值批准）。
