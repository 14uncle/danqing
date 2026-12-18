//! @author 十四叔
//! @date 2026/07/18

//! TextArea 组件:多行可编辑文本。
//!
//! 支持显式换行、按字符 soft-wrap、光标/选区、键盘编辑、
//! IME preedit、剪贴板复制/剪切/粘贴以及鼠标点击定位光标。

use std::any::Any;
use std::cell::Cell;

use crate::app::AnimationCtx;
use crate::event::{Event, ImeEvent, Key, MouseButton, NamedKey};
use crate::render::{RectBatch, TextBatch};
use crate::text::{FontFamily, Line, break_lines};
use crate::widget::form::text_editor::{TextEditor, char_to_byte};
use crate::widget::{EventResult, MsgQueue, Widget};
use crate::{Color, Constraints, Edges, LightTheme, Point, Rect, Size, Theme};

/// 光标闪烁周期(秒)。
const BLINK_PERIOD: f32 = 0.5;

/// 主题绑定：每帧从应用状态产出随主题流动的颜色。
type ThemeBinding = Box<dyn Fn(&dyn Any) -> TextAreaColors>;
/// 占位色绑定：每帧从应用状态取占位色（产品侧接主题次级色）。
type PlaceholderBinding = Box<dyn Fn(&dyn Any) -> Color>;

/// 随主题流动的多行输入框颜色子集 (构建后仍可经 [`TextArea::bind_theme`] 每帧刷新)。
///
/// **为什么需要它**: 视图树只在启动时构建一次 (`danqing/src/window/mod.rs` 的
/// `let tree = app.view();`, 之后整棵交给 Handler 不再重建), 所以 `themed(&theme)`
/// 烘进去的颜色不会跟随运行时切主题。`TextArea` 的主题色**没有任何每帧通路**。
///
/// 形状与 [`crate::widget::TitleBar::bind_theme`] 一致 —— 后续组件要补时请沿用。
#[derive(Debug, Clone, Copy, PartialEq)]
struct TextAreaColors {
    text: Color,
    background: Color,
    selection: Color,
    caret: Color,
    border: Color,
    focus_border: Color,
}

impl TextAreaColors {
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

/// 多行文本输入组件。
/// 输入回灌绑定: 从类型擦除的应用状态产出 (代次, 文本)。
type SetBinding = Box<dyn Fn(&dyn Any) -> (u64, String)>;

pub struct TextArea {
    /// 共享文本编辑状态。
    editor: TextEditor,
    /// 主题绑定 (每帧刷新随主题流动的颜色; 见 [`TextArea::bind_theme`])。
    theme_binding: Option<ThemeBinding>,
    /// 回车回调 (裸回车触发; Shift+Enter/IME 合成期不触发; 见 [`TextArea::on_enter`])。
    enter_cb: Option<Box<dyn Fn() -> Box<dyn std::any::Any>>>,
    /// 聚焦回调 (FocusIn 产出一条应用消息; 见 [`TextArea::on_focus`])。
    focus_cb: Option<Box<dyn Fn() -> Box<dyn std::any::Any>>>,
    /// 失焦回调 (FocusOut 产出一条应用消息; 见 [`TextArea::on_blur`])。
    blur_cb: Option<Box<dyn Fn() -> Box<dyn std::any::Any>>>,
    /// 占位文字 (空态 + 无合成时显示; 见 [`TextArea::placeholder`])。
    placeholder: Option<String>,
    /// 占位颜色。
    placeholder_color: Color,
    /// 占位色绑定（每帧刷新；见 [`TextArea::bind_placeholder_color`]）。
    placeholder_binding: Option<PlaceholderBinding>,
    /// 输入回灌绑定 (代次门控; 见 [`TextArea::bind_set`])。
    set_binding: Option<SetBinding>,
    /// 上次见到的回灌代次。
    last_set_rev: u64,
    /// 是否获得焦点。
    focused: bool,
    /// 字体大小。
    font_size: u16,
    /// 文本字族（SPEC-ui-type-hierarchy）：内容/preedit 的 measure 与 paint 同族；
    /// 默认 Mono。
    font_family: FontFamily,
    /// 斜体覆盖（SPEC-widget-italic）：None = 沿用显式族原值。
    italic: Option<bool>,
    /// 占位符等辅助文字字族（字重分层低档）；默认 Mono。
    aux_font_family: FontFamily,
    /// 文本颜色。
    color: Color,
    /// 背景色。
    background: Color,
    /// 背景色是否由调用方显式指定（`background()`）；显式指定后 `bind_theme`
    /// 不再覆盖（聊天输入卡用透明底让卡面承托）。
    background_explicit: bool,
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
    /// 显式宽度(未指定则按约束上限)。
    width: Option<f32>,
    /// 最小高度(未指定则只随内容增长;内容超高时仍随内容,供 Scrollable 滚动)。
    height: Option<f32>,
    /// layout/paint 缓存:自身绝对矩形。
    area: Cell<Rect>,
    /// 每行文本的字符区间与宽度。
    lines: Vec<Line>,
    /// 每行每个字符右侧的 x 偏移,用于命中测试。
    char_offsets: Vec<Vec<f32>>,
    /// 行高。
    line_height: f32,
    /// 光标可见性(由动画控制闪烁)。
    caret_visible: bool,
    /// IME 合成文本。
    preedit: Option<String>,
    /// 鼠标拖拽选区状态。
    dragging: bool,
    /// 稳定焦点标识 (供 `App::focus_request` 按名聚焦)。
    id: Option<&'static str>,
}

impl TextArea {
    /// 创建多行文本输入框,使用默认浅色主题 token。
    pub fn new() -> Self {
        Self::themed(&LightTheme)
    }

    /// 使用指定主题创建多行文本输入框。
    pub fn themed(theme: &impl Theme) -> Self {
        let colors = TextAreaColors::from_theme(theme);
        Self {
            editor: TextEditor::new(),
            theme_binding: None,
            focused: false,
            font_size: theme.font_size_body(),
            font_family: FontFamily::Mono,
            italic: None,
            aux_font_family: FontFamily::Mono,
            color: colors.text,
            background: colors.background,
            background_explicit: false,
            selection_color: colors.selection,
            caret_color: colors.caret,
            padding: Edges::symmetric(theme.spacing_md(), theme.spacing_sm()),
            radius: theme.radius_sm(),
            border_color: colors.border,
            focus_border_color: colors.focus_border,
            border_width: 1.0,
            width: None,
            height: None,
            area: Cell::new(Rect::default()),
            lines: vec![Line::empty()],
            char_offsets: vec![Vec::new()],
            line_height: 0.0,
            caret_visible: true,
            preedit: None,
            enter_cb: None,
            focus_cb: None,
            blur_cb: None,
            placeholder: None,
            placeholder_color: Color::from_srgb8(160, 160, 160),
            placeholder_binding: None,
            set_binding: None,
            last_set_rev: 0,
            dragging: false,
            id: None,
        }
    }

