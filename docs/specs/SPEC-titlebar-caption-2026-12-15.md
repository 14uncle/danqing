# Spec: 标题栏三键图标化（titlebar-caption） — 2026-12-15

Status: **implemented**（2026-12-15 五阶段全过：build T0–T2 → review（变异验证 4 组全捕获）→ code-simplify（`scale_rgb` 收口三处按压/悬停色阶）；三件套绿：lib 1033 passed / 1 ignored，集成 62 passed）
所属能力地图：`docs/specs/capability-map-ui-enrich-v2-2026-12-15.md` → module `titlebar-caption`
前置：`icon-library`（已 implemented；`Minimize` / `Maximize` / `Restore` / `Close` / `Plus` 五枚掩码与 `push_icon_mask_centered` helper 已就位）。
继承：`TitleBar` 既有几何 / 命中 / 事件 / 主题绑定 / 内嵌槽 / LOGO 行为不变，本 spec 只换「按钮符号画法」并补红绿灯 pressed 反馈。

## 0. 先说假设（不认可请直接纠正）

1. **只换符号绘制，不动命中与事件**：`button_rect`、`hit_button`、`button_icon_rect`（图标槽矩形）、`placed_roles`、hover / pressed 状态机、点击产消息、拖拽 / 双击最大化、内嵌槽全部零变化。
2. **Standard 三键映射**：`Close → IconKind::Close`、`Minimize → IconKind::Minimize`、`Maximize → 最大化 ? IconKind::Maximize : IconKind::Restore`（`is_maximized == true` 时画还原，保持既有语义）。
3. **TrafficLights 三键映射**：`Close → Close`、`Minimize → Minimize`、`Maximize → Plus`（保持既有「红绿灯 + 形」语义，不随 `is_maximized` 变；macOS 规范无 square/restore 切换）。
4. **尺寸比例按旧视觉体量取近似值**（实机走查可微调常量）：
   - Standard：图标画在既有 `button_icon_rect`（`button_size` 方形槽，默认 20×20）内居中，边长 = 槽边长 × `CAPTION_GLYPH_RATIO` = **0.8**（默认 16×16）——IconPark 字形本体占掩码约 75–83%，视觉占幅 ≈ 旧手绘约 11.6px；
   - TrafficLights：图标在圆形按钮内居中，边长 = 直径 × `TRAFFIC_GLYPH_RATIO` = **0.75**（默认 12×12 圆 → 9×9 槽，视觉符号 ≈ 7px，贴近旧手绘 6.96px）。
5. **颜色口径不变**：Standard 仍走 `button_symbol_color(role)`（关闭 hover 反白、按下符号 ×0.7、背景 ×0.85）；TrafficLights 符号仍用 `TRAFFIC_GLYPH_COLOR`（`rgba(0,0,0,0.55)`）。
6. **TrafficLights 补 pressed 反馈**（本轮交互反馈项）：按下时圆形填充色 RGB × `TRAFFIC_PRESSED_SCALE` = **0.8**（alpha 不变）；符号在 `hovered || pressed` 时显示（按下期间即使 hover 丢失也可见）。
7. **图标经 `push_icon_mask_centered` 绘制**，走 `TextBatch::push_icon`（文本层 / DPI / tint 与其余图标同源）；`TitleBar::paint` 已持有 `texts`，不新增参数。

## Objective

把标题栏右侧最小化 / 最大化 / 还原 / 关闭与左侧红绿灯的符号从「`push_rect` / `push_diagonal` 手绘」换成 IconPark 掩码图标；补上红绿灯按下反馈，使标题栏三键观感与框架其余图标一致、交互状态完整。

**成功观**：三类标题栏样式（Standard 常态 / Standard 最大化 / TrafficLights hover / pressed）的符号都是清晰图标；手绘 `paint_button_symbol` / `paint_hollow_square` 删除；命中 / 点击 / 拖拽 / 内嵌槽 / LOGO 行为零变化。

## Current Behavior

- `src/widget/title_bar.rs`：
  - `paint_button_symbol`（:693）：用 `push_rect` / `push_diagonal` 手绘 —— 关 ×（双斜线点阵）、最大化 □（4 边矩形）/ 红绿灯 +、还原 □□（方框 + 右上折线）、最小化 —（圆角横条）。
  - `paint_hollow_square`（:787）：空心方框 4 条矩形边。
  - `paint`（:1286-1318）：Standard 每键画背景后调 `paint_button_symbol`；TrafficLights 画圆后仅 `hovered` 时叠加深色符号。
  - TrafficLights 无 pressed 视觉变化（圆色与常态相同，pressed 期间若 hover 为真仍显示符号但圆无变化；若无 hover 则符号消失）。
  - 相关测试：`default_maximize_shows_single_square`（:2038）、`maximized_shows_restore_icon`（:2066）、`traffic_lights_hover_shows_glyph`（:1605）、`traffic_lights_unaffected_by_is_maximized`（:2129）、`traffic_lights_paint_circles_with_theme_colors`（:1568）均按手绘矩形几何/颜色断言。
