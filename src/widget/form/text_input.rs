//! @author 十四叔
//! @date 2026/07/17

//! TextInput 组件：单行可编辑文本。
//!
//! 支持光标、选区、键盘编辑、IME preedit 显示与 commit 插入；
//! 可选密文掩码（[`TextInput::masked`]，显示层替换为 *，内部值与编辑行为不变）。

use std::any::Any;
use std::borrow::Cow;
use std::cell::Cell;

use crate::app::AnimationCtx;
use crate::event::{Event, ImeEvent, Key, MouseButton, NamedKey};
use crate::render::{RectBatch, TextBatch};
use crate::text::FontFamily;
use crate::widget::form::text_editor::TextEditor;
use crate::widget::{EventResult, MsgQueue, Widget};
use crate::{Color, Constraints, Edges, LightTheme, Rect, Size, Theme};

/// 光标闪烁周期 (秒)。
const BLINK_PERIOD: f32 = 0.5;

/// 密文掩码字形 (星号 *): 显示层替换用，每个正文字符一个掩码（chat-ui-polish R-7：● 嫌重改星号）。
const MASK_CHAR: char = '*';

/// 掩码串：每个字符一个 [`MASK_CHAR`]。
fn mask_repeat(len: usize) -> String {
    MASK_CHAR.to_string().repeat(len)
}

/// 显示文本：掩码态下正文替换为掩码串（每字符一个 *），明文态原样（零拷贝）。
///
/// 只换**显示层**——内部值、`value()`、`on_change` 一律走原文。
fn display_of(text: &str, masked: bool) -> Cow<'_, str> {
    if masked {
        Cow::Owned(mask_repeat(text.chars().count()))
    } else {
        Cow::Borrowed(text)
    }
}

/// 主题绑定：每帧从应用状态产出随主题流动的颜色。
type ThemeBinding = Box<dyn Fn(&dyn Any) -> TextInputColors>;

/// 清空信号绑定: rev 计数, 值变化即清空正文。
type ClearBinding = Box<dyn Fn(&dyn Any) -> u64>;

/// 掩码显示绑定: 每帧从应用状态读取是否掩码 (true = 密文 *)。
type MaskedBinding = Box<dyn Fn(&dyn Any) -> bool>;
/// 占位色绑定: 每帧从应用状态取占位色 (产品侧接主题次级色)。
type PlaceholderBinding = Box<dyn Fn(&dyn Any) -> Color>;

/// 随主题流动的输入框颜色子集 (构建后仍可经 [`TextInput::bind_theme`] 每帧刷新)。
///
/// **为什么需要它**: 视图树只在启动时构建一次, `themed(&theme)` 烘进去的颜色
/// 不会跟着运行时切主题走 —— 暗色主题下用浅色主题的正文色打字, 就是
/// (51,51,51) 压在 (38,38,43) 的栏底上, WCAG 对比度 **1.19**, 等于看不见。
///
/// **`placeholder_color` 有意不在其中**: 它在 `themed()` 里是固定的中性灰
/// `(160,160,160)`, **本来就不随主题走** (中性灰在两个主题上都可用)。把它塞进来
/// 会顺带改掉所有其它产品的占位色 —— 那不是本次要动的东西。
///
/// 形状与 [`crate::widget::TitleBar::bind_theme`] 一致 —— 后续组件要补时请沿用。
#[derive(Debug, Clone, Copy, PartialEq)]
struct TextInputColors {
    text: Color,
    background: Color,
    selection: Color,
    caret: Color,
    border: Color,
    focus_border: Color,
}

impl TextInputColors {
    /// 从主题解析 —— `themed` 与 `bind_theme` **共用这一份**, 免得两处各写一套口径。
    fn from_theme(theme: &impl Theme) -> Self {
        Self {
            text: theme.text_primary(),
            background: theme.surface_input(),
            selection: theme.selection(),
            caret: theme.caret(),
            border: theme.border(),
            focus_border: theme.accent(),
        }
    }
}

/// 单行文本输入组件。
pub struct TextInput {
    /// 共享文本编辑状态。
    editor: TextEditor,
    /// 主题绑定 (每帧刷新随主题流动的颜色; 见 [`TextInput::bind_theme`])。
    theme_binding: Option<ThemeBinding>,
    /// 清空信号绑定 (见 [`TextInput::bind_clear`])。
    clear_binding: Option<ClearBinding>,
    /// 上次见到的清空代次。
    last_clear_rev: u64,
    /// 密文掩码显示 (见 [`TextInput::masked`])：true 时显示 *，内部值不变。
    masked: bool,
    /// 回车回调 (见 [`TextInput::on_enter`]；IME 合成期不触发)。
    enter_cb: Option<Box<dyn Fn() -> Box<dyn std::any::Any>>>,
    /// 掩码显示绑定 (每帧取态; 见 [`TextInput::bind_masked`])。
    masked_binding: Option<MaskedBinding>,
    /// 是否获得焦点。
    focused: bool,
    /// 字体大小。
    font_size: u16,
    /// 文本字族（SPEC-ui-type-hierarchy）：内容/掩码/preedit 的 measure 与 paint
    /// 同族；默认 Mono。
    font_family: FontFamily,
    /// 斜体覆盖（SPEC-widget-italic）：None = 沿用显式族原值。
    italic: Option<bool>,
    /// 占位符等辅助文字字族（字重分层低档）；默认 Mono。
    aux_font_family: FontFamily,
    /// 文本颜色。
    color: Color,
    /// 背景色。
    background: Color,
    /// 选中背景色。
    selection_color: Color,
    /// 光标颜色。
    caret_color: Color,
    /// 内边距。
    padding: Edges,
    /// 背景圆角半径。
    radius: f32,
    /// 边框颜色。
    border_color: Color,
    /// 获得焦点时的边框颜色。
    focus_border_color: Color,
    /// 边框粗细。
    border_width: f32,
    /// 关闭自绘背景与边框: 由外层容器绘制外壳, 组件只管文本/光标/选区/IME。
    chromeless: bool,
    /// 显式宽度 (未指定则按约束上限)。
    width: Option<f32>,
    /// layout/paint 缓存：自身绝对矩形。
    area: Cell<Rect>,
    /// 每个字符右侧的 x 偏移 (用于鼠标点击定位光标与 IME 区域)。
    char_offsets: Vec<f32>,
    /// 行高 (用于 IME 区域与光标高度)。
    line_height: f32,
    /// 垂直内边距 (由 control_height 和行高动态计算，保证精确对齐)。
    vertical_pad: f32,
    /// 光标可见性 (由动画控制闪烁)。
    caret_visible: bool,
    /// IME 合成文本 (显示在光标处，带下划线)。
    preedit: Option<String>,
    /// 鼠标拖拽选区状态。
    dragging: bool,
    /// 占位文字 (空态显示, 居中, 可经 offset 微调垂直位置)。
    placeholder: Option<String>,
    /// 占位文字颜色。
    placeholder_color: Color,
    /// 占位色绑定 (每帧刷新; 见 [`TextInput::bind_placeholder_color`])。
    placeholder_binding: Option<PlaceholderBinding>,
    /// 占位文字相对正常 baseline 的垂直偏移 (正=下, 负=上)。
    /// 产品层可据此微调占位文字位置, 不影响光标/输入文字。
    placeholder_offset: f32,
    /// 标准控件高度 (来自 Theme token)。
    control_height: f32,
}

impl TextInput {
    /// 创建文本输入框，使用默认浅色主题 token。
    pub fn new() -> Self {
        Self::themed(&LightTheme)
    }

    /// 使用指定主题创建文本输入框。
    pub fn themed(theme: &impl Theme) -> Self {
        let colors = TextInputColors::from_theme(theme);
        Self {
            editor: TextEditor::new(),
            theme_binding: None,
            clear_binding: None,
            last_clear_rev: 0,
            masked: false,
            enter_cb: None,
            masked_binding: None,
            focused: false,
            font_size: theme.font_size_body(),
            font_family: FontFamily::Mono,
            italic: None,
            aux_font_family: FontFamily::Mono,
            color: colors.text,
            background: colors.background,
            selection_color: colors.selection,
            caret_color: colors.caret,
            padding: Edges::symmetric(theme.spacing_md(), theme.spacing_sm()),
            radius: theme.radius_sm(),
            border_color: colors.border,
            focus_border_color: colors.focus_border,
            border_width: 1.0,
            chromeless: false,
            width: None,
            area: Cell::new(Rect::default()),
            char_offsets: Vec::new(),
            line_height: 0.0,
            vertical_pad: 0.0,
            caret_visible: true,
            preedit: None,
            dragging: false,
            placeholder: None,
            placeholder_color: Color::from_srgb8(160, 160, 160),
            placeholder_binding: None,
            placeholder_offset: 0.0,
            control_height: theme.control_height(),
        }
    }

    /// 绑定主题：每帧从应用状态重取主题，刷新随主题流动的颜色
    /// (正文/底色/选区/光标/边框/焦点边框); 其余规格 (字号、内边距、圆角、
    /// 控件高度、占位色) 保持构建时的值 —— 见 [`TextInputColors`] 关于占位色的说明。
    ///
    /// **构建态的颜色不会跟随运行时切主题** —— 视图树只建一次。产品侧若要支持
    /// 明暗切换, 必须挂上这个绑定。形状与 [`crate::widget::TitleBar::bind_theme`] 一致。
    pub fn bind_theme<S: 'static, T: Theme + 'static>(
        mut self,
        f: impl Fn(&S) -> T + 'static,
    ) -> Self {
        self.theme_binding = Some(Box::new(move |state: &dyn Any| {
            let state = state
                .downcast_ref::<S>()
                .expect("TextInput 主题绑定的状态类型不匹配");
            TextInputColors::from_theme(&f(state))
        }));
        self
    }

