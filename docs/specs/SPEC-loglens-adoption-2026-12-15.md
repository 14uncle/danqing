# Spec: LogLens 图标补全与交互反馈（loglens-adoption） — 2026-12-15

Status: **implemented**（2026-12-15 五阶段全过：danqing-log 钉 `bb24885f`；build T0–T6 → review（变异验证 7 组全捕获）→ code-simplify；三件套绿：`cargo fmt --check` + `cargo clippy --all-targets -- -D warnings` + `cargo test` 607 passed / 3 ignored）
所属能力地图：`docs/specs/capability-map-ui-enrich-v2-2026-12-15.md` → module `loglens-adoption`
前置：`icon-library`（68 枚掩码 + 公开 `Icon`/`IconKind`）、`titlebar-caption`、`clipboard-adoption` 已落地；danqing `origin/dev` 已含 `bb24885`（icon-library + titlebar-caption + restore）。
仓库：`danqing-log`（`dev`，当前 `Cargo.lock` 钉 danqing `6c46c7e`；工作树含未提交的 theme-segmented 在途改动，见 Open Q2）。

## 0. 先说假设（不认可请直接纠正）

1. **纯 UI 表现层 + 交互反馈**：不改日志打开/过滤/搜索/合并/分析/导出/许可等业务行为与 `Msg` 语义；`view.rs` 仅把「自绘纯文字入口」换图标并补 hover/pressed/pointer 与 press→release 触发（按钮类语义，与剪贴板同口径）。
2. **图标一律走框架 `Icon`（`Icon::themed(&theme(), kind).size(..).color(..).paint(rect, rects, texts)`）或 `TextBatch::push_icon` 掩码**；不手绘图标几何、不写文本字符替代（旧 `±` 与 `⚙`/`←`/`↻` 全部退役）。
3. **反馈颜色全部派生自 `Theme` token**，不写死新颜色：
   - 新增通用两级派生底（与剪贴板 `theme.rs` 同口径）：`hover_bg = Color::rgba(text_primary.r/g/b, 0.10)`、`pressed_bg = Color::rgba(text_primary.r/g/b, 0.18)`；
   - 已有 hover 底（`surface_variant` / `accent` 填充）保留；press 在其上再压一档：`pressed = hover_fill.lerp(text_primary, 0.18)`（`Color::lerp`，浅色向深压、暗色向亮提，两主题均可辨）。
4. **按压反馈采用「按下记锚点 + 区内抬起才触发」**：适用于按钮类入口（底栏 4 入口 / 表头「列…」/ 过滤栏「字段…」/ 分析面板动作行 / 直方图可点行 / toast / 设置卡 `Link`、`SubmitInput`），拖出/离窗取消并复位；选中行/展开切换/滚动条拖拽/文本选区等既有立即手势语义保持（除展开标识按按钮处理，见 §4）。
5. **图标尺寸**：底栏 12px（与 `AUX_FONT_SIZE=12` 同高，图标与文字垂直居中）、表头「列…」/过滤栏「字段…」12px、分析面板动作行 12px、toast 关闭 12px、表格行展开标识 14px（原 16px 文本 glyph 的视觉体量近似）、间距统一 4px（分析动作行/面板内沿用 3px 或 4px，由常量单点定义，测试同源）。
6. **不改框架**：所需图标 `Settings / Download / Stop / Save / Merge / Columns / Filter / ArrowLeft / Retry / ChevronRight / ChevronDown / Close / Plus` 均已在 `IconKind` 内；`Icon`/`IconKind`/`Color::lerp`/`CursorIcon` 已公开。本轮预期 danqing 零代码改动，只更新 `Cargo.lock` 钉 `bb24885f`。
7. **人工走查由用户执行**（浅色 / 深色双主题；`cargo run` 实机）。

## Objective

按能力地图 `loglens-adoption` 过一遍 LogLens：把将就字形（底栏 `⚙ 设置`、分析面板 `← 换个字段` / `↻ 重跑`、表格行展开 `+`/`-`）换成 IconPark 掩码；给底栏 / 表头 / 过滤栏纯文字入口、Warn toast 补图标与完整反馈（hover / pressed / Press-Release / Pointer）；顺带补齐 4 个自绘行面（分析面板 / RowList / 直方图）与设置卡自绘 `Link` / `SubmitInput` 的按压态与手型。

**成功观**：LogLens 全部可点入口要么是框架自带反馈组件（`Button`/`Tabs`/`CloseButton`/`SegmentedControl`/`ContextMenu`/`EmptyState` 动作钮），要么具备可测的 hover + pressed + `CursorIcon::Pointer`；无文本字符/将就字形替代图标；既有功能测试零回退。

