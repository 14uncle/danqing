# Implementation Plan: segmented-control 分段控件

Source spec: `docs/specs/SPEC-segmented-control-2026-12-08.md`

## Overview

`SegmentedControl`：胶囊容器 + accent 填充选中段（on_accent 文字）；等宽 2–6 段；点击/键盘（←/→、Enter/Space）同一消息通道；禁用段走 interaction-states 契约（u64 mask 同 Tabs）；可选段图标。

## Architecture Decisions

- **API 形状对齐 Tabs**：`.segment` / `.active` / `.bind` / `.on_change` / `disabled_segment` / `bind_disabled_mask` / `bind_theme`；active 越界钳制同款。
- **视觉**：外层 `surface_variant` 胶囊 → hover `surface` 段底 → 选中 accent 圆角填充 → 图标+文字（on_accent / text_primary / disabled_color）→ 焦点环（Button dashed 同款）。
- **段图标配对规则同 `tab_icon`**：`.segment_icon` 挂最近段、后设覆盖。
- **键盘 = 鼠标同一消息通道**：移动选中即产 `on_change`（与点击一致）。

## Task List

### Phase 1: 组件

- [ ] T0 基线：`git status`；三件套基线绿
- [ ] T1 `SegmentedControl`（API + 布局 + 绘制 + 事件 + 绑定）+ 测试（RED → GREEN）

### Checkpoint: 组件

- [ ] `cargo test --lib widget::form::segmented` 绿
- [ ] `cargo clippy -- -D warnings` 绿

### Phase 2: 演示与收口

- [ ] T2 showcase「分段控件」卡（基础/图标段/禁用段）+ 实机截图
- [ ] T3 三件套 + review + spec/todo 回填

## Risks and Mitigations

| Risk | Impact | Mitigation |
|---|---|---|
| 等分段宽导致文字截断 | 中 | 段宽取最长段测量 + padding；constraints 收口 |
| 键盘与点击消息重复/丢失 | 中 | 同一 `select()` 函数收口两条入口，测试对拍 |
| 选中段填充盖住胶囊圆角接缝 | 低 | 选中段圆角 = 胶囊 radius，内缩 2px |

## Open Questions

- Q1–Q4 按推荐裁决（accent 填充 / V1 做段图标 / Enter+Space 重发 / 等宽）；用户 `go` 视为采纳。