    /// 绑定占位色: 每帧从应用状态取色 (明暗切换时占位符跟随主题次级色)。
    pub fn bind_placeholder_color<S: 'static>(mut self, f: impl Fn(&S) -> Color + 'static) -> Self {
        self.placeholder_binding = Some(Box::new(move |state: &dyn Any| {
            let state = state
                .downcast_ref::<S>()
                .expect("TextInput 占位色绑定的状态类型不匹配");
            f(state)
        }));
        self
    }

    /// 绑定清空信号: 每帧读 rev 值, **变化即清空正文** (首次同步与同值不清)。
    /// 「应用侧触发清空」(如激活成功后清掉 key 输入框) 的机制 —— 与
    /// danqing-log 产品侧 `Bar::bind_clear_filter/search` 同源, 此处下沉为框架机制
    /// (2026-09-19, SPEC-v1x-licensing 安全评审修复)。
    pub fn bind_clear<S: 'static>(mut self, f: impl Fn(&S) -> u64 + 'static) -> Self {
        self.clear_binding = Some(Box::new(move |state: &dyn Any| {
            let state = state
                .downcast_ref::<S>()
                .expect("TextInput 清空绑定的状态类型不匹配");
            f(state)
        }));
        self
    }

    /// 密文掩码显示（密码框）：正文与 IME 合成文本一律显示为 ●（每字符一个），
    /// 内部值、`value()`、`on_change`、光标/选区/点击定位行为全部不变
    /// （几何按掩码字宽走，显示与定位自洽）。
    ///
    /// 默认 false（明文，既有产品观感不变）。视图树只建一次——运行时切换
    /// 明文/密文用 [`Self::bind_masked`]。
    pub fn masked(mut self, masked: bool) -> Self {
        self.masked = masked;
        self
    }

    /// 绑定掩码态：每帧从应用状态重取（如 `|app| !app.key_reveal`），
    /// 明文⇄密文切换即时生效。形状与 [`Self::bind_clear`] 一致。
    pub fn bind_masked<S: 'static>(mut self, f: impl Fn(&S) -> bool + 'static) -> Self {
        self.masked_binding = Some(Box::new(move |state: &dyn Any| {
            let state = state
                .downcast_ref::<S>()
                .expect("TextInput 掩码绑定的状态类型不匹配");
            f(state)
        }));
        self
    }

    /// 当前正文色 —— 供产品侧回归锁断言「颜色是否跟着主题走」。
    #[doc(hidden)]
    pub fn text_color(&self) -> Color {
        self.color
    }

    /// 设置文本内容。
    pub fn text(mut self, text: impl Into<String>) -> Self {
        self.editor.set_text(text);
        self
    }

    /// 设置字号。
    pub fn font_size(mut self, size: u16) -> Self {
        self.font_size = size;
        self
    }

    /// 设置文本字族（SPEC-ui-type-hierarchy）：measure 与 paint 同族。
    /// 默认 [`FontFamily::Mono`]（行为不变）。
    pub fn font_family(mut self, family: FontFamily) -> Self {
        self.font_family = family;
        self
    }

    /// 设置主文本斜体态（SPEC-widget-italic）：内容、掩码与 IME preedit
    /// 保留基族/字重切换真斜体脸；占位符辅助族不受影响。
    ///
    /// 未调用时沿用显式族原值；`false` 强制同字重直立；目标脸不存在时
    /// 保持原族。与 [`Self::font_family`] 的调用顺序无关。
    pub fn italic(mut self, italic: bool) -> Self {
        self.italic = Some(italic);
        self
    }

    /// 当前主文本有效字族：仅显式设置斜体旋钮时覆盖原族。
    fn effective_font_family(&self) -> FontFamily {
        self.italic.map_or(self.font_family, |italic| {
            self.font_family.with_italic(italic)
        })
    }

    /// 设置占位符等辅助文字字族（字重分层低档）；默认 [`FontFamily::Mono`]。
    pub fn aux_font_family(mut self, family: FontFamily) -> Self {
        self.aux_font_family = family;
        self
    }

    /// 设置文本颜色。
    pub fn color(mut self, color: Color) -> Self {
        self.color = color;
        self
    }

    /// 设置背景色。
    pub fn background(mut self, color: Color) -> Self {
        self.background = color;
        self
    }

    /// 设置光标颜色 (深色主题下 theme.caret() 对比度不足时显式指定)。
    pub fn caret_color(mut self, color: Color) -> Self {
        self.caret_color = color;
        self
    }

    /// 设置选中背景色 (深色主题下 theme.selection() 偏暗时显式指定)。
    pub fn selection_color(mut self, color: Color) -> Self {
        self.selection_color = color;
        self
    }

    /// 设置背景圆角半径。
    pub fn radius(mut self, radius: f32) -> Self {
        self.radius = radius;
        self
    }

    /// 设置显式宽度。
    pub fn width(mut self, width: f32) -> Self {
        self.width = Some(width);
        self
    }

    /// 设置内边距 (文本起点与外框边缘的间距)。
    ///
    /// chromeless 场景下外层容器自绘占位文字/外壳时,
    /// 用同一份 padding 对齐两侧的文字起点, 避免光标与占位文字错位。
    pub fn padding(mut self, padding: Edges) -> Self {
        self.padding = padding;
        self
    }

    /// 设置占位文字与颜色 (文本为空且无 IME 合成时显示)。
    ///
    /// 占位文字默认与正常文字同 baseline (居中);
    /// 可经 [`Self::placeholder_offset`] 微调垂直位置, 不影响光标/输入文字。
    pub fn placeholder(mut self, text: impl Into<String>, color: Color) -> Self {
        self.placeholder = Some(text.into());
        self.placeholder_color = color;
        self
    }

    /// 占位文字垂直偏移 (逻辑像素, 正=下, 负=上)。
    ///
    /// 相对正常 baseline 偏移, 仅影响占位文字, 不影响光标与输入文字。
    /// 典型用法: 产品层需要占位文字靠下对齐时传正值。
    pub fn placeholder_offset(mut self, offset: f32) -> Self {
        self.placeholder_offset = offset;
        self
    }

    /// 关闭自绘背景与边框: 外壳 (底色/边框/焦点态描边) 交由外层容器绘制,
    /// 组件只负责文本、光标、选区与 IME preedit。
    ///
    /// 焦点态描边由外层经 [`Self::is_focused`] 查询后画在自己的外壳矩形上,
    /// 避免组件在内缩的文字区里再画一圈小边框 (双框)。
    pub fn chromeless(mut self) -> Self {
        self.chromeless = true;
        self
    }

    /// 是否持有键盘焦点 (供外层容器绘制焦点态外壳)。
    pub fn is_focused(&self) -> bool {
        self.focused
    }

    /// 是否有进行中的 IME 合成 (preedit 未上屏)。
    ///
    /// 合成期间 `value()` 仍为空 —— 外层容器画占位文字时须连同此状态判断,
    /// 否则占位文字与拼音字母重叠, 直到候选词上屏才消失。
    pub fn is_composing(&self) -> bool {
        self.preedit.is_some()
    }

    /// 设置文本变化回调 (每次编辑后触发)。
    pub fn on_change<M: 'static>(mut self, f: impl Fn(&str) -> M + 'static) -> Self {
        self.editor = self.editor.on_change(f);
        self
    }

    /// 设置回车回调（回车触发一次；**IME 合成期回车只上屏不触发**——中文
    /// 输入的选词回车不得误发，见 chat-ui-polish P-1）。
    pub fn on_enter<M: 'static>(mut self, f: impl Fn() -> M + 'static) -> Self {
        self.enter_cb = Some(Box::new(move || Box::new(f())));
        self
    }

    /// 当前文本 (不含 preedit)。
    pub fn value(&self) -> &str {
        self.editor.text()
    }

    /// 清空文本 (可撤销)。
    ///
    /// 保留组件实例与焦点状态 —— 需要「清空输入」时不要用新建实例替代:
    /// FocusIn 只派发一次, 新实例永远等不到焦点态 (光标不显示)。
    ///
    /// 不产生 `on_change` 消息: 应用状态侧须自行同步清空 (下帧 bind 也会纠回)。
    pub fn clear(&mut self) {
        self.editor.select_all();
        self.editor.cut_selection();
        self.preedit = None;
    }

    /// 设置文本内容 (可撤销)。
    ///
    /// 替换全部文本并把光标移到末尾。不产生 `on_change` 消息:
    /// 应用状态侧须自行同步 (下帧 bind 也会纠回)。
    pub fn set_text(&mut self, text: impl Into<String>) {
        self.editor.set_text(text);
        self.preedit = None;
    }

    /// 替换占位文字, 保留焦点与输入状态。
    pub fn set_placeholder(&mut self, text: impl Into<String>) {
        self.placeholder = Some(text.into());
    }

    /// 全选文本 (光标移到末尾, 锚点留在起点)。
    ///
    /// 给「回到输入框」这类**重复按同一个键**的场景用: 光标已在框里时,
    /// 全选让用户直接覆写, 而不必先把旧草稿删干净。deselect 走
    /// [`Self::clear`] 或让用户自己按方向键。
    pub fn select_all(&mut self) {
        self.editor.select_all();
    }

    /// 光标位置 (测试用)。
    #[cfg(test)]
    pub(crate) fn cursor(&self) -> usize {
        self.editor.cursor()
    }

    /// 设置光标位置 (测试用)。
    #[cfg(test)]
    pub(crate) fn set_cursor(&mut self, cursor: usize) {
        self.editor.set_cursor(cursor);
    }

    /// 选区锚点 (测试用)。
    #[cfg(test)]
    pub(crate) fn anchor(&self) -> usize {
        self.editor.anchor()
    }

    /// 设置选区锚点 (测试用)。
    #[cfg(test)]
    pub(crate) fn set_anchor(&mut self, anchor: usize) {
        self.editor.set_anchor(anchor);
    }

    /// 当前背景色 (测试用)。
    #[cfg(test)]
    pub(crate) fn background_color(&self) -> Color {
        self.background
    }

    /// 当前文本颜色 (测试用)。
    #[cfg(test)]
    pub(crate) fn text_color_value(&self) -> Color {
        self.color
    }

    /// 当前圆角半径 (测试用)。
    #[cfg(test)]
    pub(crate) fn radius_value(&self) -> f32 {
        self.radius
    }

    /// 当前标准控件高度 (测试用)。
    #[cfg(test)]
    pub(crate) fn control_height_value(&self) -> f32 {
        self.control_height
    }

    /// 当前垂直内边距 (测试用)。
    #[cfg(test)]
    pub(crate) fn vertical_pad_value(&self) -> f32 {
        self.vertical_pad
    }

    /// 在光标处插入文本。
    fn insert(&mut self, text: &str) {
        self.editor.insert(text);
    }

    /// 通知应用文本已变化。
    fn notify_change(&self, msgs: &mut MsgQueue) {
        self.editor.notify_change(msgs);
    }

    /// 删除当前选区 (若存在，测试用)。
    #[cfg(test)]
    fn delete_selection(&mut self) {
        self.editor.delete_selection();
    }

    /// 撤销上一次编辑。
    fn undo(&mut self) -> bool {
        self.editor.undo()
    }

    /// 重做上一次撤销。
    fn redo(&mut self) -> bool {
        self.editor.redo()
    }

    /// 选区范围 (起点，终点),保证 start <= end。
    fn selection_range(&self) -> (usize, usize) {
        self.editor.selection_range()
    }

    /// 测量到给定字符索引的文本宽度。
    fn measure_to(&self, _texts: &mut TextBatch, char_idx: usize) -> f32 {
        if char_idx == 0 {
            return 0.0;
        }
        self.char_offsets.get(char_idx - 1).copied().unwrap_or(0.0)
    }

    /// 将本地 x 坐标 (相对于文本起点) 转换为字符索引。
    fn hit_to_index(&self, local_x: f32) -> usize {
        if self.char_offsets.is_empty() {
            return 0;
        }
        self.char_offsets
            .partition_point(|offset| *offset <= local_x)
            .min(self.char_offsets.len())
    }

    fn move_cursor(&mut self, delta: isize, extend_selection: bool) {
        self.editor.move_cursor(delta, extend_selection);
    }
}

