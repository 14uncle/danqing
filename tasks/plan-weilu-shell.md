# Implementation Plan：围炉（Weilu）所需的框架肌肉（Text 换行 / Scrollable 跟随 / LogoKind::Weilu）

Source spec: `../danqing-weilu/SPEC-ui-theme-2026-12-03.md` §W-TEXT / §W-SHELL
产品侧计划：`../danqing-weilu/tasks/plan-ui-theme.md`

## Overview

围炉 v1.0 的 UI 修整需要三块框架能力：单行 `Text` 补自动换行、`Scrollable` 补「跟随底部」、`TitleBar` 补围炉 logo 变体。三件都是**增量 API，默认不改变既有行为**，改动集中在三个文件与 showcase。

## Architecture Decisions

1. **`Text` 扩展而非新控件**：`break_lines`（`src/text/line_layout.rs`）已是成熟实现且被 `TextArea` 使用；给 `Text` 加 `.wrap()` 复用同一口径，避免第二套断行。
2. **跟随底部用 revision 绑定**：与 `bind_theme`/`bind_visible` 同构，状态驱动、无命令式 setter；只在 revision 变化时吸附，不干扰用户手动滚动。
3. **Logo 程序化绘制**：沿用家族成法（`LogoKind` 变体 + `logo_frame_color`/`logo_fill_color`/`logo_dot_color` 三色 token），不引入图片资源。
4. **兼容性**：三件都默认关闭/无行为，既有测试零改动应全绿。

## Task List

- [ ] F1 `Text::wrap()`
- [ ] F2 `Scrollable::bind_follow_bottom(revision)`
- [ ] F3 `LogoKind::Weilu`
- [ ] F4 showcase 覆盖 + 文档注释

## Checkpoint

- [ ] `cargo fmt --check`、`cargo clippy --all-targets -- -D warnings`、`cargo test --lib --tests` 全绿
- [ ] 既有产品（log/plainsight 等）不因 API 变更需要改动
- [ ] 提交后**等用户 push**；push 前不得让产品仓换钉

## Task Details

### F1 Text::wrap()

- **Files:** `src/widget/base/text.rs`、`examples/showcase.rs`
- **Acceptance:**
  - 不调用 `.wrap()` 时行为与现在完全一致；
  - `.wrap()` 时宽度 = 约束 `max_width`，用 `text::break_lines` 断行，高度 = 行数 × 行高；
  - 内容中的 `\n` 产生新行；空内容 = 一行高度；
  - `paint` 逐行绘制，颜色仍受 `color`/`bind_color` 控制。
- **Tests:** 中文断行、长英文断行、显式换行、高度、默认关（原有 `text` 测试不改应全绿）。
- **Verify:** `cargo test --lib widget::base::text`
- **Scope:** S

### F2 Scrollable::bind_follow_bottom(revision)

- **Files:** `src/widget/view/scrollable.rs`
- **Acceptance:**
  - `fn bind_follow_bottom<S: 'static>(f: impl Fn(&S) -> u64 + 'static)`；
  - 每帧 `sync`：revision 与上次不同 → 偏移吸到底部（`max(0, child - viewport)`）；
  - revision 不变时保留用户滚动位置；内容不足一屏时偏移为 0；
  - 未绑定时行为不变。
- **Tests:** 构造已知内容/视口，revision 变化前后偏移断言；越界钳制。
- **Verify:** `cargo test --lib widget::view::scrollable`
- **Scope:** S

### F3 LogoKind::Weilu

- **Files:** `src/widget/title_bar.rs`
- **Acceptance:**
  - `LogoKind` 新增 `Weilu` 变体（中文文档：玉色圆角框 + 玻璃白内填 + 三块围坐玉件 + 中心朱砂火点）；
  - `paint` 分支按三种主题色绘制；`logo_variant()` 可返回；
  - 既有六个变体绘制测试不回归。
- **Tests:** 新增 `logo_kind_weilu_*`：矩形数量、三块围坐件位置对称、朱砂点唯一且居中、填充色取自 `logo_fill_color`。
- **Verify:** `cargo test --lib widget::title_bar`
- **Scope:** S

### F4 showcase 覆盖

- **Files:** `examples/showcase.rs`
- **Acceptance:** `.wrap()` 文本示例与 `LogoKind::Weilu` 标题栏示例可见；其余示例不回归。
- **Verify:** `cargo run --example danqing-showcase`（人工目视）

## Risks and Mitigations

| Risk | Impact | Mitigation |
|---|---|---|
| `wrap` 高度与 `Scrollable` 测量冲突 | Med | F1 先单独测高度；F2 用固定内容测偏移 |
| logo 变体绘制在 24px 下糊成一团 | Med | 三块玉件尺寸按 `logo_size` 比例（×0.2），测试锁位置；实机看 100%/150% 缩放 |
| 改动意外影响既有产品 | High | 默认关 + 既有测试零修改全绿；产品仓 lock 未换钉前不受影响 |

## Open Questions

- `.wrap()` 是否永远吃满 `constraints.max_width`（推荐），还是允许 `wrap_lines(max_width)` 固定列宽？建议前者，后者等第三场景再抽象。
