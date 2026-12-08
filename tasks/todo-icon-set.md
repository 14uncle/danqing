# TODO：矢量图标集与 Icon 组件（V1）

Source spec: `docs/specs/SPEC-icon-set.md` · Plan: `tasks/plan-icon-set.md`
能力地图：`docs/specs/capability-map.md` → module `icon-set`
状态：**待用户批准**（批准前不编码）

---

### T0 基线验证

**Description：** 在**当前工作区**（含未提交改动：`icon.rs` 线径微调、markdown/scrollable 等在途改动）跑一遍三件套，记录既有失败/警告，作为本线起点。不改任何代码。

**Acceptance：**
- [x] `cargo test --lib --tests` 结果记录（通过/失败清单）——852 lib 通过 + 8/14/5/3/1/6/12/9 各集成套件全绿
- [x] `cargo clippy -- -D warnings` 结果记录——零警告
- [x] 明确标注哪些失败/警告属于既有在途工作，非本线引入——基线干净，无既有失败

**状态：** ✅ 完成（2026-12-08）
**Verification：** 上述两条命令原样执行
**Dependencies：** 无
**Files：** 无（只读）
**Scope：** XS

---

### T1 Theme::icon_size 默认 token

**Description：** 在 `Theme` trait 增加 `fn icon_size(&self) -> f32 { 16.0 }`，带默认实现，现有 `LightTheme` / `DarkTheme` / 自定义主题零改动即可编译。位置靠近 `control_height`。

**Acceptance：**
- [x] `Theme::icon_size()` 默认返回 16.0
- [x] `LightTheme` / `DarkTheme` 不写 override 也能取到 16.0
- [x] 现有自定义 Theme 实现未因新增方法而编译失败

**状态：** ✅ 完成（2026-12-08；`light_theme_icon_size_is_16` + `dark_theme_icon_size_matches_light_theme` 两测）
**Verification：** `cargo test --lib` + `cargo clippy -- -D warnings`
**Dependencies：** T0
**Files：** `src/theme.rs`、`tests/design_system.rs`（如已有 token 断言）
**Scope：** S

---

### T2 Icon 叶子组件

**Description：** 在 `src/widget/base/icon.rs` 增加 `Icon` 组件：`new` / `themed` / `size` / `color` / `bind_color` / `bind_kind`；实现 `Widget` 的 `layout`（`constraints.constrain(Size::new(size,size))`）、`paint`（区域内居中 `paint_icon`）、`event`（Ignored）、`hit_area`（None）。经 `base/mod.rs`、`widget/mod.rs`、`lib.rs` 导出。**不新增文件**，与 `IconKind` 同文件。

**Acceptance：**
- [x] loose 约束下 layout 精确返回 `size × size`
- [x] tight 约束下被夹取、不溢出
- [x] `themed` 取 `theme.icon_size()` 与 `theme.text_secondary()`
- [x] `bind_color` / `bind_kind` 在 `sync` 后生效
- [x] 能与 `Row` + `Text` 并排，尺寸与间距符合预期（单测覆盖）
- [x] `use danqing::widget::{Icon, IconKind}` 可用（与 Button 同层导出）

**状态：** ✅ 完成（2026-12-08；7 个单测：布局 2 + 主题 1 + 绑定 2 + 绘制 1 + 组合 1）
**Verification：** `cargo test --lib icon`
**Dependencies：** T1
**Files：** `src/widget/base/icon.rs`、`src/widget/base/mod.rs`、`src/widget/mod.rs`
**Scope：** M

---

### T3 IconKind::ALL + 遍历式测试骨架

**Description：** 增加 `IconKind::ALL: [IconKind; N]`，先覆盖当前全部变体（7 种）；把 `icon_button.rs` 的「每种图标都画得出」测试改为遍历 `ALL`；在 `icon.rs` 测试模块建立可复用的「画出 / 不越界 / 颜色不串」断言 helper，供后续任务直接复用。本任务不新增图标。

**Acceptance：**
- [x] `IconKind::ALL` 覆盖当前每个变体，无重复
- [x] 测试遍历 `ALL`：每种至少画出一个图元
- [x] 测试遍历 `ALL` × 尺寸 {12,16,24,32}：所有图元落在方形内（容差 0.75px）
- [x] 所有图元颜色等于传入颜色（线性空间比较）
- [x] `icon_button.rs` 不再手写 7 项清单

**状态：** ✅ 完成（2026-12-08；`all_kinds_are_unique` + 遍历式画得出/越界/颜色 + 0 尺寸四测）
**Verification：** `cargo test --lib icon`
**Dependencies：** T2
**Files：** `src/widget/base/icon.rs`、`src/widget/base/icon_button.rs`
**Scope：** S

