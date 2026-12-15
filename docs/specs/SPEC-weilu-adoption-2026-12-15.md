# Spec: 围炉图标补全与交互反馈（weilu-adoption） — 2026-12-15

Status: **implemented**（2026-12-15 五阶段全过：danqing-weilu 钉 `bb24885f`；build T0–T5 → review（变异验证 6 组全捕获）→ code-simplify；三件套绿：`cargo fmt --check` + `cargo clippy --all-targets -- -D warnings` + `cargo test` 576 passed / 0 failed；`cargo build --offline` 通过）
所属能力地图：`docs/specs/capability-map-ui-enrich-v2-2026-12-15.md` → module `weilu-adoption`
前置：`icon-library`（68 枚掩码 + 公开 `Icon`/`IconKind`）、`titlebar-caption`、`clipboard-adoption`、`loglens-adoption` 已落地；danqing `origin/dev` 已含 `bb24885`。
仓库：`danqing-weilu`（`dev`，当前 `Cargo.lock` 钉 danqing `1f2469c`；工作树干净）。

## 0. 先说假设（不认可请直接纠正）

1. **纯 UI 表现层 + 交互反馈**：不改业务数据流、消息集合、脱敏、落盘与模型调用；`Msg` 语义不变；仅自绘控件的按钮类点击由「按下即触发」改为「按下记锚点 → 区内抬起才触发」（与 clipboard/loglens 同口径，用于呈现可见 pressed 态），文本选区/拖选手势保持原按下即起手。
2. **图标一律走框架 `Icon` / `IconKind` 掩码**（经 `TextBatch::push_icon`）；不手绘图标几何、不引入位图；不新增框架公开 API（68 枚已够用）。
3. **反馈色统一 `Theme` token 派生**（新建 `src/view/feedback.rs` 单点，与 loglens `ui_kit` 同口径）：
   - `hover_bg = rgba(text_primary, 0.10)`、`pressed_bg = rgba(text_primary, 0.18)`；
   - 已有 hover 底保留；pressed 在其上再压一档：`pressed_over(hover_fill, th) = hover_fill.lerp(text_primary, 0.18)`（`Color::lerp`，浅色向深压、暗色向亮提，两主题可辨）；
   - 删除类 pressed 用既有 danger token 通道：同 RGB、alpha 0.14（hover 既有）→ 0.24（pressed）。
4. **按钮类交互统一 press→release**：`AttachBar`（缩略块/×）、`TopicList`（行/删除）、`NoticeToast`（点消）、`MessageList`（过程块头/chip、行附件块、操作钮）按下只置 pressed 视觉、区内抬起才触发；拖出/离窗/抬起在外复位不发。文本选区/拖选/双击选词不受影响。
5. **图标尺寸**：附件条占位图标 28px（原手绘 22–28px 体量）、删除 × → `Close` 12px、折叠箭头 `ChevronRight/Down` 10px（原手绘 10px，列位推进 +14 不变）、消息行附件占位 `Image/File` 24px、NoticeToast 右侧 `Close` 12px；其余按框架 `Button::icon` 默认尺寸与间距。
6. **人工走查由用户执行**（浅色 / 深色双主题；`cargo run` 实机）。

## Objective

按能力地图 `weilu-adoption` 过一遍围炉：把将就/手绘字形（附件 ×、附件与消息行占位图、折叠箭头、议题删除 ×、「→」前缀）换 IconPark 掩码；空态 chips 与首启向导按钮补图标；补齐 `NoticeToast` / `TopicList` / `MessageList` 与 `AttachBar` 的 hover + pressed + Pointer + press→release 反馈。

**成功观**：围炉全部自绘可点元素具备可测的 hover + pressed + `CursorIcon::Pointer`；无手绘图标几何/文本字符图标；既有功能与测试零回退（press→release 口径同步的测试除外，均按新语义更新并补齐新锁）。

## 现状摸底（2026-12-15 核对，含行号）