## 现状摸底（2026-12-15 核对，含行号）

| 面 | 缺图标 / 将就图标 | 反馈缺口 | 位置 |
|---|---|---|---|
| 底栏入口 | `合并…` `会话` `导出…` `设置` 纯文字；`⚙ 设置` 为 Unicode 字符 | hover 仅文字变色，无 hover 底；无 pressed；无手型；按下即发消息看不到按压态 | `src/view.rs:2750-2861`（paint）、`2912-2920`（hover）、`3106-3129`（press）、`3504-3510`（cursor） |
| 表头 `列…` | 纯文字 | hover 仅文字换 accent；无 hover 底 / pressed / 手型；按下即发 `OpenColMenu` | `view.rs:2053-2072`、`2922-2928`、`3188-3190` |
| 过滤栏 `字段…` | 纯文字 | hover 仅文字换 accent；无 hover 底 / pressed / 手型；按下即发 `OpenPicker`；`Bar` 无 `cursor_icon` | `view.rs:3949-4009`、`4042-4060` |
| 表格展开标识 | ASCII `+` / `-` 文本字形（`GLYPH_COLLAPSED`/`GLYPH_EXPANDED`，因字体子集没有几何形） | hover 换 accent 已有；无 pressed / 手型；按下即发 `ToggleExpand` | `view.rs:60-74, 2536-2558, 3242-3261` |
| 分析面板 | 结果态动作行 `← 换个字段` / `↻ 重跑` 纯文字 + Unicode 箭头/刷新字符 | 结果动作行仅 hover 文字换 accent（无底）；选择器字段行 hover 有 accent 底但无 pressed；无手型；已有 `pressed` 锚点但无按压视觉；`CursorLeft` 不清 pressed | `src/analysis_panel.rs:229-238, 321-385, 543-613` |
| RowList（弹层行列表） | — | 已有 hover 底 + release-inside，但 `pressed` 只有锚点无按压视觉；无手型 | `src/pick_list.rs:217-341` |
| 级别直方图 | —（「清除筛选」纯文字为 2026-09-14 用户裁定，不加前缀图标） | 可点行 hover 仅文字换 accent；无 pressed 视觉；无手型；按下即触发 | `src/histogram.rs:326-505` |
| Warn toast | 无关闭 affordance（可点消但看不出可点） | 无 hover / pressed / 手型；按下即 `DismissNotice` | `src/toast.rs:123-186` |
| 设置卡自绘控件 | — | `SubmitInput`（4 个提交钮：过滤/保存当前/设偏移/设时区）仅 hover 换色，按下即提交，无 pressed / 手型；`Link`（问题反馈 / 版本行动作）仅 hover 底，按下即触发，无 pressed / 手型 | `src/settings.rs:840-986`、`1602-1717` |
| 设置卡框架控件 | 已完成（icon-adoption：8 钮 + 4 页签图标） | `Button`/`Tabs`/`CloseButton`/`SegmentedControl` 自带四态反馈 | `settings.rs:246-570, 660-697` |

## New Behavior

### 1. 底栏入口（`src/view.rs`）

- 标签与图标（图标 12px + 4px 间距 + 文字，图标与文字同色，垂直居中于状态行）：
  - `合并…` → `IconKind::Merge`；
  - `会话` → `IconKind::Save`（与空态「暂无会话」图标同义）；
  - `导出…` → `IconKind::Download`；作业态标签 `取消导出 N%` → `IconKind::Stop`（动态，新增 `export_running: bool` sync 字段读 `app.export_job.is_running()`）；
  - 设置入口 `⚙ 设置` → `IconKind::Settings` + 「设置」；更新角标锚点仍取「文字右缘」（`settings_x + settings_w` 改为含图标+间距的文字右缘，角标位置不变）。
- 命中矩形按总内容宽（icon 12 + gap 4 + text_w）加原有左右 4px 内垫计算；四个入口仍从右向左排布（设置 → 导出 → 会话 → 合并），不重叠；位置计数「放不下就不画」守卫保持。
- 反馈：
  - hover：绘制圆角浅底（`hover_bg = rgba(text_primary, 0.10)`，命中矩形内缩 2px 垂直、圆角 4）且图标/文字转 `text_primary`；
  - pressed：底换 `pressed_bg = rgba(text_primary, 0.18)`，图标/文字转 `accent`；
  - 点击：左键按下在命中区内置 pressed 锚点（新增 `pressed_bottom: Cell<Option<BottomEntry>>` 类枚举或四个 Cell，单一实现），区内抬起才发对应既有 `Msg`（`OpenSettings` / `ExportEntryClicked` / `OpenSessionMenu` / `OpenMergeMenu`）；拖出/离窗/抬起在外复位不发；右/中键不冒充左键（P29 语义不变）；
  - `cursor_icon()`：hover 到任一入口（或按下中）时返回 `Some(CursorIcon::Pointer)`（复用现有 hover 缓存或锚点状态）。