---

## Checkpoint A（地基）

- [ ] `cargo test --lib` 全绿
- [ ] `cargo clippy -- -D warnings` 零警告
- [ ] `Row(Icon + Text)` 并排布局有单测
- [ ] 用户确认任务拆分后进入 Phase 2

---

### T4 既有 7 种视觉复核与优化

**Description：** 逐一复核 `Copy` / `Retry` / `More` / `Send` / `Stop` / `Edit` / `Check` 在 12/16/24/32px 下的观感；语义与 API 不变，几何按需优化（线径、比例、圆角、图形辨识度）。以本任务定下后续 18 种新图标的线径/圆角基线；记录改了哪些、为什么。

**Acceptance：**
- [x] 7 种全部复核并记录结论：Retry 调整（缺口圆弧 + 外侧箭头）、Copy 调整（拉开两页偏移）、More/Send/Stop/Edit/Check 保留
- [x] 调整项语义不变，12/16/24/32 几何测试全过
- [x] 未调整项与目标线径基线一致
- [x] 改动不破坏 `IconButton` / `Markdown` 既有用法（全量测试绿）
- [ ] 用户看 showcase 确认观感不低于当前版本（待 T8 图标集卡片）

**状态：** ⏳ 代码完成（2026-12-08），视觉确认待 T8 后
**Verification：** `cargo test --lib icon` + `cargo run --example danqing-showcase`（人工看）
**Dependencies：** T3
**Files：** `src/widget/base/icon.rs`
**Scope：** M

---

### T5 箭头/动作组 8 种

**Description：** 新增 `Search`、`Plus`、`Close`、`ArrowLeft`、`ArrowRight`、`ArrowUp`、`ArrowDown`、`ChevronDown`：enum 变体 + `paint_icon` 分支 + `ALL` 补齐。沿用 T4 定下的线径/圆角基线；图形外缘控制在 0.46s 内。

**Acceptance：**
- [x] 8 种全部进 enum、`paint_icon`、`ALL`
- [x] 每种在 12/16/24/32px 画得出、不越界、颜色不串
- [x] `ArrowLeft/Right/Up/Down` 方向语义正确（俯视可辨）

**状态：** ✅ 完成（2026-12-08；`arrow_action_group_is_in_all_and_paints` + 遍历式几何/颜色测试）
**Verification：** `cargo test --lib icon`
**Dependencies：** T4
**Files：** `src/widget/base/icon.rs`
**Scope：** M

---

### T6 对象组 6 种

**Description：** 新增 `Folder`、`File`、`Settings`、`Calendar`、`Trash`、`Link`：enum + `paint_icon` + `ALL`。`Settings` 用滑杆范式（三条横线 + 错位旋钮），不画齿轮；`Link` 用两个斜向交叠的圆角环 + 连接杆。

**Acceptance：**
- [x] 6 种全部进 enum、`paint_icon`、`ALL`
- [x] 每种在 12/16/24/32px 画得出、不越界、颜色不串
- [x] `Settings` / `Calendar` / `Trash` 在 12px 下仍可辨语义（几何复核；最终观感随 showcase 验收）

**状态：** ✅ 完成（2026-12-08；`object_group_is_in_all_and_paints` + 遍历式几何/颜色测试）
**Verification：** `cargo test --lib icon`
**Dependencies：** T4（与 T5 可并行概念上，但同文件，串行执行）
**Files：** `src/widget/base/icon.rs`
**Scope：** M

---

### T7 状态/通信组 4 种

**Description：** 新增 `Warning`、`Info`、`Chat`、`List`：enum + `paint_icon` + `ALL`。

**Acceptance：**
- [x] 4 种全部进 enum、`paint_icon`、`ALL`
- [x] 每种在 12/16/24/32px 画得出、不越界、颜色不串
- [x] `Warning` 三角描边闭合、感叹号不触边

**状态：** ✅ 完成（2026-12-08；`status_communication_group_is_in_all_and_paints` + 遍历式几何/颜色测试）
**Verification：** `cargo test --lib icon`
**Dependencies：** T4
**Files：** `src/widget/base/icon.rs`
**Scope：** S

---

## Checkpoint B（变体）

- [ ] 25 种 × {12,16,24,32} 全部「画得出 + 不越界 + 颜色不串」
- [ ] `IconKind::ALL` 无重复、无遗漏
- [ ] 既有 7 种与新 18 种线径/圆角风格统一（showcase 实机确认）
- [ ] `cargo test --lib` 全绿

---