| 面 | 缺图标 / 将就图标 | 反馈缺口 | 位置 |
|---|---|---|---|
| 附件条占位图 | 图片占位 = 手绘矩形框 + 圆点 + 两条 `push_diagonal` 山形；文件占位 = 手绘矩形 + 三条横线 | — | `src/view/attach_bar.rs:239-287` |
| 附件条 × / 缩略块 | × = 圆底 + 两条 `push_diagonal` 手绘交叉 | 缩略块仅 hover 描边；× 仅 hover 换 danger 色；无 pressed；按下即发消息 | `attach_bar.rs:289-317, 352-405` |
| 议题清单 | 删除 `×` 为 Unicode 字符文本 | 删除区仅 hover 淡红底；无 pressed；无 `cursor_icon`（整组件无手型）；按下即触发 | `src/view/topic_list.rs:210-289` |
| 通知 toast | 无关闭 affordance（整块可点消但看不出） | 无 hover / pressed / Pointer；按下即 `DismissNotice` | `src/view/notice_toast.rs:124-191` |
| 消息区折叠箭头 | `chevron()` 手绘两条 `push_diagonal` 斜线（块头 + chip 两处） | 头行/chip 仅 hover 浅底；无 pressed | `src/view/message_list.rs:190-228, 849-975` |
| 消息行附件占位 | 无缩略图时手绘页片矩形 + 两条横线 | 仅 hover 描边；无 pressed；按下即 `OpenAttachment` | `message_list.rs:1056-1074, 1450-1467` |
| 消息操作钮 | 已有 `IconKind`（Copy/Retry/Edit/Save） | 仅 hover 浅底 + accent 图标；无 pressed；按下即触发（含复制对勾） | `message_list.rs:1151-1231, 1469-1483` |
| 陪谈空态 chips | 「翻台账」「生成复盘」纯文字；「接着想」槽位用文本 `→ ` 前缀 | 框架 Button 自带四态 | `src/view/mod.rs:686-737` |
| 首启向导钮 | 开始 / 查看脱敏告知 / 下一步 / 上一步 / 同意并进围炉 / 关闭 纯文字（导入三钮已有图标） | 框架 Button 自带四态/禁用/loading | `src/view/onboarding.rs:142-256` |
| 全局 | 已有 IconKind 使用（侧栏、设置、消息钮、附件条等） | 无统一反馈色派生 helper；自定义行面各缺 pressed/Pointer | — |

## New Behavior

### 1. 反馈 helper（`src/view/feedback.rs`，新文件）

- `hover_bg(th: &impl Theme) -> Color`（text_primary alpha 0.10）
- `pressed_bg(th: &impl Theme) -> Color`（text_primary alpha 0.18）
- `pressed_over(hover_fill: Color, th: &impl Theme) -> Color`（`hover_fill.lerp(th.text_primary(), 0.18)`）
- `paint_icon(rects, texts, kind: IconKind, rect: Rect, color: Color)`（`Icon::new(kind).size(min).color(color).paint(...)`）
- `view/mod.rs` 加 `mod feedback;`；其余 view 模块只调 helper，不重复拼 `Icon::new(...).paint(...)` 与派生公式。

### 2. 附件条 `AttachBar`（`src/view/attach_bar.rs`）

- **占位图换掩码**：
  - `item.thumb.is_none()` 时：`item.image` 画 `IconKind::Image`、否则画 `IconKind::File`，边长 28px，块内居中（`(BLOCK-28)/2`），颜色 `secondary`；
  - 删除图片占位的矩形框/圆点/山形 diagonal 与文件占位的页片/三线矩形；`push_diagonal` 导入从本文件移除。
- **× 换 Close 掩码**：
  - 删除圆底上的两条手绘 diagonal，改在 13×13 remove 区内居中画 `IconKind::Close` 12px（badge 圆形底保持 `surface`）；
  - 颜色：常态 `secondary`、hover `danger`、pressed `on_accent`（`theme.on_accent()`，sync 缓存）+ badge 填充 `danger`（红底白叉，按压视觉明确）。