impl Default for TextInput {
    fn default() -> Self {
        Self::new()
    }
}

impl Widget for TextInput {
    fn sync(&mut self, state: &dyn Any) {
        if let Some(binding) = &self.clear_binding {
            let rev = binding(state);
            if rev != self.last_clear_rev {
                self.last_clear_rev = rev;
                if !self.editor.text().is_empty() {
                    self.set_text("");
                }
                self.preedit = None;
            }
        }
        if let Some(binding) = &self.masked_binding {
            self.masked = binding(state);
        }
        if let Some(binding) = &self.theme_binding {
            let c = binding(state);
            self.color = c.text;
            self.background = c.background;
            self.selection_color = c.selection;
            self.caret_color = c.caret;
            self.border_color = c.border;
            self.focus_border_color = c.focus_border;
        }
        if let Some(binding) = &self.placeholder_binding {
            self.placeholder_color = binding(state);
        }
    }

    fn animate(&mut self, ctx: &AnimationCtx) {
        if self.focused {
            let t = ctx.elapsed.as_secs_f32();
            self.caret_visible = (t % (BLINK_PERIOD * 2.0)) < BLINK_PERIOD;
        } else {
            self.caret_visible = false;
        }
    }

    fn layout(&mut self, constraints: Constraints, texts: &mut TextBatch) -> Size {
        let font_family = self.effective_font_family();
        // 显示文本 (掩码态为 ● 串): 测量与字符偏移一律按显示走,
        // 光标/选区/点击定位才与画出来的字形自洽。
        let display = display_of(self.editor.text(), self.masked);
        let content_width = texts.measure_in(font_family, &display, self.font_size);
        let line_height = texts.line_height_in(font_family, f32::from(self.font_size));
        let height = self.control_height;
        let vertical_pad = ((height - line_height) / 2.0).max(0.0);
        let width = self
            .width
            .unwrap_or(constraints.max_width)
            .max(content_width + self.padding.horizontal());
        let size = constraints.constrain(Size::new(width, height));
        self.area.set(Rect::new(crate::Point::ZERO, size));
        self.line_height = line_height;
        self.vertical_pad = vertical_pad;

        // 缓存每个字符右侧的 x 偏移，用于鼠标点击定位光标。
        self.char_offsets.clear();
        let mut x = 0.0f32;
        for ch in display.chars() {
            x += texts.measure_in(font_family, &ch.to_string(), self.font_size);
            self.char_offsets.push(x);
        }
        size
    }

    fn paint(&self, area: Rect, rects: &mut RectBatch, texts: &mut TextBatch) {
        let font_family = self.effective_font_family();
        // 缓存绝对矩形，供 IME 区域与后续事件使用。
        self.area.set(area);

        // 背景与边框共用同一份像素对齐几何：轮廓精确重合 (贴合),
        // 且 1px 描边落在完整像素行上满强度渲染 (底边发虚的根因对策)。
        // chromeless 模式下外壳由外层容器绘制, 这里跳过。
        if !self.chromeless {
            let surface = area.snap_to_pixels();
            rects.push_rect(surface, self.background, self.radius);

            // 边框：聚焦时使用 accent，否则使用默认边框色。
            let border_color = if self.focused {
                self.focus_border_color
            } else {
                self.border_color
            };
            rects.push_rounded_border(surface, border_color, self.radius, self.border_width);
        }

        // 文本起点
        let text_x = area.origin.x + self.padding.left;
        let baseline = area.origin.y
            + self.vertical_pad
            + texts.ascent_in(font_family, f32::from(self.font_size));

        // 内容裁剪 (2026-09-20 danqing-log 人工验收): 单行输入没有横滚机制,
        // 长文本 (粘贴 262 字符的 license key) 会越出框体盖到界面上 ——
        // 字形/选区/preedit/光标一律裁进边框内侧。横向「随光标滚动」是
        // 更大的功能, 需要时另立; 先把「绝不越界」钉死。
        let clip = Rect::from_xywh(
            area.origin.x + self.border_width,
            area.origin.y,
            (area.size.width - 2.0 * self.border_width).max(0.0),
            area.size.height,
        );
        rects.push_clip(clip);
        texts.push_clip(clip);

        // 选区高亮
        let (sel_start, sel_end) = self.selection_range();
        if sel_start < sel_end && self.focused {
            let x0 = text_x + self.measure_to(texts, sel_start);
            let x1 = text_x + self.measure_to(texts, sel_end);
            rects.push_rect(
                Rect::from_xywh(
                    x0,
                    area.origin.y + self.vertical_pad,
                    x1 - x0,
                    self.line_height,
                ),
                self.selection_color,
                0.0,
            );
        }

        // 基础文本 (掩码态为 ● 串 —— 显示层替换, 内部值不变)
        texts.push_text_in(
            font_family,
            &display_of(self.editor.text(), self.masked),
            text_x,
            baseline,
            self.font_size,
            self.color,
        );

        // 占位文字: 空态 + 无 IME 合成时显示, 可经 offset 微调垂直位置
        if self.editor.text().is_empty() && self.preedit.is_none() {
            if let Some(placeholder) = &self.placeholder {
                texts.push_text_in(
                    self.aux_font_family,
                    placeholder,
                    text_x,
                    baseline + self.placeholder_offset,
                    self.font_size,
                    self.placeholder_color,
                );
            }
        }

        // preedit 文本与下划线 (掩码态合成文本同样显示掩码, 不泄字)
        if let Some(preedit) = &self.preedit {
            let pre_display = display_of(preedit, self.masked);
            let pre_x = text_x + self.measure_to(texts, self.editor.cursor());
            texts.push_text_in(
                font_family,
                &pre_display,
                pre_x,
                baseline,
                self.font_size,
                self.color,
            );
            let pre_width = texts.measure_in(font_family, &pre_display, self.font_size);
            let underline_y =
                baseline + texts.line_height_in(font_family, f32::from(self.font_size)) * 0.15;
            rects.push_rect(
                Rect::from_xywh(pre_x, underline_y, pre_width, 1.0),
                self.color,
                0.0,
            );
        }

        // 光标。组合期画在 preedit **之后**：画在组合起点时，屏上唯一的
        // 文字就是 preedit，光标看起来像「跑到了正文最前面」（2026-12-07
        // 围炉实录「录入中文过程光标始终跑到前面」）。
        if self.focused && self.caret_visible {
            let preedit_w = self.preedit.as_ref().map_or(0.0, |preedit| {
                texts.measure_in(
                    font_family,
                    &display_of(preedit, self.masked),
                    self.font_size,
                )
            });
            let caret_x = text_x + self.measure_to(texts, self.editor.cursor()) + preedit_w;
            let caret_height = texts.line_height_in(font_family, f32::from(self.font_size));
            let caret_y = area.origin.y + self.vertical_pad;
            rects.push_rect(
                Rect::from_xywh(caret_x, caret_y, 2.0, caret_height),
                self.caret_color,
                0.0,
            );
        }

        texts.pop_clip();
        rects.pop_clip();
    }

