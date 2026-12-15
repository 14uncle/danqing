# Spec: 剪贴板图标补全与交互反馈（clipboard-adoption） — 2026-12-15

Status: **implemented**（2026-12-15 五阶段全过：danqing push + clipboard lock 钉 `bb24885`；build T0–T4 → review（变异验证 4 组全捕获）→ code-simplify（`theme::paint_icon` 单点 + 过期注释修订）；三件套绿：`cargo fmt --check` + `clippy --all-targets -- -D warnings` + `cargo test` 651 passed / 3 ignored）
所属能力地图：`docs/specs/capability-map-ui-enrich-v2-2026-12-15.md` → module `clipboard-adoption`
前置：框架 `icon-library`（68 枚掩码 + `Icon`/`IconKind`/`Button::icon`/`Tabs::tab_icon`）、`titlebar-caption`、`SPEC-restore-icon` 已落地（danqing 本地 `dev` 已提交，**待 push 后产品仓才能钉 lock**）。
仓库：`danqing-clipboard`（当前 `dev` 干净，commit `3b3f836`）。

## 0. 先说假设（不认可请直接纠正）

1. **纯 UI 表现层 + 交互反馈**：不改剪贴板业务行为、数据层、热键、粘贴注入、隐私/排除/规则逻辑；`Msg` 集合只保留既有语义。
2. **图标一律用框架 `Icon` / `IconKind` 掩码**（经 `TextBatch::push_icon`）；不手绘图标几何、不引入位图；自定义叶子组件内部可构造 `Icon::themed(...).color(...).paint(...)` 局部绘制，不新增框架公开 API。
3. **剪贴板无标题栏**（`main.rs:view()` 为无框列表 + 底栏），标题栏改造对本产品无视觉面；设置卡里的 `CloseButton` 随框架升级自动变掩码图标。
4. **保留自定义 `TabBar` 结构**，不换框架 `Tabs`：框架 `Tabs` 固定 `font_size_body`（15px）+ 每 tab 左右 12px padding，五页签带图标约需 415px，撑爆卡片；自定义 `TabBar` 可精确控制 360→384 宽卡片下的等宽五格。
5. **设置卡宽 360 → 384**：为让「12px 图标 + 2px 间距 + 13px 四字标签（粘贴规则）」五格等分不溢出（每格 67.2 ≥ 66）；`CARD_WIDTH` 单点同步影响清空确认卡宽，属预期。
6. **依赖前置**：clipboard `Cargo.lock` 现钉 danqing `8a6ea2b`，需 `cargo update -p danqing` 钉到含 icon-library/titlebar-caption 的新 rev；按农场约定 **danqing 先 push**。开发期可临时 `.cargo/config.toml` `[patch]` 本地验证，提交前删除、lock 恢复钉远端 rev。
7. **可点元素反馈口径**：凡本轮触碰的可点区至少有 hover + pressed（可触发可见按压态者）+ 手型光标（自定义叶子实现 `cursor_icon`）；框架 `Button` 自带 hover/pressed/focus/disabled/loading，不重复改造。即时动作（点行粘贴、点星收藏、点页签切换、点热键框进入监听）以状态立即变化作为反馈，不额外引入按压延迟。
8. **人工走查由用户执行**（浅色主题唯一；`cargo run` 实机）。

## Objective

按农场「UI 丰富化」要求过一遍剪贴板：把将就图标（手绘五角星、文本 `×`、纯文字页签/设置入口）换成框架 IconPark 掩码，给缺图标的功能入口（设置页签、底部设置、按钮、规则重置、历史行类型/图片占位）补上图标，并补齐自定义控件的 hover / pressed / 指针反馈。

**成功观**：设置页 / 底栏 / 历史列表 / 排除名单 / 粘贴规则每一处可点元素都有明确视觉反馈；`IconKind` 掩码贯穿全界面；无手绘图标扫描线 / 文本字符替代；既有测试零回退。

## 现状摸底（2026-12-15 核对）