- **反馈与点击**：
  - 新增 `pressed_remove: Option<usize>` / `pressed_chip: Option<usize>`；
  - 缩略块 hover 描边 `accent` 保持；pressed 描边 `pressed_over(accent, theme)`；
  - × hover 圆底/图标色保持现有 danger 反馈；pressed 如上红底；release-inside 才发既有 `Msg::RemoveAttachment(index)` + `Msg::FocusChatInput`；
  - 缩略块 release-inside 才发既有 `Msg::OpenAttachment(stored)`（不再补 FocusChatInput，保持旧语义）；拖出/离窗/抬起在外复位不发；
  - `CursorLeft` 清 hover 与 pressed；`cursor_icon()` Pointer 保持（按下中亦 Pointer）。

### 3. 议题清单 `TopicList`（`src/view/topic_list.rs`）

- **删除 × 换 Close 掩码**：删除 `texts.push_text("\u{00d7}", ...)`，在 `TOPIC_DELETE_W(28)` 区居中画 `IconKind::Close` 12px，颜色 `danger`（保持既有语义色）；命中区仍右 28px。
- **反馈**：
  - 新增 `pressed: Option<(usize, bool)>`（bool = 是否压在删除区）与 sync 派生字段 `pressed_bg`（`pressed_over(hover_bg, theme)`，hover_bg = `surface_input()`）；
  - 非当前/非 header/非 locked 行：hover 浅底保持 `hover_bg` + 标题 accent；**pressed 底 = `pressed_bg`**（压一档）+ 标题 accent；
  - 删除区：hover 淡红底保持（danger alpha 0.14）；**pressed 底 = danger alpha 0.24**（同 RGB 加深一档）；删除图标 hover/pressed 仍 `danger`；
  - locked 行/header 无任何反馈保持；
  - 点击：左键按下记 `pressed` 锚点（不立即发消息）；同区（同行且同为删除区/非删除区）抬起才发既有 `Msg::DeleteTopic(id)` / `Msg::OpenTopic(id)`；拖出/离窗/抬起在外复位不发；右键不冒充左键；
  - `cursor_icon()`：hover 或 pressed 时 `Some(CursorIcon::Pointer)`，离窗/无行 None。
- 既有标题截断 `fit_title` 与行高/侧栏宽守卫不变。

### 4. 通知 toast `NoticeToast`（`src/view/notice_toast.rs`）

- 右侧新增 `Close` 12px 关闭 affordance：`content_w` 与截断预算计入 `CLOSE_SIZE(12) + CLOSE_GAP(8)`；`width_cap` 仍作用总宽。
- 反馈（参照 loglens-adoption T5 同口径）：
  - 保留不透明 `background()` 底（不换半透明 token）；hover/pressed 用圆角叠层：hover `hover_bg`、pressed `pressed_bg`；
  - 关闭图标色：常态 `text_secondary`、hover `text_primary`、pressed `accent`；
  - 新增 `hovered`/`pressed` cell + sync 派生色；左键按下在矩形内置 pressed，release-inside 才发 `Msg::DismissNotice`，拖出/外/离窗复位不发；非模态铁律（隐藏零拦截、矩形外 Ignored）保持；
  - `cursor_icon()`：`visible && (hovered || pressed)` → Pointer，否则 None；
  - 既有 `push_layer` / 位置 / 色条 / 锚定通知不上浮层全部保持。

### 5. 消息区 `MessageList`（`src/view/message_list.rs`）

