# Implementation Plan: accent 前景色 token（on_accent）

Source spec: `docs/specs/SPEC-accent-foreground-2026-12-08.md`

## Overview

给 `Theme` 增加带默认实现的 `on_accent()`：白对 accent 过 WCAG AA 4.5 时用白，否则退回页面底色当墨水。showcase 所有压在 accent 上的按钮标签改用该 token，替代逐处手写的 `Color::WHITE`。

## Architecture Decisions

- **默认实现放 trait 内**（带方法体）：内置三主题零改动继承，外部自定义主题自动获得；无需改 `LightTheme` / `DarkTheme` / `SceneTheme`。
- **判据 = 白优先 + AA 门槛**：语义简单（"白能用就用白"），结果由 `contrast_ratio` 解出来；不引入新常量表。
- **只换 showcase 的 accent 前景**：`RectBatch` 的白描边、焦点环等非文字用途不动；产品仓库不动。

## Task List

### Phase 1: token

- [ ] T0 基线：`git status` 确认只有本 spec 范围内改动（`examples/showcase.rs` 在途白字修复）；三件套基线绿
- [ ] T1 `Theme::on_accent()` 默认实现 + 4 个回归测试（RED → GREEN）

### Checkpoint: token

- [ ] `cargo test --lib theme` 绿
- [ ] `cargo clippy -- -D warnings` 绿

### Phase 2: 消费与收口

- [ ] T2 showcase 全部 accent 按钮标签改用 `t.on_accent()`；实机截图
- [ ] T3 三件套 + review + spec/todo 回填

### Checkpoint: Complete

- [ ] 浅 / 暗 / 场景主题 `on_accent` 对 accent ≥ 4.5
- [ ] showcase 无 accent 前景手写白字
- [ ] 交付说明（未 push，提交待用户指示）

## Risks and Mitigations

| Risk | Impact | Mitigation |
|---|---|---|
| 暗色主题结果从用户预期的白字变近黑墨字 | 中 | 已在 spec Q1 说明并获默认采用；实机截图确认观感 |
| showcase 里某处白字其实不在 accent 上（如浮层、白描边） | 低 | 逐一按调用点分类，只换 Text 前景的 12 处 |
| 自定义主题 `background()` 带 alpha | 低 | 现有三主题背景均不透明；token 文档注明「页面底色当墨水」，alpha 主题需自行覆盖 |

## Open Questions

- Q1–Q3 已按推荐裁决（对比度优先 / 不加 `Text::on_accent` / showcase 全量收敛）；用户 `go` 视为采纳。