    fn event(&mut self, event: &Event, area: Rect, msgs: &mut MsgQueue) -> EventResult {
        // IME 组合期键盘归输入法：preedit 未上屏前，方向/退格/空格/快捷键一律
        // 不落到编辑器（否则 Ctrl+Z 等会在组合中途清走正文、光标跳回行首，
        // preedit 随之画到正文前面；2026-12-07 围炉实录）。
        if self.preedit.is_some() && matches!(event, Event::Key { pressed: true, .. }) {
            return EventResult::Consumed;
        }
        let mut changed = false;
        let result = match event {
            Event::FocusIn => {
                self.focused = true;
                self.caret_visible = true;
                EventResult::Consumed
            }
            Event::FocusOut => {
                self.focused = false;
                self.preedit = None;
                self.dragging = false;
                EventResult::Consumed
            }
            Event::Key {
                key,
                pressed: true,
                shift,
                ctrl,
                ..
            } => match key {
                Key::Character(s) if !ctrl => {
                    self.insert(s);
                    changed = true;
                    EventResult::Consumed
                }
                Key::Named(NamedKey::Space) => {
                    self.insert(" ");
                    changed = true;
                    EventResult::Consumed
                }
                Key::Character(s) if *ctrl && s == "a" => {
                    self.select_all();
                    EventResult::Consumed
                }
                Key::Character(s) if *ctrl && s == "z" => {
                    if *shift {
                        changed = self.redo();
                    } else {
                        changed = self.undo();
                    }
                    EventResult::Consumed
                }
                Key::Character(s) if *ctrl && s == "y" => {
                    changed = self.redo();
                    EventResult::Consumed
                }
                Key::Named(NamedKey::ArrowLeft) => {
                    self.move_cursor(-1, *shift);
                    EventResult::Consumed
                }
                Key::Named(NamedKey::ArrowRight) => {
                    self.move_cursor(1, *shift);
                    EventResult::Consumed
                }
                Key::Named(NamedKey::Home) => {
                    self.editor.set_cursor(0);
                    if !shift {
                        self.editor.set_anchor(0);
                    }
                    EventResult::Consumed
                }
                Key::Named(NamedKey::End) => {
                    let end = self.editor.text().chars().count();
                    self.editor.set_cursor(end);
                    if !shift {
                        self.editor.set_anchor(end);
                    }
                    EventResult::Consumed
                }
                Key::Named(NamedKey::Backspace) => {
                    changed = self.editor.backspace();
                    EventResult::Consumed
                }
                Key::Named(NamedKey::Delete) => {
                    changed = self.editor.delete();
                    EventResult::Consumed
                }
                Key::Named(NamedKey::Enter) => {
                    // 裸回车 = 回调；合成期回车是选词上屏，由顶部 preedit 守卫吞掉。
                    if let Some(cb) = &self.enter_cb {
                        msgs.push(cb());
                    }
                    EventResult::Consumed
                }
                _ => EventResult::Ignored,
            },
            Event::Ime(ImeEvent::Preedit { value, .. }) => {
                self.preedit = if value.is_empty() {
                    None
                } else {
                    Some(value.clone())
                };
                EventResult::Consumed
            }
            Event::Ime(ImeEvent::Commit { value }) => {
                self.preedit = None;
                self.insert(value);
                changed = true;
                EventResult::Consumed
            }
            Event::Ime(ImeEvent::Disabled) => {
                self.preedit = None;
                EventResult::Consumed
            }
            Event::Copy => EventResult::Consumed,
            Event::Cut => {
                if self.selected_text().is_some() {
                    self.editor.cut_selection();
                    changed = true;
                }
                EventResult::Consumed
            }
            Event::Paste => EventResult::Consumed,
            Event::CursorMoved(p) => {
                if self.dragging {
                    let text_x = area.origin.x + self.padding.left;
                    let local_x = p.x - text_x;
                    self.editor.set_cursor(self.hit_to_index(local_x));
                }
                EventResult::Ignored
            }
            Event::CursorLeft => {
                self.dragging = false;
                EventResult::Ignored
            }
            Event::MouseInput {
                button: MouseButton::Left,
                pressed: true,
                position,
            } => {
                let text_x = area.origin.x + self.padding.left;
                let local_x = position.x - text_x;
                self.editor.set_cursor(self.hit_to_index(local_x));
                self.editor.set_anchor(self.editor.cursor());
                self.dragging = true;
                EventResult::Consumed
            }
            Event::MouseInput {
                button: MouseButton::Left,
                pressed: false,
                ..
            } => {
                self.dragging = false;
                EventResult::Ignored
            }
            _ => EventResult::Ignored,
        };
        if changed {
            self.notify_change(msgs);
        }
        result
    }

    fn focusable(&self) -> bool {
        true
    }

    /// 重置焦点视觉: 与 FocusOut 同语义 (清聚焦/IME 合成/拖拽/光标),
    /// 但隐藏面板收不到 FocusOut, 须主动清除 (面板隐藏时被容器调用)。
    fn reset_focus(&mut self) {
        self.focused = false;
        self.preedit = None;
        self.dragging = false;
        self.caret_visible = false;
    }

    fn selected_text(&self) -> Option<String> {
        self.editor.selected_text()
    }

    fn wants_ime(&self) -> bool {
        true
    }

    fn ime_area(&self) -> Option<Rect> {
        let area = self.area.get();
        let cursor = self.editor.cursor();
        let cursor_x = if cursor == 0 {
            0.0
        } else {
            self.char_offsets.get(cursor - 1).copied().unwrap_or(0.0)
        };
        let x = area.origin.x + self.padding.left + cursor_x;
        let y = area.origin.y + self.vertical_pad;
        Some(Rect::from_xywh(x, y, 0.0, self.line_height))
    }