- **折叠箭头换掩码**：删除 `chevron` 内两条手绘 diagonal；改 `paint_icon(..., if expanded { IconKind::ChevronDown } else { IconKind::ChevronRight }, Rect::from_xywh(*x, y, size, size), color)`；`size=10`，`*x += size + 4.0` 推进列位不变（头行 x=0、chip 标题后 `+4` 间距跟随不变）；头行/chip 的 hover/运行/失败颜色口径不变。
- **消息行附件占位换掩码**：`attachment.thumb.is_none()`（或附件缺项）时，按 `attachment.image` 画 `IconKind::Image` / `IconKind::File` 24px 居中于 56 块内，颜色 `secondary`；删除手绘页片矩形与横线。
- **pressed 反馈**：
  - 新增 `pressed_op: Option<(usize, OpKind)>`、`pressed_proc: Option<(usize, BlockHit)>`、`pressed_attach: Option<(usize, usize)>` 与 sync 派生 `pressed_bg`（`pressed_over(op_bg, theme)`）；
  - 操作钮：hover 底色 `op_bg` + accent 图标保持；pressed 底色换 `pressed_bg` + accent 图标；禁用钮（locked 的 Retry/Edit）无 hover/pressed 不响应；提示气泡仍随 hover 出现；
  - 过程块头行/chip：hover 浅底 `op_bg` 保持；pressed 浅底换 `pressed_bg`，文字/箭头转 accent（running/failed 既有配色优先）；
  - 行附件块：hover 描边 `accent` 保持；pressed 描边 `pressed_over(accent, theme)`；
  - 事件：左键按下在过程块头/chip、行附件块、操作钮上只记对应 pressed 锚点并消费（不立即切换/打开/复制）；同目标抬起才执行既有动作（块头/chip 切换、`Msg::OpenAttachment`、操作钮 `op_click_msg` + Copy 对勾）；指针移到别目标或离窗/抬起在外清锚点不发；`CursorLeft` 清三个 pressed 锚点；Markdown/问句文本按下拖选路径保持原样；
  - `cursor_icon()` Pointer 条件保持（hover 即可代表）、增加 pressed 锚点兜底。

### 6. 空态 chips 与「→」前缀（`src/view/mod.rs`）

- `chat_empty` 两 chips 补图标：`翻台账` → `.icon(IconKind::List)`、`生成复盘` → `.icon(IconKind::Calendar)`（`chip_button` 已有图标色 `text_primary`）。
- `topic_slot` 三条「接着想」：
  - 标签去掉文本 `"→ "` 前缀（`format!("→ {}", t.title)` → `t.title.clone()`）；
  - 加 `.icon(IconKind::ArrowRight)` 与 `.icon_color(theme.text_primary())`（替换原前缀语义；fallback 文案「聊聊今天/记一笔账/来次复盘」同样带箭头图标）。
- 其余 chips（附件/入账/记一笔）已有图标保持。

### 7. 首启向导钮（`src/view/onboarding.rs`）

- 在既有 `action_button(theme, label)` 上挂 `.icon(...)`（框架 Button 自带四态/禁用/loading；`action_button` 已绑 `bind_icon_color(on_accent)`）：

| 按钮 | IconKind |
|---|---|
| 开始（欢迎步） | `ArrowRight` |
| 查看脱敏告知（添柴步） | `Lock` |
| 下一步（添柴/点火步） | `ArrowRight` |
| 上一步（添柴/点火/安心步） | `ArrowLeft` |
| 同意并进围炉（安心步） | `Check` |
| 关闭（隐私查看卡） | `Close` |

- 导入三钮（已有 Folder/File/Upload 图标）保持；`bind_disabled` 仍作用于下一步（差 C1/C2 时禁用观感与图标压淡随框架）。

### 8. 依赖与联动

- T0：`cargo update -p danqing --offline` 将 `Cargo.lock` 从 `1f2469c` 钉到 `bb24885fb95677c42e4c2c771f4ca33ed318d381`（`Cargo.toml` 保持纯 git 依赖；无 `.cargo/config.toml` patch）。
- 无新依赖、无框架代码改动。

## Commands

```bash
cd F:/github/farm01/danqing-weilu
cargo update -p danqing --offline
cargo fmt
cargo clippy --all-targets --offline -- -D warnings
cargo test --offline
cargo run
```

提交前三件套：`cargo fmt` + `cargo clippy --all-targets -- -D warnings` + `cargo test` 全绿。

## Project Structure

```
src/view/feedback.rs      # 新：hover_bg / pressed_bg / pressed_over / paint_icon 单点
src/view/attach_bar.rs    # 占位图 Image/File 掩码；× Close 掩码；pressed 视觉 + release + Pointer
src/view/topic_list.rs    # 删除 × Close 掩码；行/删除 pressed 底；release 触发；Pointer
src/view/notice_toast.rs  # Close 图标 + hover/pressed 叠层 + release 关闭 + Pointer
src/view/message_list.rs  # 折叠箭头 chevron 掩码；附件占位 Image/File；过程块/操作钮/附件 pressed + release
src/view/mod.rs           # mod feedback；空态 chips 图标；topic_slot ArrowRight 替「→ 」前缀
src/view/onboarding.rs    # 向导钮图标
Cargo.lock                # 钉 danqing bb24885f
```