- `UPDATE_DOT` 仍画在「设置」文字右上，随 icon+gap 右移后位置仍贴文字右缘。

### 2. 表头 `列…`（`src/view.rs`）

- 内容改 `IconKind::Columns` 12px + 4px + 文本 `列…`（`COLS_BTN_LABEL` 保留纯文字常量，宽度改为 `measure` 图标+间距+文本之和的辅助函数单点）；`cols_btn_rect` 命中含图标与左右 4px 内垫，固定表头右角不随 `x_offset`。
- 反馈：hover 底 `hover_bg` 圆角 4 + 文字/图标 accent（保留既有 hover 换 accent）；pressed 底 `pressed_bg`；左键按下记 `pressed_cols_btn`，区内抬起发 `Msg::OpenColMenu`，拖出/离窗复位；`cursor_icon()` hover/pressed 时 Pointer。
- 表头未变部分：列宽手柄 hover（accent 竖线）、表头体拖拽换位、右键不再入口（2026-12-15 用户裁）全部保持；顺带给手柄 hover 时 `cursor_icon()` 返回 `CursorIcon::EwResize`（列宽可水平拖拽；拖拽中保持该光标，`col_w_drag`/`col_move_drag` 激活时 Pointer/EwResize 不回退 None）。

### 3. 过滤栏 `字段…`（`src/view.rs` `Bar`）

- 内容改 `IconKind::Filter` 12px + 4px + 文本 `字段…`；`fields_reserved` 与按钮右对齐布局、输入区让位同源（`fields_reserved` 计入图标+间距宽）；`fields_btn_rect` 覆盖完整内容 + 左右 4px。
- 反馈：hover 底 `hover_bg` 圆角 4 + 图标/文字 accent（保留既有变色）；新增 `fields_pressed: Cell<bool>`，pressed 底 `pressed_bg`；左键按下置 pressed，区内抬起发 `Msg::OpenPicker`，拖出/离窗复位；右键不冒充。
- `Bar` 实现 `cursor_icon()`：`fields_hover || fields_pressed` → `Some(CursorIcon::Pointer)`，其余 None；`CursorLeft` 同时清 hover 与 pressed。

### 4. 表格行展开标识（`src/view.rs`）

- 退役 `GLYPH_COLLAPSED` / `GLYPH_EXPANDED` / `EXPAND_FONT_SIZE` 与 ASCII 约束说明；改 `expand_icon_kind(expanded: bool) -> IconKind`：折叠行 `ChevronRight`，已展开行 `ChevronDown`；14px，在行首 `[0, EXPAND_W)` 区内水平垂直居中（`EXPAND_W=20` 够 14px 图标；绘制几何单点 `expand_icon_rect(area, row_y)` 供测试与 paint 同源）。
- 颜色：常态 `text_primary`，hover/按下 `accent`，按下再压一档 `accent.lerp(text_primary, 0.18)`；`hover_expand` 既有语义保持（只认最左 `EXPAND_W` 且指针在列表内）。
- 交互：可展开行/不可展开行都按按下锚点记录行（`pressed_expand: Cell<Option<u64>>`）；同区抬起才发 `Msg::ToggleExpand(row)`；不可展开行在抬起时发既有 `Notice("本行无嵌套可展", Warn)`；拖出/离窗复位；不可展开行仍不发 `ToggleExpand`；`cursor_icon()` 在 `hover_expand || pressed_expand.is_some()` 时 Pointer。
- 键盘 `←/→` 展开语义、行选中/文本选区/单元格双击语义不变。

### 5. 分析面板（`src/analysis_panel.rs`）

- 结果态动作行：
  - `ROW_BACK`：`IconKind::ArrowLeft` 12px + 4px + 文本「换个字段」（退役 `← ` 字符）；
  - `ROW_RERUN`：`IconKind::Retry` 12px + 4px + 文本「重跑」（退役 `↻ ` 字符）；
  - 行高 `ROW_H=28` 内图文字垂直居中；布局宽 = 图标+间距+文本（不参与既有 `fit` 截断以外的额外测量；若面板窄则动作行标签仍可被面板 `push_clip` 裁切，宽度守卫测试断言图标+文字不压右侧）。