| 面 | 缺图标 / 将就图标 | 反馈缺口 | 位置 |
|---|---|---|---|
| 底栏 | 「设置」纯文字入口 | hover 底已有；无 pressed；无手型；按下即发消息看不到按压态 | `src/ui/bottom_bar.rs:236-250,308-318` |
| 设置页签 | `TabBar` 五页签纯文字（无图标） | 仅 hover 文字变色，无 hover 底 / pressed | `src/ui/settings.rs:219-355` |
| 设置按钮 | `ghost_button`「添加」「取消」、`清空...`、`确认清空` 纯文字 | 框架 Button 自带 hover/focus/pressed | `settings.rs:400,450,486,813-834` |
| 排除名单 | 删除用文本字符 `"×"` | 仅整行 hover，删除钮自身无 hover/pressed；无手型 | `settings.rs:718-780` |
| 粘贴规则 | 「重置」纯文字 | 重置区 hover 底已有；无 pressed；无手型 | `settings.rs:566-660` |
| 关于页链接 | `Link` 纯文字 | hover 下划线已有；无 pressed；无手型 | `settings.rs:846-920` |
| 快捷键字段 | — | hover/listening 底已有；无手型 | `settings.rs:1036-1110` |
| 历史列表 | 收藏星为手绘 scanline 五角星（约 100 行几何）；类型 tag「文件/富文本」纯文字；图片无缩略图时无图标占位 | hover/选中已有；无手型 | `src/ui/history_list.rs:134-240,412-549` |
| 全局 | 全仓 0 处 `IconKind` | 全仓无 `cursor_icon()` | — |

## New Behavior

### 1. 底栏 `BottomBar`（`src/ui/bottom_bar.rs`）

- 「设置」入口改 `IconKind::Settings` 14px 图标 + 4px 间距 + 文字「设置」（颜色同 `text_secondary`）。
- `SETTINGS_W` 56 → **72**（点击区/按钮块/输入框宽随之重算；输入宽 480−2×20−72）。
- 交互：hover 浅底（既有）；**pressed 态**（`hover_bg` 加深至 0.18 alpha 或 `text_primary` 0.18，图标/文字 `accent`）与 **press→release 点击语义**（按下在区内置 pressed；区内抬起才发 `Msg::OpenSettings`；拖出/离窗复位）；`cursor_icon() -> Pointer`（指针悬停设置区时；需缓存 hover 位置）。
- 搜索框占位/焦点/输入逻辑不变。

### 2. 设置页 `src/ui/settings.rs`

- **TabBar 图标化**（保留自定义叶子）：
  - 五页签映射：常规 = `Settings`、快捷键 = `Keyboard`、隐私 = `Lock`、粘贴规则 = `List`、关于 = `Info`；
  - 每格内容 = 图标 12px + 间距 2px + 标签（`TAB_SIZE` 13）；内容整体在格内水平居中、垂直居中；颜色随选中（accent）/ hover（primary）/ 常态（secondary）；
  - `CARD_WIDTH` 360 → **384**；测试锁每格内容宽 ≤ 格宽（`(CARD_WIDTH − 2×spacing_xl) / 5`）且五个图标掩码 id 齐全；
  - hover 增 **圆角浅底**（`hover_bg()`，内缩 2px、圆角 4），选中指示线保持；点击仍按下即切（选中态立即变化即反馈）。
- **按钮补图标**（走 `Button::icon` + 既有 `.bind_icon_color` 同色口径）：
  - 排除名单「添加」→ `Plus`；
  - 「清空...」→ `Trash`；清空确认「确认清空」→ `Trash`、「取消」→ `Close`；
  - `ghost_button` 增 icon 参数（或拆 `icon_ghost_button`）；`暂停记录/恢复记录` 动态文案暂不加图标（框架 `Button::icon` 为静态，动态绑定不在本轮；见 Deferred）。
- **排除名单删除钮**：
  - 文本 `"×"` → `IconKind::Close` 12px 掩码（居中于右侧 24px 删除区）；
  - 新增 `delete_hover: Option<usize>` / `delete_pressed: Option<usize>`：悬停该行删除区时 —— 删除区圆角浅底（`hover_bg()`）+ 图标转 `danger`；按下时图标再暗一档（`danger × 0.7`）；**release-inside 才发 `Msg::ExclusionRemove`**（拖出复位）；`cursor_icon` 在删除区上 Pointer。
  - 行 hover 底色保持；非删除区点击不触发。
- **粘贴规则「重置」**：
  - 变更行 / 任意行？保持「仅 `row.changed()` 可点」；可点行的重置区 = `IconKind::Retry` 12px + 间距 2px + 文字「重置」（12px `font_size_small` 现有）；
  - `RULE_RESET_W` 48 → **64**（容纳图标+文字+内边距；标签与格式列可用宽随常量自动收窄，测试 `rule_labels_fit_available_columns` 同步复核）；hover 底已有；新增 pressed 底（`hover_bg` 深化）与 **release-inside 发 `Msg::ResetPasteRule`**；`cursor_icon` 在可点重置区 Pointer。
