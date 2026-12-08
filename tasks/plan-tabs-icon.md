# Implementation Plan: Tabs 导航 icon+文字（IconKind）

Source spec: `docs/specs/SPEC-tabs-2026-12-08.md`

## Overview

`Tabs` 每个页签的图标从 RGBA-only 扩为 `TabIcon { Rgba(..), Vector(IconKind) }`：新增 `.tab_icon(IconKind)`，矢量图标走文本管线、颜色跟随页签文字四态；RGBA 路径经 `paint_image` 保留不变。

## Architecture Decisions

- **单枚举存每页签图标**：`icons: Vec<Option<TabIcon>>`，布局的 `has_icon` 判断不变（只看 `is_some`）。
- **矢量走 `paint` / RGBA 走 `paint_image`**：颜色 tint 与分层由文本管线负责；`paint_image` 只 match `Rgba`。
- **颜色零新增 API**：复用 `color_active` / `color_inactive` / `color_hover` / `color_disabled`。
- **后设者覆盖**：`.icon` 与 `.tab_icon` 写同一槽位。

## Task List

### Phase 1: 数据与布局

- [ ] T0 基线：`git status`；三件套基线绿
- [ ] T1 `TabIcon` 枚举 + `.tab_icon` + 后设者覆盖 + 宽度增量测试（RED → GREEN）

### Checkpoint: 布局

- [ ] `cargo test --lib widget::view::tabs` 绿
- [ ] `cargo clippy -- -D warnings` 绿

### Phase 2: 绘制与收口

- [ ] T2 矢量图标四态着色（选中/hover/未选中/禁用）+ 纵向行偏移 + RGBA 回归测试
- [ ] T3 showcase 导航页 icon+文字 Tabs 演示
- [ ] T4 三件套 + review + spec/todo 回填

## Risks and Mitigations

| Risk | Impact | Mitigation |
|---|---|---|
| 纵向模式图标 y 漏行偏移（历史 Critical） | 高 | 测试断言第二行图标 y 差一个行高 |
| RGBA 路径被改坏 | 高 | `paint_image` 仅 match `Rgba`；既有测试 + 新回归测试 |
| 图标颜色取值与文字不一致 | 中 | 同一 match 表达式取色，测试逐态断言 |

## Open Questions

- Q1–Q4 按推荐裁决（`.tab_icon` / 后设者覆盖 / 不加 `.icon_color` / 横向 showcase）；用户 `go` 视为采纳。