## Testing Strategy

先红后绿（既有测试为骨架改写/新增；禁止删守卫凑绿）：

1. **AttachBar**：占位图 paint 产 `Image` / `File` 掩码且不再有手绘矩形/斜线（原 push_diagonal 笔画零）；× paint 产 `Close` 掩码；hover/pressed 颜色断言（× pressed 红底 on_accent 图标；chip pressed 描边 `pressed_over(accent)`）；press-only 不发消息、release-inside 发 `RemoveAttachment(index)` + `FocusChatInput` / `OpenAttachment`、拖出取消；Pointer；既有按索引删除/真缩略图/截断测试零回退（press→release 同步）。
2. **TopicList**：删除区 paint 产 `Close` 掩码且不再产 `\u{00d7}` 字形；行 hover/pressed 底、删除 hover/pressed 底颜色断言；press-only 不发、release-inside 发 `DeleteTopic`/`OpenTopic`、拖出/离窗取消、右键不冒充；locked/header 无反馈；Pointer；既有 `fit_title` 测试零回退。
3. **NoticeToast**：paint 产 `Close` 掩码；文案截断与宽上限守恒；hover/pressed 叠层色断言 + 底色仍不透明；press-only 不发、release-inside 发 `DismissNotice`、拖出取消；`CursorLeft` 复位；Pointer；隐藏零拦截/锚定不走浮层/渲染层配对/两级色条测试零回退。
4. **MessageList**：展开/折叠两态图标掩码（ChevronDown/Right）且旧手绘 stroke 矩形消失；头行/chip 箭头位置锁（复用/改写 `chip_chevron_follows_label`，用图标实例子矩形 + label 列位 +14 锁）；附件占位 Image/File 掩码；过程块头/chip、操作钮、附件块 pressed 视觉断言；press-only 不触发（不切换不开不复制）、release-inside 触发既有行为、拖出取消、`CursorLeft` 清锚点；禁用操作钮无 pressed；Pointer；既有过块/布局/附件/阅读字体测试零回退（press→release 同步）。
5. **空态 chips / 向导**：`chat_empty` 两 chips 与 `topic_slot` 图标（列表/日历/箭头）布局结构锁（Button 图标结构可按现有测试手法：检查子树图标/文本内容或渲染输出）；`topic_slot` 标签不再以 `→ ` 开头；向导各步按钮图标存在（渲染/结构锁）。
6. **双主题**：关键颜色派生断言可跑 Light/Dark 各一处（hover/pressed/删除 danger 阶梯）。
7. **变异验证（review）**：至少「附件占位仍手绘 / × 用旧 diagonal」「议题删除 press 即触发」「折叠箭头两态互换」「消息操作钮 pressed 视觉缺失或 press 即复制」「NoticeToast 叠层不画」「topic_slot 仍带 → 前缀」被测试抓红。
8. **人工走查（用户）**：
   - W1 附件条：图片/文件占位图标；× hover/pressed/松开移除；缩略块 hover/pressed/松开打开；
   - W2 侧栏议题：删除 Close 图标、hover/pressed 底、按压拖出取消、手型；
   - W3 陪谈：空态「翻台账/生成复盘/接着想」图标；首启向导六钮图标；消息折叠箭头两态/位置不变；消息操作钮/过程块/附件块 hover↔pressed 与松开触发；
   - W4 通知 toast：Close 图标、hover/pressed 叠层、松开消隐、手型；深浅双主题各过一遍。

## Success Criteria（可测）