- 反馈：
  - 结果动作行：hover 底 `hover_bg` 圆角 3（内缩 x2 / y2）+ 图标/文字 `accent`；pressed 底 `pressed_bg` + 图标/文字 `accent`；已有 press 锚点/`release-inside` 触发语义保持，pressed 锚点行画按压视觉；
  - 选择器字段行：保持 hover `accent` 填充 + `accent_ink`；新增 pressed 填充 `accent.lerp(text_primary, 0.18)` + `accent_ink`；release-inside 触发 `Msg::AnalyzeField` 保持；
  - `CursorLeft` 同时清 `hover` 与 `pressed`；`cursor_icon()`：`hover.is_some() || pressed.is_some()` → `Some(CursorIcon::Pointer)`，否则 None；
  - 不可点行（标题/作用域/数据行/「还有 N 列」）无反馈、不消费语义保持。

### 6. RowList（`src/pick_list.rs`）

- 新增 `pressed_bg: Color`（sync 期 `hover_bg(self.hover_bg, text_primary)` 或 `self.hover_bg.lerp(t.text_primary(), 0.18)` 单点）；`pressed` 锚点已按载荷存储 —— paint 增加按压行视觉：命中 `pressed` 载荷的行画 `pressed_bg` 圆角 4（若该行同时高亮 `accent` 填充，则填充换 `accent.lerp(text_primary, 0.18)` 保留 `accent_ink`）；hover 行视觉保持 `surface_variant`。
- 交互：既有 press 锚点 + release-inside 触发保持；`CursorLeft` 已清 pressed；`RowList` 实现 `cursor_icon()` → hover 可点行时 `Some(CursorIcon::Pointer)`，否则 None（弹层的四个消费者自动获得手型）。
- 尾行（「还有 N …」）不可点无反馈不变。

### 7. 级别直方图（`src/histogram.rs`）

- 新增 `pressed: Cell<Option<usize>>` 与 sync 缓存 `hover_bg` / `pressed_bg` 派生色。
- 可点桶行：hover 增圆角浅底 `hover_bg`（内缩 x2 / y-2 / 高 `ROW_H-2`，与生效行/清除行块同形）+ 文字/计数 `accent`（既有文字变色保留）；pressed 底 `pressed_bg` + 文字/计数 `accent`。
- 清除行：hover 底 `surface_variant` 保持；pressed 底 `active_bg.lerp(text_primary, 0.18)`、文字 `text_primary`；保持「清除筛选」纯文字（不加图标，尊重 2026-09-14 用户裁定）。
- 交互：可点行/清除行按下记 `pressed` 锚点（左键），同区抬起才发 `Msg::ApplyLevelFilter`；拖出/离窗/抬起在外取消；不可点行按下仍按既有行为吞点击 + 发 `Notice(reason, Warn)`（不进入 pressed，不发过滤消息）；`CursorLeft` 清 hover 与 pressed；`cursor_icon()`：`hover.is_some() || pressed.is_some()` → `Some(CursorIcon::Pointer)`，只读侧栏/不可点行不给手型。

### 8. Warn toast（`src/toast.rs`）

- 新增 `Close` 图标 12px 作关闭 affordance，固定于 toast 右侧内边距处（垂直居中）；文案截断预算与 `content_w` 计入 `TOAST_CLOSE_SIZE(12) + TOAST_CLOSE_GAP(8)`，仍受 `width_cap = min(窗口宽×0.6, MAX_W)` 约束（超长仍省略号，不溢宽）。
- 反馈：
  - hover：整块 toast 叠加圆角 `hover_bg = rgba(text_primary, 0.10)`（不替换不透明底色，避免暗色 `surface_variant` 半透明透底）；关闭图标色 `text_secondary → text_primary`；
  - pressed：整块叠加 `pressed_bg = rgba(text_primary, 0.18)`；关闭图标色 `accent`（主题 token）；
  - 交互：`CursorMoved` 在命中矩形内置 hovered、`CursorLeft` 清 hovered/pressed；左键按下在矩形内置 pressed，区内抬起才发 `Msg::DismissNotice`（拖出/离窗/抬起在外不发）；非模态铁律保持（隐藏时零拦截、矩形外 `Ignored` 放行）；
  - `cursor_icon()`：`visible && (hovered || pressed)` → `Some(CursorIcon::Pointer)`，否则 None。
- 既有点位（底缘贴状态栏顶、水平居中、软阴影 8 层、Info/None 不现身）全部不变；测试中位置常量同步更新。

### 9. 设置卡自绘控件（`src/settings.rs`；受 Open Q2 工作树状态影响）

