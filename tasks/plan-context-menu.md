# Implementation Plan: context-menu 右键上下文菜单

Source spec: `docs/specs/SPEC-context-menu-2026-12-08.md`

## Overview

`ContextMenu` 包裹注册区域，右键在光标处弹出菜单（走既有弹层通道，与 Dropdown 同构）；条目 icon+文字+快捷键+禁用+分隔线；键盘导航经新增的 `dispatch_popup_key`（弹层展开期间 Key 直达持有者）。

## Architecture Decisions

- **弹层通道复用**：`popup_area` / `paint_popup` / `on_popup_dismiss` / `dispatch_popup_event` / `dismiss_popup_at` 全部现成；`hit_area() = None` 让「点注册区内菜单外」也走点外收起 + 事件照常透传 child（标准 UX）。
- **视觉同构 Dropdown**：两层铺底 + 圆角边框 + `push_soft_shadow(shadow_md)`；hover 行 `surface_variant`；禁用走 `state::disabled_color`。
- **`dispatch_popup_key` 命中即拥有**：与 `dispatch_popup_event` 同语义（Ignored 不回落），插在 `app_key_filter` 之后、焦点路由之前；无弹层返回 None 零影响。
- **单一高亮**：hover 与 ↑↓ 共用 `highlight: Option<usize>`；弹出时置 None（Q4）。

## Task List

### Phase 1: 组件与鼠标交互

- [ ] T0 基线：`git status`；三件套基线绿
- [ ] T1 `MenuItem` / `ContextMenu` + 右键弹出 + 几何测量 + `paint_popup` + 鼠标交互 + 测试（RED → GREEN）

### Checkpoint: 组件

- [ ] `cargo test --lib widget::view::context_menu` 绿
- [ ] `cargo clippy -- -D warnings` 绿

### Phase 2: 键盘与收口

- [ ] T2 `dispatch_popup_key` 通道 + handler 接线 + 菜单键盘导航 + 通道测试
- [ ] T3 showcase 右键菜单演示卡 + 实机截图（右键模拟）
- [ ] T4 三件套 + review + spec/todo 回填

## Risks and Mitigations

| Risk | Impact | Mitigation |
|---|---|---|
| wrapper 事件转发形态与既有组件不一致 | 中 | 实现前读 Padding/ReachArea 的转发写法择一沿用 |
| `dispatch_popup_key` 影响既有键盘路径 | 高 | 只在弹层展开时返回 Some；无弹层测试锁 None + 全量既有测试回归 |
| 右键重开语义（dismiss→reopen）依赖事件顺序 | 中 | 测试锁「右键注册区 = 移动锚点」净效果 |

## Open Questions

- Q1–Q4 按推荐裁决（V1 不翻转 / 做 `dispatch_popup_key` / 菜单内右键无操作 / 无初值高亮）；用户 `go` 视为采纳。
