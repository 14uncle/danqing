# Implementation Plan: empty-state 空状态组件

Source spec: `docs/specs/SPEC-empty-state-2026-12-08.md`

## Overview

`EmptyState`：图标→标题→说明→可选动作按钮垂直堆叠、双轴居中；token 驱动；动作按钮复用 `Button`（不重造）；`action_elevated` 可选投影走 `push_soft_shadow`。

## Architecture Decisions

- **按钮即真实 Button**：`action(Button)` 收现成按钮（Q2），反馈契约零重造。
- **填满父区域 + paint 居中**（Q3）：layout 返回 constrain(max)，内容块在 paint 时几何居中。
- **颜色绑定形状与 Tabs/Dropdown 一致**：`bind_theme` 每帧刷新 title/description/icon 三色。
- **图标复用 `TextBatch::push_icon`**（与 Button/Tabs 同管线）。

## Task List

### Phase 1: 组件

- [ ] T0 基线：`git status`；三件套基线绿
- [ ] T1 `EmptyState`（API + 布局 + 绘制 + 绑定 + action_elevated）+ 测试（RED → GREEN）

### Checkpoint: 组件

- [ ] `cargo test --lib widget::view::empty_state` 绿
- [ ] `cargo clippy -- -D warnings` 绿

### Phase 2: 演示与收口

- [ ] T2 showcase「空状态」卡（只读 / 带动作按钮）+ 实机截图
- [ ] T3 三件套 + review + spec/todo 回填

## Risks and Mitigations

| Risk | Impact | Mitigation |
|---|---|---|
| 内容居中几何错位（图标/文字/按钮各段中线不齐） | 中 | 测试断言各段中线 x 一致 |
| 按钮在 EmptyState 内与独立绘制漂移 | 中 | 对拍测试（同构造两路 paint 实例序列一致） |
| action_elevated 阴影实例污染纯排版断言 | 低 | 阴影断言独立成测 |

## Open Questions

- Q1–Q4 按推荐裁决（text_secondary / 收现成 Button / 填满+居中 / 单行）；用户 `go` 视为采纳。