- `SubmitInput`（4 个提交钮）：
  - hover 换色保持（`submit_idle → submit_accent`）；新增 `submit_pressed: Cell<bool>`，pressed 色 `accent.lerp(text_primary, 0.18)`（或 `accent` 再压一档，常量单点）；左键按下在 `submit_rect` 内置 pressed，区内抬起才调用 `submit`（Enter 键立即提交不变），拖出/离窗复位；
  - `cursor_icon()`：`submit_hover || submit_pressed` → `Some(CursorIcon::Pointer)`。
- `Link`（问题反馈整行 / 版本行动作行内形）：
  - hover 底 `surface_variant` + 常显下划线保持；新增 `pressed: bool`，pressed 底 `hover_bg.lerp(text_primary, 0.18)`、文字/下划线保持 `accent`；左键按下置 pressed，区内抬起才发动作消息（`Msg::OpenUrl` / `Msg::PerformUpdateAction`），拖出/离窗复位；
  - `cursor_icon()`：`hovered || pressed` → `Some(CursorIcon::Pointer)`。
- `VersionRow` 转发 `cursor_icon()` 或依赖框架树查询；既有布局/主题绑定不变。

### 10. 依赖与联动

- T0：danqing-log 工作树先处理 Open Q2；`cargo update -p danqing` 将 `Cargo.lock` 从 `6c46c7e` 钉到 `bb24885fb95677c42e4c2c771f4ca33ed318d381`（`Cargo.toml` 保持纯 git 依赖；无 `.cargo/config.toml` patch）。
- 框架升级自动带来的可见变化：`CloseButton`（设置卡关闭钮）已是 Close 掩码；`IconInput` 等既有无变化。
- 无新依赖、无框架代码改动。

## Commands

```bash
cd F:/github/farm01/danqing-log
cargo update -p danqing
cargo fmt
cargo clippy --all-targets -- -D warnings
cargo test
cargo run
```

提交前三件套：`cargo fmt` + `cargo clippy --all-targets -- -D warnings` + `cargo test` 全绿。

## Project Structure

```
src/view.rs            # 底栏 4 入口 / 列… / 字段… 图标 + hover/pressed/Pointer/release 触发；展开标识 chevron 掩码 + 按压 + 手型；paint/event 测试
src/analysis_panel.rs  # ← 换字段 / ↻ 重跑 换图标；动作行 hover/pressed 底；picker 行 pressed；Pointer；测试
src/pick_list.rs       # RowList pressed 视觉 + Pointer；测试
src/histogram.rs       # 可点行/清除行 pressed 视觉 + release 触发 + Pointer；测试
src/toast.rs           # Close 图标 + hover/pressed 叠层 + release 关闭 + Pointer；测试
src/settings.rs        # SubmitInput / Link pressed + Pointer + release 触发（若 Q2 允许）；测试
Cargo.lock             # 钉 danqing bb24885f
docs/specs/SPEC-loglens-adoption-2026-12-15.md   # 本 spec（danqing 仓）
tasks/plan-loglens-adoption.md / todo-loglens-adoption.md   # 后续 plan/todo（danqing-log 仓）
```

## Code Style

- 注释/文档中文；改动处顺手清理过期注释（例如展开标识的「只许 ASCII / 字体子集缺几何形」段落在换图标后删除并说明新口径；`view.rs` 底栏注释 `⚙ 设置` 更新为 Settings 图标）。
- 图标绘制单点收口（参考剪贴板 `theme.rs::paint_icon`）：为 loglens 产品侧定义一个内部 helper（例如 `view.rs` 或 `src/ui_kit.rs`（若新建需 `//! @author 十四叔` + `//! @date` 文件头）中 `pub(crate) fn paint_icon(rects, texts, theme, kind, rect, color)`），各文件绘制图标只调它，不重复 `Icon::themed(...).size(...).color(...).paint(...)`；避免跨模块重复实现。
- 反馈派生色 helper 单点：`hover_bg(th)` / `pressed_bg(th)` / `pressed_over(hover, th)` 三处公式只写一份，所有新反馈复用。

## Testing Strategy

先红后绿（既有测试为骨架改写/新增；禁止删守卫凑绿）：