- **关于页 `Link`**：
  - 图标 12px `IconKind::Link` + 间距 4px + 文字（整体下划线覆盖图标+文字）；hover 下划线、按下文字/图标 `accent × 0.8`、**release-inside 才 `Msg::OpenUrl`**、`cursor_icon` Pointer；宽度计算/点击区随图标纳入。
- **`HotkeyField`**：现有 hover/listening 底不变，补 `cursor_icon`（悬停时 Pointer）。

### 3. 历史列表 `src/ui/history_list.rs`

- **收藏星换掩码**：删除 `paint_star` / `fill_star_scanline` / `triangle_scanline` 及对应几何注释；在每行星区绘制 `IconKind::Star` 14px 掩码：
  - 已收藏 = `star_color()`（金黄）；
  - 未收藏仅行 hover 时 = `star_color_ghost()`（半透明金黄）；
  - 命中区、tooltip、点击切换 `Msg::TogglePin` 语义不变；`cursor_icon` 在星区上 Pointer（行 hover 也在行上 Pointer）。
- **类型 tag 加图标**（胶囊：圆角底已有）：
  - `Files` → `IconKind::File`、`RichText` → `IconKind::Edit`，图标 12px + 间距 2px + 原文字（11px）；
  - tag 宽计算 `icon(12)+gap(2)+text+2*pad` 与绘制/文本让位同源（`TAG_PAD_X` 不变）；行文本最大宽预算随之扣减；
  - `Image` 行保持「缩略图或无标签」。
- **图片无缩略图占位**：`Image` 条且 `thumb_cache` 无条目时，在左侧缩略图槽（`THUMB_SIZE` 44 区）居中画 `IconKind::Image` 20px（`text_secondary`），文本起点仍按 `lead_off`（有占位时 `THUMB_SIZE + THUMB_GAP` 让位，与有缩略图一致）。
- 空态提示（无搜索结果）本轮不改（Deferred）。

### 4. 依赖与联动

- danqing `dev` 推送后，clipboard `cargo update -p danqing` 钉新 rev（`Cargo.lock` 更新）；`Cargo.toml` 保持纯 git 依赖；本地 patch 临时用后删除。
- 框架升级自动带来的可见变化：设置卡 `CloseButton` × 变 `IconKind::Close` 掩码、排除名单 `IconInput` 放大镜变 `IconKind::Search` 掩码（`IconInput` 公共 API 不变）。

## Commands

```bash
cd F:/github/farm01/danqing-clipboard
cargo fmt
cargo clippy --all-targets -- -D warnings
cargo test
cargo run
```

提交前三件套：`cargo fmt` + `cargo clippy --all-targets -- -D warnings` + `cargo test` 全绿。

## Project Structure

```
src/ui/theme.rs           # 可能需要 pressed 派生色 helper（若复用现成 token 则不动）
src/ui/bottom_bar.rs      # 设置入口图标 + pressed + release 点击 + SETTINGS_W + cursor_icon
src/ui/history_list.rs    # Star 掩码替换 scanline、tag 图标、Image 占位、cursor_icon、测试
src/ui/settings.rs        # TabBar 图标 + CARD_WIDTH、按钮图标、排除删除 Close、规则 Retry、Link、HotkeyField、测试
Cargo.lock                # 钉含新框架能力的 danqing rev
```

## Code Style

- 注释/文档中文；无新增依赖；颜色只走 `theme.rs` / 框架 token（pressed 深化走既有派生口径，不写死新色值）。
- 自定义叶子绘制图标示例：

```rust
fn paint_icon(texts: &mut TextBatch, kind: IconKind, rect: Rect, color: Color) {
    let icon = Icon::themed(&theme(), kind).size(rect.size.width).color(color);
    icon.paint(rect, &mut RectBatch::new(), texts);
}
```

（`Widget::paint` 中 `rects` 可传实际批次；`Icon` 只推 `TextBatch` 实例。）

## Testing Strategy

先红后绿（既有测试为骨架改写/新增）：