1. 将就/手绘字形清零：`attach_bar.rs` 的占位图与 × 手绘、`topic_list.rs` 的 `\u{00d7}` 文本、`message_list.rs` 的 `chevron` 手绘 diagonal 与行附件占位页片矩形全部改 `IconKind` 掩码；`pending` 无残留手绘图标几何。
2. 缺图标补全：附件条占位（Image/File）与 ×（Close）；议题删除（Close）；消息折叠箭头（ChevronRight/ChevronDown）；消息行附件占位（Image/File）；空态 chips（List/Calendar）与 `topic_slot`（ArrowRight 替「→ 」）；向导六钮（ArrowRight/Lock/ArrowLeft/Check/Close）。
3. 反馈补齐：AttachBar（缩略块/×）、TopicList（行/删除）、NoticeToast、MessageList（过程块头/chip、操作钮、附件块）均具备 hover + pressed + Pointer + press→release；`CursorLeft` 清 pressed；框架 Button/Tabs/IconButton 不重复改造。
4. 颜色纪律：新建 `view/feedback.rs` 单点派生，全部走 `Theme` token（或既有 token 通道加 alpha 刻度）；不写死新颜色；NoticeToast 保持不透明底 + 圆角叠层。
5. 业务零变化：`Msg` 语义、数据流、脱敏/落盘/模型调用不变；文本选区/拖选路径保持；`Cargo.toml` 纯 git 依赖 + `Cargo.lock` 钉 `bb24885f`（无 path/patch）。
6. 三件套全绿（`fmt` + `clippy --all-targets -- -D warnings` + `cargo test`）；新增/改写测试红→绿有记录；review 变异验证全捕获。
7. 人工走查 W1–W4 通过（结果回填 todo）。

## Boundaries

- **Always**：图标走 `Icon` / `IconKind` 掩码；反馈色走 `Theme` token 派生且单点；改触发时序的控件同步改测试；三件套全绿；提交前无本地 patch、lock 钉远端 rev。
- **Ask first**：动 danqing 框架或新增 `IconKind`；改 `Msg` 集合或业务语义；动既有布局常数（`BLOCK`/`TOPIC_DELETE_W`/`OP_CHIP` 等）导致尺寸变化；新增依赖；danqing 任何 push。
- **Never**：手绘图标几何 / 文本字符替代图标（`×`/`→` 等）；写死主题色；把 `.cargo/config.toml` patch 或不可复现 lock 提交进仓库；改 `focus-history.json` 数据格式；删既有守卫凑绿。

## Out of Scope（Deferred）

- 确认类浮层（写回/入账/loop 同意门/更新确认）与设置页已有框架按钮补图标（框架控件已具四态；能力地图只点名空态 chips 与向导钮）。
- 侧栏/设置/来源页既有 `IconKind` 全面重排；消息操作钮扩新动作（更多菜单等属新交互）。
- 附件条缩略块名称/删除区布局重排；首启猫插画（已定稿）。
- 大纲导轨、滚动条、标题栏三键（已由框架模块覆盖）。
- 框架全局 `cursor_icon` 传播与 `IconButton` 行为。

## Open Questions

- **Q1 图标映射确认**：附件条占位 `Image`/`File`、×→`Close`；议题删除→`Close`；折叠箭头 `ChevronDown`/`ChevronRight`；消息行附件占位 `Image`/`File`；空态 `翻台账→List` / `生成复盘→Calendar`；`topic_slot` 前缀→`ArrowRight`；向导：`开始→ArrowRight` / `查看脱敏告知→Lock` / `下一步→ArrowRight` / `上一步→ArrowLeft` / `同意并进围炉→Check` / `关闭→Close`。有更贴切替换请指出，否则按表执行。
- **Q2 交互时序**：上述自绘按钮面统一改 press→release（与 clipboard/loglens 一致，呈现 pressed 态）；消息区文本选区/拖选不改。是否接受？
- **Q3 NoticeToast**：除 pressed 反馈外，一并补右侧 `Close` 12px 图标（与 loglens toast 对齐、给可点暗示）；是否接受？

## 交付回填（2026-12-15）