1. **底栏四入口**：paint 产对应掩码 id（`TextBatch::icon_mask_ids()` 与 `Icon::paint` 参考掩码比对：Merge / Save / Download（idle）/ Stop（running）/ Settings）；设置标签不再含 `⚙`/纯文本布局；hover 底与 pressed 底色区别于常态/彼此；press-only 不发消息、release-inside 发对应既有 Msg、拖出/抬起在外不发且复位；右/中键不冒充；`cursor_icon()` hover/pressed → Pointer；四入口不重叠、位置计数让位守卫保持。
2. **列… / 字段…**：掩码 Columns / Filter；layout 宽度含图标+间距且不压列名/输入区；hover/pressed 底绘制；press→release 才发 `OpenColMenu` / `OpenPicker`；右键不发；Pointer 断言；`fields_reserved` 让位与输入区宽度同源。
3. **展开标识**：`expand_icon_kind(false)==ChevronRight` / `true==ChevronDown`；paint 产对应掩码实例（折叠/展开两态），且展开列不再产 ASCII `+`/`-` 文本字形（替换旧 `expand_glyph_is_ascii_and_lights_up_on_hover`）；hover/pressed 颜色断言；可展开行 press→release 发 `ToggleExpand`，不可展开行 press→release 发 `Notice` 且不发 `ToggleExpand`；Pointer；键盘 `←/→` 展开测试零回退。
4. **分析面板**：动作行 paint 产 ArrowLeft / Retry 掩码，文本不再含 `←` / `↻`；hover/pressed 底色断言；picker 行 pressed 填充色断言；press-only 不发、release-inside 发 `AnalyzeField`/`AnalysisBack`；`CursorLeft` 清 pressed/hover；Pointer 断言；既有高度预算/空态/布局测试零回退。
5. **RowList**：按下行画 pressed 底（区别于 hover 底）；高亮+pressed 组合色；press-only 不发消息、release-inside 发 `on_pick` 载荷（既有锚点语义保持）；Pointer；四个消费者（列菜单/字段查询/会话/合并源）既有测试零回退。
6. **直方图**：可点行/清除行 hover+pressed 视觉断言；press-only 不发 `ApplyLevelFilter`、release-inside 发；拖出/离窗取消；不可点行按下仍发 `Notice` 且不发过滤；只读侧栏不给 Pointer；既有只读说明 / 清除行几何测试零回退。
7. **Toast**：paint 产 Close 掩码 + 文案仍画；hover/pressed 叠层颜色断言；press-only 不发 `DismissNotice`、release-inside 发、拖出不发；`CursorLeft` 复位；Pointer 断言；既有点位/宽度上限/软阴影/Info 零绘制/生命周期测试零回退；`tests.rs` 整树行为锁同步改 press+release（受 Q2 影响）。
8. **设置卡自绘控件（若 Q2 允许）**：`SubmitInput` / `Link` 按下视觉颜色、press→release 触发、拖出取消、Enter 立即提交不变、Pointer；既有 settings 测试零回退。
9. **变异验证（review）**：至少「底栏导出图标不随 running 切换 / 错用同一图标」「press 即触发回退（release 未实现）」「上/下 chevron 互换」「分析重跑图标画成 Close」「toast 关闭图标缺失或 hover 不画叠层」被测试抓红。
10. **人工走查（用户）**：
    - W1 底栏：四入口图标+hover 底+pressed+松开触发+手型；窄窗位置计数让位正常；
    - W2 表格区：展开 chevron 两态/hover/pressed/手型；列… / 字段… 图标与三态反馈；
    - W3 侧栏/弹层/toast：分析面板换字段/重跑与选择器 pressed；列菜单/会话/合并源 RowList pressed+手型；直方图桶行/清除行；Warn toast 关闭图标与 hover/pressed；

## Success Criteria（可测）

1. 将就字形清零：底栏 `⚙ 设置`、分析面板 `← 换个字段`/`↻ 重跑`、表格行首 `+`/`-` 全部改 `Icon` + `IconKind` 掩码；`GLYPH_COLLAPSED`/`GLYPH_EXPANDED` 删除。
2. 缺图标入口补全：底栏（Merge / Save / Download↔Stop / Settings）、表头列…（Columns）、过滤栏字段…（Filter）、分析动作行（ArrowLeft / Retry）、toast 关闭（Close）。
3. 反馈补齐：底栏四入口 / 列… / 字段… / 展开标识 / 分析面板动作行与选择器行 / RowList / 直方图可点行与清除行 / toast / SubmitInput / Link 均有 hover + pressed + Pointer + press→release（或既有立即反馈语义明确保留并写清理由）；框架组件不重复改造。
4. 颜色纪律：新反馈色全部走 `Theme` token 派生（`hover_bg` / `pressed_bg` / `lerp` 单点），不写死新颜色；双主题不透明底不被半透明 token 替换（toast 用叠层而非换底）。
5. 布局：底栏四入口与位置计数不重叠；列… / 字段… 让位与输入/列名不重叠；分析面板高度预算/截断守卫全部通过；toast 宽上限与截断仍成立。
6. 业务零变化：`Msg` 语义、过滤/搜索/展开/分析/合并/导出/许可逻辑不变；`Cargo.toml` 纯 git 依赖 + `Cargo.lock` 钉 `bb24885f`（无 path/patch）。
7. 三件套全绿（`fmt` + `clippy --all-targets -- -D warnings` + `cargo test`）；新增/改写测试红→绿有记录；review 变异验证全捕获。
8. 人工走查 W1–W3 通过（结果回填 todo）。

