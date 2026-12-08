# Spec: accent 前景色 token（on_accent）— V1

Status: **implemented**（2026-12-08 用户 `go` 批准；`Theme::on_accent` 默认实现 + 4 个回归测试 + showcase 全量换 token 已落地；914→918 lib 测试绿，未提交）
所属能力地图：`docs/specs/capability-map.md` → module `button` 的前置 token（本 delta 只落 token，不做 icon+文字按钮）
依据：2026-12-08 用户实机报修「正常按钮，文本颜色和背景色不协调」；showcase 临时用 `.color(Color::WHITE)` 修好观感，但这是产品侧逐处手写的取色，必然漂移 —— 应收为 `Theme` token。
纪律：本 spec 只覆盖 accent 前景色 token；不动 `Text::new` 默认色、不动 `Button` 默认配色、不改任何产品仓库。

## 0. 先说假设（不认可请直接纠正）

1. **token 名 `Theme::on_accent()`**，语义 = 「压在 `accent()` 上的前景色（文字 / 图标）」；给默认实现，内置主题零改动继承。
2. **默认推导 = 白优先、不过 AA 退页面墨**：`contrast_ratio(Color::WHITE, accent()) >= 4.5` 时返回白，否则返回 `background()`（页面底色当墨水用）。理由：深 accent 上白字是通行观感；亮 accent（暗色主题亮玉色、场景主题橙）上白字过不了 AA，用页面墨才是解出来的颜色而不是挑出来的。
3. **浅色主题的结果 = 白**：玉色 `#0F766E` 对白 5.47，对页面底 5.07 —— 白胜且过 AA，用户报修的那个按钮就是这一支。
4. **暗色主题的结果 = 近黑页面墨**（对 accent 5.25），不是白（对 accent 3.33，不过 AA）。这是本 spec 最需要用户拍板的一条（见 Q1）。
5. **不加 `Text::on_accent()` 便捷构造**：`.color(t.on_accent())` 已经够短，API 面越小越好（见 Q2）。
6. **不改 `Text::new` 默认黑、不改 `Button` 的默认配色**：默认值一动，所有既有产品界面跟着变，不在本 delta 内。
7. **只改 showcase 一个使用点**：交互状态卡片改用 `t.on_accent()`，其余展示卡里手写的 `Color::WHITE` 一并换掉（同一文件，顺带收敛演示口径）。

## Objective

给「accent 底上的前景色」一个**由对比度解出来的主题 token**，替代产品逐处手写的 `Color::WHITE` / `Color::BLACK`。

**用户**：danqing 框架的使用者（showcase、围炉等）；最终用户看到的主按钮文字与底色始终协调、且过 WCAG AA。
**成功观**：写 `Text::new("保存").color(t.on_accent())` 即得到正确前景色；内置三主题（浅 / 暗 / 场景）的 accent 按钮文字对 accent 背景对比度全部 ≥ 4.5。

## Current Behavior

- `Theme` 没有「accent 上的前景色」token；`accent()` 只保证对**页面底**的对比度（回归锁 `dark_theme_accent_vs_background_contrast`）。
- `Text::new` 默认 `Color::BLACK`；`Button::themed(t, Text::new("正常"))` 于是在深玉色底上得到黑字 —— 用户 2026-12-08 实机报修即此。
- showcase 里每处 accent 按钮都手写 `.color(Color::WHITE)`（counter / anim / job / audio 等卡片各写各的），新卡片漏写就退回黑字。

## New Behavior

### 1. `Theme::on_accent()`（`src/theme.rs`）

```rust
/// accent 底上的前景色（文字 / 图标）。
///
/// 白优先：白对 accent 过 WCAG AA 4.5 时用白；否则退回页面底色当墨水
/// （深色主题亮玉色、场景主题橙等亮 accent 走后者）。
fn on_accent(&self) -> Color {
    let accent = self.accent();
    if contrast_ratio(Color::WHITE, accent) >= 4.5 {
        Color::WHITE
    } else {
        self.background()
    }
}
```

- 默认实现足够，内置 `LightTheme` / `DarkTheme` / `SceneTheme` **不覆盖**。
- 返回值不透明（`a == 1.0`）：`accent()` 本身不透明，前景不引入额外透明度语义。
- `contrast_ratio` 已存在且忽略 alpha，直接用。

### 2. showcase（`examples/showcase.rs`）

- `interaction_states_card` 的 `label` 闭包：`.color(Color::WHITE)` → `.color(t.on_accent())`。
- 同文件其余 accent 按钮标签（`counter_row` / `anim_card` / `job_card` / `audio_card` / `drag_drop_card` / 图片打开按钮等）凡手写 `Color::WHITE` 且压在 accent 上的，统一换成 `t.on_accent()`。
- 非 accent 面上的白字（如浮层上的白字、纯装饰白）**不动**。

