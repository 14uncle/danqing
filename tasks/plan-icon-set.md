# 实施计划：矢量图标集与 Icon 组件（V1）

Source spec: `docs/specs/SPEC-icon-set.md`
能力地图：`docs/specs/capability-map.md` → module `icon-set`
状态：**待用户批准**（批准前不编码）

## Overview

把 danqing 图标从 7 种扩到 25 种，并新增可组合的 `Icon` 叶子组件；补齐 `Theme::icon_size()` token、`IconKind::ALL` 单一真源、几何/颜色/越界测试与 showcase 演示卡。既有 7 种几何不动，不引入任何外部资源或依赖。

## 架构决策

- **绘制层与组件层分开**：`IconKind` + `paint_icon` 负责几何；`Icon` 是能进 `Row` / `Button` 的叶子组件。两者都经 `src/lib.rs` re-export。
- **`IconKind::ALL` 是单一真源**：测试、图标选择器、showcase 都遍历它；新增 kind 必须同时进 `ALL`，否则测试立刻变红。
- **尺寸走主题 token**：`Theme::icon_size()` 带默认实现（16px），不破坏现有自定义 Theme。
- **既有 7 种保留语义、允许视觉优化**：先复核、必要时调整；当前工作区未提交的线径微调作为起点；改动以 showcase 实机观感和用户确认为准。
- **只用矩形/圆角/对角点队列**：不依赖 `RectInstance.rotation`，不引入 SVG / 图标字体 / 位图。
- **新增 18 种按语义分三组**：箭头动作组（8）、对象组（6）、状态通信组（4），逐组落地、逐组测试。

## 依赖图

```
T0 基线验证（只读）
    ↓
T1 Theme::icon_size token
    ↓
T2 Icon 叶子组件 + re-export
    ↓
T3 IconKind::ALL + 测试骨架
    ↓
T4 既有 7 种视觉复核与优化（定风格基线）
    ├── T5 箭头/动作组 8 种
    ├── T6 对象组 6 种
    └── T7 状态/通信组 4 种
            ↓
T8 showcase + 25 项计数锁
    ↓
T9 三件套 + review 收口
```

**并行机会**：T5 / T6 / T7 互不依赖，但都改同一个 `icon.rs`，单 agent 串行执行；多 agent 并行会把同文件改乱，不推荐。T4 先做，用既有 7 种定下新图标组的线径/圆角基线。

## Task List

### Phase 0：基线

- [ ] T0 基线验证：在**当前工作区**（含未提交改动）跑 `cargo test --lib --tests` + `cargo clippy -- -D warnings`，记录既有失败/警告，不修无关项。

### Phase 1：地基

- [ ] T1 `Theme::icon_size()` 默认 token（16px）
- [ ] T2 `Icon` 叶子组件 + `base/mod.rs` / `widget/mod.rs` / `lib.rs` re-export
- [ ] T3 `IconKind::ALL` + 遍历式测试骨架（画出/不越界/颜色）

### Checkpoint A（地基）

- [ ] T1–T3 全绿：`cargo test --lib`、`cargo clippy -- -D warnings`
- [ ] `Row(Icon + Text)` 能并排布局且尺寸精确（T2 单测覆盖）
- [ ] 人工确认：请用户看一次 spec 与任务拆分后才进入 Phase 2

### Phase 2：图标变体与既有复核

- [ ] T4 既有 7 种视觉复核与优化（Copy / Retry / More / Send / Stop / Edit / Check）
- [ ] T5 箭头/动作组 8 种：Search、Plus、Close、ArrowLeft、ArrowRight、ArrowUp、ArrowDown、ChevronDown
- [ ] T6 对象组 6 种：Folder、File、Settings、Calendar、Trash、Link
- [ ] T7 状态/通信组 4 种：Warning、Info、Chat、List

### Checkpoint B（变体）

- [ ] 25 种 × 12/16/24/32px 全部「画得出 + 不越界 + 颜色不串」
- [ ] `IconKind::ALL` 无重复、无遗漏
- [ ] 既有 7 种与新 18 种线径/圆角风格统一（showcase 实机确认）

### Phase 3：接线与收口

- [ ] T8 showcase 图标集演示卡 + `ALL.len() == 25` 计数锁
- [ ] T9 三件套 + `/agent-skills:code-review-and-quality` + code-simplify

### Checkpoint C（完成）

- [ ] spec 成功判据 7 条逐条有归属
- [ ] `cargo fmt` / `cargo clippy -- -D warnings` / `cargo test --lib --tests` 全绿
- [ ] showcase 实机看过 12/16/24px 观感
- [ ] 用户验收

## Risks and Mitigations

| 风险 | 影响 | 缓解 |
|---|---|---|
| 25 种手绘图标视觉不一致 | 中 | 统一线径基线 `(s*0.08).max(1.4)`、统一圆角；分组落地时逐组实机看 |
| 小尺寸（12px）线条糊成一坨 | 中 | 线径有 1.4px 下限；测试锁不越界；showcase 同时铺 12/16/24px |
| `IconKind::ALL` 与 match 漏项 | 高 | `ALL` 驱动测试；新增变体漏画直接红 |
| 当前工作区脏，基线可能不绿 | 中 | T0 先记录基线失败，明确哪些不是本线引入；不顺手修无关项 |
| `Icon` 与 `icon_input.rs` 私有 `IconKind` 命名混淆 | 低 | 私有枚举不导出；文档注明两者无关 |
| 改既有 7 种影响围炉等已用产品观感 | 中 | 语义/API 不变；showcase 实机确认；必要时产品和回归各看一次 |

## Open Questions

- 无（spec 的 Q1–Q3 已随 2026-12-08「go」按推荐值批准：25 种清单、`Link` = 链条、默认 16px）。
