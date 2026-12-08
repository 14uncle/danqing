# Implementation Plan: surface 阴影绘制原语（多层伪模糊）

Source spec: `docs/specs/SPEC-surface-2026-12-08.md`

## Overview

`RectBatch::push_soft_shadow` 用多层递减 alpha 的圆角矩形近似高斯晕（零新 shader），Dropdown 弹层作为首个消费者接入 `Theme::shadow_md`，showcase 三档演示卡。

## Architecture Decisions

- **零新 shader / 实例类型**：N 层（8）圆角矩形外扩递减，全用现有 `push_rounded_rect`。
- **原语在 `RectBatch`**：参数纯几何 + 颜色，`render` 不依赖 `theme`。
- **同层绘制**：阴影先、实体后，不 `push_layer`，层语义零变化。
- **blur==0 退单层**：硬投影兜底。

## Task List

### Phase 1: 原语

- [ ] T0 基线（已验：932 lib + 9 套件绿，工作区净）
- [ ] T1 `push_soft_shadow` + 层数常量 + 结构测试（RED → GREEN）

### Checkpoint: 原语

- [ ] `cargo test --lib render::rect` 绿
- [ ] `cargo clippy -- -D warnings` 绿

### Phase 2: 接入与收口

- [ ] T2 Dropdown `paint_popup` 接入 shadow_md + 回归测试
- [ ] T3 showcase「阴影 surface」三档演示卡 + 实机截图
- [ ] T4 三件套 + review + spec/todo 回填

## Risks and Mitigations

| Risk | Impact | Mitigation |
|---|---|---|
| 8 层叠加观感有色带 / 过淡 | 中 | 实机截图调权重 w；不够再调层数 |
| 阴影实例污染既有「矩形实例数」类断言 | 中 | 新测试断言增量；既有测试不动（它们不调 shadow） |
| Dropdown 弹层阴影被自己的层挡住 | 低 | 同层内阴影先画，打底后画覆盖内圈，只剩外缘晕 |

## Open Questions

- Q1–Q4 按推荐裁决（8 层 / 线性 (1-t) / 仅 Dropdown / RectBatch 方法）；用户 `go` 视为采纳。