- 图标资产：`IconKind::Minimize`（minus）/ `Maximize`（square）/ `Restore`（自绘 window/restore）/ `Close`（close）/ `Plus`（plus）已可用；`push_icon_mask_centered(texts, kind, area, size, color)` 已由 `icon-library` 提供。

## New Behavior

### 1. 符号种类选择

新增 `TitleBar::button_icon_kind(&self, role: ButtonRole) -> IconKind`（纯函数式读取）：

| 样式 | Close | Minimize | Maximize |
|---|---|---|---|
| Standard（`is_maximized == false`） | `IconKind::Close` | `IconKind::Minimize` | `IconKind::Maximize` |
| Standard（`is_maximized == true`） | `IconKind::Close` | `IconKind::Minimize` | `IconKind::Restore` |
| TrafficLights | `IconKind::Close` | `IconKind::Minimize` | `IconKind::Plus` |

- `is_maximized` 仍由 `set_maximized` / `bind_maximized` / `sync` 维护，判断逻辑不变。

### 2. 绘制

- `TitleBar::paint` Standard 分支：
  ```rust
  let bg = self.button_rect(area, role);
  if let Some(bg_color) = self.button_background_color(role) {
      rects.push_rect(bg, bg_color, 0.0);
  }
  let icon = self.button_icon_rect(bg);
  let glyph = icon.size.width * CAPTION_GLYPH_RATIO;
  push_icon_mask_centered(texts, self.button_icon_kind(role), icon, glyph, self.button_symbol_color(role));
  ```
- `TitleBar::paint` TrafficLights 分支：
  ```rust
  let circle = self.button_rect(area, role);
  let btn = &self.buttons[role.index()];
  let fill = if btn.pressed { darken(self.traffic_color(role), TRAFFIC_PRESSED_SCALE) } else { self.traffic_color(role) };
  rects.push_rect(circle, fill, circle.size.width / 2.0);
  if btn.hovered || btn.pressed {
      let glyph = circle.size.width * TRAFFIC_GLYPH_RATIO;
      push_icon_mask_centered(texts, self.button_icon_kind(role), circle, glyph, TRAFFIC_GLYPH_COLOR);
  }
  ```
- 新增常量（`src/widget/title_bar.rs` 顶部）：
  - `CAPTION_GLYPH_RATIO: f32 = 0.8`
  - `TRAFFIC_GLYPH_RATIO: f32 = 0.75`
  - `TRAFFIC_PRESSED_SCALE: f32 = 0.8`
- 删除 `paint_button_symbol` 与 `paint_hollow_square`；`button_icon_rect` 保留（Standard 图标槽几何，测试同源）。
- 导入 `crate::widget::base::push_icon_mask_centered`（crate 内部可见）；`push_diagonal` 若仅 LOGO 仍用则保留，若不再用则移除。

### 3. 交互反馈补全（TrafficLights）

- resting：三圆 = 主题三色，无符号。
- hover：圆色不变 + 显示对应图标符号（`TRAFFIC_GLYPH_COLOR`）。
- pressed：圆色 RGB × 0.8（alpha 不变）+ 显示符号（`hovered || pressed`，即使 hover 丢失按下时仍可见）。
- 松开 / 离窗：沿用既有状态机复位 `pressed` / `hovered`，无新事件处理。

## Commands

```bash
cargo fmt
cargo clippy -- -D warnings
cargo test --lib --tests
cargo build --example danqing-showcase
```

提交前三件套：`cargo fmt` + `cargo clippy -- -D warnings` + `cargo test --lib --tests` 全绿。

## Project Structure

```
src/widget/title_bar.rs    # button_icon_kind、paint 分支改 push_icon_mask_centered、删手绘函数、常量、测试改写/新增
examples/showcase.rs       # 无需改（标题栏演示自动用新绘制）；如需展示红绿灯 pressed 可在走查确认
```

## Code Style

- 内部实现英文命名；新增/改动的注释用中文；公开 API 不变（无新增 pub 项）。
- 图标颜色只从既有 `button_symbol_color` / `TRAFFIC_GLYPH_COLOR` 传入，不写死新颜色。
- 示例（Standard 分支）：

