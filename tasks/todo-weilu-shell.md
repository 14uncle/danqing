# Todo：围炉所需框架肌肉（Text 换行 / Scrollable 跟随 / LogoKind::Weilu）

Source spec: `../danqing-weilu/SPEC-ui-theme-2026-12-03.md` · Plan: `tasks/plan-weilu-shell.md`

### F1 Text::wrap()

**Description：** `Text` 增加 `.wrap()`，复用 `text::break_lines`；默认关闭。
**Acceptance：**

- [x] 默认行为与既有完全一致
- [x] 换行宽度 = 约束上限，高度 = 行数 × 行高，`\n` 生效
- [x] 中文/英文/空内容/显式换行测试过（中英断行、显式换行、空内容、默认关）

**Verification：** `cargo test --lib widget::base::text`
**Files：** `src/widget/base/text.rs`、`examples/showcase.rs`
**Scope：** S

### F2 Scrollable::bind_follow_bottom

**Description：** revision 变化时把滚动偏移吸到底部，供聊天跟随新消息。
**Acceptance：**

- [x] revision 变化 → 偏移到最底；同 revision 保留手动位置
- [x] 内容不足一屏时为 0，越界钳制
- [x] 未绑定无行为

**Verification：** `cargo test --lib widget::view::scrollable`
**Files：** `src/widget/view/scrollable.rs`
**Scope：** S

### F3 LogoKind::Weilu

**Description：** 新增围炉 logo 变体：玉框 + 玻璃白 + 三块围坐玉件 + 中心朱砂火点。
**Acceptance：**

- [x] 变体与绘制分支落地，使用品牌玉色/玻璃白/朱砂三色
- [x] `logo_variant()` 返回正确
- [x] 既有六变体测试零回归

**Verification：** `cargo test --lib widget::title_bar`
**Files：** `src/widget/title_bar.rs`
**Scope：** S

### F4 showcase + 收口

**Description：** showcase 展示 wrap 与 Weilu logo；跑三件套并提交。
**Acceptance：**

- [x] showcase 可运行、两处示例可见
- [x] `cargo fmt` + `clippy -D warnings` + `cargo test --lib --tests` 全绿（724 lib + 集成全过）

**Verification：** 三件套命令
**Dependencies：** F1–F3
**Scope：** XS

## 人工闸

- [ ] 提交后向用户回报 commit sha，**等用户 push**
- [ ] push 完成后再回产品仓执行 P0 换钉