1. **BottomBar**：设置区命中/点击/拖出语义（press→release）；paint 产 `IconKind::Settings` 掩码实例（`TextBatch::icon_mask_ids`）；pressed 态底色/文字色与 hover 不同；`SETTINGS_W` 布局锁（输入框与设置区不重叠）。
2. **TabBar**：五图标掩码 id 齐全（Settings/Keyboard/Lock/List/Info）；每格内容宽 ≤ 格宽（`CARD_WIDTH=384`）；hover 底绘制锁；点击切换消息保持。
3. **排除名单**：删除区 paint 产 `IconKind::Close`（不再有文本 `×` glyph）；删除 hover/pressed 颜色断言；release-inside 发 `ExclusionRemove`、press-only / 拖出不发；命中区仍右 24px。
4. **规则重置**：可点行重置区绘制 `IconKind::Retry`；release-inside 发 `ResetPasteRule`；默认行/非重置区不触发；格式列不重叠测试复核。
5. **Link**：绘制 `IconKind::Link`；release-inside 发 `OpenUrl`；hover 下划线 / pressed 色。
6. **历史列表**：pinned 星 paint 产 `IconKind::Star` 掩码（不再有 scanline rect 几何，`RectBatch` 少掉那些行）；hover unmatched 不画星；tag 图标（File/Edit）与文本布局不重叠；Image 无缩略图时产 `IconKind::Image` 实例；既有 marker/字体/缩略图测试零回退。
7. **框架升级回归**：`CloseButton` / `IconInput` 既有测试在 clipboard 全绿；`cargo test` 总通过数记录。
8. **变异验证（review）**：至少「TabBar 漏一枚图标」「删除钮误在 press 触发」「pinned/hover 星颜色反转」「规则重置图标改错」被测试抓红。

人工走查（用户）：

- W1 底层：设置入口图标+文字、hover/pressed/松开发消息；搜索/粘贴/收藏交互不变。
- W2 设置页：五页签图标+选中/hover；添加/清空/取消/确认清空图标；排除名单删除 hover/pressed；规则重置图标与 hover；关于链接图标与 pressed。
- W3 历史列表：收藏星金黄/幽灵两态、tooltip、点击收藏；文件/富文本标签图标；图片无缩略图占位；窗口 480 宽无溢出裁切。

## Success Criteria（可测）

1. 底栏设置入口 / 设置页五页签 / 排除名单删除 / 历史收藏星不再使用文本字符或手绘 scanline，全部走 `Icon` + `IconKind`；`history_list.rs` 中 `paint_star` / `fill_star_scanline` / `triangle_scanline` 删除。
2. 缺图标入口补全：底栏设置（Settings）、TabBar 五图标、ghost/清空/确认/取消按钮图标、规则重置（Retry）、Link（Link）、历史 tag（File/Edit）、Image 无缩略图占位（Image）。
3. 反馈：BottomBar 设置、排除删除、规则重置、Link 具备 hover + pressed + release-click + Pointer；TabBar 增 hover 底；HotkeyField / 历史星/行补 Pointer；即时动作保持原即时反馈。
4. 布局：`CARD_WIDTH=384`、`SETTINGS_W=72`、`RULE_RESET_W=64` 下所有既有布局测试（标签不溢出、不重叠、点击区一致）通过并新增宽度守卫。
5. 业务零变化：`Msg` 语义、数据层、热键、粘贴注入、排除/规则逻辑不变；`Cargo.toml` 仍纯 git 依赖 + `Cargo.lock` 钉新 rev。
6. 三件套全绿（`fmt` + `clippy --all-targets -- -D warnings` + `cargo test`）；新增/改写测试红→绿有记录；review 变异验证通过。
7. 人工走查 W1–W3 通过（结果回填 todo）。

## Boundaries

- **Always**：图标走框架 `Icon`/`IconKind`；颜色走 `theme.rs` token；改触发时序的控件同步改测试；三件套全绿；提交前无本地 patch、lock 钉远端 rev。
- **Ask first**：改 `CARD_WIDTH`/`SETTINGS_W` 以外的布局尺寸；改 `Msg` 集合或业务行为；新增依赖；动框架公开 API（本轮预期零框架改动）；danqing push。
- **Never**：手绘图标几何 / 文本字符图标；写死主题色；把 `.cargo/config.toml` patch 或不可复现 lock 提交进仓库；改 `focus-history.json` 数据格式。

## Out of Scope（Deferred）

- 搜索框左侧放大镜图标（占位/光标对齐常量牵连，placeholder 已足够）。
- 「暂停记录/恢复记录」动态图标（框架 `Button::icon` 静态；需框架 `bind_icon_kind`，另立框架 delta）。
- 历史列表无搜索结果空态组件化（`EmptyState`）。
- 框架 `Button`/`Tabs` 全局手型光标（属框架交互层，不在本产品模块）。
- 设置页其它结构重排、主题切换（剪贴板单浅色）。