```rust
for role in self.style.placed_roles() {
    if !self.is_button_visible(role) {
        continue;
    }
    let bg = self.button_rect(area, role);
    if let Some(bg_color) = self.button_background_color(role) {
        rects.push_rect(bg, bg_color, 0.0);
    }
    let icon = self.button_icon_rect(bg);
    push_icon_mask_centered(
        texts,
        self.button_icon_kind(role),
        icon,
        icon.size.width * CAPTION_GLYPH_RATIO,
        self.button_symbol_color(role),
    );
}
```

## Testing Strategy

单元测试（`src/widget/title_bar.rs` `#[cfg(test)]`，先红后绿）：

1. **映射纯函数** `button_icon_kind_maps_style_and_role`：Standard 常态 / Standard 最大化 / TrafficLights 三组 × 三角色逐一断言（含 TrafficLights 不受 `is_maximized` 影响）。
2. **Standard 绘制锁**：
   - 默认三键 → `TextBatch::icon_mask_ids()` 恰为 `[Close, Minimize, Maximize]` 的 id 集合；`TextBatch` 实例中包含 3 个边长 = `button_size × 0.8`（默认 16）居中对齐各 `button_icon_rect` 的图标矩形；`RectBatch` 中不再有手绘符号几何。
   - `set_maximized(true)` → 集合变为 `[Close, Minimize, Restore]`（Maximize id 消失、Restore 出现），图标矩形落点不变。
3. **TrafficLights 绘制锁**：
   - resting：三圆主题色（现有断言保留）；`TextBatch::icon_mask_ids()` 为空（无符号）；`RectBatch` 无符号矩形。
   - hover：`CursorMoved` 到某键中心 → `icon_mask_ids()` 恰为该键映射的图标 id；图标实例 9×9（直径 × 0.75）居中于圆。
   - pressed：`MouseInput pressed=true` → 该圆颜色 = 主题色 RGB × 0.8（alpha 不变），其余两圆仍为原主题色；符号仍显示（即使 hover 被清也由 `pressed` 驱动）。
4. **既有回归**：点击产消息、拖拽 / 双击最大化、hover 背景矩形、焦点无关、内嵌槽转发/对齐、LOGO 变体、`bind_maximized` 等全部测试不改语义且全绿。
5. **删旧测试适配**：`default_maximize_shows_single_square` / `maximized_shows_restore_icon` / `traffic_lights_hover_shows_glyph` / `traffic_lights_unaffected_by_is_maximized` / `traffic_lights_paint_circles_with_theme_colors` 改写为掩码/实例断言；删除只服务手绘几何的 `count_hollow_square_rects_at` / `maximize_symbol_rects`。
6. **变异验证（review 阶段）**：至少验证「Maximize/Restore 映射互换」「TrafficLights pressed 不加深」「TrafficLights hover 不画图标」「Standard 改画错误图标」各被测试抓红。

人工验证：

- `cargo build --example danqing-showcase` + 实机看标题栏：Standard 常态与最大化（□ / 还原）图标清晰、关闭 hover 反白、按下状态正常；TrafficLights（如需可在 showcase 切换或临时样式）三色圆 + hover 符号 + pressed 加深。
- 深 / 浅主题各看一遍。

## Success Criteria（可测）

1. `paint_button_symbol` / `paint_hollow_square` 已删除；`TitleBar` 符号全部经 `push_icon_mask_centered`（`TextBatch` 图标实例）绘制，`RectBatch` 不再含标题栏符号手绘几何。
2. `button_icon_kind` 映射与 §1 表格逐项一致（Standard 最大化切 `Restore`；TrafficLights 最大化恒 `Plus`）。
3. Standard 图标尺寸 = `button_icon_rect` 边长 × 0.8、居中；TrafficLights = 圆直径 × 0.75、居中；符号颜色沿用既有口径。
4. TrafficLights：resting 无符号；hover 显示映射图标；pressed 圆色 RGB × 0.8 且符号仍显示。
5. 测试改写/新增红→绿；`TextBatch::icon_mask_ids` 锁住每键实际掩码；既有行为测试零回退。
6. 公开 API、按钮命中区、事件流、内嵌槽、LOGO / 标题 / 背景绘制零变化。
7. `cargo fmt --check` + `cargo clippy -- -D warnings` + `cargo test --lib --tests` 全绿；showcase 编译通过。
8. 人工走查视觉：Standard 三态与 TrafficLights 三态符号清晰、无裁切；深浅主题正常。

## Boundaries

- **Always（必须）**：
  - 符号一律走 `push_icon_mask_centered`（掩码经文本管线）；
  - 不改 `button_rect` 布局与命中几何；
  - 提交前三件套全绿；中文注释。
- **Ask first（先问）**：
  - 改标题栏按钮尺寸 / 位置 / 间距 token 或新增 IconKind；
  - 改点击 / 拖拽 / 双击 / 内嵌槽事件语义；
  - 为标题栏按钮引入键盘焦点或自定义光标的交互变更。
