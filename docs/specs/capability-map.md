# Capability Map: danqing UI 丰富化（V1）

> **Status: approved**（2026-12-08 用户批准；含追加 `context-menu`）
> 依据：用户 2026-12-08 指示「danqing UI 界面太素了」+ 四问裁决——改 danqing 框架层 / 「菜单」指现有 Tabs 导航 / 补禁用加载态 + 阴影层次 + 图标集扩充 + 新组件 / 图标用手绘矢量；随后追加右键菜单。
> 纪律：每个 module 按农场五阶段 spec → plan → build → review → code-simplify 推进；本文件只定模块边界、依赖方向与构建顺序，不写实现。

## 模块表

| Module id | 职责 | 依赖 |
|---|---|---|
| `icon-set` | IconPark outline 60 图标（64×64 A8 掩码）经 `GlyphAtlas` + `TextBatch::push_icon` 渲染；`Icon` 组件 / `Theme::icon_size` 保留 | — |
| `surface` | 阴影绘制原语（多层伪模糊，不改 `RectInstance` 布局）；弹层/浮卡接入已有 `theme.shadow_*` token | — |
| `interaction-states` | 禁用 / 加载态共享契约与绘制辅助：`Button` / `IconButton` / `Tabs` / `segmented-control` / `context-menu` 条目统一视觉、事件拦截、焦点跳过 | — |
| `button` | `Button::icon(IconKind)` 一等 icon+文字 API（间距 / 对齐 / 主题），与 disabled / loading 叠加 | `icon-set`、`interaction-states` |
| `tabs` | `Tabs` 图标从 RGBA-only 扩为 `IconKind`（保留 RGBA 兼容），导航项 icon+文字 | `icon-set`、`interaction-states` |
| `context-menu` | 右键上下文菜单：在注册区域右键弹出、光标锚点、条目 icon+文字+快捷键+禁用+分隔线、键盘导航、Esc / 点外收起 | `icon-set`、`interaction-states`、`surface` |
| `empty-state` | 空状态组件：图标 + 标题 + 说明 + 可选动作按钮 | `icon-set`、`button`、`surface` |
| `segmented-control` | 分段控件：横向分段、选中 / hover / disabled 反馈 | `interaction-states`、`icon-set` |

**构建顺序**：`icon-set` → `surface` ∥ `interaction-states` → `button` ∥ `tabs` ∥ `context-menu` → `empty-state` ∥ `segmented-control`

## 本轮边界（用户裁决）

- 「菜单」= 现有 `Tabs` 导航；**不新建**通用 Menu 组件、不做 Dropdown 选项图标。
- 右键菜单是独立模块 `context-menu`（用户 2026-12-08 追加）。
- 「新组件等」本轮只做 `empty-state` + `segmented-control`；工具栏 / Badge / Tooltip 组件化 deferred。
- 只改 danqing 框架；围炉产品换用图标是后续 delta，不在本 initiative。
- 每个新 / 改组件必须进 `examples/showcase.rs`（框架规约）。

## 跨模块契约

- `icon-set` 对外导出：`IconKind`（含 `IconKind::ALL`）、`Icon` 组件；`paint_icon` 已删除，掩码经 `TextBatch::push_icon` 内部绘制。
- `surface` 对外导出：`RectBatch::push_soft_shadow(...)`（名字在 `surface` spec 定稿）；弹层组件通过 `Theme::shadow_*()` 取参数。
- `interaction-states` 对外导出：共享状态绘制辅助与事件拦截约定；各组件只接线，不各写一套禁用色 / 加载动画。

## 已裁决的开放问题

| 问题 | 裁决 |
|---|---|
| disabled / loading 范围 | `Button` / `IconButton` 同时支持 disabled + loading；`Tabs` 支持禁用页签（不加载）；`segmented-control` 支持禁用段；表单控件（TextInput / Checkbox / Switch / Dropdown）本轮不做 |
| `empty-state` 动作按钮 | 可选 builder：默认只读（图标 + 标题 + 说明），需要时挂动作按钮 |

## 风险

1. 手绘图标扩到 25 种，`paint_icon` 体积与视觉一致性风险 —— 用统一线径 / 圆角基线与「每 kind 必画 + 不越界」测试兜底。
2. 多层伪模糊阴影可能有色带 —— 层数足够 + 实机看观感；不够再单独立项扩 shader。
3. `Tabs` 图标 API 迁移不能破坏既有 RGBA 路径 —— 新老两条并存，产品按需切换。
4. `context-menu` 需要新的右键命中与光标锚点语义 —— 复用现有 popup 通道，事件层只补右键判定。