## Boundaries

- **Always**：图标走框架 `Icon`/`IconKind` 掩码；反馈色走 `Theme` token 派生且单点；改触发时序的控件同步改测试；三件套全绿；提交前无本地 patch、lock 钉远端 rev；改动前确认工作树无在途冲突。
- **Ask first**：动 danqing 框架代码或新增 `IconKind`；改布局常量以外的大尺寸（底栏/头/卡片宽）；改 `Msg` 集合或业务语义；动 `src/settings.rs`/`src/main.rs`/`src/tests.rs` 中未提交的 theme-segmented 改动（见 Q2）；danqing 任何 push。
- **Never**：手绘图标几何 / 文本字符替代图标（`⚙ ← ↻ + -` 等）；写死主题色；把 `.cargo/config.toml` patch 或不可复现 lock 提交进仓库；改 `focus-history.json` 数据格式；删既有守卫凑绿。

## Out of Scope（Deferred）

- 设置卡框架控件再美化（`Button` / `Tabs` / `CloseButton` / `SegmentedControl` 已由 icon-adoption / theme-segmented 覆盖）。
- 导出格式三钮 / 算符六钮 / 时间步进六钮 / 退出合并按钮的图标（icon-adoption 已裁定「不硬凑」并留档）。
- 右键菜单「夹 / 去书签」图标（`MenuItem` 静态 icon 与双态文案冲突，维持旧裁定）。
- 行选中 / 单元格双击 / 文本选区 / 滚动条拖拽 / 列宽拖拽 / 换位拖拽的既有交互语义改造（已各有反馈，仅补 cursor_icon）。
- 直方图 / 分析空态加图标（分析空态 Q3 已裁定宁缺不硬凑）。
- 底栏位置计数/状态行布局重排、窄窗进一步响应式策略。
- 框架全局 `cursor_icon` 传播与 `IconButton` 行为。

## Open Questions

- **Q1 图标映射确认**：`合并…→Merge`、`会话→Save`（与空态同义）、`导出…→Download / 取消导出→Stop`、`设置→Settings`、`列…→Columns`、`字段…→Filter`、展开标识 `折叠→ChevronRight / 展开→ChevronDown`、分析面板 `换个字段→ArrowLeft` / `重跑→Retry`、toast 关闭→`Close`。—— 有更贴切的替换请指出；否则按表执行。
- **Q2 工作树在途改动冲突（开工前必须裁决）**：danqing-log 当前 `dev` 有未提交的 theme-segmented 改动 —— `src/settings.rs`（+235 行）、`src/main.rs`、`src/tests.rs` 修改 + 未跟踪 `docs/specs/SPEC-ui-theme-segmented.md`、`tasks/plan-ui-theme-segmented.md`、`tasks/todo-ui-theme-segmented.md`（另 `docs/intent/loglens-first-sale-30d-2026-11-17.md`、`tasks/acceptance-pending.md`）。本模块要改 `Cargo.lock` 并触及 `settings.rs` / `tests.rs`，不能把在途改动吞进本模块提交。请选：
  - **A（建议）**：先把 theme-segmented 那批改动提交（或由你自行完成提交）→ 再 `cargo update -p danqing` + 本模块五阶段；
  - **B**：暂停本模块，等该在途改动收口；
  - **C**：把 theme-segmented 临时 stash 后跑本模块（结束后恢复），但 `settings.rs`/`tests.rs` 两侧改动要手工合并，风险较高。
- **Q3**：`Cargo.lock` 钉 `bb24885f`（danqing 已 push）是否直接作为 T0 第一步？该项不动代码，仅 `cargo update -p danqing`。

## 交付回填（2026-12-15）