- **Never（永不做）**：
  - 恢复手绘几何或第二套符号绘制路径；
  - 在标题栏内写死新主题色（沿用既有 token / 常量）。

## Out of Scope（Deferred）

- 产品侧图标替换与反馈补齐 → `clipboard-adoption` / `loglens-adoption` / `weilu-adoption`。
- 标题栏键盘可聚焦按钮、动画（hover 过渡 / 图标旋转）。
- LOGO 变体、标题栏高度 / 圆角 / 主题系统改造。
- 红绿灯符号颜色随主题重构（维持 `TRAFFIC_GLYPH_COLOR` 惯例）。

## Open Questions

- 无（图标清单与来源已由 `icon-library` 落地；比例常量若实机走查觉得偏大/偏小，可在走查后微调并同步测试期望）。

## 交付回填（2026-12-15）

- **提交**：`020c333`（spec/plan/todo + T0 基线）→ `3806933`（T1 Standard 三键）→ `e0956f3`（T2 TrafficLights + 删手绘）→ T3 收口提交（review/simplify/回填）。
- **成功判据**：
  1. ✅ `paint_button_symbol` / `paint_hollow_square` 已删除；`TitleBar` 符号全部走 `push_icon_mask_centered`（`TextBatch` 图标实例）；`RectBatch` 无符号手绘几何。
  2. ✅ `button_icon_kind` 映射：Standard 常态 `Close/Minimize/Maximize`、最大化 `Close/Minimize/Restore`；TrafficLights `Close/Minimize/Plus` 恒不受 `is_maximized` 影响。
  3. ✅ Standard 图标 = `button_icon_rect` 边长 × 0.8（默认 16×16）居中；TrafficLights = 圆直径 × 0.75（默认 9×9）居中；颜色沿用 `button_symbol_color` / `TRAFFIC_GLYPH_COLOR`。
  4. ✅ TrafficLights：resting 无符号；hover 显示映射图标；pressed 圆色 RGB × 0.8（alpha 不变）且符号在 `hovered || pressed` 时可见（含 hover 丢失子断言）。
  5. ✅ 测试改写/新增红→绿；`TextBatch::icon_mask_ids` 锁每键掩码；既有行为测试零回退（`embedded_tab_text_shares_title_baseline` 过滤右侧图标实例后仍锁文字共基线）。
  6. ✅ 公开 API、命中区、事件流、内嵌槽、LOGO / 标题 / 背景绘制零变化。
  7. ✅ `cargo fmt --check` + `cargo clippy -- -D warnings` + `cargo test --lib --tests` 全绿（lib 1033 passed / 1 ignored；集成 62 passed）；`cargo build --example danqing-showcase` 通过。
  8. ✅ 机器侧全部通过；人工实机走查 W1–W2（Standard 三态、TrafficLights 三态、深浅主题）留用户执行，不阻塞机器侧收口。
- **Review（含变异验证）**：
  - 变异 A：`Maximize` ↔ `Restore` 映射互换 → `button_icon_kind_maps_style_and_role` 红；
  - 变异 B：TrafficLights pressed 不加深 → `traffic_lights_pressed_darkens_circle_and_keeps_glyph` 红；
  - 变异 C：TrafficLights 仅 pressed 显符号（hover 丢符号）→ `traffic_lights_hover_shows_glyph` 红（`[]` vs `[9]`）；
  - 变异 D：Standard paint 忽略 `button_icon_kind` 恒画 `Plus` → `default_maximize_shows_single_square` 红（`[8]` vs `[9,60,61]`）；
  - 过程中发现并修正：`push_icon` 落点吸附物理像素格（13.5→14 / 15.5→16），Traffic 测试 helper 补 `snapped_icon_rect` 与实现同口径；`embedded_tab_text_shares_title_baseline` 过滤右侧三键图标实例，保持原文字共基线断言精确。
- **code-simplify**：抽 `scale_rgb(color, scale)` 收口 `button_symbol_color`（0.7）、`button_background_color`（0.85）、TrafficLights pressed（`TRAFFIC_PRESSED_SCALE`）三处重复的 RGB 缩放；行为零变化。
- **备注**：图标落点由 `push_icon` 吸附物理像素格；TrafficLights 符号尺寸按圆直径 `TRAFFIC_GLYPH_RATIO = 0.75`（默认 9×9，原 6.96px 视觉占幅近似）；比例常量单点可调。
- **修订（2026-12-15）**：`Restore` 掩码资产改为自绘窗口图形（前景矩形 + 后景上/右折线），使用方代码零改动；详见 `SPEC-restore-icon-2026-12-15.md`。
