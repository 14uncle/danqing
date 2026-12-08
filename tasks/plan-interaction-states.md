# 实施计划：交互状态（禁用 / 加载）V1

Source spec: `docs/specs/SPEC-interaction-states-2026-12-08.md`
能力地图：`docs/specs/capability-map.md` → module `interaction-states`
状态：**待用户批准**（批准前不编码）

## Overview

给 `Button` / `IconButton` 加 disabled + loading，给 `Tabs` 加禁用页签；共享 `widget/state.rs` 的禁用色 / 遮罩 / 加载脉冲辅助。blocked 控件不产消息、不进焦点链；loading 布局稳定并显示脉冲 `IconKind::Loading`。

## 架构决策

- **共享辅助先落地**：`state.rs` 只放语义常量 + 纯函数，按钮 / 页签只接线，不各写禁用色与脉冲。
- **loading 复用图标后端**：`IconKind::Loading` 掩码经 `TextBatch::push_icon` 绘制，alpha 脉冲由 `ctx.elapsed` 驱动；不新增动画系统。
- **布局不为 loading 让路**：仍测原内容，只换绘制内容 → 宽度稳定。
- **blocked 语义统一**：`disabled || loading` → 不产消息、`focusable() == false`、清 hover/pressed/focused；两态同时为真时 disabled 胜出。
- **颜色走 Theme / state 常量**：`Button` 遮罩取 `theme.background()` @0.55；`IconButton`/`Tabs` 前景乘 0.45。
- **Tabs 禁用用 `u64` mask**：最多 64 页签，绑定无分配。

## 依赖图

```
T0 干净基线（theme.rs 并发改动）
    ↓
T1 state.rs 共享辅助 + 模块接线
    ├── T2 Button disabled/loading
    ├── T3 IconButton disabled/loading
    └── T4 Tabs 禁用页签
            ↓
T5 showcase「交互状态」卡片
    ↓
T6 三件套 + review + 回填
```

**并行机会**：T2 / T3 / T4 互不依赖，但同仓串行执行；T1 是共同前置。

## Task List

### Phase 0：基线

- [ ] T0 干净基线：`src/theme.rs` 有另一会话的未提交 `surface_code` 改动；先由用户提交或 stash；跑三件套记录基线。

### Phase 1：共享辅助

- [ ] T1 `src/widget/state.rs`：`DISABLED_ALPHA` / `DISABLED_SCRIM_ALPHA` / `LOADING_PERIOD` / `LOADING_MIN_ALPHA`、`disabled_color`、`loading_alpha`、`paint_loading`；`widget/mod.rs` 声明模块；`base/mod.rs` 导出 `MASK_SIZE`。

### Checkpoint A（辅助）

- [ ] `loading_alpha` 范围/周期、`disabled_color`、`paint_loading` 单测绿
- [ ] `cargo test --lib widget::state` + clippy 绿

### Phase 2：控件接线

- [ ] T2 `Button`：字段/绑定/builders、sync/animate/paint/event/focusable
- [ ] T3 `IconButton`：同上
- [ ] T4 `Tabs`：`disabled_mask` + binding、`TabColors.disabled`、点击/悬停拦截

### Checkpoint B（控件）

- [ ] 三控件单测全绿：拦截输入、跳焦点、loading 宽度稳定、禁用/加载绘制
- [ ] `cargo test --lib widget::base` + `widget::view::tabs` 绿

### Phase 3：展示与收口

- [ ] T5 showcase「交互状态」卡片：正常 / disabled / loading 的 Button、IconButton；Tabs 禁用页签
- [ ] T6 三件套 + `/agent-skills:code-review-and-quality` + code-simplify + spec 回填

### Checkpoint C（完成）

- [ ] spec 成功判据 8 条逐条有归属
- [ ] showcase 实机看四种状态
- [ ] 用户验收

## Risks and Mitigations

| 风险 | 影响 | 缓解 |
|---|---|---|
| `theme.rs` 并发未提交改动 | 高 | T0 先提交/stash；本线只 stage 自己文件 |
| `Button` 通用子组件无法单独改色，禁用遮罩可能洗白 | 中 | 遮罩用页面背景 @0.55；showcase 实机看；必要时产品用 `.disabled_scrim` 覆盖 |
| loading 脉冲在 Adaptive 模式降帧 | 低 | v1 接受；OnDemand 每帧 request_redraw 已够 |
| Tabs 超过 64 页签 mask 溢出 | 低 | 文档注明上限；超出忽略 |
| 状态切换时焦点残留 | 中 | `focusable()==false` 让 FocusManager 丢焦；单测覆盖持焦切 disabled |

## Open Questions

- 无（spec Q1–Q4 已随 2026-12-08「go」按推荐值批准）。