- **问答裁决**：Q1 图标映射按表执行；Q2 用户在开工前已自行提交 theme-segmented 改动（`2574a8e` / `c0970da` / `b6a07e6`），工作树干净后本模块开工；Q3 已执行 `cargo update -p danqing --offline` 钉 `bb24885fb95677c42e4c2c771f4ca33ed318d381`。
- **提交（danqing-log `dev`）**：`9f5319d`（plan/todo）→ `f32f267`（T0 钉 danqing `bb24885`）→ `076f68a`（T1 `ui_kit` + 底栏四入口）→ `a8cb8bb`（T2 列…/字段…/展开 chevron）→ `0ca40e3`（T3 分析面板）→ `0dc0b1a`（T4 RowList + 直方图）→ `ba0db96`（T5 toast）→ `5b21477`（T6 settings 自绘控件）→ T7 收口提交（simplify + 回填）。
- **新增/改写测试**：基线 590 → **607 passed / 3 ignored**（+17：T1 底栏 4、T2 列…/展开 2、T3 分析面板 3、T4 RowList/直方图 4、T5 toast 2、T6 settings 2）；既有 press-only 测试按新口径同步（底栏/列…/字段…/展开/直方图清除行/SubmitInput/Link/整树 toast 锁）；旧 ASCII 展开守卫改写为 chevron 掩码锁。
- **成功判据**：
  1. ✅ 将就字形清零：底栏 `⚙ 设置` → Settings 图标；分析面板 `← 换个字段` / `↻ 重跑` → ArrowLeft/Retry + 纯文案；表格行首 `+`/`-` → ChevronRight/ChevronDown 掩码（`GLYPH_COLLAPSED`/`GLYPH_EXPANDED`/`EXPAND_FONT_SIZE`/`expand_glyph_x` 已删）。
  2. ✅ 缺图标入口补全：底栏 Merge / Save / Download↔Stop / Settings；表头 Columns；过滤栏 Filter；分析动作行 ArrowLeft / Retry；toast Close。
  3. ✅ 反馈补齐：底栏四入口 / 列… / 字段… / 展开标识 / 分析动作行与选择器行 / RowList / 直方图可点行与清除行 / toast / SubmitInput / Link 均具备 hover + pressed + Pointer + press→release（立即手势保持并注明）；框架组件不重复改造；`CursorLeft` 清 pressed。
  4. ✅ 颜色纪律：`ui_kit::{hover_bg, pressed_bg, pressed_over}` 派生单点，全部走 `Theme` token；toast 用圆角叠层保留不透明底。
  5. ✅ 布局：底栏四入口不重叠、位置计数让位；列…/字段… 含图标+间距且不压列名/输入区；分析面板高度预算/截断；toast 宽上限/截断守恒。
  6. ✅ 业务零变化：`Msg` 语义与过滤/搜索/展开/分析/合并/导出/许可逻辑不变；`Cargo.toml` 纯 git 依赖 + `Cargo.lock` 钉 `bb24885f`（无 path/patch）。
  7. ✅ 三件套全绿（fmt check / clippy 0 / 607 passed / 3 ignored）；测试红→绿记录见 todo；review 变异验证 7 组全捕获。
  8. ⏳ 人工走查 W1–W3 留用户执行（todo 末尾清单）。
- **Review（变异验证，全捕获后已还原）**：
  - A：导出图标不随 running 切换（恒 Download）→ `bottom_bar_paints_expected_icons_and_switches_export_icon_when_running` 红；
  - B：底栏抬起在区外仍触发（条件改 `true`）→ `bottom_entries_emit_on_release_inside_only` 红；
  - C：展开 chevron 两态互换 → `expand_icon_uses_chevron_masks_with_hover_pressed_and_release_toggle` 红；
  - D：分析重跑图标改 Close → `result_action_rows_paint_arrow_left_and_retry_masks` 红；
  - E：toast hover/pressed 叠层不画 → `toast_paints_close_icon_and_hover_pressed_overlays` 红；
  - F：RowList pressed 视觉缺失 → `pressed_row_paints_pressed_bg_and_hover_gives_pointer` 红；
  - G：直方图按下不记锚点 → `clickable_row_press_release_emits_with_hover_pressed_backdrop_and_pointer` 红。
- **code-simplify（行为零变化/健壮性收口）**：`ui_kit::paint_icon` 去 `Theme` 参数（`Icon::new` + 显式 size/color，1 参数少 5 调用点）；`Bar` 隐藏态清 `fields_btn_rect`/hover/pressed 并 `cursor_icon` 加 Hidden 闸（防切模式残留手型/按压态）；RowList `CursorMoved` 拖出锚定行即清 `pressed`（按压视觉与锚点同步复位，补测试断言）；过期注释清扫（`⚙`/`+/-`/`←` 措辞）。
- **遗留**：人工走查 W1–W3；`expand_glyph` 命名保留在函数/测试名（仍指行首展开标识列，语义未变）。