### 3. 不变量

- 既有 `accent()` 取值与所有主题 token **零改动**；既有对比度回归锁不受影响。
- 产品侧现有 `.color(Color::WHITE)` 代码照常编译、照常工作（这只是新增默认方法）。
- `Theme` trait 新增方法带默认实现 → 所有既有自定义主题实现不破。

## Commands

```bash
cargo fmt
cargo clippy -- -D warnings
cargo test --lib --tests
cargo run --example danqing-showcase
```

## Project Structure

```
src/theme.rs            # Theme::on_accent 默认实现 + 回归锁
examples/showcase.rs    # accent 按钮标签改用 on_accent()
```

## Code Style

- `Theme` trait 新增方法必须有中文文档注释，说明「白优先 / 退页面墨」的判据。
- 阈值 4.5 就写 `4.5` 并注 WCAG AA；不新造全局常量（现有代码库同款写法）。
- 测试命名沿用现有回归锁风格，见下。

## Testing Strategy

`src/theme.rs` 单元测试：

- `on_accent_is_white_when_white_clears_aa`：浅色主题 → 结果等于 `Color::WHITE`。
- `on_accent_clears_wcag_aa_for_builtin_themes`：`LightTheme` / `DarkTheme` / 两个场景主题样例（`theme.rs` 现有测试里的调色板样例）逐主题断言 `contrast_ratio(on_accent, accent) >= 4.5`。
- `on_accent_falls_back_to_page_ink_on_bright_accent`：暗色主题（白对 accent 3.33）→ 结果等于 `background()`。
- `on_accent_is_opaque`：alpha == 1.0。
- 自定义主题（测试内 `impl Theme`）用亮色 accent 时走墨水分支，验证默认实现可被外部主题继承。

人工验证：
- showcase「交互状态」卡片：正常按钮白字玉底；调 `DarkTheme` 的示例（如现有暗色演示入口）确认亮玉底上是深墨字，观感可接受。

## Success Criteria（可测）

1. `Theme::on_accent()` 存在且带默认实现；内置三主题不覆盖即得正确值。
2. 浅色主题 `on_accent() == Color::WHITE`；且对 accent 对比度 ≥ 4.5。
3. 暗色 / 场景主题的 `on_accent()` 对各自 accent 对比度 ≥ 4.5（亮 accent 自动退墨水）。
4. showcase 交互状态卡片不再出现手写 `Color::WHITE` 作 accent 前景；实机观感与用户报修前一致或更好。
5. 全部既有测试不破；`cargo fmt --check` + `cargo clippy -- -D warnings` + `cargo test --lib --tests` 全绿。
6. 未改 `Text::new` 默认色、未改 `Button` 默认配色、未改任何产品仓库。

## Boundaries

- **Always**：
  - token 带默认实现，外部主题零成本继承；
  - 对比度判据写进测试（不是注释承诺）；
  - showcase 用 token，不再逐处手写取色。
- **Ask first**：
  - 改任何主题的 `accent()` / `background()` 取值；
  - 给 `on_accent` 加 per-theme 覆盖（如暗色钉死白字、接受 3.33）；
  - 把 `Text::new` 默认色从黑改掉；
  - 让 `Button` 自动替子组件改色（当前架构下子组件是不透明 `Node`，做不到）。
- **Never**：
  - 在 token 里写死具体色值（必须由 `accent()` / `background()` 推导）；
  - 引入新依赖或新配色常量表；
  - 产品逐处手写白字继续新增。

## Out of Scope（Deferred）

- `Button::icon(...)` / icon+文字按钮本体（`button` 模块）。
- 自动反白图标（`Icon` 组件要不要吃 `on_accent`）—— `Icon.color()` 调用方已可传 token，不另做。
- `on_surface` / `on_danger` / `on_warning` 等其余「X 底上前景」token 族 —— 等第二个真实需求出现再抽。
- 暗色主题 accent 取值本身的重校准（若 Q1 裁决「暗色也要白字」，才需要把 accent 压暗到能让白字过 AA）。
- 围炉产品侧换用 token（后续 delta，不在本 initiative）。

## Open Questions

- **Q1 暗色主题要不要白字**：按本 spec 推导，暗色主题亮玉 accent 上是**近黑墨字**（5.25，过 AA）；若坚持白字观感，白对 accent 只有 3.33（不过 AA），得二选一：① 接受墨字（推荐，对比度优先）；② 压暗暗色 accent 直到白字过 4.5；③ 暗色主题覆盖 `on_accent = WHITE` 并接受 3.33。
- **Q2 要不要 `Text::on_accent(theme)` 便捷构造**：推荐不加（`.color(t.on_accent())` 已够短，少一个 API）。
- **Q3 showcase 换色范围**：只换交互状态卡片，还是同文件全部 accent 按钮标签一并收敛（推荐后者）？