    /// 绑定主题：每帧从应用状态重取主题，刷新随主题流动的颜色
    /// (正文/底色/选区/光标/边框/焦点边框); 其余规格 (字号、内边距、圆角、
    /// 边框粗细) 保持构建时的值。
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
                .expect("TextArea 主题绑定的状态类型不匹配");
            TextAreaColors::from_theme(&f(state))
        }));
        self
    }

    /// 绑定占位色：每帧从应用状态取色（明暗切换时占位符跟随主题次级色）。
    pub fn bind_placeholder_color<S: 'static>(mut self, f: impl Fn(&S) -> Color + 'static) -> Self {
        self.placeholder_binding = Some(Box::new(move |state: &dyn Any| {
            let state = state
                .downcast_ref::<S>()
                .expect("TextArea 占位色绑定的状态类型不匹配");
            f(state)
        }));
        self
    }

    /// 设置初始文本。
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

    /// 设置主文本斜体态（SPEC-widget-italic）：内容与 IME preedit 保留
    /// 基族/字重切换真斜体脸；占位符辅助族不受影响。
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
        self.background_explicit = true;
        self
    }

    /// 设置背景圆角半径。
    pub fn radius(mut self, radius: f32) -> Self {
        self.radius = radius;
        self
    }

    /// 设置边框粗细 (0 = 不画边框)。
    ///
    /// 用于「外层卡片承托」的复合输入卡: 文本区去边框融进卡面,
    /// 焦点提示交给卡片或占位文案, 避免双层描边。
    pub fn border_width(mut self, width: f32) -> Self {
        self.border_width = width;
        self
    }

    /// 设置稳定焦点标识 (供 `App::focus_request` 按名聚焦)。
    pub fn id(mut self, id: &'static str) -> Self {
        self.id = Some(id);
        self
    }

    /// 设置显式宽度。
    pub fn width(mut self, width: f32) -> Self {
        self.width = Some(width);
        self
    }

    /// 设置最小高度。
    ///
    /// 内容不足时保持该高度 (如填满 Scrollable 视口,避免背景接缝);
    /// 内容超高时仍随内容增长, 由外层 Scrollable 滚动。
    pub fn height(mut self, height: f32) -> Self {
        self.height = Some(height);
        self
    }

    /// 设置文本变化回调(每次编辑后触发)。
    pub fn on_change<M: 'static>(mut self, f: impl Fn(&str) -> M + 'static) -> Self {
        self.editor = self.editor.on_change(f);
        self
    }

    /// 回车回调 (chat-ui-polish R-4): **裸回车**触发一次; Shift+Enter 换行、
    /// IME 合成期回车只上屏/选词, 均不触发。
    pub fn on_enter<M: 'static>(mut self, f: impl Fn() -> M + 'static) -> Self {
        self.enter_cb = Some(Box::new(move || Box::new(f())));
        self
    }

    /// 聚焦回调 (FocusIn 产出一条应用消息)。
    ///
    /// 典型用法: 输入卡把「文本区聚焦」透出为应用状态, 卡面 `Box`
    /// 画聚焦描边 (`bind_border_color`)——焦点视觉不只停在光标上。
    pub fn on_focus<M: 'static>(mut self, f: impl Fn() -> M + 'static) -> Self {
        self.focus_cb = Some(Box::new(move || Box::new(f())));
        self
    }

    /// 失焦回调 (FocusOut 产出一条应用消息; 与 [`TextArea::on_focus`] 配对)。
    pub fn on_blur<M: 'static>(mut self, f: impl Fn() -> M + 'static) -> Self {
        self.blur_cb = Some(Box::new(move || Box::new(f())));
        self
    }

    /// 占位文字 (空态 + 无合成时显示)。
    pub fn placeholder(mut self, text: impl Into<String>, color: Color) -> Self {
        self.placeholder = Some(text.into());
        self.placeholder_color = color;
        self
    }

    /// 输入回灌绑定: `f` 返回 (代次, 文本), 代次变化即 [`TextArea::set_text`]
    /// (空 = 清空)。覆盖「发送清空」与「编辑重发回填」两条链; 同代次不回灌,
    /// 不与用户输入打架。
    pub fn bind_set<S: 'static>(mut self, f: impl Fn(&S) -> (u64, String) + 'static) -> Self {
        self.set_binding = Some(Box::new(move |state: &dyn Any| {
            let state = state
                .downcast_ref::<S>()
                .expect("TextArea 回灌绑定的状态类型不匹配");
            f(state)
        }));
        self
    }

    /// 清空文本 (可撤销; 不触发 `on_change`)。
    pub fn clear(&mut self) {
        self.editor.select_all();
        self.editor.cut_selection();
        self.preedit = None;
    }

    /// 设置文本 (可撤销; 不触发 `on_change`)。
    pub fn set_text(&mut self, text: &str) {
        self.editor.select_all();
        self.editor.cut_selection();
        self.insert(text);
        self.preedit = None;
    }

    /// 当前文本(不含 preedit)。
    pub fn value(&self) -> &str {
        self.editor.text()
    }

    /// 光标位置(测试用)。
    #[cfg(test)]
    pub(crate) fn cursor(&self) -> usize {
        self.editor.cursor()
    }

    /// 设置光标位置(测试用)。
    #[cfg(test)]
    pub(crate) fn set_cursor(&mut self, cursor: usize) {
        self.editor.set_cursor(cursor);
    }

    /// 选区锚点(测试用)。
    #[cfg(test)]
    pub(crate) fn anchor(&self) -> usize {
        self.editor.anchor()
    }

    /// 设置选区锚点(测试用)。
    #[cfg(test)]
    pub(crate) fn set_anchor(&mut self, anchor: usize) {
        self.editor.set_anchor(anchor);
    }

    /// 当前背景色(测试用)。
    #[cfg(test)]
    pub(crate) fn background_color(&self) -> Color {
        self.background
    }

    /// 当前文本颜色(测试用)。
    #[cfg(test)]
    pub(crate) fn text_color_value(&self) -> Color {
        self.color
    }

    /// 当前光标所在行索引(测试用)。
    #[cfg(test)]
    pub(crate) fn cursor_line_index(&self) -> usize {
        self.cursor_line()
    }

    /// 当前圆角半径(测试用)。
    #[cfg(test)]
    pub(crate) fn radius_value(&self) -> f32 {
        self.radius
    }

    /// 重新计算行排版与每行字符偏移。
    fn rebuild_lines(&mut self, texts: &mut TextBatch, content_width: f32) {
        let font_family = self.effective_font_family();
        self.lines = break_lines(self.editor.text(), content_width, &mut |ch| {
            texts.measure_in(font_family, &ch.to_string(), self.font_size)
        });

        self.char_offsets.clear();
        for line in &self.lines {
            let mut offsets = Vec::with_capacity(line.len());
            let start_byte = char_to_byte(self.editor.text(), line.start);
            let end_byte = char_to_byte(self.editor.text(), line.end);
            let mut x = 0.0f32;
            for ch in self.editor.text()[start_byte..end_byte].chars() {
                x += texts.measure_in(font_family, &ch.to_string(), self.font_size);
                offsets.push(x);
            }
            self.char_offsets.push(offsets);
        }
    }

    /// 返回光标所在行的索引。
    fn cursor_line(&self) -> usize {
        self.line_index_of_char(self.editor.cursor())
    }

    /// 返回字符索引所在行的索引。
    ///
    /// 字符索引等于某行 end 时,归该行所有(表示行尾插入位置)。
    fn line_index_of_char(&self, char_idx: usize) -> usize {
        self.lines
            .iter()
            .position(|line| char_idx <= line.end)
            .unwrap_or(self.lines.len().saturating_sub(1))
    }

    /// 测量到指定行指定列的文本宽度。
    fn measure_to(&self, line_idx: usize, col: usize) -> f32 {
        if col == 0 {
            return 0.0;
        }
        let offsets = &self.char_offsets[line_idx];
        offsets.get(col - 1).copied().unwrap_or(0.0)
    }

    /// 将本地 x 坐标(相对于文本起点)转换为列数。
    fn hit_to_col(&self, line_idx: usize, local_x: f32) -> usize {
        let offsets = &self.char_offsets[line_idx];
        if offsets.is_empty() {
            return 0;
        }
        offsets
            .partition_point(|offset| *offset <= local_x)
            .min(offsets.len())
    }

    /// 将本地 (x, y) 转换为字符索引。
    fn hit_to_index(&self, local_x: f32, local_y: f32) -> usize {
        let line_idx = if local_y <= self.padding.top {
            0
        } else {
            let idx = ((local_y - self.padding.top) / self.line_height).floor() as usize;
            idx.min(self.lines.len().saturating_sub(1))
        };
        let line = self.lines[line_idx];
        let col = self.hit_to_col(line_idx, local_x - self.padding.left);
        (line.start + col).min(line.end)
    }

    /// 在光标处插入文本。
    fn insert(&mut self, text: &str) {
        self.editor.insert(text);
    }

    /// 通知应用文本已变化。
    fn notify_change(&self, msgs: &mut MsgQueue) {
        self.editor.notify_change(msgs);
    }

    /// 全选文本。
    fn select_all(&mut self) {
        self.editor.select_all();
    }

    /// 选区范围(起点,终点),保证 start <= end。
    fn selection_range(&self) -> (usize, usize) {
        self.editor.selection_range()
    }

    /// 水平移动光标。
    fn move_cursor_horizontal(&mut self, delta: isize, extend_selection: bool) {
        self.editor.move_cursor(delta, extend_selection);
    }

    /// 垂直移动光标(按行)。
    fn move_cursor_vertical(&mut self, delta: isize, extend_selection: bool) {
        let line_idx = self.cursor_line();
        let col = self.editor.cursor() - self.lines[line_idx].start;
        let target_idx = if delta < 0 {
            line_idx.saturating_sub(delta.unsigned_abs())
        } else {
            (line_idx + delta as usize).min(self.lines.len() - 1)
        };
        let target_line = self.lines[target_idx];
        let target_col = col.min(target_line.len());
        self.editor.set_cursor(target_line.start + target_col);
        if !extend_selection {
            self.editor.set_anchor(self.editor.cursor());
        }
    }

    /// 撤销上一次编辑。
    fn undo(&mut self) -> bool {
        self.editor.undo()
    }

    /// 重做上一次撤销。
    fn redo(&mut self) -> bool {
        self.editor.redo()
    }
}

