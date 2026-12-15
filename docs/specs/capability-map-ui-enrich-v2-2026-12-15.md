# Capability Map: UI 丰富化 V2（图标补全 + 标题栏 + 交互反馈）

Status: **implemented**（2026-12-15 五个模块全部交付；2026-12-15 用户裁决：① clipboard 改码——用户每日在用；② IconPark 源可拉取；③ 新增清单与反馈深度按建议）

依据：用户 2026-12-15「UI 丰富化」四条——① 过一遍 clipboard / loglens / weilu 缺图标与将就图标，框架图标库按需补全；② 标题栏右侧最小化 / 最大化 / 还原 / 关闭图标替换自绘；③ agent 补充；④ 能点击操作的地方加上 UI 反馈。

纪律：每个 module 按农场五阶段 `spec → plan → build → review → code-simplify` 推进；本文件只定模块边界、依赖方向与构建顺序，不写实现。

## 模块表

| Module id | 职责 | 依赖 |
|---|---|---|
| `icon-library` | 框架图标库按需补全（8 枚：Minimize / Maximize / Restore / Eye / EyeClose / Keyboard / Merge / Columns）+ 收编框架将就图标（`IconInput` 私有 Magnifier/Eye、`CloseButton` × 手绘 → 掩码） | — |
| `titlebar-caption` | 框架 `TitleBar` Standard / TrafficLights 三键符号改 `push_icon` 掩码，删手绘 `paint_button_symbol` / `paint_hollow_square`；补 TrafficLights pressed 反馈 | `icon-library` |
| `clipboard-adoption` | 剪贴板：设置页签 / 底栏设置入口 / 排除名单删除 × / 收藏星补图标；反馈补齐（删除 × 自身 hover/pressed、TabBar pressed、可点区手型） | `icon-library`、`titlebar-caption`（经框架 push 后的 lock） |
| `loglens-adoption` | LogLens：将就字形（⚙ 设置、← 换个字段、↻ 重跑）换图标；底栏 / 表头 / 过滤栏纯文字入口补图标 + hover 底 / pressed / 手型；Warn toast 补反馈 | 同上 |
| `weilu-adoption` | 围炉：附件 × / 占位图 / 折叠箭头 / 议题删除 × / 「→」前缀换图标；空态 chips 与向导钮补图标；NoticeToast / TopicList / MessageList pressed 反馈补齐 | 同上 |

**构建顺序**：`icon-library` → `titlebar-caption` →（danqing 两模块提交并 push）→ `clipboard-adoption` ∥ `loglens-adoption` ∥ `weilu-adoption`

## 跨模块契约

- 新增图标一律 IconPark outline 掩码（源 commit `8dc132d`），走既有 `manifest.txt → gen_iconpark_svg.py → gen_icon_masks → gen_icon_assets.py → IconKind::ALL` 管线；禁止新手绘图标几何。
- `IconKind` 只追加到 `ALL` 末尾，既有 60 枚名字 / 顺序 / id 不变。
- 标题栏符号与产品图标全部经 `TextBatch::push_icon`（文本层）绘制，层级、DPI、tint 由文本管线保证。
- 交互反馈统一口径（农场「交互反馈硬规则」落地）：
  - 可点元素必须有可见反馈（hover 底色或色变至少其一）；
  - 有 hover 的补 pressed（底色 / 文字加深，沿用框架 Button 的 0.7 色阶 / 0.85 底阶口径）与 `CursorIcon::Pointer` 手型；
  - 反馈颜色一律走 `Theme` token 或既有派生口径，不在产品里写死新颜色；
  - 一个交互语义只在承载组件里画一次，不重复叠反馈。
- 跨仓链路：danqing 提交并 push → 各产品仓 `cargo update -p danqing` 钉 `Cargo.lock` → 产品提交。顺序不能反。
- 每个新图标 / 新反馈形态必须有测试锁（paint 产出断言或状态断言）并在各仓 showcase / 走查可见。

## 用户裁决记录（2026-12-15）

| # | 问题 | 裁决 |
|---|---|---|
| 1 | clipboard 已终止仓是否改码 | **改**——用户每日在用 |
| 2 | IconPark 源可达性 | `https://iconpark.oceanengine.com/official` 与 `https://github.com/bytedance/iconpark` 均可访问（本机 curl 需 `--ssl-no-revoke` 绕过 Windows schannel 吊销检查）；构建期拉取，不入仓 |
| 3 | 新增图标清单 | `Minimize`(minus)、`Maximize`(square)、`Restore`(copy)、`Eye`(preview-open)、`EyeClose`(preview-close)、`Keyboard`(keyboard)、`Merge`(merge)、`Columns`(column)，8 枚全采纳 |
| 4 | 反馈改造深度 | 三产品全部可点入口过一遍（含 toast 点消、纯文字入口、自定义行/删除钮） |

## 风险

1. `gen_icon_masks` 重跑会重写全部掩码——需核对既有 60 枚零 diff（resvg 同版本应字节一致），避免顺带污染资产。
2. `Restore` 复用 IconPark `copy` 源：与 `IconKind::Copy` 共用同一掩码文件（语义不同、字形同族，IconPark copy 即两枚叠放圆角方框）；若不接受再换源或自造，在 `titlebar-caption` 走查裁决。
3. 剪贴板自定义绘制面多（底栏 / 页签 / 列表 / 规则 / 排除名单），反馈口径需逐面核对，避免只改图标不改反馈。
4. 三产品各自自定义行控件较多，pressed 状态引入要保证不破坏既有 hover / 选中 / 禁用层级。

## 交付记录（2026-12-15）

| Module id | Spec | 状态 |
|---|---|---|
| `icon-library` | `SPEC-icon-library-2026-12-15.md`（Restore 视觉修订见 `SPEC-restore-icon-2026-12-15.md`） | implemented（danqing `bb24885`，已 push） |
| `titlebar-caption` | `SPEC-titlebar-caption-2026-12-15.md` | implemented（随 danqing `bb24885` 交付） |
| `clipboard-adoption` | `SPEC-clipboard-adoption-2026-12-15.md` | implemented（danqing-clipboard `dev` `f7d9b1a..6100192`） |
| `loglens-adoption` | `SPEC-loglens-adoption-2026-12-15.md` | implemented（danqing-log `dev` `9f5319d..94bd7be`，607 passed / 3 ignored） |
| `weilu-adoption` | `SPEC-weilu-adoption-2026-12-15.md` | implemented（danqing-weilu `dev` `9a70394..bc1a57e`，576 passed / 0 failed） |

人工走查项（各 spec 交付记录 W 段）留用户实机执行；三产品 lock 均钉 danqing `bb24885fb95677c42e4c2c771f4ca33ed318d381`。
