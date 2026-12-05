# Todo：围炉设置页框架肌肉（Tabs 纵向模式 / 密码框 / 眼睛图标）

Source spec: `../danqing-weilu/SPEC-settings-vtabs-2026-12-05.md` · Plan: `tasks/plan-weilu-settings.md`
产品侧：`../danqing-weilu/tasks/todo-settings-vtabs.md`

## Phase 1：框架肌肉

### F1 `Tabs` 纵向模式

**Description：** `Tabs` 新增方向能力 `.vertical()`：条目纵向堆叠、命中测试按纵向累计、指示线旋转到选中项左侧竖线（颜色/粗细同横向 token）；`hover_highlight` 纵向生效。横向默认态（含标题栏 `embed`）零变化。

**Acceptance：**
- [x] `.vertical()` builder 生效：条目纵向排布，行高/文字基线与横向页签同成法
- [x] 点击纵向条目切换 active，`bind`/`on_change` 语义与横向一致；bar-only（children 空）按 labels 判界，选中切换不被钳回 0
- [x] 指示线为选中项左侧竖线，粗细/颜色与横向指示线同 token
- [x] `hover_highlight` 纵向条目悬停显示高亮底
- [x] 横向回归：现有测试全绿零改动

**Verification：**
- [x] `cargo test --lib` 新增纵向几何/命中/选中测试全绿，现有横向测试零改动
- [x] `cargo fmt` + `cargo clippy -- -D warnings` 干净

**Dependencies：** 无（F1–F3 互不依赖，单人按序执行）
**Files：** `src/widget/view/tabs.rs`
**Scope：** M

### F2 `TextInput` 密文掩码

**Description：** `TextInput` 新增密文显示模式：渲染把字符换成 ●（每字符一掩码），内部值不变；输入/退格/光标/选区/粘贴/`on_change`/`value()`/`clear()`/`set_text()` 行为与明文一致。掩码态经每帧绑定通道决定（视图树只建一次，构建期值只作首帧兜底）。

**Acceptance：**
- [x] 掩码态渲染显示 ●，`value()` 返回原文
- [x] 编辑/光标/选区行为与明文一致，`on_change` 报原文
- [x] 绑定通道每帧取态，明⇄密切换即时生效
- [x] 明文默认态零变化（现有测试全绿零改动）
- [x] IME composing 态不崩（composing 文本照常进 `on_change`）

**Verification：**
- [x] `cargo test --lib` 新增掩码显示/编辑/切换测试全绿
- [x] `cargo fmt` + `cargo clippy -- -D warnings` 干净

**Dependencies：** 无
**Files：** `src/widget/form/text_input.rs`
**Scope：** S–M

### F3 `IconInput` 眼睛图标形态

**Description：** `IconInput` 图标从写死放大镜改为可选形态：放大镜默认不变；新增眼睛睁/闭两态，由每帧绑定通道决定显示哪个；图标点击产出消息机制不变。

**Acceptance：**
- [x] 默认形态（放大镜）零变化（现有几何/绘制/点击测试全绿零改动）
- [x] 眼睛形态两态（睁/闭）几何可辨，绑定通道每帧取态切换
- [x] 眼睛态点击照样产出消息（点击测试覆盖两态）

**Verification：**
- [x] `cargo test --lib` 新增眼睛两态/点击测试全绿
- [x] `cargo fmt` + `cargo clippy -- -D warnings` 干净

**Dependencies：** 无
**Files：** `src/widget/form/icon_input.rs`
**Scope：** S

## Checkpoint F

- [x] `cargo fmt` + `cargo clippy -- -D warnings` + `cargo test --lib --tests` 全绿（801 测 0 败；后续 P2 补件后 804 测 0 败）
- [x] danqing 提交；**等用户 push**（未 push 前产品仓解不到新 rev）（已 push `09dfa25..1e5bd8c`，2026-12-05 用户授权；含 P2 补件 1e5bd8c）
- [x] 产品侧 `todo-settings-vtabs.md` P0 换钉前不得开工（已按序完成 P0–P3）