    fn hit_area(&self) -> Option<Rect> {
        Some(self.area.get())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::LightTheme;

    /// 主题 token 在**实例里**的表示 —— 与 `RectBatch::instance_colors` 同一表示。
    ///
    /// 实例里存的是**线性空间**值 (GPU 边界做 sRGB→linear, 见 `render/linear.rs`),
    /// 所以这里必须同样解码。拿 token 的原始 sRGB 分量去比, 断言的是修好双重
    /// gamma **之前**的旧行为。
    fn rgba_of(c: Color) -> [f32; 4] {
        let l = crate::render::LinearRgba::from(c);
        [l.r, l.g, l.b, l.a]
    }

    /// `bind_clear`: rev 变化 → 清空正文; 首次同步与同 rev 不清。
    /// (2026-09-19 下沉自 danqing-log `Bar::bind_clear_*` 同款语义。)
    #[test]
    fn bind_clear_clears_text_only_on_rev_change() {
        struct S(u64);
        let mut input = TextInput::themed(&LightTheme).bind_clear(|s: &S| s.0);
        input.set_text("secret-key");
        input.sync(&S(0));
        assert_eq!(input.value(), "secret-key", "首次同步 (同 rev) 不清");
        input.sync(&S(1));
        assert_eq!(input.value(), "", "rev 变化 → 清空");
        input.set_text("abc");
        input.sync(&S(1));
        assert_eq!(input.value(), "abc", "同 rev 不再清");
    }

    /// 超长内容必须被裁进边框内侧 (2026-09-20 danqing-log 人工验收:
    /// 粘贴 262 字符的 license key, 渲染越出录入框盖到设置卡上)。
    #[test]
    fn overflowing_text_is_clipped_inside_input_area() {
        let input = TextInput::themed(&LightTheme)
            .font_size(14)
            .text("x".repeat(300));
        let area = Rect::from_xywh(10.0, 10.0, 100.0, 30.0);
        let mut rects = RectBatch::new();
        let mut texts = TextBatch::new();
        input.paint(area, &mut rects, &mut texts);
        let mut glyphs = 0;
        for (_pos, cmin, cmax) in texts.glyph_clips() {
            glyphs += 1;
            assert!(
                cmin[0] >= area.origin.x - 0.01,
                "字形裁剪下界越出左边界: cmin={cmin:?}"
            );
            assert!(
                cmax[0] <= area.origin.x + area.size.width + 0.01,
                "字形裁剪上界越出右边界: cmax={cmax:?}"
            );
        }
        assert!(glyphs > 0, "测试没画出任一字形, 断言为空转");
    }

    /// `bind_theme` 必须**每帧重取**主题 —— 视图树只在启动时构建一次,
    /// 所以 `themed(&theme)` 烘进去的颜色不会跟着运行时切主题走。
    ///
    /// 用 `SceneTheme` 作测试主题: `LightTheme` 与 `DarkTheme` 是**两个类型**,
    /// 而 `bind_theme<S, T>` 要求 `T` 单一, 没法用它们构造「同一类型、两个主题」。
    /// `SceneTheme` 是「一个类型 + 可换调色板」, 正好。
    #[test]
    fn bind_theme_refreshes_colors_each_frame() {
        use crate::theme::{ScenePalette, SceneTheme};

        fn scene(text_primary: Color, accent: Color) -> SceneTheme {
            SceneTheme::new(ScenePalette {
                base: Color::WHITE,
                accent,
                text_primary,
                text_secondary: Color::WHITE,
                surface: Color::WHITE,
                surface_input: Color::WHITE,
                backdrop_light: Color::WHITE,
                backdrop_dark: Color::WHITE,
            })
        }
        struct S(SceneTheme);

        let mut input = TextInput::themed(&LightTheme).bind_theme(|s: &S| s.0);
        input.sync(&S(scene(
            Color::from_srgb8(1, 2, 3),
            Color::from_srgb8(4, 5, 6),
        )));

        assert_eq!(
            input.color,
            Color::from_srgb8(1, 2, 3),
            "正文色应来自新主题"
        );
        assert_eq!(
            input.focus_border_color,
            Color::from_srgb8(4, 5, 6),
            "焦点边框色 = 新主题的 accent"
        );
    }

    #[test]
    fn bind_placeholder_color_refreshes_each_frame() {
        use crate::theme::{ScenePalette, SceneTheme};

        struct S(SceneTheme);
        let scene = SceneTheme::new(ScenePalette {
            base: Color::WHITE,
            accent: Color::WHITE,
            text_primary: Color::WHITE,
            text_secondary: Color::from_srgb8(13, 14, 15),
            surface: Color::WHITE,
            surface_input: Color::WHITE,
            backdrop_light: Color::WHITE,
            backdrop_dark: Color::WHITE,
        });
        let mut input = TextInput::themed(&LightTheme)
            .placeholder("提示", Color::from_srgb8(9, 9, 9))
            .bind_placeholder_color(|s: &S| s.0.text_secondary());
        input.sync(&S(scene));
        assert_eq!(
            input.placeholder_color,
            Color::from_srgb8(13, 14, 15),
            "占位色应每帧从绑定取新主题次级色"
        );
    }

    /// 外框**上边**那条描边段的颜色。
    ///
    /// 按几何定位而非「批次里出现过 accent」: accent 同时用于光标与选区, 后者在
    /// 焦点取色失效时照样存在 —— 那种写法会让本测试因错误的原因变绿。
    fn top_border_color(input: &mut TextInput) -> [f32; 4] {
        let area = Rect::from_xywh(0.0, 0.0, 200.0, LightTheme.control_height());
        let mut rects = RectBatch::new();
        let mut texts = TextBatch::new();
        input.paint(area, &mut rects, &mut texts);
        let colors = rects.instance_colors();
        let idx = rects
            .instance_rects()
            .iter()
            .position(|r| r.origin.y == area.origin.y && r.size.height == 1.0 && r.size.width > 1.0)
            .expect("外框上边应被绘制");
        colors[idx]
    }

    #[test]
    fn focus_in_turns_the_border_accent_and_focus_out_restores_it() {
        let mut input = TextInput::new();
        let resting = rgba_of(LightTheme.border());
        let focused = rgba_of(LightTheme.accent());
        assert_ne!(
            resting, focused,
            "前提: 两个 token 必须不同, 否则本测试无法证伪"
        );

        assert_eq!(top_border_color(&mut input), resting, "静默态: 常规边框色");

        let mut msgs = MsgQueue::new();
        assert_eq!(
            input.event(&Event::FocusIn, Rect::default(), &mut msgs),
            EventResult::Consumed,
            "FocusIn 应被消费"
        );
        assert_eq!(
            top_border_color(&mut input),
            focused,
            "焦点态: 边框转 accent"
        );

        input.event(&Event::FocusOut, Rect::default(), &mut msgs);
        assert_eq!(
            top_border_color(&mut input),
            resting,
            "失焦后: 复原常规边框色"
        );
    }

    #[test]
    fn text_input_uses_theme_defaults() {
        let input = TextInput::new();
        assert_eq!(input.text_color_value(), LightTheme.text_primary());
        assert_eq!(input.background_color(), LightTheme.surface_input());
        assert_eq!(input.radius_value(), LightTheme.radius_sm());
        assert_eq!(input.control_height_value(), LightTheme.control_height());
    }

    #[test]
    fn text_input_layout_height_equals_control_height() {
        let mut input = TextInput::new();
        let mut texts = TextBatch::new();
        let size = input.layout(Constraints::loose(Size::new(200.0, 100.0)), &mut texts);
        assert!(
            (size.height - LightTheme.control_height()).abs() < 0.01,
            "输入框高度应精确等于 control_height {}, 实际 {}",
            LightTheme.control_height(),
            size.height
        );
    }

    #[test]
    fn text_input_themed_uses_provided_theme() {
        let input = TextInput::themed(&LightTheme);
        assert_eq!(input.text_color_value(), LightTheme.text_primary());
        assert_eq!(input.background_color(), LightTheme.surface_input());
    }

    #[test]
    fn text_input_custom_overrides_theme() {
        let custom_bg = Color::from_srgb8(255, 0, 0);
        let input = TextInput::new().background(custom_bg).radius(8.0);
        assert_eq!(input.background_color(), custom_bg);
        assert_eq!(input.radius_value(), 8.0);
    }

    #[test]
    fn caret_and_selection_color_overrides() {
        let caret = Color::from_srgb8(200, 200, 230);
        let sel = Color::rgba(1.0, 1.0, 1.0, 0.3);
        let input = TextInput::new().caret_color(caret).selection_color(sel);
        assert_eq!(input.caret_color, caret, "光标色应显式覆盖");
        assert_eq!(input.selection_color, sel, "选中色应显式覆盖");
        // chromeless + 覆盖后仍不画外壳
        let area = Rect::from_xywh(0.0, 0.0, 200.0, 36.0);
        let mut texts = TextBatch::new();
        let mut rects = RectBatch::new();
        input.chromeless().paint(area, &mut rects, &mut texts);
        assert!(rects.is_empty(), "chromeless 配覆盖色仍不画外壳");
    }

    fn input() -> TextInput {
        TextInput::new().text("Hello")
    }

    #[test]
    fn chromeless_skips_background_and_border() {
        let area = Rect::from_xywh(0.0, 0.0, 200.0, 36.0);
        let mut texts = TextBatch::new();

        let normal = TextInput::new();
        let mut rects = RectBatch::new();
        normal.paint(area, &mut rects, &mut texts);
        assert!(!rects.is_empty(), "默认模式应自绘背景 + 边框");

        let chromeless = TextInput::new().chromeless();
        let mut rects = RectBatch::new();
        chromeless.paint(area, &mut rects, &mut texts);
        assert!(rects.is_empty(), "chromeless 不应自绘外壳 (背景/边框)");
    }

    #[test]
    fn enter_fires_on_enter_except_during_composition() {
        let area = Rect::default();
        let mut t = TextInput::new().on_enter(|| "sent");
        // IME 合成期回车 = 选词上屏语义，不触发回调。
        let mut msgs = Vec::new();
        t.event(
            &Event::Ime(ImeEvent::Preedit {
                value: "ni".into(),
                cursor: None,
            }),
            area,
            &mut msgs,
        );
        t.event(
            &Event::Key {
                key: Key::Named(NamedKey::Enter),
                pressed: true,
                shift: false,
                ctrl: false,
                alt: false,
            },
            area,
            &mut msgs,
        );
        assert!(msgs.is_empty(), "IME 合成期回车不得触发 on_enter");
        // 上屏后回车：触发一次。
        t.event(
            &Event::Ime(ImeEvent::Commit {
                value: "你".into()
            }),
            area,
            &mut msgs,
        );
        t.event(
            &Event::Key {
                key: Key::Named(NamedKey::Enter),
                pressed: true,
                shift: false,
                ctrl: false,
                alt: false,
            },
            area,
            &mut msgs,
        );
        assert_eq!(msgs.len(), 1, "回车应产出一次回调消息");
        // 未注册回调：回车仍被消费、零消息（旧行为不变）。
        let mut plain = TextInput::new();
        let mut msgs = Vec::new();
        plain.event(
            &Event::Key {
                key: Key::Named(NamedKey::Enter),
                pressed: true,
                shift: false,
                ctrl: false,
                alt: false,
            },
            area,
            &mut msgs,
        );
        assert!(msgs.is_empty(), "未注册时回车零消息");
    }

    /// 组合期键盘整体归输入法（与 TextArea 同锁）：preedit 未上屏前
    /// Ctrl+Z/退格/空格都不得改动正文，否则撤销会把光标清回行首、
    /// 组合文本画到正文前面（2026-12-07 围炉实录）。
    #[test]
    fn keys_are_swallowed_during_ime_composition() {
        let area = Rect::default();
        let mut t = TextInput::new();
        let mut msgs = Vec::new();
        t.event(
            &Event::Ime(ImeEvent::Commit {
                value: "你好".into(),
            }),
            area,
            &mut msgs,
        );
        t.event(
            &Event::Ime(ImeEvent::Preedit {
                value: "ni".into(),
                cursor: None,
            }),
            area,
            &mut msgs,
        );
        assert_eq!(t.cursor(), 2, "上屏后光标在正文末尾");

        for key in [
            Event::Key {
                key: Key::Character("z".into()),
                pressed: true,
                shift: false,
                ctrl: true,
                alt: false,
            },
            Event::Key {
                key: Key::Named(NamedKey::Backspace),
                pressed: true,
                shift: false,
                ctrl: false,
                alt: false,
            },
            Event::Key {
                key: Key::Named(NamedKey::Space),
                pressed: true,
                shift: false,
                ctrl: false,
                alt: false,
            },
            // 组合期 Esc 首按 = 取消组合，归输入法；框架「Esc 清焦」让位给
            // 第二次（语义选择在此钉死，防漂移）。
            Event::Key {
                key: Key::Named(NamedKey::Escape),
                pressed: true,
                shift: false,
                ctrl: false,
                alt: false,
            },
        ] {
            assert_eq!(t.event(&key, area, &mut msgs), EventResult::Consumed);
        }
        assert_eq!(t.value(), "你好", "组合期按键不得改动正文");
        assert_eq!(t.cursor(), 2, "组合期光标不得跳动");
        assert!(t.is_composing(), "组合态不得被按键破坏");

        t.event(
            &Event::Ime(ImeEvent::Commit {
                value: "好".into()
            }),
            area,
            &mut msgs,
        );
        assert_eq!(t.value(), "你好好");
        assert_eq!(t.cursor(), 3);
    }

    /// 组合期光标画在 preedit 之后（与 TextArea 同锁）：画在组合起点会
    /// 看起来像光标跑到了正文最前面。
    #[test]
    fn caret_sits_after_preedit_during_composition() {
        fn caret_x(t: &TextInput, area: Rect) -> f32 {
            let mut rects = RectBatch::new();
            let mut texts = TextBatch::new();
            t.paint(area, &mut rects, &mut texts);
            let h = texts.line_height(f32::from(t.font_size));
            rects
                .instance_rects()
                .into_iter()
                .find(|r| r.size.width == 2.0 && r.size.height == h)
                .map(|r| r.origin.x)
                .expect("光标实例必须在")
        }

        let mut t = TextInput::new();
        let area = Rect::from_xywh(0.0, 0.0, 600.0, 40.0);
        let mut msgs = Vec::new();
        let mut texts = TextBatch::new();
        t.layout(Constraints::loose(Size::new(600.0, 40.0)), &mut texts);
        t.event(&Event::FocusIn, area, &mut msgs);
        t.event(
            &Event::Ime(ImeEvent::Commit {
                value: "你好".into(),
            }),
            area,
            &mut msgs,
        );
        t.layout(Constraints::loose(Size::new(600.0, 40.0)), &mut texts);
        let before = caret_x(&t, area);

        t.event(
            &Event::Ime(ImeEvent::Preedit {
                value: "ni".into(),
                cursor: None,
            }),
            area,
            &mut msgs,
        );
        let after = caret_x(&t, area);
        let pre_w = TextBatch::new().measure("ni", t.font_size);
        assert!(
            (after - before - pre_w).abs() < 0.5,
            "组合期光标应在 preedit 之后: before={before}, after={after}, pre_w={pre_w}"
        );
    }

    #[test]
    fn composing_state_tracks_preedit_lifecycle() {
        let mut t = TextInput::new();
        let mut msgs = Vec::new();
        assert!(!t.is_composing());
        t.event(
            &Event::Ime(ImeEvent::Preedit {
                value: "ni".into(),
                cursor: None,
            }),
            Rect::default(),
            &mut msgs,
        );
        assert!(t.is_composing(), "preedit 期间应处于合成态");
        t.event(
            &Event::Ime(ImeEvent::Commit {
                value: "你".into()
            }),
            Rect::default(),
            &mut msgs,
        );
        assert!(!t.is_composing(), "上屏后合成态应结束");
        assert_eq!(t.value(), "你");
    }

    #[test]
    fn clear_empties_text_and_resets_cursor() {
        let mut t = TextInput::new().text("要清空的文本");
        t.clear();
        assert_eq!(t.value(), "");
        assert_eq!(t.cursor(), 0);
    }

    #[test]
    fn insert_moves_cursor() {
        let mut t = input();
        t.insert(" world");
        assert_eq!(t.value(), "Hello world");
        assert_eq!(t.cursor(), 11);
    }

    #[test]
    fn space_inserts_space() {
        let mut t = input();
        t.event(
            &Event::Key {
                key: Key::Named(NamedKey::Space),
                pressed: true,
                shift: false,
                ctrl: false,
                alt: false,
            },
            Rect::default(),
            &mut Vec::new(),
        );
        assert_eq!(t.value(), "Hello ");
        assert_eq!(t.cursor(), 6);
    }

    #[test]
    fn undo_restores_deleted_text() {
        let mut t = input();
        // 删除 'o'
        t.event(
            &Event::Key {
                key: Key::Named(NamedKey::Backspace),
                pressed: true,
                shift: false,
                ctrl: false,
                alt: false,
            },
            Rect::default(),
            &mut Vec::new(),
        );
        assert_eq!(t.value(), "Hell");

        // Ctrl+Z 撤销
        t.event(
            &Event::Key {
                key: Key::Character("z".to_string()),
                pressed: true,
                shift: false,
                ctrl: true,
                alt: false,
            },
            Rect::default(),
            &mut Vec::new(),
        );
        assert_eq!(t.value(), "Hello");
        assert_eq!(t.cursor(), 5);
    }

    #[test]
    fn undo_redo_cycle() {
        let mut t = input();
        t.event(
            &Event::Key {
                key: Key::Character("z".to_string()),
                pressed: true,
                shift: false,
                ctrl: true,
                alt: false,
            },
            Rect::default(),
            &mut Vec::new(),
        );
        assert_eq!(t.value(), "Hello"); // 空撤销栈，无变化

        t.insert("!");
        assert_eq!(t.value(), "Hello!");

        t.undo();
        assert_eq!(t.value(), "Hello");

        t.redo();
        assert_eq!(t.value(), "Hello!");
    }

    #[test]
    fn new_edit_clears_redo_stack() {
        let mut t = input();
        t.insert("!");
        t.undo();
        assert_eq!(t.value(), "Hello");

        t.insert("?");
        t.redo(); // 重做栈已被清空
        assert_eq!(t.value(), "Hello?");
    }

    #[test]
    fn redo_via_keyboard_shortcuts() {
        let mut t = input();
        t.insert("!");
        t.undo();
        assert_eq!(t.value(), "Hello");

        // Ctrl+Shift+Z 重做
        t.event(
            &Event::Key {
                key: Key::Character("z".to_string()),
                pressed: true,
                shift: true,
                ctrl: true,
                alt: false,
            },
            Rect::default(),
            &mut Vec::new(),
        );
        assert_eq!(t.value(), "Hello!");

        t.undo();
        assert_eq!(t.value(), "Hello");

        // Ctrl+Y 重做
        t.event(
            &Event::Key {
                key: Key::Character("y".to_string()),
                pressed: true,
                shift: false,
                ctrl: true,
                alt: false,
            },
            Rect::default(),
            &mut Vec::new(),
        );
        assert_eq!(t.value(), "Hello!");
    }

    #[test]
    fn undo_stack_depth_limit() {
        let mut t = TextInput::new();
        for i in 0..=crate::widget::form::text_editor::MAX_UNDO {
            t.insert(&i.to_string());
        }
        // 只能撤销最后 MAX_UNDO 次编辑
        for _ in 0..crate::widget::form::text_editor::MAX_UNDO {
            t.undo();
        }
        // 再撤销一次应无变化 (栈已空)
        let after_undos = t.value().to_string();
        t.undo();
        assert_eq!(t.value(), after_undos);
    }

    #[test]
    fn undo_restores_cursor_and_anchor() {
        let mut t = input();
        t.set_cursor(1);
        t.set_anchor(4); // 选中 "ell"
        t.insert("?"); // 替换为 "H?o", 光标在 2
        assert_eq!(t.value(), "H?o");
        assert_eq!(t.cursor(), 2);

        t.undo();
        assert_eq!(t.value(), "Hello");
        assert_eq!(t.cursor(), 1);
        assert_eq!(t.anchor(), 4);
    }

    #[test]
    fn backspace_deletes_previous_char() {
        let mut t = input();
        // cursor 在末尾，Backspace 删除 'o'
        assert_eq!(t.cursor(), 5);
        t.event(
            &Event::Key {
                key: Key::Named(NamedKey::Backspace),
                pressed: true,
                shift: false,
                ctrl: false,
                alt: false,
            },
            Rect::default(),
            &mut Vec::new(),
        );
        assert_eq!(t.value(), "Hell");
        assert_eq!(t.cursor(), 4);
    }

    #[test]
    fn selection_and_delete() {
        let mut t = input();
        // 选中 "ell"
        t.set_cursor(1);
        t.set_anchor(4);
        t.delete_selection();
        assert_eq!(t.value(), "Ho");
        assert_eq!(t.cursor(), 1);
    }

    #[test]
    fn arrow_with_shift_extends_selection() {
        let mut t = input();
        t.set_cursor(1);
        t.set_anchor(1);
        t.move_cursor(2, true);
        assert_eq!(t.cursor(), 3);
        assert_eq!(t.anchor(), 1);
    }

    #[test]
    fn selected_text_returns_selection() {
        let mut t = input();
        t.set_cursor(1);
        t.set_anchor(4);
        assert_eq!(t.selected_text(), Some("ell".to_string()));
    }

    #[test]
    fn ctrl_a_selects_all_text() {
        let mut t = input();
        t.event(&Event::FocusIn, Rect::default(), &mut Vec::new());
        t.event(
            &Event::Key {
                key: Key::Character("a".to_string()),
                pressed: true,
                shift: false,
                ctrl: true,
                alt: false,
            },
            Rect::default(),
            &mut Vec::new(),
        );
        assert_eq!(t.selected_text(), Some("Hello".to_string()));
        assert_eq!(t.cursor(), 5);
        assert_eq!(t.anchor(), 0);
    }

    #[test]
    fn cut_deletes_selection() {
        let mut t = input();
        t.set_cursor(1);
        t.set_anchor(4);
        t.event(&Event::Cut, Rect::default(), &mut Vec::new());
        assert_eq!(t.value(), "Ho");
        assert_eq!(t.cursor(), 1);
        assert_eq!(t.anchor(), 1);
        assert!(t.selected_text().is_none());

        // Cut 应记录撤销快照
        t.undo();
        assert_eq!(t.value(), "Hello");
    }

    #[test]
    fn mouse_click_positions_cursor() {
        let mut t = input();
        let mut texts = TextBatch::new();
        // 触发 layout 以计算 char_offsets
        t.layout(Constraints::loose(Size::new(500.0, 100.0)), &mut texts);

        // 点击文本起点左侧，光标应在 0
        t.event(
            &Event::MouseInput {
                button: MouseButton::Left,
                pressed: true,
                position: crate::Point::new(0.0, 0.0),
            },
            Rect::from_xywh(0.0, 0.0, 500.0, 100.0),
            &mut Vec::new(),
        );
        assert_eq!(t.cursor(), 0);

        // 点击文本末尾右侧，光标应在末尾
        let end_x = t.char_offsets.last().copied().unwrap_or(0.0) + 100.0;
        t.event(
            &Event::MouseInput {
                button: MouseButton::Left,
                pressed: true,
                position: crate::Point::new(end_x, 0.0),
            },
            Rect::from_xywh(0.0, 0.0, 500.0, 100.0),
            &mut Vec::new(),
        );
        assert_eq!(t.cursor(), 5);
    }

    #[test]
    fn mouse_drag_selects_text() {
        let mut t = input();
        let mut texts = TextBatch::new();
        t.layout(Constraints::loose(Size::new(500.0, 100.0)), &mut texts);

        let area = Rect::from_xywh(0.0, 0.0, 500.0, 100.0);
        // 按下并拖到末尾
        t.event(
            &Event::MouseInput {
                button: MouseButton::Left,
                pressed: true,
                position: crate::Point::new(0.0, 0.0),
            },
            area,
            &mut Vec::new(),
        );
        let end_x = t.char_offsets.last().copied().unwrap_or(0.0) + 100.0;
        t.event(
            &Event::CursorMoved(crate::Point::new(end_x, 0.0)),
            area,
            &mut Vec::new(),
        );
        t.event(
            &Event::MouseInput {
                button: MouseButton::Left,
                pressed: false,
                position: crate::Point::new(end_x, 0.0),
            },
            area,
            &mut Vec::new(),
        );
        assert_eq!(t.selected_text(), Some("Hello".to_string()));
        assert!(!t.dragging);
    }

    #[test]
    fn ime_area_follows_caret_after_paint() {
        let mut t = input();
        // 将光标移到开头，避免光标偏移干扰原点判断。
        t.set_cursor(0);
        t.set_anchor(0);

        let mut texts = TextBatch::new();
        t.layout(Constraints::loose(Size::new(500.0, 100.0)), &mut texts);

        // paint 前 area 为本地原点，IME 区域应位于 (padding.left, vertical_pad)。
        let local = t.ime_area().unwrap();
        assert!((local.origin.x - t.padding.left).abs() < f32::EPSILON);
        assert!((local.origin.y - t.vertical_pad_value()).abs() < f32::EPSILON);

        // paint 后缓存绝对矩形，IME 区域应跟随光标平移。
        let abs = Rect::from_xywh(20.0, 30.0, 500.0, 100.0);
        let mut rects = RectBatch::new();
        t.paint(abs, &mut rects, &mut texts);

        let area = t.ime_area().unwrap();
        let expected_x = abs.origin.x + t.padding.left;
        let expected_y = abs.origin.y + t.vertical_pad_value();
        assert!((area.origin.x - expected_x).abs() < f32::EPSILON);
        assert!((area.origin.y - expected_y).abs() < f32::EPSILON);
        assert_eq!(area.size.width, 0.0);
        assert_eq!(area.size.height, t.line_height);
    }

    #[test]
    fn placeholder_shown_when_empty_and_not_composing() {
        let color = Color::from_srgb8(160, 160, 160);
        let t = TextInput::new().placeholder("搜索历史...", color);
        let area = Rect::from_xywh(0.0, 0.0, 200.0, 36.0);
        let mut rects = RectBatch::new();
        let mut texts = TextBatch::new();
        t.paint(area, &mut rects, &mut texts);
        // 无文本内容时应有占位文字字形
        assert!(!texts.is_empty(), "空输入应渲染占位文字");
    }

    #[test]
    fn placeholder_hidden_when_text_present() {
        let color = Color::from_srgb8(160, 160, 160);
        let t = TextInput::new()
            .text("Hello")
            .placeholder("搜索历史...", color);
        let area = Rect::from_xywh(0.0, 0.0, 200.0, 36.0);
        let mut rects = RectBatch::new();
        let mut texts = TextBatch::new();
        t.paint(area, &mut rects, &mut texts);
        // 有文本内容时不应有占位文字字形 (只有 "Hello" 5 个)
        assert_eq!(texts.len(), 5, "有输入时不应渲染占位文字");
    }

    #[test]
    fn placeholder_hidden_during_composition() {
        let color = Color::from_srgb8(160, 160, 160);
        let mut t = TextInput::new().placeholder("搜索历史...", color);
        // 触发 IME 合成
        let mut msgs = Vec::new();
        t.event(
            &Event::Ime(ImeEvent::Preedit {
                value: "ni".into(),
                cursor: None,
            }),
            Rect::from_xywh(0.0, 0.0, 200.0, 36.0),
            &mut msgs,
        );
        let area = Rect::from_xywh(0.0, 0.0, 200.0, 36.0);
        let mut rects = RectBatch::new();
        let mut texts = TextBatch::new();
        t.paint(area, &mut rects, &mut texts);
        // 合成中: 只有 preedit 字母, 没有占位文字
        assert_eq!(texts.len(), 2, "合成中不应渲染占位文字, 只有 preedit 字母");
    }

    /// 字形落点 x 序列 (测试 scale=1.0, 物理域与逻辑域同值)。
    fn glyph_xs(texts: &TextBatch) -> Vec<f32> {
        texts.glyph_clips().map(|g| g.0[0]).collect()
    }

    /// 密文掩码只换**显示层**: 画出的字形是 ● (每字符一个、步进为 ● 宽),
    /// 内部值仍是原文。A/B: paint 改回 `editor.text()` 须精确红 (步进不同)。
    #[test]
    fn masked_paint_shows_dot_glyphs_not_plain_text() {
        let input = TextInput::themed(&LightTheme)
            .font_size(14)
            .masked(true)
            .text("sk-123");
        assert_eq!(input.value(), "sk-123", "内部值保持原文");
        let area = Rect::from_xywh(0.0, 0.0, 200.0, LightTheme.control_height());
        let mut rects = RectBatch::new();
        let mut texts = TextBatch::new();
        input.paint(area, &mut rects, &mut texts);
        let dot_adv = texts.measure("*", 14);
        let s_adv = texts.measure("密", 14);
        assert_ne!(
            dot_adv, s_adv,
            "前提: 掩码字形与宽字形步进不同, 否则本测试无法证伪"
        );
        assert_eq!(texts.len(), 6, "掩码态每字符恰一个字形");
        let xs = glyph_xs(&texts);
        for pair in xs.windows(2) {
            assert!(
                (pair[1] - pair[0] - dot_adv).abs() < 1.0,
                "掩码字形步进应为 * 宽: {xs:?}"
            );
        }
    }

    /// 掩码态下编辑/回调与明文一致: `on_change` 报**原文**, 退格照常。
    #[test]
    fn masked_edit_reports_real_text_to_on_change() {
        let mut input = TextInput::new()
            .masked(true)
            .on_change(|s: &str| s.to_string());
        let mut msgs = MsgQueue::new();
        let type_key = |c: &str| Event::Key {
            key: Key::Character(c.to_string()),
            pressed: true,
            shift: false,
            ctrl: false,
            alt: false,
        };
        input.event(&type_key("a"), Rect::default(), &mut msgs);
        input.event(&type_key("b"), Rect::default(), &mut msgs);
        input.event(
            &Event::Key {
                key: Key::Named(NamedKey::Backspace),
                pressed: true,
                shift: false,
                ctrl: false,
                alt: false,
            },
            Rect::default(),
            &mut msgs,
        );
        assert_eq!(input.value(), "a", "编辑行为与明文一致");
        let reported: Vec<String> = msgs
            .iter()
            .map(|m| m.downcast_ref::<String>().unwrap().clone())
            .collect();
        assert_eq!(
            reported,
            vec!["a".to_string(), "ab".to_string(), "a".to_string()],
            "on_change 一律报原文"
        );
    }

    /// 掩码态经每帧绑定通道切换 (视图树只建一次): 明文开关翻转即时生效。
    #[test]
    fn bind_masked_toggles_masking_per_frame() {
        struct S(bool); // true = 显示明文
        let mut input = TextInput::new().text("key").bind_masked(|s: &S| !s.0);
        input.sync(&S(false));
        assert!(input.masked, "未显示明文时应掩码");
        input.sync(&S(true));
        assert!(!input.masked, "显示明文时应露出原文");
        input.sync(&S(false));
        assert!(input.masked, "再切回密文应重新掩码");
    }

    /// 掩码态的光标/点击定位走掩码几何: 字符偏移等宽 (● 步进),
    /// 点击远右端光标落到末尾。A/B: char_offsets 改回原文字宽须精确红。
    #[test]
    fn masked_offsets_and_click_use_mask_geometry() {
        let mut input = TextInput::new().masked(true).text("sk-123");
        let mut texts = TextBatch::new();
        let size = input.layout(Constraints::loose(Size::new(200.0, 50.0)), &mut texts);
        let dot_adv = texts.measure("*", input.font_size);
        assert_eq!(input.char_offsets.len(), 6);
        for (i, off) in input.char_offsets.iter().enumerate() {
            assert!(
                (off - dot_adv * (i as f32 + 1.0)).abs() < 0.01,
                "掩码偏移应等宽步进: {:?}",
                input.char_offsets
            );
        }
        let mut msgs = MsgQueue::new();
        input.event(
            &Event::MouseInput {
                button: MouseButton::Left,
                pressed: true,
                position: crate::Point::new(190.0, size.height / 2.0),
            },
            Rect::new(crate::Point::ZERO, size),
            &mut msgs,
        );
        assert_eq!(input.cursor(), 6, "点击定位按掩码几何落到末尾");
    }

    /// 掩码态下 IME 合成不崩且不泄字: 合成文本也显示掩码, 上屏进原文。
    #[test]
    fn masked_preedit_renders_dots_and_commits_real_text() {
        let mut input = TextInput::new().masked(true);
        let mut msgs = Vec::new();
        input.event(
            &Event::Ime(ImeEvent::Preedit {
                value: "ni".into(),
                cursor: None,
            }),
            Rect::default(),
            &mut msgs,
        );
        assert!(input.is_composing());
        let area = Rect::from_xywh(0.0, 0.0, 200.0, 36.0);
        let mut rects = RectBatch::new();
        let mut texts = TextBatch::new();
        input.paint(area, &mut rects, &mut texts);
        assert_eq!(texts.len(), 2, "合成文本也显示掩码 (2 个 ●)");
        let dot_adv = texts.measure("*", input.font_size);
        let xs = glyph_xs(&texts);
        if let (Some(&x0), Some(&x1)) = (xs.first(), xs.get(1)) {
            assert!(
                (x1 - x0 - dot_adv).abs() < 1.0,
                "合成掩码步进应为掩码字形宽（像素取整容差）"
            );
        }
        input.event(
            &Event::Ime(ImeEvent::Commit {
                value: "你".into()
            }),
            Rect::default(),
            &mut msgs,
        );
        assert_eq!(input.value(), "你", "上屏进原文");
    }

    /// 族旋钮（SPEC-ui-type-hierarchy）：内容与占位分族；默认 Mono 不变。
    /// 字面身份借同批 UV 参考对照断言（图集键 = 族/字/号）。
    #[test]
    fn text_input_font_family_routes_content_and_placeholder() {
        let px = LightTheme.font_size_body();
        // 空内容 → 占位字面应走 aux 族（轻脸）。
        let mut input = TextInput::new()
            .font_family(FontFamily::Reading)
            .aux_font_family(FontFamily::ReadingRegular)
            .placeholder("占", Color::BLACK);
        let mut texts = TextBatch::new();
        let size = input.layout(Constraints::loose(Size::new(300.0, 40.0)), &mut texts);
        let mut rects = RectBatch::new();
        input.paint(
            Rect::from_xywh(0.0, 0.0, size.width, size.height),
            &mut rects,
            &mut texts,
        );
        texts.push_text_in(
            FontFamily::ReadingRegular,
            "占",
            0.0,
            -50.0,
            px,
            Color::BLACK,
        );
        texts.push_text_in(FontFamily::Reading, "占", 0.0, -50.0, px, Color::BLACK);
        texts.push_text_in(FontFamily::Mono, "占", 0.0, -50.0, px, Color::BLACK);
        let uvs = texts.instance_uv_rects();
        let n = uvs.len();
        let painted = &uvs[..n - 3];
        assert!(
            painted.contains(&uvs[n - 3]),
            "占位字面应来自 aux 族（轻脸）"
        );
        assert!(
            !painted.contains(&uvs[n - 2]) && !painted.contains(&uvs[n - 1]),
            "占位不得走内容族或默认 Mono"
        );

        // 有内容 → 内容字面应走 font_family（Latin "W"：两族异宽可度量；
        // CJK 全角两族同宽，锁不住度量漂移）。
        let mut input = TextInput::new().font_family(FontFamily::Reading).text("W");
        let mut texts = TextBatch::new();
        let size = input.layout(Constraints::loose(Size::new(300.0, 40.0)), &mut texts);
        let mut rects = RectBatch::new();
        input.paint(
            Rect::from_xywh(0.0, 0.0, size.width, size.height),
            &mut rects,
            &mut texts,
        );
        texts.push_text_in(FontFamily::Reading, "W", 0.0, -50.0, px, Color::BLACK);
        texts.push_text_in(FontFamily::Mono, "W", 0.0, -50.0, px, Color::BLACK);
        let uvs = texts.instance_uv_rects();
        let n = uvs.len();
        let painted = &uvs[..n - 2];
        assert!(painted.contains(&uvs[n - 2]), "内容字面应来自 Reading 脸");
        assert!(!painted.contains(&uvs[n - 1]), "不得是 Mono 脸");

        // 度量/绘制同族锁（review M5 变异捕获缺口）：char_offsets 是光标/选区/
        // 点击定位的几何源，必须按族度量。
        let w_read = texts.measure_in(FontFamily::Reading, "W", px);
        let w_mono = texts.measure_in(FontFamily::Mono, "W", px);
        assert!((w_read - w_mono).abs() > 0.5, "前提: 两族 W 宽应不同");
        assert_eq!(
            input.char_offsets.last().copied().unwrap_or(0.0),
            w_read,
            "字符偏移缓存必须按族度量（光标/点击几何同源）"
        );
    }

    /// 在统一约束下布局并绘制，供有效族与显式族 A/B 对照。
    fn layout_and_paint_input(
        input: &mut TextInput,
        texts: &mut TextBatch,
        rects: &mut RectBatch,
    ) -> Size {
        let size = input.layout(Constraints::loose(Size::new(300.0, 40.0)), texts);
        input.paint(
            Rect::from_xywh(0.0, 0.0, size.width, size.height),
            rects,
            texts,
        );
        size
    }

    /// 两个基础输入控件都必须锁住默认兼容、builder 顺序与重复覆盖。
    #[test]
    fn text_input_italic_default_order_and_repeat_matrix() {
        for base in [FontFamily::MonoBold, FontFamily::ReadingBold] {
            let target = base.with_italic(true);
            let mut explicit = TextInput::new().font_family(target).text("W");
            let mut family_first = TextInput::new().font_family(base).italic(true).text("W");
            let mut italic_first = TextInput::new().italic(true).font_family(base).text("W");
            let mut texts = TextBatch::new();
            let mut rects = RectBatch::new();
            let expected = layout_and_paint_input(&mut explicit, &mut texts, &mut rects);
            assert_eq!(
                layout_and_paint_input(&mut family_first, &mut texts, &mut rects),
                expected
            );
            assert_eq!(
                layout_and_paint_input(&mut italic_first, &mut texts, &mut rects),
                expected
            );
            let uvs = texts.instance_uv_rects();
            assert_eq!(uvs[0], uvs[1], "family→italic 应等于显式 {target:?}");
            assert_eq!(uvs[0], uvs[2], "italic→family 应等于显式 {target:?}");
        }

        for italic in [
            FontFamily::MonoItalic,
            FontFamily::MonoBoldItalic,
            FontFamily::MonoRegularItalic,
            FontFamily::ReadingItalic,
            FontFamily::ReadingBoldItalic,
        ] {
            let upright = italic.with_italic(false);
            let mut explicit_italic = TextInput::new().font_family(italic).text("W");
            let mut untouched = TextInput::new().font_family(italic).text("W");
            let mut forced = TextInput::new()
                .font_family(italic)
                .italic(true)
                .italic(false)
                .text("W");
            let mut explicit_upright = TextInput::new().font_family(upright).text("W");
            let mut texts = TextBatch::new();
            let mut rects = RectBatch::new();
            let italic_size = layout_and_paint_input(&mut explicit_italic, &mut texts, &mut rects);
            assert_eq!(
                layout_and_paint_input(&mut untouched, &mut texts, &mut rects),
                italic_size
            );
            let upright_size =
                layout_and_paint_input(&mut explicit_upright, &mut texts, &mut rects);
            assert_eq!(
                layout_and_paint_input(&mut forced, &mut texts, &mut rects),
                upright_size
            );
            let uvs = texts.instance_uv_rects();
            assert_eq!(uvs[0], uvs[1], "None 必须保留显式斜体脸 {italic:?}");
            assert_eq!(uvs[2], uvs[3], "重复覆盖最后的 false 必须强制直立");
            assert_ne!(uvs[1], uvs[2], "斜体/直立 UV 前提必须不同");
        }
    }

    /// 聚焦选区 + 掩码 preedit：下划线、选区、光标和字形几何均与显式斜体族一致。
    #[test]
    fn text_input_italic_matches_explicit_selection_preedit_geometry() {
        let px = LightTheme.font_size_body();
        let mut actual = TextInput::new()
            .font_family(FontFamily::ReadingBold)
            .italic(true)
            .masked(true)
            .text("W");
        let mut expected = TextInput::new()
            .font_family(FontFamily::ReadingBoldItalic)
            .masked(true)
            .text("W");
        let area = Rect::from_xywh(0.0, 0.0, 300.0, 40.0);
        for input in [&mut actual, &mut expected] {
            input.select_all();
            let mut msgs = MsgQueue::new();
            input.event(&Event::FocusIn, area, &mut msgs);
            input.event(
                &Event::Ime(ImeEvent::Preedit {
                    value: "i".into(),
                    cursor: None,
                }),
                area,
                &mut msgs,
            );
        }
        assert_eq!(actual.selection_range(), (0, 1), "测试必须覆盖选区");
        assert!(actual.focused && actual.caret_visible, "测试必须画聚焦光标");

        let mut texts = TextBatch::new();
        let mut rects = RectBatch::new();
        let size = layout_and_paint_input(&mut actual, &mut texts, &mut rects);
        let mut expected_texts = TextBatch::new();
        let mut expected_rects = RectBatch::new();
        assert_eq!(
            layout_and_paint_input(&mut expected, &mut expected_texts, &mut expected_rects),
            size
        );
        assert_eq!(actual.char_offsets, expected.char_offsets);
        assert_eq!(actual.line_height, expected.line_height);
        assert_eq!(actual.vertical_pad, expected.vertical_pad);
        let painted_rects = rects.instance_rects();
        assert_eq!(painted_rects, expected_rects.instance_rects());
        assert_eq!(texts.instance_rects(), expected_texts.instance_rects());

        let selection_width = actual.char_offsets.last().copied().unwrap_or(0.0);
        assert!(
            painted_rects.iter().any(|r| {
                r.size.height == actual.line_height && r.size.width == selection_width
            }),
            "选区矩形必须实际绘制"
        );
        assert!(
            painted_rects
                .iter()
                .any(|r| { r.size.height == actual.line_height && r.size.width == 2.0 }),
            "组合期光标必须实际绘制"
        );
        let underline_width = texts.measure_in(FontFamily::ReadingBoldItalic, "*", px);
        assert!(
            painted_rects
                .iter()
                .any(|r| { r.size.height == 1.0 && r.size.width == underline_width }),
            "preedit 下划线必须按有效族测宽"
        );
    }

    /// 斜体旋钮（SPEC-widget-italic）：掩码正文与 preedit 同走有效族，
    /// 字符偏移与显式目标族一致；builder 顺序无关。
    #[test]
    fn text_input_italic_routes_masked_content_and_preedit() {
        let px = LightTheme.font_size_body();
        let mut input = TextInput::new()
            .italic(true)
            .font_family(FontFamily::ReadingBold)
            .masked(true)
            .text("W");
        let mut msgs = MsgQueue::new();
        input.event(
            &Event::Ime(ImeEvent::Preedit {
                value: "i".into(),
                cursor: None,
            }),
            Rect::default(),
            &mut msgs,
        );
        let mut texts = TextBatch::new();
        let size = input.layout(Constraints::loose(Size::new(300.0, 40.0)), &mut texts);
        input.paint(
            Rect::from_xywh(0.0, 0.0, size.width, size.height),
            &mut RectBatch::new(),
            &mut texts,
        );
        assert_eq!(texts.len(), 2, "掩码正文与 preedit 应各画一个字形");
        texts.push_text_in(
            FontFamily::ReadingBoldItalic,
            "*",
            0.0,
            -50.0,
            px,
            Color::BLACK,
        );
        texts.push_text_in(FontFamily::ReadingBold, "*", 0.0, -50.0, px, Color::BLACK);
        let uvs = texts.instance_uv_rects();
        assert_eq!(uvs[0], uvs[2], "掩码正文应画 ReadingBoldItalic");
        assert_eq!(uvs[1], uvs[2], "掩码 preedit 应画 ReadingBoldItalic");
        assert_ne!(uvs[0], uvs[3], "正文不得退回直立粗体");
        assert_ne!(uvs[1], uvs[3], "preedit 不得退回直立粗体");
        assert_eq!(
            input.char_offsets.last().copied().unwrap_or(0.0),
            texts.measure_in(FontFamily::ReadingBoldItalic, "*", px),
            "字符偏移必须与显式斜体族几何一致"
        );
    }

    /// 主文本斜体覆盖不得泄漏到独立辅助占位族。
    #[test]
    fn text_input_italic_does_not_override_aux_placeholder() {
        let px = LightTheme.font_size_body();
        let mut input = TextInput::new()
            .font_family(FontFamily::ReadingBold)
            .italic(true)
            .aux_font_family(FontFamily::ReadingRegular)
            .placeholder("W", Color::BLACK);
        let mut texts = TextBatch::new();
        let size = input.layout(Constraints::loose(Size::new(300.0, 40.0)), &mut texts);
        input.paint(
            Rect::from_xywh(0.0, 0.0, size.width, size.height),
            &mut RectBatch::new(),
            &mut texts,
        );
        texts.push_text_in(
            FontFamily::ReadingRegular,
            "W",
            0.0,
            -50.0,
            px,
            Color::BLACK,
        );
        texts.push_text_in(
            FontFamily::ReadingBoldItalic,
            "W",
            0.0,
            -50.0,
            px,
            Color::BLACK,
        );
        let uvs = texts.instance_uv_rects();
        assert_eq!(uvs[0], uvs[1], "占位符应保持 ReadingRegular");
        assert_ne!(uvs[0], uvs[2], "占位符不得跟随主文本粗斜");
    }
}