impl Default for TextArea {
    fn default() -> Self {
        Self::new()
    }
}

impl Widget for TextArea {
    fn sync(&mut self, state: &dyn Any) {
        let refill = self.set_binding.as_ref().map(|binding| binding(state));
        if let Some((rev, text)) = refill
            && rev != self.last_set_rev
        {
            self.last_set_rev = rev;
            self.set_text(&text);
        }
        if let Some(binding) = &self.theme_binding {
            let c = binding(state);
            self.color = c.text;
            if !self.background_explicit {
                self.background = c.background;
            }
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
        self.line_height = texts.line_height_in(font_family, f32::from(self.font_size));
        let content_width =
            self.width.unwrap_or(constraints.max_width).max(0.0) - self.padding.horizontal();
        self.rebuild_lines(texts, content_width.max(0.0));

        let max_line_width = self.lines.iter().map(|l| l.width).fold(0.0, f32::max);
        let width = self
            .width
            .unwrap_or(constraints.max_width)
            .max(max_line_width + self.padding.horizontal());
        let content_height = self.lines.len() as f32 * self.line_height + self.padding.vertical();
        let height = content_height.max(self.height.unwrap_or(0.0));
        let size = constraints.constrain(Size::new(width, height));
        self.area.set(Rect::new(Point::ZERO, size));
        size
    }

    fn paint(&self, area: Rect, rects: &mut RectBatch, texts: &mut TextBatch) {
        let font_family = self.effective_font_family();
        self.area.set(area);

        // 背景与边框共用同一份像素对齐几何: 轮廓精确重合 (贴合),
        // 且 1px 描边落在完整像素行上满强度渲染 (底边发虚的根因对策)。
        let surface = area.snap_to_pixels();
        rects.push_rect(surface, self.background, self.radius);

        // 边框: 聚焦时使用 accent,否则使用默认边框色。
        let border_color = if self.focused {
            self.focus_border_color
        } else {
            self.border_color
        };
        rects.push_rounded_border(surface, border_color, self.radius, self.border_width);

        let text_x = area.origin.x + self.padding.left;
        let ascent = texts.ascent_in(font_family, f32::from(self.font_size));
        let (sel_start, sel_end) = self.selection_range();

        for (line_idx, line) in self.lines.iter().enumerate() {
            let line_y = area.origin.y + self.padding.top + line_idx as f32 * self.line_height;
            let baseline = line_y + ascent;

            // 选区高亮
            if sel_start < sel_end && self.focused {
                let line_sel_start = sel_start.max(line.start).min(line.end);
                let line_sel_end = sel_end.max(line.start).min(line.end);
                if line_sel_start < line_sel_end {
                    let x0 = text_x + self.measure_to(line_idx, line_sel_start - line.start);
                    let x1 = text_x + self.measure_to(line_idx, line_sel_end - line.start);
                    rects.push_rect(
                        Rect::from_xywh(x0, line_y, x1 - x0, self.line_height),
                        self.selection_color,
                        0.0,
                    );
                }
            }

            // 基础文本
            let start_byte = char_to_byte(self.editor.text(), line.start);
            let end_byte = char_to_byte(self.editor.text(), line.end);
            texts.push_text_in(
                font_family,
                &self.editor.text()[start_byte..end_byte],
                text_x,
                baseline,
                self.font_size,
                self.color,
            );
        }

        // 占位文字: 空态 + 无合成时显示 (chat-ui-polish R-4)。
        if self.editor.text().is_empty() && self.preedit.is_none() {
            if let Some(placeholder) = &self.placeholder {
                let baseline = area.origin.y + self.padding.top + ascent;
                texts.push_text_in(
                    self.aux_font_family,
                    placeholder,
                    area.origin.x + self.padding.left,
                    baseline,
                    self.font_size,
                    self.placeholder_color,
                );
            }
        }

        // preedit 文本与下划线(显示在光标处)。
        if let Some(preedit) = &self.preedit {
            let line_idx = self.cursor_line();
            let line = self.lines[line_idx];
            let col = self.editor.cursor() - line.start;
            let pre_x = text_x + self.measure_to(line_idx, col);
            let pre_y = area.origin.y + self.padding.top + line_idx as f32 * self.line_height;
            let baseline = pre_y + ascent;
            texts.push_text_in(
                font_family,
                preedit,
                pre_x,
                baseline,
                self.font_size,
                self.color,
            );
            let pre_width = texts.measure_in(font_family, preedit, self.font_size);
            let underline_y = baseline + self.line_height * 0.15;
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
            let line_idx = self.cursor_line();
            let line = self.lines[line_idx];
            let col = self.editor.cursor() - line.start;
            let preedit_w = self.preedit.as_ref().map_or(0.0, |preedit| {
                texts.measure_in(font_family, preedit, self.font_size)
            });
            let caret_x = text_x + self.measure_to(line_idx, col) + preedit_w;
            let caret_y = area.origin.y + self.padding.top + line_idx as f32 * self.line_height;
            rects.push_rect(
                Rect::from_xywh(caret_x, caret_y, 2.0, self.line_height),
                self.caret_color,
                0.0,
            );
        }
    }

    fn event(&mut self, event: &Event, area: Rect, msgs: &mut MsgQueue) -> EventResult {
        // IME 组合期键盘归输入法：preedit 未上屏前，方向/退格/空格/快捷键一律
        // 不落到编辑器——否则 Ctrl+Z 会在组合中途清走正文、光标跳回行首，
        // 后续 preedit 画到正文前面（2026-12-07 围炉实录「录入中文光标跑到
        // 前面」；此前只拦了回车，空格还会往正文插空格）。
        if self.preedit.is_some() && matches!(event, Event::Key { pressed: true, .. }) {
            return EventResult::Consumed;
        }
        let mut changed = false;
        let result = match event {
            Event::FocusIn => {
                self.focused = true;
                self.caret_visible = true;
                if let Some(cb) = &self.focus_cb {
                    msgs.push(cb());
                }
                EventResult::Consumed
            }
            Event::FocusOut => {
                self.focused = false;
                self.preedit = None;
                self.dragging = false;
                if let Some(cb) = &self.blur_cb {
                    msgs.push(cb());
                }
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
                    self.move_cursor_horizontal(-1, *shift);
                    EventResult::Consumed
                }
                Key::Named(NamedKey::ArrowRight) => {
                    self.move_cursor_horizontal(1, *shift);
                    EventResult::Consumed
                }
                Key::Named(NamedKey::ArrowUp) => {
                    self.move_cursor_vertical(-1, *shift);
                    EventResult::Consumed
                }
                Key::Named(NamedKey::ArrowDown) => {
                    self.move_cursor_vertical(1, *shift);
                    EventResult::Consumed
                }
                Key::Named(NamedKey::Home) => {
                    let line = self.lines[self.cursor_line()];
                    self.editor.set_cursor(line.start);
                    if !shift {
                        self.editor.set_anchor(line.start);
                    }
                    EventResult::Consumed
                }
                Key::Named(NamedKey::End) => {
                    let line = self.lines[self.cursor_line()];
                    self.editor.set_cursor(line.end);
                    if !shift {
                        self.editor.set_anchor(line.end);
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
                    // 裸回车 = 回调(发送语义); Shift+Enter 换行。合成期回车是
                    // 选词上屏，由顶部 preedit 守卫吞掉（chat-ui-polish 必改 10）。
                    if *shift {
                        self.insert("\n");
                        changed = true;
                    } else if let Some(cb) = &self.enter_cb {
                        msgs.push(cb());
                    } else {
                        self.insert("\n");
                        changed = true;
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
                    let local_x = p.x - area.origin.x;
                    let local_y = p.y - area.origin.y;
                    self.editor.set_cursor(self.hit_to_index(local_x, local_y));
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
                if area.contains(*position) {
                    let local_x = position.x - area.origin.x;
                    let local_y = position.y - area.origin.y;
                    self.editor.set_cursor(self.hit_to_index(local_x, local_y));
                    self.editor.set_anchor(self.editor.cursor());
                    self.dragging = true;
                    EventResult::Consumed
                } else {
                    EventResult::Ignored
                }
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

    fn focus_id(&self) -> Option<&'static str> {
        self.id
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
        let line_idx = self.cursor_line();
        let line = self.lines[line_idx];
        let col = self.editor.cursor() - line.start;
        let cursor_x = self.measure_to(line_idx, col);
        let x = area.origin.x + self.padding.left + cursor_x;
        let y = area.origin.y + self.padding.top + line_idx as f32 * self.line_height;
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

        let mut area = TextArea::themed(&LightTheme).bind_theme(|s: &S| s.0);
        area.sync(&S(scene(
            Color::from_srgb8(1, 2, 3),
            Color::from_srgb8(4, 5, 6),
        )));

        assert_eq!(area.color, Color::from_srgb8(1, 2, 3), "正文色应来自新主题");
        assert_eq!(
            area.focus_border_color,
            Color::from_srgb8(4, 5, 6),
            "焦点边框色 = 新主题的 accent"
        );
    }

    #[test]
    fn bind_placeholder_color_refreshes_each_frame() {
        use crate::theme::{ScenePalette, SceneTheme};

        fn scene(secondary: Color) -> SceneTheme {
            SceneTheme::new(ScenePalette {
                base: Color::WHITE,
                accent: Color::WHITE,
                text_primary: Color::WHITE,
                text_secondary: secondary,
                surface: Color::WHITE,
                surface_input: Color::WHITE,
                backdrop_light: Color::WHITE,
                backdrop_dark: Color::WHITE,
            })
        }
        struct S(SceneTheme);

        let mut area = TextArea::themed(&LightTheme)
            .placeholder("提示", Color::from_srgb8(9, 9, 9))
            .bind_placeholder_color(|s: &S| s.0.text_secondary());
        area.sync(&S(scene(Color::from_srgb8(7, 8, 9))));
        assert_eq!(
            area.placeholder_color,
            Color::from_srgb8(7, 8, 9),
            "占位色应每帧从绑定取新主题次级色"
        );
    }

    #[test]
    fn explicit_background_survives_bind_theme() {
        use crate::theme::{ScenePalette, SceneTheme};

        struct S(SceneTheme);
        let scene = SceneTheme::new(ScenePalette {
            base: Color::WHITE,
            accent: Color::WHITE,
            text_primary: Color::WHITE,
            text_secondary: Color::WHITE,
            surface: Color::WHITE,
            surface_input: Color::from_srgb8(20, 20, 20),
            backdrop_light: Color::WHITE,
            backdrop_dark: Color::WHITE,
        });
        let mut area = TextArea::themed(&LightTheme)
            .background(Color::TRANSPARENT)
            .bind_theme(|s: &S| s.0);
        area.sync(&S(scene));
        assert_eq!(
            area.background,
            Color::TRANSPARENT,
            "显式透明底不得被 bind_theme 覆盖回 surface_input"
        );
    }

    #[test]
    fn text_area_uses_theme_defaults() {
        let area = TextArea::new();
        assert_eq!(area.text_color_value(), LightTheme.text_primary());
        assert_eq!(area.background_color(), LightTheme.surface_input());
        assert_eq!(area.radius_value(), LightTheme.radius_sm());
    }

    #[test]
    fn text_area_themed_uses_provided_theme() {
        let area = TextArea::themed(&LightTheme);
        assert_eq!(area.text_color_value(), LightTheme.text_primary());
        assert_eq!(area.background_color(), LightTheme.surface_input());
    }

    #[test]
    fn text_area_custom_overrides_theme() {
        let custom_bg = Color::from_srgb8(255, 0, 0);
        let area = TextArea::new().background(custom_bg).radius(8.0);
        assert_eq!(area.background_color(), custom_bg);
        assert_eq!(area.radius_value(), 8.0);
    }

    fn area() -> Rect {
        Rect::from_xywh(0.0, 0.0, 500.0, 500.0)
    }

    /// 主题 token 在**实例里**的表示 —— 与 `RectBatch::instance_colors` 同一表示。
    ///
    /// 实例里存的是**线性空间**值 (GPU 边界做 sRGB→linear, 见 `render/linear.rs`),
    /// 所以这里必须同样解码。拿 token 的原始 sRGB 分量去比, 断言的是修好双重
    /// gamma **之前**的旧行为。
    fn rgba_of(c: Color) -> [f32; 4] {
        let l = crate::render::LinearRgba::from(c);
        [l.r, l.g, l.b, l.a]
    }

    /// 外框**上边**那条描边段的颜色。
    ///
    /// 按几何定位而非「批次里出现过 accent」: accent 同时用于光标与选区, 后者在
    /// 焦点取色失效时照样存在 —— 那种写法会让本测试因错误的原因变绿。
    fn top_border_color(ta: &mut TextArea) -> [f32; 4] {
        let a = area();
        let mut rects = RectBatch::new();
        let mut texts = TextBatch::new();
        ta.paint(a, &mut rects, &mut texts);
        let colors = rects.instance_colors();
        let idx = rects
            .instance_rects()
            .iter()
            .position(|r| r.origin.y == a.origin.y && r.size.height == 1.0 && r.size.width > 1.0)
            .expect("外框上边应被绘制");
        colors[idx]
    }

    #[test]
    fn focus_in_turns_the_border_accent_and_focus_out_restores_it() {
        let mut ta = TextArea::new();
        let resting = rgba_of(LightTheme.border());
        let focused = rgba_of(LightTheme.accent());
        assert_ne!(
            resting, focused,
            "前提: 两个 token 必须不同, 否则本测试无法证伪"
        );

        assert_eq!(top_border_color(&mut ta), resting, "静默态: 常规边框色");

        let mut msgs = MsgQueue::new();
        assert_eq!(
            ta.event(&Event::FocusIn, area(), &mut msgs),
            EventResult::Consumed,
            "FocusIn 应被消费"
        );
        assert_eq!(top_border_color(&mut ta), focused, "焦点态: 边框转 accent");

        ta.event(&Event::FocusOut, area(), &mut msgs);
        assert_eq!(top_border_color(&mut ta), resting, "失焦后: 复原常规边框色");
    }

    #[test]
    fn border_width_zero_draws_no_border() {
        // 复合输入卡（外层卡片承托）: 文本区边框归零后不再有任何描边实例,
        // 否则卡内会出现第二层框。
        let ta = TextArea::new().border_width(0.0);
        let a = area();
        let mut rects = RectBatch::new();
        let mut texts = TextBatch::new();
        ta.paint(a, &mut rects, &mut texts);
        let border_count = rects
            .instance_rects()
            .iter()
            .filter(|r| r.size.height == 1.0 && r.size.width > 1.0)
            .count();
        assert_eq!(border_count, 0, "border_width(0) 不应再画边框");
    }

    #[test]
    fn id_builder_is_reported_as_focus_id() {
        // 启动即聚焦输入框（chat-ui-polish R-4）：TextArea 必须能被
        // App::focus_request 按稳定 id 找到。
        let ta = TextArea::new().id("chat-input");
        assert_eq!(ta.focus_id(), Some("chat-input"));
        assert_eq!(TextArea::new().focus_id(), None, "未设 id 时不参与按名聚焦");
    }

    #[test]
    fn height_builder_sets_min_height() {
        let mut texts = TextBatch::new();
        let mut t = TextArea::new().width(400.0).height(160.0);
        let size = t.layout(Constraints::loose(Size::new(800.0, 800.0)), &mut texts);
        assert!(
            (size.height - 160.0).abs() < 0.01,
            "空内容时应保持显式高度 160, 实际 {}",
            size.height
        );
    }

    #[test]
    fn height_builder_does_not_cap_content_growth() {
        let mut texts = TextBatch::new();
        let long = "行\n".repeat(30);
        let mut t = TextArea::new().width(400.0).height(160.0).text(long);
        let size = t.layout(Constraints::loose(Size::new(800.0, 800.0)), &mut texts);
        assert!(
            size.height > 160.0,
            "内容超高时应随内容增长以支持滚动, 实际 {}",
            size.height
        );
    }

    #[test]
    fn on_focus_and_on_blur_emit_messages() {
        let mut ta = TextArea::new().on_focus(|| "in").on_blur(|| "out");
        let mut msgs = MsgQueue::new();
        ta.event(&Event::FocusIn, area(), &mut msgs);
        assert_eq!(msgs.len(), 1, "FocusIn 应产出聚焦消息");
        assert_eq!(msgs[0].downcast_ref::<&str>(), Some(&"in"));
        ta.event(&Event::FocusOut, area(), &mut msgs);
        assert_eq!(msgs.len(), 2, "FocusOut 应产出失焦消息");
        assert_eq!(msgs[1].downcast_ref::<&str>(), Some(&"out"));
    }

    #[test]
    fn on_enter_fires_on_bare_enter_only() {
        let mut t = TextArea::new().on_enter(|| "sent");
        let mut msgs = Vec::new();
        let area = Rect::default();
        // Shift+Enter = 换行, 不触发。
        t.event(
            &Event::Key {
                key: Key::Named(NamedKey::Enter),
                pressed: true,
                shift: true,
                ctrl: false,
                alt: false,
            },
            area,
            &mut msgs,
        );
        assert!(msgs.is_empty(), "Shift+Enter 不得触发回车回调");
        assert_eq!(t.value(), "\n");
        // IME 合成期回车 = 选词语义, 不触发。
        t.clear();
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
        assert!(msgs.is_empty(), "IME 合成期回车不得触发");
        assert_eq!(t.value(), "", "组合期回车只吞键，不得往正文插换行");
        t.event(
            &Event::Ime(ImeEvent::Commit {
                value: "你".into()
            }),
            area,
            &mut msgs,
        );
        // 裸回车触发一次。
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
        assert_eq!(msgs.len(), 1, "裸回车应产出一次回调");
    }

    /// 组合期键盘整体归输入法（2026-12-07 围炉实录「录入中文光标跑到前面」）：
    /// preedit 未上屏前 Ctrl+Z/退格/空格都不得改动正文——撤销会把光标清回
    /// 行首，后续 preedit 随之画到正文前面。
    #[test]
    fn keys_are_swallowed_during_ime_composition() {
        let mut t = TextArea::new();
        let mut msgs = Vec::new();
        let area = Rect::default();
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
        assert!(t.preedit.is_some(), "组合态不得被按键破坏");

        // 上屏照常落在正文末尾。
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

    /// 组合期光标画在 preedit 之后（2026-12-07 围炉实录「录入中文过程光标
    /// 始终跑到前面」：画在组合起点时，屏上唯一文字是 preedit，光标看起来
    /// 就跑到了正文最前面）。判据：挂上 preedit 后光标右移恰好一个 preedit 宽。
    #[test]
    fn caret_sits_after_preedit_during_composition() {
        fn caret_x(t: &TextArea, area: Rect) -> f32 {
            let mut rects = RectBatch::new();
            let mut texts = TextBatch::new();
            t.paint(area, &mut rects, &mut texts);
            rects
                .instance_rects()
                .into_iter()
                .find(|r| r.size.width == 2.0 && r.size.height == t.line_height)
                .map(|r| r.origin.x)
                .expect("光标实例必须在")
        }

        let mut t = TextArea::new();
        let area = Rect::from_xywh(0.0, 0.0, 600.0, 120.0);
        let mut msgs = Vec::new();
        let mut texts = TextBatch::new();
        t.layout(Constraints::loose(Size::new(600.0, 120.0)), &mut texts);
        t.event(&Event::FocusIn, area, &mut msgs);
        t.event(
            &Event::Ime(ImeEvent::Commit {
                value: "你好".into(),
            }),
            area,
            &mut msgs,
        );
        t.layout(Constraints::loose(Size::new(600.0, 120.0)), &mut texts);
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
    fn bind_set_refills_and_clears_on_rev_change() {
        struct S(u64, &'static str);
        let mut t = TextArea::new().bind_set(|s: &S| (s.0, s.1.to_string()));
        t.sync(&S(1, "回填"));
        assert_eq!(t.value(), "回填");
        t.sync(&S(1, "别的"));
        assert_eq!(t.value(), "回填", "同代次不回灌(不与用户输入打架)");
        t.sync(&S(2, ""));
        assert_eq!(t.value(), "", "代次变化空文本 = 清空");
    }

    #[test]
    fn insert_and_newline() {
        let mut t = TextArea::new();
        let mut texts = crate::TextBatch::new();
        t.layout(Constraints::loose(Size::new(500.0, 500.0)), &mut texts);
        t.insert("ab");
        t.insert("\n");
        t.insert("c");
        assert_eq!(t.value(), "ab\nc");
        assert_eq!(t.cursor(), 4);
    }

    #[test]
    fn enter_after_first_line_advances_caret_to_second_line() {
        // 回归测试:第一行输入字符后按 Enter,
        // 光标必须落在第二行首列(而非 fallback 回第一行行首)。
        // 根因:`break_lines` 未为末尾 '\n' 产生占位空行。
        let mut t = TextArea::new();
        let mut texts = crate::TextBatch::new();
        t.layout(Constraints::loose(Size::new(500.0, 500.0)), &mut texts);

        t.insert("ab");
        assert_eq!(t.cursor(), 2);

        t.event(
            &Event::Key {
                key: Key::Named(NamedKey::Enter),
                pressed: true,
                shift: false,
                ctrl: false,
                alt: false,
            },
            area(),
            &mut Vec::new(),
        );
        assert_eq!(t.value(), "ab\n");
        assert_eq!(t.cursor(), 3);

        // 下一帧 layout 才会重建行;测试中显式触发。
        t.layout(Constraints::loose(Size::new(500.0, 500.0)), &mut texts);

        // 光标应在新行(索引 1)而非第一行(索引 0)。
        // paint() 通过同一个 cursor_line() 推 caret_y,
        // 因此本断言同时覆盖布局与渲染两个面。
        assert_eq!(t.cursor_line_index(), 1);
    }

    #[test]
    fn space_inserts_space() {
        let mut t = TextArea::new();
        let mut texts = crate::TextBatch::new();
        t.layout(Constraints::loose(Size::new(500.0, 500.0)), &mut texts);
        t.insert("ab");
        t.event(
            &Event::Key {
                key: Key::Named(NamedKey::Space),
                pressed: true,
                shift: false,
                ctrl: false,
                alt: false,
            },
            area(),
            &mut Vec::new(),
        );
        assert_eq!(t.value(), "ab ");
        assert_eq!(t.cursor(), 3);
    }

    #[test]
    fn arrow_up_down_moves_between_lines() {
        let mut t = TextArea::new().text("ab\ncd");
        let mut texts = crate::TextBatch::new();
        t.layout(Constraints::loose(Size::new(500.0, 500.0)), &mut texts);
        // 光标在末尾(第 1 行第 2 列之后)。
        assert_eq!(t.cursor(), 5);

        t.move_cursor_vertical(-1, false);
        // 移到上一行,列数 clamp 到上一行长度 2
        assert_eq!(t.cursor(), 2);

        t.move_cursor_vertical(1, false);
        assert_eq!(t.cursor(), 5);
    }

    #[test]
    fn home_end_keys_move_per_line() {
        let mut t = TextArea::new().text("ab\ncd");
        let mut texts = crate::TextBatch::new();
        t.layout(Constraints::loose(Size::new(500.0, 500.0)), &mut texts);
        t.set_cursor(5); // 第 1 行末尾
        t.set_anchor(5);

        // End 应跳到行尾
        t.event(
            &Event::Key {
                key: Key::Named(NamedKey::End),
                pressed: true,
                shift: false,
                ctrl: false,
                alt: false,
            },
            area(),
            &mut Vec::new(),
        );
        assert_eq!(t.cursor(), 5);

        // Home 应跳到行首
        t.event(
            &Event::Key {
                key: Key::Named(NamedKey::Home),
                pressed: true,
                shift: false,
                ctrl: false,
                alt: false,
            },
            area(),
            &mut Vec::new(),
        );
        assert_eq!(t.cursor(), 3);
    }

    #[test]
    fn backspace_across_newline() {
        let mut t = TextArea::new().text("ab\ncd");
        let mut texts = crate::TextBatch::new();
        t.layout(Constraints::loose(Size::new(500.0, 500.0)), &mut texts);
        t.set_cursor(3); // 第 1 行开头
        t.set_anchor(3);
        t.event(
            &Event::Key {
                key: Key::Named(NamedKey::Backspace),
                pressed: true,
                shift: false,
                ctrl: false,
                alt: false,
            },
            area(),
            &mut Vec::new(),
        );
        assert_eq!(t.value(), "abcd");
        assert_eq!(t.cursor(), 2);
    }

    #[test]
    fn delete_across_newline() {
        let mut t = TextArea::new().text("ab\ncd");
        let mut texts = crate::TextBatch::new();
        t.layout(Constraints::loose(Size::new(500.0, 500.0)), &mut texts);
        t.set_cursor(2); // 第 0 行末尾
        t.set_anchor(2);
        t.event(
            &Event::Key {
                key: Key::Named(NamedKey::Delete),
                pressed: true,
                shift: false,
                ctrl: false,
                alt: false,
            },
            area(),
            &mut Vec::new(),
        );
        assert_eq!(t.value(), "abcd");
        assert_eq!(t.cursor(), 2);
    }

    #[test]
    fn ctrl_a_selects_all() {
        let mut t = TextArea::new().text("ab\ncd");
        let mut texts = crate::TextBatch::new();
        t.layout(Constraints::loose(Size::new(500.0, 500.0)), &mut texts);
        t.event(&Event::FocusIn, area(), &mut Vec::new());
        t.event(
            &Event::Key {
                key: Key::Character("a".to_string()),
                pressed: true,
                shift: false,
                ctrl: true,
                alt: false,
            },
            area(),
            &mut Vec::new(),
        );
        assert_eq!(t.selected_text(), Some("ab\ncd".to_string()));
    }

    #[test]
    fn undo_restores_deleted_text() {
        let mut t = TextArea::new().text("Hello");
        let mut texts = crate::TextBatch::new();
        t.layout(Constraints::loose(Size::new(500.0, 500.0)), &mut texts);

        t.event(
            &Event::Key {
                key: Key::Named(NamedKey::Backspace),
                pressed: true,
                shift: false,
                ctrl: false,
                alt: false,
            },
            area(),
            &mut Vec::new(),
        );
        assert_eq!(t.value(), "Hell");

        t.event(
            &Event::Key {
                key: Key::Character("z".to_string()),
                pressed: true,
                shift: false,
                ctrl: true,
                alt: false,
            },
            area(),
            &mut Vec::new(),
        );
        assert_eq!(t.value(), "Hello");
        assert_eq!(t.cursor(), 5);
    }

    #[test]
    fn undo_redo_cycle() {
        let mut t = TextArea::new().text("Hello");
        let mut texts = crate::TextBatch::new();
        t.layout(Constraints::loose(Size::new(500.0, 500.0)), &mut texts);

        t.insert("!");
        assert_eq!(t.value(), "Hello!");

        t.undo();
        assert_eq!(t.value(), "Hello");

        t.redo();
        assert_eq!(t.value(), "Hello!");
    }

    #[test]
    fn redo_via_keyboard_shortcuts() {
        let mut t = TextArea::new().text("Hello");
        let mut texts = crate::TextBatch::new();
        t.layout(Constraints::loose(Size::new(500.0, 500.0)), &mut texts);

        t.insert("!");
        t.undo();
        assert_eq!(t.value(), "Hello");

        // Ctrl+Shift+Z
        t.event(
            &Event::Key {
                key: Key::Character("z".to_string()),
                pressed: true,
                shift: true,
                ctrl: true,
                alt: false,
            },
            area(),
            &mut Vec::new(),
        );
        assert_eq!(t.value(), "Hello!");

        t.undo();
        // Ctrl+Y
        t.event(
            &Event::Key {
                key: Key::Character("y".to_string()),
                pressed: true,
                shift: false,
                ctrl: true,
                alt: false,
            },
            area(),
            &mut Vec::new(),
        );
        assert_eq!(t.value(), "Hello!");
    }

    #[test]
    fn undo_restores_multiline_cursor_and_anchor() {
        let mut t = TextArea::new().text("ab\ncd");
        let mut texts = crate::TextBatch::new();
        t.layout(Constraints::loose(Size::new(500.0, 500.0)), &mut texts);

        // 选中 "b\nc"
        t.set_cursor(1);
        t.set_anchor(4);
        t.insert("?");
        assert_eq!(t.value(), "a?d");

        t.undo();
        assert_eq!(t.value(), "ab\ncd");
        assert_eq!(t.cursor(), 1);
        assert_eq!(t.anchor(), 4);
    }

    #[test]
    fn new_edit_clears_redo_stack() {
        let mut t = TextArea::new().text("Hello");
        let mut texts = crate::TextBatch::new();
        t.layout(Constraints::loose(Size::new(500.0, 500.0)), &mut texts);

        t.insert("!");
        t.undo();
        assert_eq!(t.value(), "Hello");

        t.insert("?");
        t.redo();
        assert_eq!(t.value(), "Hello?");
    }

    #[test]
    fn undo_stack_depth_limit() {
        let mut t = TextArea::new();
        for i in 0..=crate::widget::form::text_editor::MAX_UNDO {
            t.insert(&i.to_string());
        }
        for _ in 0..crate::widget::form::text_editor::MAX_UNDO {
            t.undo();
        }
        let after_undos = t.value().to_string();
        t.undo();
        assert_eq!(t.value(), after_undos);
    }

    #[test]
    fn mouse_click_positions_cursor() {
        let mut t = TextArea::new().text("ab\ncd");
        let mut texts = crate::TextBatch::new();
        t.layout(Constraints::loose(Size::new(500.0, 500.0)), &mut texts);

        // 点击第一行靠左,光标应接近行首。
        t.event(
            &Event::MouseInput {
                button: MouseButton::Left,
                pressed: true,
                position: Point::new(0.0, 10.0),
            },
            area(),
            &mut Vec::new(),
        );
        assert_eq!(t.cursor(), 0);
    }

    #[test]
    fn ime_area_follows_caret() {
        let mut t = TextArea::new().text("ab\ncd");
        let mut texts = crate::TextBatch::new();
        t.layout(Constraints::loose(Size::new(500.0, 500.0)), &mut texts);
        t.set_cursor(3);
        t.set_anchor(3);

        let mut rects = crate::RectBatch::new();
        t.paint(area(), &mut rects, &mut texts);
        let ime = t.ime_area().unwrap();
        assert!(ime.origin.y > area().origin.y + t.padding.top);
    }

    /// 族旋钮（SPEC-ui-type-hierarchy）：内容与占位分族；默认 Mono 不变。
    /// 字面身份借同批 UV 参考对照断言（图集键 = 族/字/号）。
    #[test]
    fn text_area_font_family_routes_content_and_placeholder() {
        let px = LightTheme.font_size_body();
        let mut area_w = TextArea::new()
            .font_family(FontFamily::Reading)
            .aux_font_family(FontFamily::ReadingRegular)
            .placeholder("占", Color::BLACK);
        let mut texts = TextBatch::new();
        let size = area_w.layout(Constraints::loose(Size::new(300.0, 200.0)), &mut texts);
        let mut rects = RectBatch::new();
        area_w.paint(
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
        texts.push_text_in(FontFamily::Mono, "占", 0.0, -50.0, px, Color::BLACK);
        let uvs = texts.instance_uv_rects();
        let n = uvs.len();
        let painted = &uvs[..n - 2];
        assert!(painted.contains(&uvs[n - 2]), "占位字面应来自轻脸");
        assert!(!painted.contains(&uvs[n - 1]), "占位不得走默认 Mono");

        // 有内容 → 内容字面应走 font_family（Latin "W"：两族异宽可度量；
        // CJK 全角两族同宽，锁不住度量漂移）。
        let mut area_w = TextArea::new().font_family(FontFamily::Reading).text("W");
        let mut texts = TextBatch::new();
        let size = area_w.layout(Constraints::loose(Size::new(300.0, 200.0)), &mut texts);
        let mut rects = RectBatch::new();
        area_w.paint(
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
            area_w.char_offsets[0].last().copied().unwrap_or(0.0),
            w_read,
            "每行字符偏移缓存必须按族度量（光标/点击几何同源）"
        );
    }

    /// 在统一约束下布局并绘制，供有效族与显式族 A/B 对照。
    fn layout_and_paint_text_area(
        text_area: &mut TextArea,
        texts: &mut TextBatch,
        rects: &mut RectBatch,
    ) -> Size {
        let size = text_area.layout(Constraints::loose(Size::new(300.0, 200.0)), texts);
        text_area.paint(
            Rect::from_xywh(0.0, 0.0, size.width, size.height),
            rects,
            texts,
        );
        size
    }

    /// 多行输入同样必须锁住默认兼容、builder 顺序与重复覆盖。
    #[test]
    fn text_area_italic_default_order_and_repeat_matrix() {
        for base in [FontFamily::MonoBold, FontFamily::ReadingBold] {
            let target = base.with_italic(true);
            let mut explicit = TextArea::new().font_family(target).text("W");
            let mut family_first = TextArea::new().font_family(base).italic(true).text("W");
            let mut italic_first = TextArea::new().italic(true).font_family(base).text("W");
            let mut texts = TextBatch::new();
            let mut rects = RectBatch::new();
            let expected = layout_and_paint_text_area(&mut explicit, &mut texts, &mut rects);
            assert_eq!(
                layout_and_paint_text_area(&mut family_first, &mut texts, &mut rects),
                expected
            );
            assert_eq!(
                layout_and_paint_text_area(&mut italic_first, &mut texts, &mut rects),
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
            let mut explicit_italic = TextArea::new().font_family(italic).text("W");
            let mut untouched = TextArea::new().font_family(italic).text("W");
            let mut forced = TextArea::new()
                .font_family(italic)
                .italic(true)
                .italic(false)
                .text("W");
            let mut explicit_upright = TextArea::new().font_family(upright).text("W");
            let mut texts = TextBatch::new();
            let mut rects = RectBatch::new();
            let italic_size =
                layout_and_paint_text_area(&mut explicit_italic, &mut texts, &mut rects);
            assert_eq!(
                layout_and_paint_text_area(&mut untouched, &mut texts, &mut rects),
                italic_size
            );
            let upright_size =
                layout_and_paint_text_area(&mut explicit_upright, &mut texts, &mut rects);
            assert_eq!(
                layout_and_paint_text_area(&mut forced, &mut texts, &mut rects),
                upright_size
            );
            let uvs = texts.instance_uv_rects();
            assert_eq!(uvs[0], uvs[1], "None 必须保留显式斜体脸 {italic:?}");
            assert_eq!(uvs[2], uvs[3], "重复覆盖最后的 false 必须强制直立");
            assert_ne!(uvs[1], uvs[2], "斜体/直立 UV 前提必须不同");
        }
    }

    /// 窄宽真实折行 + 跨行选区 + preedit：行模型与所有几何对照显式斜体族。
    #[test]
    fn text_area_italic_matches_explicit_multiline_selection_preedit_geometry() {
        let px = LightTheme.font_size_body();
        let mut measure = TextBatch::new();
        let char_width = measure.measure_in(FontFamily::MonoRegularItalic, "W", px);
        let width = char_width * 2.5
            + Edges::symmetric(LightTheme.spacing_md(), LightTheme.spacing_sm()).horizontal();
        let mut actual = TextArea::new()
            .width(width)
            .font_family(FontFamily::MonoRegular)
            .italic(true)
            .text("WWWW");
        let mut expected = TextArea::new()
            .width(width)
            .font_family(FontFamily::MonoRegularItalic)
            .text("WWWW");
        for text_area in [&mut actual, &mut expected] {
            text_area.set_cursor(4);
            text_area.set_anchor(1);
            let mut msgs = MsgQueue::new();
            text_area.event(&Event::FocusIn, area(), &mut msgs);
            text_area.event(
                &Event::Ime(ImeEvent::Preedit {
                    value: "i".into(),
                    cursor: None,
                }),
                area(),
                &mut msgs,
            );
        }
        assert_eq!(actual.selection_range(), (1, 4), "测试必须覆盖跨行选区");
        assert!(actual.focused && actual.caret_visible, "测试必须画聚焦光标");

        let mut texts = TextBatch::new();
        let mut rects = RectBatch::new();
        let size = layout_and_paint_text_area(&mut actual, &mut texts, &mut rects);
        let mut expected_texts = TextBatch::new();
        let mut expected_rects = RectBatch::new();
        assert_eq!(
            layout_and_paint_text_area(&mut expected, &mut expected_texts, &mut expected_rects),
            size
        );
        assert!(actual.lines.len() > 1, "窄宽 WWWW 必须真实折行");
        assert_eq!(actual.lines, expected.lines);
        assert_eq!(actual.char_offsets, expected.char_offsets);
        assert_eq!(actual.line_height, expected.line_height);
        assert!(actual.cursor_line_index() > 0, "preedit 必须落在后续行");
        assert_eq!(actual.cursor_line_index(), expected.cursor_line_index());
        let painted_rects = rects.instance_rects();
        assert_eq!(painted_rects, expected_rects.instance_rects());
        assert_eq!(texts.instance_rects(), expected_texts.instance_rects());

        let selection_count = painted_rects
            .iter()
            .filter(|r| r.size.height == actual.line_height && r.size.width != 2.0)
            .count();
        assert!(selection_count >= 2, "跨行选区必须逐行实际绘制");
        let caret = painted_rects
            .iter()
            .find(|r| r.size.height == actual.line_height && r.size.width == 2.0)
            .expect("组合期光标必须实际绘制");
        assert!(
            caret.origin.y >= actual.padding.top + actual.line_height,
            "光标必须跟到 preedit 所在后续行"
        );
        let underline_width = texts.measure_in(FontFamily::MonoRegularItalic, "i", px);
        assert!(
            painted_rects
                .iter()
                .any(|r| { r.size.height == 1.0 && r.size.width == underline_width }),
            "preedit 下划线必须按有效族测宽"
        );
    }

    /// 斜体旋钮（SPEC-widget-italic）：正文与 preedit 同走有效族，
    /// 行偏移与显式目标族一致。
    #[test]
    fn text_area_italic_routes_content_and_preedit() {
        let px = LightTheme.font_size_body();
        let mut area = TextArea::new()
            .font_family(FontFamily::MonoRegular)
            .italic(true)
            .text("W");
        let mut msgs = MsgQueue::new();
        area.event(
            &Event::Ime(ImeEvent::Preedit {
                value: "i".into(),
                cursor: None,
            }),
            Rect::default(),
            &mut msgs,
        );
        let mut texts = TextBatch::new();
        let size = area.layout(Constraints::loose(Size::new(300.0, 200.0)), &mut texts);
        area.paint(
            Rect::from_xywh(0.0, 0.0, size.width, size.height),
            &mut RectBatch::new(),
            &mut texts,
        );
        assert_eq!(texts.len(), 2, "正文与 preedit 应各画一个字形");
        texts.push_text_in(
            FontFamily::MonoRegularItalic,
            "W",
            0.0,
            -50.0,
            px,
            Color::BLACK,
        );
        texts.push_text_in(FontFamily::MonoRegular, "W", 0.0, -50.0, px, Color::BLACK);
        texts.push_text_in(
            FontFamily::MonoRegularItalic,
            "i",
            0.0,
            -50.0,
            px,
            Color::BLACK,
        );
        texts.push_text_in(FontFamily::MonoRegular, "i", 0.0, -50.0, px, Color::BLACK);
        let uvs = texts.instance_uv_rects();
        assert_eq!(uvs[0], uvs[2], "正文应画 MonoRegularItalic");
        assert_ne!(uvs[0], uvs[3], "正文不得退回 MonoRegular");
        assert_eq!(uvs[1], uvs[4], "preedit 应画 MonoRegularItalic");
        assert_ne!(uvs[1], uvs[5], "preedit 不得退回 MonoRegular");
        assert_eq!(
            area.char_offsets[0].last().copied().unwrap_or(0.0),
            texts.measure_in(FontFamily::MonoRegularItalic, "W", px),
            "行字符偏移必须与显式斜体族几何一致"
        );
    }

    /// 主文本斜体覆盖不得泄漏到独立辅助占位族。
    #[test]
    fn text_area_italic_does_not_override_aux_placeholder() {
        let px = LightTheme.font_size_body();
        let mut area = TextArea::new()
            .italic(true)
            .font_family(FontFamily::ReadingBold)
            .aux_font_family(FontFamily::ReadingRegular)
            .placeholder("W", Color::BLACK);
        let mut texts = TextBatch::new();
        let size = area.layout(Constraints::loose(Size::new(300.0, 200.0)), &mut texts);
        area.paint(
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