- **批复**：Q1 图标映射按表执行；Q2 自绘按钮面统一 press→release（文本选区拖选不变）；Q3 NoticeToast 一并补 Close 图标，均随用户「go」批准。
- **提交（danqing-weilu `dev`）**：`9a70394`（plan/todo）→ `0c3585d`（T0 钉 danqing `bb24885` + clippy 1.97 基线 lint 清理）→ `2500947`（T1 feedback + AttachBar）→ `a7f8a64`（T2 TopicList）→ `2a6e8df`（T3 NoticeToast）→ `f9ea802`（T4 MessageList）→ `e146964`（T5 空态 chips/topic_slot/向导钮）→ T6 收口提交（simplify + 新锁 + 回填）。
- **测试**：基线 560 passed → **576 passed / 0 failed**（+16 新锁：AttachBar 3、TopicList 3、NoticeToast 2、MessageList 5（含折叠两态锁）、chips/topic_slot/向导 3）；既有 press-only 测试按新口径同步（AttachBar ×/缩略块、MessageList chip 展开/附件打开/操作钮、NoticeToast 点消）；旧手绘笔画锁改写为图标掩码/实例位置锁。
- **成功判据**：
  1. ✅ 将就/手绘字形清零：`attach_bar.rs` 占位图与 × 手绘（`push_diagonal` 已移除）、`topic_list.rs` 的 `\u{00d7}` 文本、`message_list.rs` 的 `chevron` 手绘 diagonal 与行附件占位页片/横线均改 `IconKind` 掩码。
  2. ✅ 缺图标补全：附件占位 Image/File、× Close、议题删除 Close、折叠箭头 ChevronRight/ChevronDown、消息行附件占位 Image/File、空态 chips List/Calendar、`topic_slot` ArrowRight、向导六钮 ArrowRight/Lock/ArrowLeft/Check/Close。
  3. ✅ 反馈补齐：AttachBar / TopicList / NoticeToast / MessageList 各可点区 hover + pressed + Pointer + press→release；`CursorLeft` 清 pressed；框架 Button/Tabs/IconButton 不重复改造。
  4. ✅ 颜色纪律：新建 `view/feedback.rs` 单点（hover_bg / pressed_bg / pressed_over / paint_icon），全走 Theme token；NoticeToast 圆角叠层保持不透明底。
  5. ✅ 业务零变化：`Msg`/数据流/脱敏/落盘/模型调用不变；文本选区/拖选路径保持；`Cargo.toml` 纯 git 依赖 + `Cargo.lock` 钉 `bb24885f`（无 path/patch）。
  6. ✅ 三件套全绿（fmt check / clippy 0 / 576 passed）；红→绿记录见 todo；review 变异验证 6 组全捕获。
  7. ⏳ 人工走查 W1–W4 留用户执行（todo 末尾清单）。
- **Review（变异验证，全捕获后已还原）**：
  - A：附件图片占位错用 File 掩码 → `placeholders_and_remove_paint_icon_masks_only` 红；
  - B：议题按下即发 `OpenTopic` → `row_and_delete_pressed_feedback_and_release_semantics` 红；
  - C：折叠箭头两态互换 → `chevron_kind_follows_block_open_state` 红；
  - D：消息操作钮 pressed 视觉不画 → `op_chip_pressed_feedback_and_release_copy` 红；
  - E：NoticeToast hover/pressed 叠层不画 → `toast_paints_close_mask_and_hover_pressed_overlays` 红；
  - F：`topic_slot` 标签恢复 `→ ` 前缀 → `topic_slot_label_drops_arrow_prefix` 红。
- **code-simplify（行为零变化）**：MessageList 操作钮图标改走 `feedback::paint_icon` 单点并移除 `Icon`/`push_diagonal` 旧导入；移除 feedback 临时 `allow(dead_code)`；补折叠两态独立锁 `chevron_kind_follows_block_open_state`；旧 chevron 顶点注释改按图标中心说明。
- **备注**：T0 另修 4 处 clippy 1.97 新 lint 基线告警（`tests/pull_privacy.rs` needless_borrows、`tests/memory.rs` drain_collect、`src/view/message_list.rs` redundant_pattern_matching），零行为变化，使三件套在干净基线上可运行。
