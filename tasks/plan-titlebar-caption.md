# Implementation Plan: 标题栏三键图标化（titlebar-caption）

Source spec: `docs/specs/SPEC-titlebar-caption-2026-12-15.md`
所属能力地图：`docs/specs/capability-map-ui-enrich-v2-2026-12-15.md` → module `titlebar-caption`
前置：`icon-library` 已 implemented（`Minimize` / `Maximize` / `Restore` / `Close` / `Plus` 掩码 + `push_icon_mask_centered`）。
状态：**待批准**（批准前不编码）

## Overview

把 `TitleBar` Standard 与 TrafficLights 两类样式的三键符号从手绘矩形/对角线换成 IconPark 掩码图标（经 `push_icon_mask_centered`），删除 `paint_button_symbol` / `paint_hollow_square`，并给 TrafficLights 补 pressed 反馈（圆色 RGB × 0.8、`hovered || pressed` 显示符号）。命中、事件、LOGO、标题、内嵌槽与公开 API 零变化。

## Architecture Decisions

- **只换符号分支**：`button_rect` / `button_icon_rect` / `hit_button` / 事件状态机原样保留；`button_icon_rect` 继续作 Standard 图标槽几何（测试同源）。
- **映射集中单点**：新增 `TitleBar::button_icon_kind(&self, role) -> IconKind`，Standard 最大化随 `is_maximized` 切 `Maximize` ↔ `Restore`，TrafficLights 最大化恒 `Plus`。
- **比例常量**：`CAPTION_GLYPH_RATIO = 0.8`（Standard：槽边长 × 0.8，默认 16×16）、`TRAFFIC_GLYPH_RATIO = 0.75`（圆直径 × 0.75，默认 9×9）、`TRAFFIC_PRESSED_SCALE = 0.8`；走查可微调。
- **颜色口径不动**：Standard 仍走 `button_symbol_color` / `button_background_color`；TrafficLights 符号仍 `TRAFFIC_GLYPH_COLOR`。
- **测试观测面**：用 `TextBatch::icon_mask_ids()`（`icon-library` T5 已加）锁每键实际掩码；图标落点用 16×16 / 9×9 居中矩形断言；删除只服务手绘几何的 `count_hollow_square_rects_at` / `maximize_symbol_rects`。
- **不保留双轨**：`paint_button_symbol` / `paint_hollow_square` 在 TrafficLights 切换完成后删除。

## 依赖图

```
T0 基线（只读）
  └── T1 映射纯函数 + Standard 三键切掩码（改写 max/restore 测试，红→绿）
        └── T2 TrafficLights 切掩码 + pressed 反馈（改写 traffic 测试 + 新 pressed 测试，红→绿）
              └── T3 收口（showcase 编译 + 三件套 + review 变异验证 + code-simplify + 回填）
```

## Task List

### Phase 0：基线

- [ ] **T0 干净基线**（`git status` 记录；三件套基线；不碰既有无关改动）

### Phase 1：Standard 三键

- [ ] **T1 `button_icon_kind` + Standard 三键切掩码**
  - [ ] 映射测试（Standard 常态/最大化 × 三角色）
  - [ ] 改写 `default_maximize_shows_single_square` / `maximized_shows_restore_icon` 为掩码 id + 16×16 落点断言
  - [ ] Standard 分支改 `push_icon_mask_centered`；新增常量；保留 `paint_button_symbol` 供 T2 前 TrafficLights 使用

### Checkpoint A

- [ ] T1 测试红→绿；Standard 三键 `icon_mask_ids` 与落点断言通过
- [ ] `cargo test --lib widget::title_bar` 全绿（含既有 hover/click/embed/logo 测试）

### Phase 2：TrafficLights

- [ ] **T2 TrafficLights 切掩码 + pressed 反馈 + 删手绘**
  - [ ] 改写 `traffic_lights_paint_circles_with_theme_colors` / `traffic_lights_hover_shows_glyph` / `traffic_lights_unaffected_by_is_maximized`
  - [ ] 新增 `traffic_lights_pressed_darkens_circle_and_keeps_glyph`
  - [ ] TrafficLights 分支改 `push_icon_mask_centered` + pressed 圆色 × 0.8 + `hovered || pressed` 显示符号
  - [ ] 删除 `paint_button_symbol` / `paint_hollow_square` 与旧测试 helper

### Checkpoint B

- [ ] `grep paint_button_symbol\|paint_hollow_square` 无命中
- [ ] `cargo test --lib --tests` 全绿，既有行为零回退

### Phase 3：收口

- [ ] **T3 showcase 编译 + 三件套 + review（变异验证）+ code-simplify + 回填**
  - [ ] `cargo build --example danqing-showcase`
  - [ ] 三件套全绿
  - [ ] 变异验证（Maximize/Restore 互换 / TrafficLights pressed 不加深 / hover 不画图标 / Standard 错误图标）
  - [ ] code-simplify 收尾
  - [ ] spec `Status: implemented` + 判据回填；todo 全勾；人工走查项标明待用户

### Checkpoint C：完成

- [ ] spec 成功判据 1–8 逐条有归属
- [ ] 用户走查项（Standard 三态 / TrafficLights 三态 / 深浅主题）留待用户

## Risks and Mitigations

| 风险 | 影响 | 缓解 |
|---|---|---|
| 旧测试大量按手绘矩形几何断言 | 中 | 逐条改写为 `icon_mask_ids` + 实例矩形；删除只服务手绘的 helper |
| 图标在 40×40 按钮 / 12×12 圆内过大或过小 | 低 | 常量 `CAPTION_GLYPH_RATIO` / `TRAFFIC_GLYPH_RATIO` 单点可调；showcase 实机走查 |
| `TextBatch` 含标题字形，`len()` 不等于图标数 | 中 | 用 `icon_mask_ids()` 只数掩码；实例定位按落点矩形筛选 |
| TrafficLights pressed 颜色与主题 token 比较受线性空间影响 | 低 | 按既有 `rgba_of(scaled_color)` 比较口径（与 `traffic_lights_paint_circles_with_theme_colors` 同法） |
| `push_diagonal` 同时用于 LOGO 绘制 | 低 | 仅删符号用法；LOGO 相关调用保留 |

## Open Questions

- 无（spec 已批；比例常量若走查嫌大/小，微调常量并同步测试期望）。