### T8 showcase 图标集演示卡 + 计数锁

**Description：** 在 `examples/showcase.rs` 新增「图标集」卡片：25 种按 16px 与 24px 两行铺开，附一个 `Row(Icon + Text)` 的按钮样例；在 `icon.rs` 加 `ALL.len() == 25` 的计数锁测试。

**Acceptance：**
- [x] showcase 能显示 25 种图标，12/16/24px 观感可查（12/16 各一行，24 两行）
- [x] `ALL.len() == 25` 测试存在且通过
- [x] 演示卡不破坏既有 showcase 卡片（构建 + PrintWindow 实机截图确认）

**状态：** ✅ 完成（2026-12-08；屏幕复核发现 Edit 16px 退化成斜杠，已同步加粗笔身/笔尖/笔尾）
**Verification：** `cargo test --lib` + `cargo run --example danqing-showcase`（人工看）
**Dependencies：** T5、T6、T7
**Files：** `examples/showcase.rs`、`src/widget/base/icon.rs`
**Scope：** S

---

### T9 三件套 + review 收口

**Description：** 跑 `cargo fmt` + `cargo clippy -- -D warnings` + `cargo test --lib --tests`；按农场纪律执行 `/agent-skills:code-review-and-quality`，随后 code-simplify；把 spec 成功判据 8 条逐条对应到测试或人工项。

**Acceptance：**
- [x] 三件套全绿（`cargo fmt --check` / `cargo clippy -- -D warnings` / `cargo test --lib --tests`：874 lib + 各集成套件全过）
- [x] code-review 通过：补 `Calendar` 极窄宽度守卫 + `Icon` 放大区域居中测试；无未决 Critical / Required
- [x] spec 成功判据 8 条逐条有归属（下表）
- [ ] 用户人工验收（已用 PrintWindow 截图逐像素复核；用户最终确认待回复）

**状态：** ✅ 机器侧完成（2026-12-08），待用户视觉确认

**成功判据 → 归属：**

| # | 判据 | 归属 |
|---|---|---|
| 1 | `IconKind::ALL` 恰好 25 项 | `all_kinds_count_is_25` + 三个分组 `*_is_in_all_and_paints` |
| 2 | 25 种 × 12/16/24/32 画得出、不越界、颜色不串 | `every_kind_paints_within_bounds_at_every_size` / `every_kind_paints_with_the_given_color` / `zero_size_paints_nothing` |
| 3 | `Icon` 能进 `Row` 与 `Text` 并排 | `composes_with_text_in_a_row` + `paint_centers_icon_in_a_larger_area` |
| 4 | `Icon::themed` 用 `icon_size` / `text_secondary` | `themed_uses_icon_size_and_secondary_color` + `theme::tests::*icon_size*` |
| 5 | 零新增依赖 / 资源 / 字体 | Cargo.toml 未改；仅改 `src/` 与 `examples/` |
| 6 | showcase 有图标集演示卡 | `examples/showcase.rs` + PrintWindow 实机截图（`target/tmp/showcase-icons2.png`） |
| 7 | 既有 7 种复核，必要项已优化 | T4：Retry 缺口圆弧、Copy 拉开两页、Edit 加粗；截图复核 |
| 8 | 三件套全绿 | 本次 T9 收口命令 |

**Review 备注（FYI）：**
- 评审基于 `ecba98e`；工作区仍有另一会话的未提交改动（`app.rs` / `markdown.rs` / `box_.rs` / `scrollable.rs` / `handler.rs`），全量测试证据包含这些改动；图标专项测试只涉及 `icon.rs` / `theme.rs`，不受影响。合并前建议先提交或 stash 那批改动。
- 首次全量跑曾出现一次 101，随后连续两次同命令全绿；疑为剪贴板类测试受系统状态影响，未复现。
- `icon.rs` 收口约 1000 行；若图标集继续扩张，再评估拆 `icon/paint.rs`（当前 spec 明确「新增 kind 只改一处」，暂不拆）。

**Verification：** 上述命令 + review
**Dependencies：** T8
**Files：** `src/widget/base/icon.rs`、`src/widget/mod.rs`、`tasks/todo-icon-set.md`
**Scope：** S

---

## 风险备注

1. 当前工作区有未提交改动，T0 基线可能不绿；先记录，不顺手修无关项。
2. T4–T7 同改 `src/widget/base/icon.rs`，串行执行。
3. 所有新图标必须同时进 `IconKind::ALL`，否则 T3 的遍历测试立刻红。
4. 改既有 7 种观感会影响围炉等已用产品；语义/API 不变，showcase 与用户确认兜底。
