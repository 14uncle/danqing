# Implementation Plan：围炉设置页框架肌肉（Tabs 纵向模式 / 密码框 / 眼睛图标）

Source spec: `../danqing-weilu/SPEC-settings-vtabs-2026-12-05.md`（2026-12-05 用户批准）§「框架侧改动要点」
产品侧计划：`../danqing-weilu/tasks/plan-settings-vtabs.md`（P0 起，必须先执行本 plan 的 F1–F3 并 push）

## Overview

给 danqing 补三块互不依赖的肌肉：① `Tabs` 纵向方向；② `TextInput` 密文掩码；③ `IconInput` 眼睛图标形态。
全部**只增不改**——横向 `Tabs`（标题栏页签）、明文 `TextInput`、放大镜 `IconInput`（LogLens 搜索框在用）像素零变化。
产品侧消费方式：纵向页签条（bar-only）+ `MultiPanel`，API key 框 = 掩码 `TextInput` + 眼睛 `IconInput`。

## Architecture Decisions

1. **纵向是 `Tabs` 的方向属性，不是新组件**（spec 已裁）：`.vertical()` builder，默认横向；指示线从底边横线旋转为选中项左侧竖线，颜色/粗细同 token。
2. **纯页签条（children 空）纵向形态必须按 labels 判界**——ui-theme 实录的 `clamp_active` 坑（children 空被钳回 0，danqing#2707ddb 修过横向），纵向不得复发。
3. **掩码是显示层替换**：内部值/编辑/光标/选区/`on_change`/`value()` 全部按原文走，仅渲染把字符换成 ●；掩码态经每帧绑定通道决定（视图树只建一次，构建期值只作首帧兜底）。
4. **眼睛是 `IconInput` 的图标形态 + 两态**：放大镜仍是默认；睁/闭两态由每帧绑定通道决定（应用状态持有 `key_reveal`），点击产出消息机制不变。

## Task List

### F1 `Tabs` 纵向模式
- [ ] `.vertical()`：条目纵向堆叠、命中按纵向累计、指示线左置；`hover_highlight` 纵向生效
- [ ] bar-only 纵向（children 空）选中切换不被钳回 0（labels 判界）
- [ ] 横向回归：现有测试全绿零改动

### F2 `TextInput` 密文掩码
- [ ] 掩码态显示 ●，`value()`/`on_change` 报原文，编辑/光标/选区行为不变
- [ ] 每帧绑定通道（`.bind_masked` 形制，命名实现时定）切换明/密即时生效
- [ ] 明文默认态零变化；IME composing 不崩

### F3 `IconInput` 眼睛图标形态
- [ ] 图标形态可选：放大镜默认不变，新增眼睛睁/闭两态（绑定通道取态）
- [ ] 眼睛态点击照样产出消息；放大镜既有测试零改动

### Checkpoint F
- [ ] `cargo fmt` + `cargo clippy -- -D warnings` + `cargo test --lib --tests` 全绿
- [ ] danqing 提交；**等用户 push**（未 push 前产品仓解不到新 rev）

## Risks and Mitigations

| 风险 | 影响 | 缓解 |
|---|---|---|
| 纵向几何/命中测试写歪（指示线、行高） | Med | 几何锚测试镜像横向写法；产品侧冒烟目检 |
| 掩码下光标/选区按原文宽测量导致漂移 | Med | 渲染与测量统一按掩码字符宽；composing 不崩测试 |
| IconInput 重构破坏放大镜既有用户 | Med | 默认形态零变化钉测试；LogLens lock 钉旧 rev 本就不受影响 |
| 纯页签条纵向复发 clamp_active 坑 | Med | F1 验收显式钉「children 空不被钳」 |

## Open Questions

无（API 方法命名——`.vertical()` / `.bind_masked()` 等——实现时按现有 builder 形制定，不改既有签名）。