## Open Questions

- **Q1**：danqing 本地 `dev` 已领先 origin（`041f4e6..bb24885` 共 8 个提交，含 icon-library / titlebar-caption / restore）；clipboard 钉新 rev 需要先 push。**是否授权 push danqing `dev`？**（或先本地 patch 验证、push 后再单独补 lock 提交。）→ ✅ 用户 2026-12-15「go」授权；已 push `1f2469c..bb24885`。
- **Q2**：`CARD_WIDTH` 360→384 与 `SETTINGS_W` 56→72 的轻微加宽是否接受？若要求卡宽不变可改「图标在上、文字在下」叠放方案（工量更大）。→ ✅ 接受（随「go」批准）。

## 交付回填（2026-12-15）

- **提交**：
  - danqing：`f0636c1`（本 spec）；push `1f2469c..bb24885`（icon-library / titlebar-caption / restore 资产）。
  - clipboard：`f7d9b1a`（plan/todo）→ `8d0a79d`（T0 钉 danqing `bb24885f`）→ `348b356`（T1 底栏）→ `66e02dc`（T2 历史列表）→ `939f728`（T3 TabBar）→ `f92c710`（T4 设置页其余控件）→ T5 收口提交（review 变异验证 + code-simplify + 回填）。
- **成功判据**：
  1. ✅ 底栏设置入口 `Settings` 掩码；设置页五页签 `Settings/Keyboard/Lock/List/Info`；排除删除 `Close`；历史收藏星 `Star`（`paint_star`/`fill_star_scanline`/`triangle_scanline` 已删）。
  2. ✅ 缺图标入口补全：底栏设置、TabBar 五图标、按钮（添加 Plus / 清空... Trash / 确认清空 Trash / 取消 Close）、规则重置 Retry、Link 图标、历史 tag（File/Edit）、Image 无缩略图占位（Image）。
  3. ✅ 反馈：BottomBar 设置 / 排除删除 / 规则重置 / Link 具备 hover + pressed + release-click + Pointer；TabBar hover 圆角浅底 + Pointer；HotkeyField Pointer；历史星/行 Pointer；即时动作保持原即时反馈。
  4. ✅ 布局：`CARD_WIDTH=384`、`SETTINGS_W=72`、`RULE_RESET_W=64`；布局/不重叠/点击区测试全过。
  5. ✅ 业务零变化：`Msg` 语义、数据层、热键、粘贴注入、排除/规则逻辑不变；`Cargo.toml` 纯 git 依赖 + `Cargo.lock` 钉 `bb24885fb95677c42e4c2c771f4ca33ed318d381`（无 path/patch）。
  6. ✅ 三件套全绿（`fmt --check` + `clippy --all-targets -- -D warnings` + `cargo test`：651 passed / 3 ignored，基线 635 → +16 新测；既有测试零回退）；测试红→绿记录在 todo；review 变异验证 4 组全捕获。
  7. ⏳ 人工走查 W1–W3 留用户执行（todo 末尾清单），机器侧收口不阻塞。
- **Review（含变异验证）**：
  - 变异 A：`TAB_ICONS[4]` 改重复 `Settings` → `tab_bar_paints_five_tab_icons` 红（`len 4` vs 5）；
  - 变异 B：排除删除按下即发 `ExclusionRemove` → `exclusion_delete_uses_close_mask_with_hover_pressed_and_release` 红（按下即出消息）；
  - 变异 C：pinned / hover 星色互换 → `pinned_star_paints_star_mask_without_scanline_rects` 红（pinned 星色断言失败）；
  - 变异 D：规则重置画 `Close` 而非 `Retry` → `rules_changed_row_paints_retry_icon` 红（`[9]` vs `[1]`）；
  - 过程修正：历史列表空态/图片注释与新实现对齐；`Link` 常量与结构文档注释归位。
- **code-simplify**：`ui/theme.rs` 增 `paint_icon(rects, texts, kind, rect, color)` 单点收口 8 处重复 `Icon::themed(...).size(...).color(...).paint(...)`；行为零变化；`Icon` 导入移入测试模块，非测试构建零未用告警。
- **备注**：`BottomBar` / `ExclusionList` / `RulesList` / `Link` 由 press 触发改 press→release（提供可见 pressed 态）；其余即时动作（点行粘贴、点星收藏、切页签、进热键监听）保持原触发时机。`RULE_RESET_W 48→64` 后标签/格式列布局测试同步复核通过。
