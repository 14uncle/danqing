# Implementation Plan: Button icon+文字（一等 API）

Source spec: `docs/specs/SPEC-button-2026-12-08.md`

## Overview

给 `Button` 加前置图标：`.icon(IconKind)` 参与布局（宽 = 图标 + 间距 + 标签），尺寸 / 间距 / 颜色默认全走 `Theme`（`icon_size` / `spacing_xs` / `on_accent`）；disabled 图标随标签压淡、loading 只留脉冲。无图标路径零变化。

## Architecture Decisions

- **图标由 Button 直接绘制**（`TextBatch::push_icon`），不包 `Row`：布局位移由 Button 算，禁用遮罩 / 加载脉冲分支不用特判子组件。
- **默认色 `on_accent()`**：默认按钮是 accent 底，图标与标签同色；暗色亮玉底自动反墨，避免再出现「白字不过 AA」。
- **默认间距 `spacing_xs()` 4px**：与 showcase 现有 `icon_label` 一致；产品可 `.icon_gap` 覆盖。
- **构建器保留 `icon_size` / `icon_gap`**：ghost 小按钮会用；成本极低。

## Task List

### Phase 1: API + 布局

- [ ] T0 基线：`git status`；三件套基线绿
- [ ] T1 `Button` icon 字段 + 构建器 + 布局位移 + 测试（RED → GREEN）
- [ ] T2 绘制：图标实例、禁用/加载叠加、颜色绑定 + 测试

### Checkpoint: 控件

- [ ] `cargo test --lib widget::base::button` 绿
- [ ] `cargo clippy -- -D warnings` 绿

### Phase 2: 演示与收口

- [ ] T3 showcase「按钮 icon+文字」卡（正常/禁用/加载）
- [ ] T4 三件套 + review + spec/todo 回填

## Risks and Mitigations

| Risk | Impact | Mitigation |
|---|---|---|
| 图标未参与 constraints 收口，约束窄时溢出 | 中 | 宽度走 `constraints.constrain`；测试双态宽度差 |
| 无图标路径被布局改动波及 | 高 | 图标偏移仅在 `Some` 时生效；全量既有 button 测试作回归 |
| 禁用遮罩盖住图标后实例顺序断言脆弱 | 低 | 断言「TextBatch 仍含图标+标签、RectBatch 末项为遮罩」而非精确下标 |

## Open Questions

- Q1–Q4 按推荐裁决（`on_accent` / 4px / 不做 `.bind_icon` / 保留 size+gap 构建器）；用户 `go` 视为采纳。
