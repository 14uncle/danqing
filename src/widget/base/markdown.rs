//! @author 十四叔
//! @date 2026/12/05
//! Markdown 组件：GFM 子集解析 → 排版 → 逐段绘制。
//!
//! 样式颜色一律走 `Theme` token（正文/次级/危险/accent/surface/分割线/选区），
//! 不自定义颜色。粗体/标题走各族真 Bold 脸（SPEC-reading-bold / SPEC-mono-bold），
//! Reading 斜体/粗斜走真斜体脸 ReadingItalic / ReadingBoldItalic（SPEC-reading-italic）；
//! Mono 文档斜体/粗斜走真斜体脸 MonoItalic / MonoBoldItalic（SPEC-mono-italic /
//! SPEC-mono-italic-completion），代码块/行内码恒直立；
//! 代码块轻底色 + 三类 token 着色
//! （关键字 accent / 字符串 danger / 注释次级），链接 accent + 下划线。
//! 代码注释可经 `code_comment_regular` 显式降为 MonoRegular；代码块语言标签
//! 可经 `code_label_regular` 独立降档；两者默认保持 SemiBold。
//!
//! 选中复制沿 `text::selection` 肌肉：鼠标拖选 → `TextSelection`（行, 字节
//! 偏移），`selected_text()` 取**渲染文本**（粗体取 `粗` 而非 `**粗**`）；
//! 物理复制到系统剪贴板由产品侧接 `clipboard` 肌肉。

use std::any::Any;
use std::cell::Cell;

use super::icon::push_icon_mask;
use crate::event::{CursorIcon, Event, MouseButton};
use crate::markdown::{
    BlockKind, CODE_HEADER_H, CODE_TEXT_PAD_X, Metrics, RenderBlock, RenderDoc, TextStyle,
    TokenClass, parse_markdown, render_markdown_capped,
};
use crate::render::{RectBatch, TextBatch};
use crate::text::selection::{self, TextSelection};
use crate::text::{FontBase, FontFamily, FontWeight};
use crate::widget::{EventResult, IconKind, MsgQueue, Widget};
use crate::{Color, Constraints, LightTheme, Point, Rect, Size, Theme};

/// 内容绑定闭包：从类型擦除的应用状态产出 markdown 文本。
type ContentBinding = Box<dyn Fn(&dyn Any) -> String>;

/// 代码块复制消息工厂（点击时携带代码原文产出一条应用消息）。
type CopyCodeFactory = Box<dyn Fn(String) -> Box<dyn Any>>;
/// 链接点击回调工厂：URL → 应用消息（2026-12-08 报修 4 二段）。
type OpenLinkFactory = Box<dyn Fn(String) -> Box<dyn Any>>;

/// 行模型（命中/选区/复制共用）：顶部 y、行高、行左缘（含列表缩进与代码内边距）、
/// 渲染文本、每个字符的起点 x 与宽（精确字符定位，2026-12-08 条 8——
/// 旧「按行宽比例」近似在混排/缩进行上会偏移半个字符）。
struct Row {
    top: f32,
    height: f32,
    /// 文本首字符左缘（相对组件原点）。
    x0: f32,
    text: String,
    /// 每个字符起点 x（相对 x0）。
    starts: Vec<f32>,
    /// 每个字符宽。
    widths: Vec<f32>,
}

/// markdown 显示组件。
///
/// 内容可静态 ([`Markdown::new`]) 或绑定状态 ([`Markdown::bind`])；
/// 解析排版在 `layout` 按宽度缓存，`paint` 逐块逐行逐段绘制；
/// 拖选选区取渲染文本（[`Markdown::selected_text`]）。
pub struct Markdown {
    content: String,
    binding: Option<ContentBinding>,
    base_px: u16,
    /// 正文字族（`SPEC-reading-font`）：prose 用所选族排版，代码默认走 Mono 基族；
    /// 代码注释轻脸由 [`Self::code_comment_regular`] 独立控制。
    font_family: FontFamily,
    /// 代码块注释是否使用 Regular 轻脸；默认关闭，保持既有 Mono 路由。
    code_comment_regular: bool,
    /// 代码块标题栏语言标签是否使用 Regular 轻脸；默认关闭，保持既有 Mono 路由。
    code_label_regular: bool,
    text_color: Color,
    secondary_color: Color,
    accent_color: Color,
    danger_color: Color,
    divider_color: Color,
    code_bg: Color,
    code_radius: f32,
    selection_color: Color,
    /// 正文换行预算（`None` = 与组件可用宽相同）。表格永远按组件可用宽铺满
    /// 面板——宽窗下不跟正文一起被 56em 上限钳住（2026-12-08 报修 2）。
    prose_width: Option<f32>,
    /// 排版缓存：(排版宽度, 产物)；内容或宽度变化时重排。
    cached: Option<(f32, RenderDoc)>,
    /// 行模型缓存（与排版缓存同步重建）。
    rows: Vec<Row>,
    /// 链接字符区间（与 `rows` 一一对应，行内字符下标 + 链接 id）；
    /// hover 指针与点击开链用。
    link_ranges: Vec<LinkRanges>,
    /// 当前选区（拖选中/已选）。
    selection: Option<TextSelection>,
    /// 拖选进行中。
    dragging: bool,
    /// 上次按下（双击选词判定：300ms / 4px 内二次按下，条 18）。
    last_press: Option<(std::time::Instant, Point)>,
    /// 代码块（块内相对矩形 + 代码原文；复制按钮绘制/命中共用，条 19）。
    code_blocks: Vec<(Rect, String)>,
    /// 悬停位置（复制按钮 hover 反馈；paint 为 &self，走 Cell）。
    hover_pos: Cell<Option<Point>>,
    /// 悬停是否落在可选文本上（指针变 I 型，2026-12-08 条 8）。
    hover_text: Cell<bool>,
    /// 悬停是否落在链接上（指针变手型，2026-12-08 报修 4）。
    hover_link: Cell<bool>,
    /// 最近一次绘制/事件矩形（`hit_area` 用：点击聚焦与光标查询）。
    area: Cell<Rect>,
    /// 代码块复制回调（None = 不画按钮）。
    on_copy_code: Option<CopyCodeFactory>,
    /// 链接点击回调（None = 点击退化为选区起点，不开链）。
    on_open_link: Option<OpenLinkFactory>,
    /// 待开链候选：按下时的 (指针位置, URL)。
    ///
    /// 2026-12-09 review R1：开链改在**抬起**判定——按下即开链会抢掉
    /// 「从链接起点拖选」并让双击链接开两次浏览器；指针一旦移动超过
    /// [`LINK_CLICK_SLOP`]（进入拖选）即作废。
    link_press: Option<(Point, String)>,
}

impl Markdown {
    /// 创建静态 markdown 组件，默认浅色主题正文样式。
    pub fn new(content: impl Into<String>) -> Self {
        Self::themed(&LightTheme, content)
    }

    /// 按主题创建：颜色/字号取 `Theme` token。
    pub fn themed(theme: &impl Theme, content: impl Into<String>) -> Self {
        Self {
            content: content.into(),
            binding: None,
            base_px: theme.font_size_body(),
            font_family: FontFamily::Mono,
            code_comment_regular: false,
            code_label_regular: false,
            text_color: theme.text_primary(),
            secondary_color: theme.text_secondary(),
            accent_color: theme.accent(),
            danger_color: theme.danger(),
            divider_color: theme.divider(),
            code_bg: theme.surface_code(),
            code_radius: theme.radius_md(),
            selection_color: theme.selection(),
            prose_width: None,
            cached: None,
            rows: Vec::new(),
            link_ranges: Vec::new(),
            selection: None,
            dragging: false,
            last_press: None,
            code_blocks: Vec::new(),
            hover_pos: Cell::new(None),
            hover_text: Cell::new(false),
            hover_link: Cell::new(false),
            area: Cell::new(Rect::default()),
            on_copy_code: None,
            on_open_link: None,
            link_press: None,
        }
    }

    /// 设置基准字号（标题等按倍率折算）。
    pub fn font_size(mut self, size: u16) -> Self {
        self.base_px = size;
        self.cached = None;
        self
    }

    /// 设置正文字族（`SPEC-reading-font`）：prose 按所选族排版，
    /// 代码块/行内代码默认走 [`FontFamily::Mono`]；代码注释轻脸由
    /// [`Self::code_comment_regular`] 独立控制。默认文档族为 [`FontFamily::Mono`]（行为不变）。
    ///
    /// 文档字族只应是 [`FontFamily::Mono`] / [`FontFamily::Reading`]；
    /// [`FontFamily::ReadingBold`] / [`FontFamily::MonoRegular`] /
    /// [`FontFamily::MonoBold`] /
    /// [`FontFamily::ReadingItalic`] / [`FontFamily::ReadingBoldItalic`] /
    /// [`FontFamily::MonoItalic`] / [`FontFamily::MonoBoldItalic`] /
    /// [`FontFamily::MonoRegularItalic`] 是字重/斜体路由的内部态，误传入时按基族归一
    /// （见 [`family_of`]）。
    pub fn font_family(mut self, family: FontFamily) -> Self {
        self.font_family = family;
        self.cached = None;
        self
    }

    /// 设置代码块注释是否使用 [`FontFamily::MonoRegular`] 轻脸。
    ///
    /// 默认 `false`，所有代码 token 保持既有 SemiBold/Bold 路由；开启后仅非粗体
    /// 注释降档，普通代码、字符串、关键字、行内码与代码直立语义均不变。
    /// 重复调用以最后一次为准。
    pub fn code_comment_regular(mut self, regular: bool) -> Self {
        self.code_comment_regular = regular;
        self.cached = None;
        self
    }

    /// 设置代码块标题栏语言标签是否使用 [`FontFamily::MonoRegular`] 轻脸。
    ///
    /// 默认 `false`，语言标签保持既有 [`FontFamily::Mono`]；开启后仅语言标签
    /// （空语言显示「代码」，否则 lang）降档，不影响代码 token、注释、行内码
    /// 与 prose。重复调用以最后一次为准。
    pub fn code_label_regular(mut self, regular: bool) -> Self {
        self.code_label_regular = regular;
        self.cached = None;
        self
    }

    /// 样式 → 字族：等宽样式（行内码/代码 token）走 Mono 基族，其余 prose 用所选族。
    fn family_of(&self, style: TextStyle) -> FontFamily {
        family_of_with_code_comment(self.font_family, style, self.code_comment_regular)
    }

    /// 设置正文换行预算（px）。段落/标题/列表/代码按此宽换行；**表格仍按
    /// 组件可用宽铺满**（宽窗下随面板变宽，2026-12-08 报修 2）。
    ///
    /// 不设 = 正文与表格同宽（既有行为）。
    pub fn prose_width(mut self, width: f32) -> Self {
        self.prose_width = Some(width);
        self.cached = None;
        self
    }

    /// 绑定内容：每帧从应用状态读取 markdown 文本。
    pub fn bind<S: 'static>(mut self, f: impl Fn(&S) -> String + 'static) -> Self {
        self.binding = Some(Box::new(move |state: &dyn Any| {
            let state = state
                .downcast_ref::<S>()
                .expect("Markdown 绑定的状态类型不匹配");
            f(state)
        }));
        self
    }

    /// 代码块标题栏复制按钮（2026-12-07 条 19）：点击产出携带代码原文的应用
    /// 消息；未注册回调则不画按钮（交互必有动作）。
    pub fn on_copy_code<M: 'static>(mut self, f: impl Fn(String) -> M + 'static) -> Self {
        self.on_copy_code = Some(Box::new(move |code| Box::new(f(code))));
        self
    }

    /// 链接点击回调（2026-12-08 报修 4 二段）：点击链接产出携带 URL 的应用
    /// 消息；未注册回调则点击退化为选区起点（既有行为）。
    pub fn on_open_link<M: 'static>(mut self, f: impl Fn(String) -> M + 'static) -> Self {
        self.on_open_link = Some(Box::new(move |url| Box::new(f(url))));
        self
    }

    /// 渲染文本全量：行行拼接（无 markdown 定界符、无悬挂 padding）。
    pub fn rendered_text(&self) -> String {
        self.rows
            .iter()
            .map(|r| r.text.as_str())
            .collect::<Vec<_>>()
            .join("\n")
    }

    /// 选区命中的渲染文本；空选区返回 `None`。
    pub fn selected_text(&self) -> Option<String> {
        let sel = self.selection.as_ref()?;
        if sel.is_empty() {
            return None;
        }
        Some(selection::copy_text(sel, &|row| {
            self.rows
                .get(row as usize)
                .map(|r| r.text.clone())
                .unwrap_or_default()
        }))
    }

    /// 命中测试：点 → (行, 行内字节偏移)。**只命中真实文字**：
    /// 行间隙、短行右侧空白、空行一律 `None`（2026-12-08 条 8——空白处
    /// 双击曾按最近行选词）。字符定位走 layout 期缓存的逐字符 x，混排/
    /// 缩进行不再按比例近似。
    fn hit_test(&self, area: Rect, pos: Point) -> Option<(u64, usize)> {
        let y = pos.y - area.origin.y;
        let x = pos.x - area.origin.x;
        for (i, row) in self.rows.iter().enumerate() {
            if y < row.top || y >= row.top + row.height {
                continue;
            }
            if row.starts.is_empty() {
                return None;
            }
            let tx = x - row.x0;
            let first = row.starts[0];
            let last = row.starts[row.starts.len() - 1] + row.widths[row.widths.len() - 1];
            // 行首左侧 / 行尾右侧留 2px 容差（点击贴边视为行内）。
            if tx < first - 2.0 || tx > last + 2.0 {
                return None;
            }
            // 取「指针所在字符」（按字符起点分区），而非最近边界——否则
            // 点在字右半会选到下一个字（条 8 双击偏字）。
            let mut own = 0;
            for (k, start) in row.starts.iter().enumerate() {
                if tx >= *start {
                    own = k;
                } else {
                    break;
                }
            }
            let byte = row
                .text
                .char_indices()
                .nth(own)
                .map(|(b, _)| b)
                .unwrap_or(row.text.len());
            return Some((i as u64, byte));
        }
        None
    }

    /// 命中位置是否落在可选文字上（产品层悬停指针用）。
    pub fn hit_text(&self, area: Rect, pos: Point) -> bool {
        self.hit_test(area, pos).is_some()
    }

    /// 命中位置的链接 URL（2026-12-08 报修 4）：悬停出可点击手型，点击
    /// 经 [`Self::on_open_link`] 开链——href 从排版期链接表贯通到命中。
    fn link_at(&self, area: Rect, pos: Point) -> Option<&str> {
        let (row, byte) = self.hit_test(area, pos)?;
        let line = self.rows.get(row as usize)?;
        let ranges = self.link_ranges.get(row as usize)?;
        let idx = line.text[..byte.min(line.text.len())].chars().count();
        let id = ranges
            .iter()
            .find(|(s, e, _)| idx >= *s && idx < *e)
            .map(|(_, _, id)| *id)?;
        let urls = &self.cached.as_ref()?.1.link_urls;
        urls.get(id.checked_sub(1)? as usize).map(String::as_str)
    }

    /// 清除本件选区（产品层开始新一次选择前调用：多行各持一个 Markdown，
    /// 旧选区不清会让 Ctrl+C 取到最早那个）。
    pub fn clear_selection(&mut self) {
        self.selection = None;
        self.dragging = false;
    }

    /// 清除指针 hover 反馈（不动拖选状态与选区）；指针离开本件但拖选仍在
    /// 进行（跨行/跨块拖动由外部接管）时用。
    pub fn clear_hover(&mut self) {
        self.hover_pos.set(None);
        self.hover_text.set(false);
        self.hover_link.set(false);
    }

    /// 结束拖选状态并保留既有选区；拖选在其它行/块抬起（本件收不到抬起
    /// 事件）时由外部收尾。
    pub fn end_drag(&mut self) {
        self.dragging = false;
        self.link_press = None;
    }

    /// 文档首位置（行模型 `(0, 0)`）；未排版（rows 空）返回 `None`。
    fn doc_start(&self) -> Option<(u64, usize)> {
        (!self.rows.is_empty()).then_some((0, 0))
    }

    /// 文档末位置（末行末字节）；未排版返回 `None`。
    fn doc_end(&self) -> Option<(u64, usize)> {
        let last = self.rows.last()?;
        Some((self.rows.len() as u64 - 1, last.text.len()))
    }

    /// 当前选区锚点（按下处）；无选区/未排版返回 `None`（跨块拖选取锚点用）。
    pub fn selection_anchor(&self) -> Option<(u64, usize)> {
        self.selection.map(|s| s.anchor)
    }

    /// 全选全文档；未排版安全 no-op。
    pub fn select_all(&mut self) {
        if let (Some(start), Some(end)) = (self.doc_start(), self.doc_end()) {
            self.selection = Some(TextSelection::new(start, end));
        }
    }

    /// 保持锚点，光标点置文档末；无选区/未排版 no-op。
    pub fn select_anchor_to_end(&mut self) {
        if let (Some(anchor), Some(end)) = (self.selection.map(|s| s.anchor), self.doc_end()) {
            self.selection = Some(TextSelection::new(anchor, end));
        }
    }

    /// 保持锚点，光标点置文档首；无选区/未排版 no-op。
    pub fn select_anchor_to_start(&mut self) {
        if let (Some(anchor), Some(start)) = (self.selection.map(|s| s.anchor), self.doc_start()) {
            self.selection = Some(TextSelection::new(anchor, start));
        }
    }

    /// 锚点=文档首，光标点=指针位置（宽松夹取）；未排版/指针不命中 no-op。
    pub fn select_start_to_pointer(&mut self, area: Rect, pos: Point) {
        if let (Some(start), Some(caret)) = (self.doc_start(), self.drag_hit(area, pos)) {
            self.selection = Some(TextSelection::new(start, caret));
        }
    }

    /// 锚点=指针位置（宽松夹取），光标点=文档末；未排版/指针不命中 no-op。
    pub fn select_pointer_to_end(&mut self, area: Rect, pos: Point) {
        if let (Some(anchor), Some(end)) = (self.drag_hit(area, pos), self.doc_end()) {
            self.selection = Some(TextSelection::new(anchor, end));
        }
    }

    /// 拖选专用命中：**宽松夹取**——行间/行外拖动回钳到最近行的行首/行尾。
    /// 按下仍走严格 [`Self::hit_test`]（空白双击不选词），拖动才允许越界。
    fn drag_hit(&self, area: Rect, pos: Point) -> Option<(u64, usize)> {
        if self.rows.is_empty() {
            return None;
        }
        let y = pos.y - area.origin.y;
        let x = pos.x - area.origin.x;
        let mut best = 0usize;
        let mut best_d = f32::MAX;
        for (i, row) in self.rows.iter().enumerate() {
            let d = (y - (row.top + row.height * 0.5)).abs();
            if d < best_d {
                best_d = d;
                best = i;
            }
        }
        let row = &self.rows[best];
        if row.starts.is_empty() {
            return Some((best as u64, 0));
        }
        let tx = x - row.x0;
        let last_x = row.starts[row.starts.len() - 1] + row.widths[row.widths.len() - 1];
        if tx <= row.starts[0] {
            return Some((best as u64, 0));
        }
        if tx >= last_x {
            return Some((best as u64, row.text.len()));
        }
        let mut own = 0;
        for (k, start) in row.starts.iter().enumerate() {
            if tx >= *start {
                own = k;
            } else {
                break;
            }
        }
        let byte = row
            .text
            .char_indices()
            .nth(own)
            .map(|(b, _)| b)
            .unwrap_or(row.text.len());
        Some((best as u64, byte))
    }

    /// 排版缓存 + 行模型/代码块几何一起重建（重排时调用一次）。
    fn rebuild_caches(&mut self, rendered: RenderDoc, width: f32, texts: &mut TextBatch) {
        let base_px = self.base_px;
        let family = self.font_family;
        let code_comment_regular = self.code_comment_regular;
        let (rows, links) = build_rows(&rendered, &mut |ch, style| {
            let px = (style.size * f32::from(base_px)).round().max(1.0) as u16;
            // 栈缓冲编码，避免逐字符 String 分配（review O7）。
            texts.measure_in(
                family_of_with_code_comment(family, style, code_comment_regular),
                ch.encode_utf8(&mut [0u8; 4]),
                px,
            )
        });
        self.rows = rows;
        self.link_ranges = links;
        // 代码块容器宽 = 正文预算（表格之外的块都不该被拉到面板满宽）。
        let code_w = self.prose_width.map(|p| p.min(width)).unwrap_or(width);
        self.code_blocks = code_geometry(&rendered, code_w);
        self.cached = Some((width, rendered));
    }

    /// 样式 → 字号（px）：字号倍率 × 基准字号，取整到 u16。
    fn px_of(&self, style: TextStyle) -> u16 {
        let px = (style.size * f32::from(self.base_px)).round().max(1.0);
        px as u16
    }

    /// 表格分隔线（2026-12-08 条 3，参考元宝）：只画横向——表头下线加重，
    /// 正文行间细线浅色；竖线不画（元宝表格无列线）。
    fn paint_table_grid(&self, rects: &mut RectBatch, x0: f32, y: f32, block: &RenderBlock) {
        let light = Color::rgba(
            self.divider_color.r,
            self.divider_color.g,
            self.divider_color.b,
            self.divider_color.a * 0.55,
        );
        let table_w = block.lines.iter().map(|l| l.width).fold(0.0f32, f32::max);
        for ri in 1..block.table_rows.len() {
            let (color, thick) = if ri == 1 {
                (self.divider_color, 1.5) // 表头下线。
            } else {
                (light, 1.0)
            };
            // 行分隔线随行几何走（行盒顶 = 上一行下内边距之后）。
            rects.push_rect(
                Rect::from_xywh(
                    x0,
                    y + block.extra_before + block.row_top(ri),
                    table_w,
                    thick,
                ),
                color,
                0.0,
            );
        }
    }

    /// 代码块复制按钮（条 19/条 5）：标题栏右端的裸图标，hover 出浅底 + accent。
    fn paint_copy_buttons(&self, rects: &mut RectBatch, texts: &mut TextBatch, area: Rect) {
        if self.on_copy_code.is_none() {
            return;
        }
        for (rel, _) in &self.code_blocks {
            let btn = code_btn_rect(Rect::new(
                Point::new(area.origin.x + rel.origin.x, area.origin.y + rel.origin.y),
                rel.size,
            ));
            let hover = self.hover_pos.get().is_some_and(|p| btn.contains(p));
            let sec = self.secondary_color;
            if hover {
                let bg = Color::rgba(sec.r, sec.g, sec.b, 0.22);
                rects.push_rect(btn, bg, 4.0);
            }
            let icon_color = if hover { self.accent_color } else { sec };
            let icon_side = 13.0;
            let icon_rect = Rect::from_xywh(
                btn.origin.x + (btn.size.width - icon_side) * 0.5,
                btn.origin.y + (btn.size.height - icon_side) * 0.5,
                icon_side,
                icon_side,
            );
            push_icon_mask(texts, IconKind::Copy, icon_rect, icon_color);
        }
    }

    /// 段颜色映射（Theme token）：代码 token 按类别着色，链接/行内码 accent。
    /// `in_code` = 代码块内（块内普通文本走正文色，行内码才 accent）。
    fn color_of(&self, style: TextStyle, in_code: bool) -> Color {
        match style.class {
            TokenClass::Comment => self.secondary_color,
            TokenClass::String => self.danger_color,
            TokenClass::Keyword => self.accent_color,
            TokenClass::Plain => {
                if style.is_link() || (style.mono && !in_code) {
                    self.accent_color
                } else {
                    self.text_color
                }
            }
        }
    }
}

/// 带代码注释字重旋钮的有效族映射：默认分支原样委托 [`family_of`]；
/// 只有显式开启且命中非粗体代码注释时切到 Regular 直立轻脸。
fn family_of_with_code_comment(
    doc_family: FontFamily,
    style: TextStyle,
    code_comment_regular: bool,
) -> FontFamily {
    if code_comment_regular && style.mono && style.class == TokenClass::Comment && !style.bold {
        return FontFamily::MonoRegular;
    }
    family_of(doc_family, style)
}

/// 样式 → 字族（`SPEC-reading-font` / `SPEC-reading-bold` / `SPEC-mono-bold` /
/// `SPEC-reading-italic` / `SPEC-mono-italic` / `SPEC-mono-italic-completion` /
/// `SPEC-font-axis`）：轴驱动——
/// 基族取文档字族的 `axis().base`（误传 ReadingBold/Italic/… 或 MonoBold/
/// MonoItalic/MonoBoldItalic/… 自动按基族归一，防止整篇 prose 变粗/变斜）；等宽
/// 样式（行内码/代码 token）恒走等宽基族且**忽略 italic**（代码/日志永远直立）；
/// 粗体取 Bold 否则 SemiBold；组合经 [`FontFamily::from_axis`] 查内嵌面表
/// （Reading 四态齐全；Mono 路由可产 SemiBold/Bold 直立 + SemiBold/Bold 斜体
/// ——`MonoRegular`/`MonoRegularItalic` 轻脸仅供显式选用，本路由不产；查无此脸
/// 回退直立再查）；查无此脸防御性兜底 Mono。
/// measure / paint / 行模型三方共用，防止几何与绘制各走一族（选区漂移病灶）。
fn family_of(doc_family: FontFamily, style: TextStyle) -> FontFamily {
    let base = if style.mono {
        FontBase::Mono
    } else {
        doc_family.axis().base
    };
    let weight = if style.bold {
        FontWeight::Bold
    } else {
        FontWeight::SemiBold
    };
    let italic = style.italic && !style.mono;
    FontFamily::from_axis(base, weight, italic)
        .or_else(|| FontFamily::from_axis(base, weight, false))
        .unwrap_or(FontFamily::Mono)
}

/// 块纵向走位（paint 与代码块几何的**单一真源**）：每块顶部 y（相对块序列
/// 起点）。空行块（分割线）只占半行高。
fn block_tops(rendered: &RenderDoc) -> Vec<f32> {
    let mut tops = Vec::with_capacity(rendered.blocks.len());
    let mut y = 0.0f32;
    for block in &rendered.blocks {
        y += block.gap_before;
        tops.push(y);
        y += block.extra_before;
        y += if block.lines.is_empty() {
            block.line_height * 0.5
        } else {
            block.lines_height()
        };
        y += block.extra_after;
    }
    tops
}

/// 代码块几何（条 19）：(块内相对容器矩形, 代码原文)；走位取 [`block_tops`]。
/// 容器含标题栏与上下内边距（条 5）。
fn code_geometry(rendered: &RenderDoc, width: f32) -> Vec<(Rect, String)> {
    rendered
        .blocks
        .iter()
        .zip(block_tops(rendered))
        .filter(|(block, _)| block.kind == BlockKind::Code)
        .map(|(block, top)| {
            let h = block.extra_before + block.lines_height() + block.extra_after;
            (
                Rect::from_xywh(block.indent, top, (width - block.indent).max(0.0), h),
                // 未折行原文（copy 取真码，不取折行拼接）。
                block.code_text.clone(),
            )
        })
        .collect()
}

/// 代码块复制按钮矩形（块内相对；**标题栏右端**，元宝形制，条 5）；
/// 窄块夹取不出界。
fn code_btn_rect(block: Rect) -> Rect {
    let w = 24.0f32.min(block.size.width);
    let h = 20.0f32.min(block.size.height);
    let inset = 8.0f32.min((block.size.width - w).max(0.0));
    Rect::from_xywh(
        block.origin.x + block.size.width - inset - w,
        block.origin.y + 5.0f32.min((block.size.height - h).max(0.0)),
        w,
        h,
    )
}

impl Widget for Markdown {
    fn sync(&mut self, state: &dyn Any) {
        if let Some(binding) = &self.binding {
            let next = binding(state);
            if next != self.content {
                self.content = next;
                self.cached = None;
            }
        }
    }

    fn layout(&mut self, constraints: Constraints, texts: &mut TextBatch) -> Size {
        if constraints.max_width.is_finite() {
            let width = constraints.max_width;
            // 宽度/内容变化才重排；行模型随重排一起重建（2026-12-08 review：
            // 曾在每次 layout 重算逐字符行模型——整篇文档每帧 O(字符数) 次
            // 测量 + String 分配）。
            if !matches!(&self.cached, Some((w, _)) if *w == width) {
                let doc = parse_markdown(&self.content);
                let metrics = Metrics {
                    text_size: f32::from(self.base_px),
                    line_height: texts.line_height_in(self.font_family, f32::from(self.base_px)),
                };
                let text_w = self.prose_width.unwrap_or(width);
                let rendered =
                    render_markdown_capped(&doc, metrics, width, text_w, &mut |ch, style| {
                        texts.measure_in(
                            self.family_of(style),
                            ch.encode_utf8(&mut [0u8; 4]),
                            self.px_of(style),
                        )
                    });
                self.rebuild_caches(rendered, width, texts);
            }
            let (w, rendered) = self.cached.as_ref().expect("布局缓存刚写入");
            let height = total_height(rendered);
            return constraints.constrain(Size::new(*w, height));
        }
        // 无宽度约束：按内容不换行测宽（同一缓存口径，内容不变不重排）。
        if !matches!(&self.cached, Some((w, _)) if w.is_infinite()) {
            let doc = parse_markdown(&self.content);
            let metrics = Metrics {
                text_size: f32::from(self.base_px),
                line_height: texts.line_height_in(self.font_family, f32::from(self.base_px)),
            };
            let rendered = render_markdown_capped(
                &doc,
                metrics,
                f32::INFINITY,
                f32::INFINITY,
                &mut |ch, style| {
                    texts.measure_in(
                        self.family_of(style),
                        ch.encode_utf8(&mut [0u8; 4]),
                        self.px_of(style),
                    )
                },
            );
            self.rebuild_caches(rendered, f32::INFINITY, texts);
        }
        let (_, rendered) = self.cached.as_ref().expect("布局缓存刚写入");
        let w = rendered
            .blocks
            .iter()
            .flat_map(|b| b.lines.iter().map(move |l| l.width + b.indent))
            .fold(0.0f32, f32::max);
        let h = total_height(rendered);
        constraints.constrain(Size::new(w, h))
    }

    fn paint(&self, area: Rect, rects: &mut RectBatch, texts: &mut TextBatch) {
        self.area.set(area);
        let Some((_, rendered)) = &self.cached else {
            return;
        };
        let sel = self.selection.filter(|s| !s.is_empty());
        // 正文块（代码/分隔线）的绘制宽 = 正文预算；表格块自带宽（铺满面板）。
        let text_area_w = self
            .prose_width
            .map(|p| p.min(area.size.width))
            .unwrap_or(area.size.width);
        // 块纵向走位单一真源（2026-12-08 review：paint 与代码块几何曾各走
        // 一份，整体漂移测试全绿）。
        let tops = block_tops(rendered);
        let mut row_i = 0u64;
        for (block, &top) in rendered.blocks.iter().zip(&tops) {
            let block_y = area.origin.y + top;
            let x0 = area.origin.x + block.indent;
            if block.lines.is_empty() {
                // 分割线：左锚满正文宽 1px 线。
                rects.push_rect(
                    Rect::from_xywh(
                        x0,
                        block_y + block.line_height * 0.5,
                        (text_area_w - block.indent).max(0.0),
                        1.0,
                    ),
                    self.divider_color,
                    0.0,
                );
                continue;
            }
            let in_code = block.kind == BlockKind::Code;
            if in_code {
                // 代码块容器：标题栏 + 上下内边距 + 圆角（2026-12-08 条 5，
                // 元宝同款「标题栏 + 语言标签 + 右上复制」）。
                let h = block.extra_before + block.lines_height() + block.extra_after;
                rects.push_rect(
                    Rect::from_xywh(x0, block_y, (text_area_w - block.indent).max(0.0), h),
                    self.code_bg,
                    self.code_radius,
                );
                let lang = if block.code_lang.is_empty() {
                    "代码"
                } else {
                    block.code_lang.as_str()
                };
                let label_px = self.base_px.saturating_sub(2).max(10);
                let label_family = if self.code_label_regular {
                    FontFamily::MonoRegular
                } else {
                    FontFamily::Mono
                };
                // 语言标签按可用宽截断（右侧留给复制钮，review O8）。
                let mut label = lang.to_string();
                let label_max_w = (text_area_w - block.indent - 48.0).max(24.0);
                while !label.is_empty()
                    && texts.measure_in(label_family, &label, label_px) > label_max_w
                {
                    label.pop();
                }
                texts.push_text_in(
                    label_family,
                    &label,
                    x0 + 12.0,
                    block_y
                        + (CODE_HEADER_H - f32::from(label_px)) * 0.5
                        + texts.ascent_in(label_family, f32::from(label_px)),
                    label_px,
                    self.secondary_color,
                );
            }
            if block.kind == BlockKind::Table {
                self.paint_table_grid(rects, x0, block_y, block);
            }
            // 代码行文字右移 CODE_TEXT_PAD_X（背景块左侧呼吸；右侧由
            // 换行预算同收给出）；首行额外下移到标题栏之下。
            let text_x0 = x0 + if in_code { CODE_TEXT_PAD_X } else { 0.0 };
            let lines_y0 = block_y + block.extra_before;
            for (li, line) in block.lines.iter().enumerate() {
                let ty = lines_y0 + block.line_top(li);
                // 选区底色（Theme selection）：x 直接取行模型的逐字符位置
                //（命中/绘制同一份几何，混排不再错位，条 8）。
                if let Some(sel) = sel
                    && let Some(row) = self.rows.get(row_i as usize)
                    && let Some((start, end)) = selection::row_slice(&sel, row_i, &row.text)
                    && end > start
                {
                    let x_start = row_x_of(row, start);
                    let x_end = row_x_of(row, end);
                    rects.push_rect(
                        Rect::from_xywh(
                            area.origin.x + row.x0 + x_start,
                            ty,
                            x_end - x_start,
                            block.line_height,
                        ),
                        self.selection_color,
                        0.0,
                    );
                }
                let line_px = line
                    .spans
                    .first()
                    .map(|s| self.px_of(rendered.styles[s.style]))
                    .unwrap_or(self.base_px);
                // 行基线取**文档字族**的 half-leading（行盒高 = metrics.line_height
                // 同源取自本族）——同段混排内联码共享基线; Mono 文档退化为旧 ascent。
                let ascent = texts.ascent_in(self.font_family, f32::from(line_px));
                // 表格行盒=metrics 行高（1.0×）+ 上下行内边距；行盒内文字居中
                // （单行表与旧 1.75× 行盒基线代数恒等，见 SPEC-table-col-token-floor）。
                let baseline = if block.kind == BlockKind::Table {
                    ty + (block.line_height - f32::from(line_px)) * 0.5 + ascent
                } else {
                    ty + ascent
                };
                let mut x = text_x0;
                for span in &line.spans {
                    let style = rendered.styles[span.style];
                    let px = self.px_of(style);
                    if span.bullet {
                        // 矢量圆点（无序列表标记）：圆角方块 ≈ 字身 1/4 见方，
                        // 色随正文 token——不依赖字形（现役字体缺 •，● 亦嫌重）。
                        // 圆点锚在「N.」字形区中点（扣掉列宽里 0.3× 字号的标点
                        // 间隙）——列宽以有序为准加宽后圆点不随列漂移（2026-12-12）。
                        let side = (f32::from(px) * 0.25).max(2.0);
                        let cx = x + (span.width - f32::from(px) * 0.3) * 0.5;
                        let cy = baseline - f32::from(px) * 0.35;
                        rects.push_rounded_rect(
                            Rect::from_xywh(cx - side / 2.0, cy - side / 2.0, side, side),
                            self.color_of(style, in_code),
                            [side / 2.0; 4],
                        );
                        x += span.width;
                        continue;
                    }
                    if span.text.is_empty() {
                        // 占位 padding（列表续行悬挂对齐 / 表格单元格内边距）。
                        x += span.width;
                        continue;
                    }
                    let color = self.color_of(style, in_code);
                    let fam = self.family_of(style);
                    // 粗体由 family_of 路由到各族真 Bold 脸（MonoBold/ReadingBold），
                    // 每字单绘——错位双绘已整体拆除（SPEC-mono-bold：双绘在整数
                    // 像素吸附下 0/1px 跳变发虚）。
                    texts.push_text_in(fam, &span.text, x, baseline, px, color);
                    if style.is_link() {
                        rects.push_rect(
                            Rect::from_xywh(x, baseline + 1.5, span.width, 1.0),
                            self.accent_color,
                            0.0,
                        );
                    }
                    x += span.width;
                }
                row_i += 1;
            }
        }
        // 代码块复制按钮（条 19/条 5：标题栏右端）。
        self.paint_copy_buttons(rects, texts, area);
    }

    fn selected_text(&self) -> Option<String> {
        // 窗口层 Ctrl+C 经此取文（2026-12-07 条 18）；同名固有方法为实现体。
        Markdown::selected_text(self)
    }

    fn hit_area(&self) -> Option<Rect> {
        let area = self.area.get();
        (area.size.width > 0.0 && area.size.height > 0.0).then_some(area)
    }

    fn cursor_icon(&self) -> Option<CursorIcon> {
        // 链接 → 手型（报修 4）；其余可选文字 → I 型（条 8）。
        if self.hover_link.get() {
            Some(CursorIcon::Pointer)
        } else {
            self.hover_text.get().then_some(CursorIcon::Text)
        }
    }

    /// 标题锚点（大纲导航）：(标题文字, 块顶 y)，供 `Scrollable::outline` 定位。
    fn anchors(&self) -> Vec<(String, f32)> {
        let Some((_, rendered)) = &self.cached else {
            return Vec::new();
        };
        rendered
            .blocks
            .iter()
            .zip(block_tops(rendered))
            .filter(|(block, _)| matches!(block.kind, BlockKind::Heading(_)))
            .map(|(block, top)| {
                let text: String = block
                    .lines
                    .iter()
                    .flat_map(|l| l.spans.iter().map(|s| s.text.as_str()))
                    .collect();
                (text, top)
            })
            .filter(|(text, _)| !text.trim().is_empty())
            .collect()
    }

    fn event(&mut self, event: &Event, area: Rect, msgs: &mut MsgQueue) -> EventResult {
        self.area.set(area);
        match event {
            Event::MouseInput {
                button: MouseButton::Left,
                pressed: true,
                position,
            } => {
                let pos = *position;
                // 代码块复制按钮优先（条 19）：命中即产出消息。
                if self.on_copy_code.is_some() {
                    for (rel, code) in &self.code_blocks {
                        let btn = code_btn_rect(Rect::new(
                            Point::new(area.origin.x + rel.origin.x, area.origin.y + rel.origin.y),
                            rel.size,
                        ));
                        if btn.contains(pos)
                            && let Some(f) = &self.on_copy_code
                        {
                            msgs.push(f(code.clone()));
                            return EventResult::Consumed;
                        }
                    }
                }
                // 链接开链候选（报修 4；2026-12-09 review R1）：按下只记候选，
                // **抬起且未移动**才开链——按下即开链会抢掉「从链接起点拖选」
                // （浏览器当场被拉起，选不了），双击链接也会开两次。
                self.link_press = self.link_at(area, pos).map(|url| (pos, url.to_string()));
                // 双击选词（2026-12-07 条 18）：300ms / 4px 内二次按下按分词取段。
                // 只对**真实文字**生效（2026-12-08 条 8：空白/行间隙双击不选词）。
                let double = self.last_press.is_some_and(|(at, p)| {
                    at.elapsed() < std::time::Duration::from_millis(300)
                        && (p.x - pos.x).abs() < 4.0
                        && (p.y - pos.y).abs() < 4.0
                });
                self.last_press = Some((std::time::Instant::now(), pos));
                let hit = self.hit_test(area, pos);
                if double {
                    // 双击 = 选词语义：本次抬起不当作链接点击（否则双击
                    // 链接会开两次浏览器）。
                    self.link_press = None;
                    if let Some((row, col)) = hit {
                        let line = self
                            .rows
                            .get(row as usize)
                            .map(|r| r.text.clone())
                            .unwrap_or_default();
                        let (start, end) = selection::token_at(&line, col);
                        self.selection = Some(TextSelection::new((row, start), (row, end)));
                    } else {
                        self.selection = None;
                    }
                    self.dragging = false;
                    return EventResult::Consumed;
                }
                // 单击按下用**宽松**命中（浏览器语义）：行间隙/行首左侧也
                // 能落光标并起拖；空白双击仍走严格命中、不选词（review O6）。
                match self.drag_hit(area, pos) {
                    Some((row, col)) => {
                        self.selection = Some(TextSelection::new((row, col), (row, col)));
                        self.dragging = true;
                    }
                    None => {
                        self.selection = None;
                        self.dragging = false;
                    }
                }
                EventResult::Consumed
            }
            Event::CursorMoved(position) => {
                self.hover_pos.set(Some(*position));
                // 拖选一旦开始（位移超出点击容差），链接点击候选作废。
                if let Some((p0, _)) = &self.link_press
                    && ((position.x - p0.x).abs() > LINK_CLICK_SLOP
                        || (position.y - p0.y).abs() > LINK_CLICK_SLOP)
                {
                    self.link_press = None;
                }
                // 指针形状（条 8）：落在可选文字上才转 I 型；落在链接上
                // 转手型（报修 4，优先级高于 I 型）。
                self.hover_text
                    .set(self.hit_test(area, *position).is_some());
                self.hover_link.set(self.link_at(area, *position).is_some());
                if self.dragging {
                    if let Some((row, col)) = self.drag_hit(area, *position)
                        && let Some(sel) = &mut self.selection
                    {
                        sel.caret = (row, col);
                    }
                    EventResult::Consumed
                } else {
                    EventResult::Ignored
                }
            }
            Event::MouseInput {
                button: MouseButton::Left,
                pressed: false,
                position,
            } => {
                let was_dragging = self.dragging;
                self.dragging = false;
                // 点按未拖 = 空选区，丢弃。
                if self.selection.is_some_and(|s| s.is_empty()) {
                    self.selection = None;
                }
                // 链接点击（2026-12-09 review R1）：抬起仍在按下点容差内
                // （未进入拖选）才开链。位移判定在 CursorMoved 里已作废
                // 候选，这里再按抬起点复核一次（防无 CursorMoved 的跳点）。
                let opened = if let Some((p0, url)) = self.link_press.take()
                    && (position.x - p0.x).abs() <= LINK_CLICK_SLOP
                    && (position.y - p0.y).abs() <= LINK_CLICK_SLOP
                    && let Some(f) = &self.on_open_link
                {
                    msgs.push(f(url));
                    true
                } else {
                    false
                };
                if opened || was_dragging {
                    EventResult::Consumed
                } else {
                    EventResult::Ignored
                }
            }
            Event::Copy => {
                // Ctrl+C（2026-12-07 条 18）：有选区即消费（窗口层经
                // `selected_text` 取文）。
                if self.selection.is_some_and(|s| !s.is_empty()) {
                    EventResult::Consumed
                } else {
                    EventResult::Ignored
                }
            }
            Event::CursorLeft => {
                // 离窗清 hover + 解拖（2026-12-08 review：只写不清会把复制
                // 按钮永久粘在 hover 提亮态；拖拽若未收到抬起事件，下次
                // CursorMoved 会继续拉选）。
                self.clear_hover();
                self.end_drag();
                EventResult::Ignored
            }
            _ => EventResult::Ignored,
        }
    }
}

/// 行内链接命中段：`(起点字节, 终点字节, 链接 id)`。
type LinkRanges = Vec<(usize, usize, u16)>;

/// 链接点击容差（px）：按下到抬起（或拖动）位移超过它视为拖选，不开链。
const LINK_CLICK_SLOP: f32 = 4.0;

/// 行模型：与 `paint` 同一走法摊平（跳过无行块），记录每行顶部、行高、
/// 文本左缘与**逐字符** x 起点/宽（命中与选区精确到字符）。
fn build_rows(
    doc: &RenderDoc,
    measure: &mut dyn FnMut(char, TextStyle) -> f32,
) -> (Vec<Row>, Vec<LinkRanges>) {
    let mut rows = Vec::new();
    let mut links: Vec<LinkRanges> = Vec::new();
    let mut y = 0.0;
    for block in &doc.blocks {
        y += block.gap_before;
        y += block.extra_before;
        if block.lines.is_empty() {
            y += block.line_height * 0.5;
            y += block.extra_after;
            continue;
        }
        let x0 = block.indent
            + if block.kind == BlockKind::Code {
                CODE_TEXT_PAD_X
            } else {
                0.0
            };
        for (li, line) in block.lines.iter().enumerate() {
            let mut text = String::new();
            let mut starts = Vec::new();
            let mut widths = Vec::new();
            let mut row_links = Vec::new();
            let mut x = 0.0f32;
            let mut chars = 0usize;
            for span in &line.spans {
                // 圆点/占位段只推进 x（标记不属于可选文本）。
                if span.bullet || span.text.is_empty() {
                    x += span.width;
                    continue;
                }
                let style = doc.styles[span.style];
                let span_start = chars;
                // 逐字起点 = span 起点 + span 内逐字步进；span 整体按 span.width
                // 推进——与 paint 完全同走法（2026-12-12 报修：有序标记列宽含
                // 0.3× 字号无字形间隙，行模型若按逐字量测推进会让列表正文的
                // 命中/选区整体左漂间隙宽，双击选词切进前半个字）。
                let mut pen = 0.0f32;
                for ch in span.text.chars() {
                    starts.push(x + pen);
                    let w = measure(ch, style);
                    widths.push(w);
                    pen += w;
                    text.push(ch);
                    chars += 1;
                }
                if style.link_id != 0 && chars > span_start {
                    row_links.push((span_start, chars, style.link_id));
                }
                x += span.width;
            }
            rows.push(Row {
                top: y + block.line_top(li),
                height: block.line_height,
                x0,
                text,
                starts,
                widths,
            });
            links.push(row_links);
        }
        y += block.lines_height();
        y += block.extra_after;
    }
    (rows, links)
}

/// 字节偏移 → 行内 x（字符起点；行尾取末字符右缘）。
fn row_x_of(row: &Row, byte: usize) -> f32 {
    if row.starts.is_empty() {
        return 0.0;
    }
    let mut chars_before = 0usize;
    for (i, (b, _)) in row.text.char_indices().enumerate() {
        if b < byte {
            chars_before = i + 1;
        } else {
            break;
        }
    }
    if chars_before < row.starts.len() {
        row.starts[chars_before]
    } else {
        row.starts[row.starts.len() - 1] + row.widths[row.widths.len() - 1]
    }
}

/// 块高度：块前间距 + 行占位（无行块给半行，分割线用）。
fn total_height(doc: &RenderDoc) -> f32 {
    // 走位取 [`block_tops`]（单一真源）：末块顶 + 额外边距 + 行占位。
    match doc.blocks.last().zip(block_tops(doc).last()) {
        Some((last, top)) => {
            top + last.extra_before
                + if last.lines.is_empty() {
                    last.line_height * 0.5
                } else {
                    last.lines_height()
                }
                + last.extra_after
        }
        None => 0.0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::render_markdown;

    #[test]
    fn markdown_view_layout_and_paint_smoke() {
        let mut md = Markdown::new(
            "# 标题\n\n**粗**和`码`文本换行测试一二三四五六七八九十。\n\n- 甲\n- 乙\n\n---",
        );
        let mut texts = TextBatch::new();
        let size = md.layout(Constraints::loose(Size::new(200.0, 1000.0)), &mut texts);
        assert!(size.height > 0.0);
        assert!(size.width <= 200.0);
        let mut rects = RectBatch::new();
        md.paint(
            Rect::from_xywh(0.0, 0.0, size.width, size.height),
            &mut rects,
            &mut texts,
        );
        assert!(!texts.is_empty(), "paint 应产出字形");
    }

    #[test]
    fn paint_draws_vector_bullet_for_unordered_list() {
        // 两个无序项 = 两颗矢量圆点（矢量圆角方块），无字形依赖。
        let mut md = Markdown::new("- 甲\n- 乙");
        let mut texts = TextBatch::new();
        let size = md.layout(Constraints::loose(Size::new(400.0, 900.0)), &mut texts);
        let mut rects = RectBatch::new();
        md.paint(
            Rect::from_xywh(0.0, 0.0, size.width, size.height),
            &mut rects,
            &mut texts,
        );
        assert_eq!(rects.len(), 2, "两个无序项应产出两颗矢量圆点");
    }

    /// 条 18：双击选词按分词取段；有选区时 Ctrl+C 被消费。
    #[test]
    fn double_click_selects_token_and_copy_consumes() {
        let mut md = Markdown::new("hello world");
        let mut texts = TextBatch::new();
        let area = Rect::from_xywh(0.0, 0.0, 400.0, 40.0);
        md.layout(Constraints::tight(Size::new(400.0, 40.0)), &mut texts);
        // 行内点击（首段上方有 gap_before；空白点击不再选词，条 8）。
        let y = md.rows[0].top + md.rows[0].height * 0.5;
        let press = Event::MouseInput {
            button: MouseButton::Left,
            pressed: true,
            position: Point::new(2.0, y),
        };
        // 单击建空选区；300ms 内二次按下 = 双击取词。
        md.event(&press, area, &mut Vec::new());
        md.event(&press, area, &mut Vec::new());
        assert_eq!(md.selected_text().as_deref(), Some("hello"));
        assert_eq!(
            md.event(&Event::Copy, area, &mut Vec::new()),
            EventResult::Consumed
        );
        // 清选区后 Copy 让行。
        md.selection = None;
        assert_eq!(
            md.event(&Event::Copy, area, &mut Vec::new()),
            EventResult::Ignored
        );
    }

    /// review（2026-12-08）：中英混排下双击选中的是**指针下的字**（逐字符
    /// 几何，不再按等宽比例偏到相邻字）。
    #[test]
    fn double_click_selects_char_under_pointer_in_mixed_text() {
        let mut md = Markdown::new("iiWW中中");
        let mut texts = TextBatch::new();
        let size = md.layout(Constraints::loose(Size::new(400.0, 200.0)), &mut texts);
        let area = Rect::from_xywh(0.0, 0.0, size.width, size.height);
        let (x0, y, starts, widths) = {
            let row = &md.rows[0];
            (
                row.x0,
                row.top + row.height * 0.5,
                row.starts.clone(),
                row.widths.clone(),
            )
        };
        let press = |x: f32| Event::MouseInput {
            button: MouseButton::Left,
            pressed: true,
            position: Point::new(x, y),
        };
        // 'W'（第 3 个字）→ 英文复合词 iiWW。
        let wx = x0 + starts[2] + widths[2] * 0.5;
        md.event(&press(wx), area, &mut Vec::new());
        md.event(&press(wx), area, &mut Vec::new());
        assert_eq!(md.selected_text().as_deref(), Some("iiWW"));
        // '中'（第 5 个字）→ 单字。
        let cx = x0 + starts[4] + widths[4] * 0.5;
        md.event(&press(cx), area, &mut Vec::new());
        md.event(&press(cx), area, &mut Vec::new());
        assert_eq!(md.selected_text().as_deref(), Some("中"));
    }

    /// 条 19：代码块标题栏复制按钮——命中产出携带代码原文的消息。
    #[test]
    fn code_block_copy_button_emits_code_text() {
        let mut md = Markdown::new("```\nlet x = 1;\n```").on_copy_code(|c| format!("<{c}>"));
        let mut texts = TextBatch::new();
        let area = Rect::from_xywh(0.0, 0.0, 400.0, 80.0);
        md.layout(Constraints::tight(Size::new(400.0, 80.0)), &mut texts);
        assert_eq!(md.code_blocks.len(), 1);
        let (rel, code) = &md.code_blocks[0];
        assert_eq!(code, "let x = 1;");
        let btn = code_btn_rect(Rect::new(
            Point::new(area.origin.x + rel.origin.x, area.origin.y + rel.origin.y),
            rel.size,
        ));
        let mut msgs = MsgQueue::new();
        let hit = Event::MouseInput {
            button: MouseButton::Left,
            pressed: true,
            position: Point::new(
                btn.origin.x + btn.size.width * 0.5,
                btn.origin.y + btn.size.height * 0.5,
            ),
        };
        assert_eq!(md.event(&hit, area, &mut msgs), EventResult::Consumed);
        assert_eq!(msgs.len(), 1);
        assert_eq!(
            msgs[0].downcast_ref::<String>().map(String::as_str),
            Some("<let x = 1;>")
        );
    }

    /// review 抓获（2026-12-08）：长代码行折行后复制不得劈出假换行——
    /// 复制取未折行原文（`RenderBlock.code_text`）。
    #[test]
    fn code_copy_keeps_unwrapped_original() {
        let mut md = Markdown::new("```\nlet x = 111111111111111111111111111111111111111;\n```")
            .on_copy_code(|c| c);
        let mut texts = TextBatch::new();
        // 窄宽强制折行（lines 被劈开，原文不得跟着劈）。
        md.layout(Constraints::tight(Size::new(120.0, 200.0)), &mut texts);
        assert_eq!(md.code_blocks.len(), 1);
        assert_eq!(
            md.code_blocks[0].1,
            "let x = 111111111111111111111111111111111111111;"
        );
    }

    /// review（2026-12-08）：块走位单一真源的数值锁——分割线只占半行高；
    /// 混合文档里代码块几何必须与 paint 同位（曾可整体漂移而测试全绿）。
    #[test]
    fn block_tops_and_code_geometry_stay_aligned() {
        let doc = parse_markdown("段落\n\n---\n\n```\n码\n```");
        let rendered = render_markdown(
            &doc,
            Metrics {
                text_size: 10.0,
                line_height: 16.0,
            },
            400.0,
            &mut |_, _| 10.0,
        );
        // gap 8 → 段落顶 8（1 行 16）→ 分割线顶 36（半高 8）→ 代码顶 52。
        assert_eq!(block_tops(&rendered), vec![8.0, 36.0, 52.0]);
        let geo = code_geometry(&rendered, 400.0);
        assert_eq!(geo.len(), 1);
        assert_eq!(geo[0].0.origin.y, 52.0, "代码块几何必须落在走位上");
    }

    /// 二轮 review 承重锁（2026-12-08）：paint 的纵向走位必须来自
    /// `block_tops`——曾把 paint 改回自带走位，60 个 markdown 测试全绿。
    /// 不假定字体度量：差取自 block_tops 本身，锁「paint 字形差 == 走位差」
    /// 的不变量（走位漂移或 paint 自走都红）。
    #[test]
    fn paint_vertical_placement_follows_block_tops() {
        let mut md = Markdown::new("段落\n\n```\n码\n```");
        let mut texts = TextBatch::new();
        let size = md.layout(Constraints::loose(Size::new(400.0, 900.0)), &mut texts);
        let mut rects = RectBatch::new();
        let mut paint_texts = TextBatch::new();
        md.paint(
            Rect::from_xywh(0.0, 0.0, size.width, size.height),
            &mut rects,
            &mut paint_texts,
        );
        // 用真实度量重算同一文档的走位。
        let metrics = Metrics {
            text_size: f32::from(md.base_px),
            line_height: texts.line_height(f32::from(md.base_px)),
        };
        let doc = parse_markdown("段落\n\n```\n码\n```");
        let rendered = render_markdown(&doc, metrics, size.width, &mut |ch, style| {
            texts.measure(&ch.to_string(), md.px_of(style))
        });
        let tops = block_tops(&rendered);
        // 文档两块：[段落, 代码块]；代码块首行再下移标题栏 + 上内边距
        //（RenderBlock.extra_before，条 5）。
        let delta = tops[1] + rendered.blocks[1].extra_before - tops[0];
        let ys: Vec<f32> = paint_texts
            .instance_rects()
            .iter()
            .map(|r| r.origin.y)
            .collect();
        let min = ys.iter().cloned().fold(f32::MAX, f32::min);
        assert!(
            ys.iter().any(|y| (*y - (min + delta)).abs() < 1.5),
            "代码行字形应比段落低 {delta}px（走位来自 block_tops）；实际 y：{ys:?}"
        );
    }

    /// 二轮 review（2026-12-08）：窄块夹取不变量——按钮不得越出代码块。
    #[test]
    fn code_btn_rect_clamps_to_narrow_block() {
        let block = Rect::from_xywh(10.0, 20.0, 20.0, 12.0);
        let btn = code_btn_rect(block);
        assert!(btn.origin.x >= block.origin.x);
        assert!(btn.origin.y >= block.origin.y);
        assert!(btn.origin.x + btn.size.width <= block.origin.x + block.size.width + 0.01);
        assert!(btn.origin.y + btn.size.height <= block.origin.y + block.size.height + 0.01);
    }

    /// 2026-12-08 条 3：表格只画横向分隔线（元宝形制）——表头 + 1 个正文行
    /// = 表头下线 1，正文末行之下不画。
    #[test]
    fn table_grid_paint_emits_header_rule_only() {
        let mut md = Markdown::new("| 甲 | 乙 | 丙 |\n| --- | --- | --- |\n| 1 | 2 | 3 |");
        let mut texts = TextBatch::new();
        let size = md.layout(Constraints::loose(Size::new(400.0, 900.0)), &mut texts);
        let mut rects = RectBatch::new();
        md.paint(
            Rect::from_xywh(0.0, 0.0, size.width, size.height),
            &mut rects,
            &mut texts,
        );
        assert_eq!(rects.len(), 1, "表头下线 1（横向分隔线, 不画列线）");
    }

    /// SPEC-table-wrap-spacing + W50：单元格折行行距与正文一致（1.0×行高）、
    /// 行间留白（1.75×行高）；折行第二行仍可命中（命中与行模型同源）。
    #[test]
    fn table_wrapped_cell_lines_tighten_and_stay_hittable() {
        let mut md = Markdown::new("| 头 | 头 |\n| --- | --- |\n| 甲甲甲甲甲甲甲甲 | 乙 |");
        let mut texts = TextBatch::new();
        let size = md.layout(Constraints::loose(Size::new(140.0, 900.0)), &mut texts);
        let lh = texts.line_height_in(md.font_family, f32::from(md.base_px));
        let texts_dbg: Vec<String> = md.rows.iter().map(|r| r.text.clone()).collect();
        assert_eq!(md.rows.len(), 3, "表头一行 + 正文折两行：{texts_dbg:?}");
        let inter = md.rows[1].top - md.rows[0].top;
        let intra = md.rows[2].top - md.rows[1].top;
        assert!(
            (inter - lh * 1.75).abs() < 0.01,
            "表头到正文行距应 = 1.75×lh，实得 {inter}"
        );
        assert!(
            (intra - lh * 1.0).abs() < 0.01,
            "单元格折行行距应 = 1.0×lh（同正文行距），实得 {intra}"
        );
        assert!((md.rows[1].height - lh * 1.0).abs() < 0.01);
        let area = Rect::from_xywh(0.0, 0.0, size.width, size.height);
        let row = &md.rows[2];
        let pos = Point::new(row.x0 + row.starts[0] + 1.0, row.top + row.height * 0.5);
        assert_eq!(
            md.hit_test(area, pos).map(|(r, _)| r),
            Some(2),
            "折行第二行可命中"
        );
    }

    /// SPEC-table-wrap-spacing：单行表格行距保持 1.75×lh（零回归），
    /// 表头下线落在正文行顶（随行几何，不再用 start×新行盒高）。
    #[test]
    fn table_single_line_pitch_and_header_rule_unchanged() {
        let mut md = Markdown::new("| 甲 | 乙 |\n| --- | --- |\n| 1 | 2 |");
        let mut texts = TextBatch::new();
        let size = md.layout(Constraints::loose(Size::new(400.0, 900.0)), &mut texts);
        let lh = texts.line_height_in(md.font_family, f32::from(md.base_px));
        assert_eq!(md.rows.len(), 2);
        assert!(
            ((md.rows[1].top - md.rows[0].top) - lh * 1.75).abs() < 0.01,
            "单行表行距应保持 1.75×lh"
        );
        let (_, rendered) = md.cached.as_ref().expect("应已排版");
        let (idx, table) = rendered
            .blocks
            .iter()
            .enumerate()
            .find(|(_, b)| b.kind == BlockKind::Table)
            .expect("应有表格");
        let table_y = block_tops(rendered)[idx];
        let mut rects = RectBatch::new();
        md.paint(
            Rect::from_xywh(0.0, 0.0, size.width, size.height),
            &mut rects,
            &mut texts,
        );
        let grid = rects
            .instance_rects()
            .into_iter()
            .find(|r| r.size.height <= 1.5)
            .expect("表头下线");
        let expect_y = table_y + table.row_top(1);
        assert!(
            (expect_y - (table_y + lh * 1.75)).abs() < 0.01,
            "单行表正文行顶应 = 1.75×lh"
        );
        assert!(
            (grid.origin.y - expect_y).abs() < 0.01,
            "表头下线 y 应随行几何 {expect_y}，实得 {}",
            grid.origin.y
        );
    }

    /// SPEC-table-wrap-spacing + W50：绘制纵向走位同样随行几何（不是顺序累加
    /// 行盒高）；首行表头/正文折行/下一行三段的字形 y 间距符合 1.0×/1.75×。
    #[test]
    fn table_wrapped_cells_paint_rows_follow_line_geometry() {
        let mut md =
            Markdown::new("| 头 | 头 |\n| --- | --- |\n| 甲甲甲甲甲甲甲甲 | 乙 |\n| 丙 | 丁 |");
        let mut texts = TextBatch::new();
        let size = md.layout(Constraints::loose(Size::new(140.0, 900.0)), &mut texts);
        let lh = texts.line_height_in(md.font_family, f32::from(md.base_px));
        assert_eq!(md.rows.len(), 4, "表头 1 + 正文折 2 + 下一行 1");
        let mut rects = RectBatch::new();
        md.paint(
            Rect::from_xywh(0.0, 0.0, size.width, size.height),
            &mut rects,
            &mut texts,
        );
        let mut ys: Vec<f32> = texts.instance_rects().iter().map(|r| r.origin.y).collect();
        ys.sort_by(|a, b| a.total_cmp(b));
        ys.dedup_by(|a, b| (*a - *b).abs() < 1.5);
        assert_eq!(ys.len(), 4, "四条文字基线组：{ys:?}");
        let intra = ys[2] - ys[1];
        let inter = ys[3] - ys[2];
        assert!(
            (intra - lh * 1.0).abs() < 1.0,
            "行内折行绘制间距应 ≈1.0×lh（同正文行距），实得 {intra}"
        );
        assert!(
            (inter - lh * 1.75).abs() < 1.0,
            "行间绘制间距应 ≈1.75×lh，实得 {inter}"
        );
        // 行间分隔线（表头下线 + 第二行下细线）同样随 row_top 走。
        let (_, rendered) = md.cached.as_ref().expect("应已排版");
        let (idx, table) = rendered
            .blocks
            .iter()
            .enumerate()
            .find(|(_, b)| b.kind == BlockKind::Table)
            .expect("应有表格");
        let table_y = block_tops(rendered)[idx];
        let mut grid_ys: Vec<f32> = rects
            .instance_rects()
            .iter()
            .filter(|r| r.size.height <= 1.5)
            .map(|r| r.origin.y)
            .collect();
        grid_ys.sort_by(|a, b| a.total_cmp(b));
        assert_eq!(grid_ys.len(), 2, "两条分隔线：{grid_ys:?}");
        assert!((grid_ys[0] - (table_y + table.row_top(1))).abs() < 0.01);
        assert!((grid_ys[1] - (table_y + table.row_top(2))).abs() < 0.01);
        assert!(
            (table.row_top(2) - lh * 4.5).abs() < 0.01,
            "折行行 + 下一行之后的行顶应 = 4.5×lh，实得 {}",
            table.row_top(2)
        );
    }

    /// SPEC-table-wrap-spacing：选区底色随行几何画在行盒上（y/高与行模型
    /// `md.rows` 逐行一致，行间留白不着色）。
    #[test]
    fn table_wrapped_cells_selection_rects_follow_rows() {
        let mut md =
            Markdown::new("| 头 | 头 |\n| --- | --- |\n| 甲甲甲甲甲甲甲甲 | 乙 |\n| 丙 | 丁 |");
        let mut texts = TextBatch::new();
        let size = md.layout(Constraints::loose(Size::new(140.0, 900.0)), &mut texts);
        let lh = texts.line_height_in(md.font_family, f32::from(md.base_px));
        assert_eq!(md.rows.len(), 4);
        md.select_all();
        let mut rects = RectBatch::new();
        md.paint(
            Rect::from_xywh(0.0, 0.0, size.width, size.height),
            &mut rects,
            &mut texts,
        );
        let mut sel: Vec<Rect> = rects
            .instance_rects()
            .into_iter()
            .filter(|r| (r.size.height - lh * 1.0).abs() < 0.01)
            .collect();
        sel.sort_by(|a, b| a.origin.y.total_cmp(&b.origin.y));
        assert_eq!(sel.len(), md.rows.len(), "每行一条选区底色");
        for (rect, row) in sel.iter().zip(&md.rows) {
            assert!(
                (rect.origin.y - row.top).abs() < 0.01,
                "选区底色顶应随行模型 {}，实得 {}",
                row.top,
                rect.origin.y
            );
            assert!(
                (rect.size.height - row.height).abs() < 0.01,
                "选区底色高应 = 行盒高 {}，实得 {}",
                row.height,
                rect.size.height
            );
        }
        // 行内折行座位连续；行间留白 = 上下内边距合计 0.75×lh。
        assert!((md.rows[2].top - (md.rows[1].top + md.rows[1].height)).abs() < 0.01);
        let gap = md.rows[3].top - (md.rows[2].top + md.rows[2].height);
        assert!(
            (gap - lh * 0.75).abs() < 0.01,
            "行间留白应 = 0.75×lh，实得 {gap}"
        );
    }

    /// SPEC-table-wrap-spacing：表块行区高（含行上下内边距）参与块走位与
    /// 总高——折行表之后的段落顶与 layout 返回高随之正确。
    #[test]
    fn table_wrapped_block_height_feeds_following_block() {
        let mut md = Markdown::new("| 头 | 头 |\n| --- | --- |\n| 甲甲甲甲甲甲甲甲 | 乙 |\n\n尾段");
        let mut texts = TextBatch::new();
        let size = md.layout(Constraints::loose(Size::new(140.0, 900.0)), &mut texts);
        let lh = texts.line_height_in(md.font_family, f32::from(md.base_px));
        // 表块：gap 0.5lh + 行区 4.5lh；尾段：gap 0.5lh + 1 行 lh。
        let expect_tail_top = (0.5 + 4.5 + 0.5) * lh;
        let tail = md.rows.last().expect("尾段行");
        assert_eq!(tail.text, "尾段");
        assert!(
            (tail.top - expect_tail_top).abs() < 0.01,
            "尾段顶应 = 5.5×lh，实得 {}",
            tail.top
        );
        assert!(
            (size.height - (expect_tail_top + lh)).abs() < 0.01,
            "总高应 = 6.5×lh，实得 {}",
            size.height
        );
    }

    /// review（2026-12-08）：离窗清 hover——按钮不得永久粘在 hover 提亮态。
    #[test]
    fn cursor_left_clears_copy_button_hover() {
        let mut md = Markdown::new("```\nx\n```").on_copy_code(|c| c);
        let mut texts = TextBatch::new();
        let area = Rect::from_xywh(0.0, 0.0, 400.0, 80.0);
        md.layout(Constraints::tight(Size::new(400.0, 80.0)), &mut texts);
        md.event(
            &Event::CursorMoved(Point::new(350.0, 60.0)),
            area,
            &mut Vec::new(),
        );
        assert!(md.hover_pos.get().is_some());
        md.event(&Event::CursorLeft, area, &mut Vec::new());
        assert!(md.hover_pos.get().is_none(), "离窗必须清 hover");
    }

    #[test]
    fn layout_is_stable_and_cache_hits() {
        let mut md = Markdown::new("段落重排稳定性测试。");
        let mut texts = TextBatch::new();
        let a = md.layout(Constraints::loose(Size::new(180.0, 900.0)), &mut texts);
        let b = md.layout(Constraints::loose(Size::new(180.0, 900.0)), &mut texts);
        assert_eq!(a, b);
    }

    #[test]
    fn infinite_width_layout_keeps_cache_and_rows_in_sync() {
        // 场景 A：只来 ∞ 宽布局 → paint 不空白（cached 必须同步写入）。
        let mut md = Markdown::new("**粗**文本");
        let mut texts = TextBatch::new();
        let size = md.layout(
            Constraints::loose(Size::new(f32::INFINITY, 900.0)),
            &mut texts,
        );
        let mut rects = RectBatch::new();
        md.paint(
            Rect::from_xywh(0.0, 0.0, size.width.max(10.0), size.height),
            &mut rects,
            &mut texts,
        );
        assert!(!texts.is_empty(), "∞ 宽布局后 paint 不应空白");
        // 场景 B：窄宽多行 → ∞ 宽单行 → 带选区 paint 不得越界 panic。
        let mut md = Markdown::new("一二三四五六七八九十十一十二十三十四十五十六十七十八十九二十");
        let mut texts = TextBatch::new();
        md.layout(Constraints::loose(Size::new(120.0, 900.0)), &mut texts);
        let size = md.layout(
            Constraints::loose(Size::new(f32::INFINITY, 900.0)),
            &mut texts,
        );
        let mut msgs: MsgQueue = Vec::new();
        let area = Rect::from_xywh(0.0, 0.0, 600.0, size.height);
        md.event(
            &Event::MouseInput {
                button: MouseButton::Left,
                pressed: true,
                position: Point::new(1.0, 2.0),
            },
            area,
            &mut msgs,
        );
        md.event(
            &Event::CursorMoved(Point::new(500.0, 900.0)),
            area,
            &mut msgs,
        );
        let mut rects = RectBatch::new();
        md.paint(area, &mut rects, &mut texts);
    }

    #[test]
    fn row_x_of_maps_char_boundaries() {
        // 行内字节偏移 → x（选区高亮 / 命中同一份逐字符几何，条 8）。
        let row = Row {
            top: 0.0,
            height: 16.0,
            x0: 8.0,
            text: "a中".into(),
            starts: vec![0.0, 10.0],
            widths: vec![10.0, 20.0],
        };
        assert_eq!(row_x_of(&row, 0), 0.0);
        assert_eq!(row_x_of(&row, 1), 10.0);
        assert_eq!(row_x_of(&row, 4), 30.0, "行尾取末字符右缘");
    }

    /// 2026-12-12 报修：双击选词在列表正文里错半字——有序标记列宽含 0.3× 字号
    /// 无字形间隙，行模型逐字起点必须与绘制同走法（span 整体按 span.width
    /// 推进），否则命中/选区整体左漂一个间隙宽。
    #[test]
    fn row_geometry_advances_spans_by_painted_width() {
        fn fixed(_: char, _: TextStyle) -> f32 {
            10.0
        }
        let metrics = Metrics {
            text_size: 10.0,
            line_height: 16.0,
        };
        let doc = parse_markdown("1. 甲");
        let out = crate::markdown::render_markdown(&doc, metrics, 400.0, &mut fixed);
        let (rows, _) = build_rows(&out, &mut fixed);
        // '1' '.' '甲'：'甲' 起点 = 标记列宽 23（2 字符 20 + 间隙 3），
        // 不能是逐字量测和 20——差值即选区左漂量（双击选词错半字）。
        assert_eq!(rows[0].starts, vec![0.0, 10.0, 23.0]);
    }

    #[test]
    fn paint_bold_draws_once_and_link_underlines() {
        // 真 Bold 单绘（SPEC-mono-bold：faux 错位双绘已拆除，取整 0/1px 跳变
        // 随之消失）；链接下划线出矩形。字面身份借同批 UV 参考对照断言。
        let mut plain = Markdown::new("粗");
        let mut bold = Markdown::new("**粗**");
        let mut link = Markdown::new("[链](u)");
        let mut tp = TextBatch::new();
        let mut tb = TextBatch::new();
        let mut tl = TextBatch::new();
        let sp = plain.layout(Constraints::loose(Size::new(400.0, 900.0)), &mut tp);
        let sb = bold.layout(Constraints::loose(Size::new(400.0, 900.0)), &mut tb);
        let sl = link.layout(Constraints::loose(Size::new(400.0, 900.0)), &mut tl);
        let mut rp = RectBatch::new();
        let mut rb = RectBatch::new();
        let mut rl = RectBatch::new();
        plain.paint(
            Rect::from_xywh(0.0, 0.0, sp.width, sp.height),
            &mut rp,
            &mut tp,
        );
        bold.paint(
            Rect::from_xywh(0.0, 0.0, sb.width, sb.height),
            &mut rb,
            &mut tb,
        );
        link.paint(
            Rect::from_xywh(0.0, 0.0, sl.width, sl.height),
            &mut rl,
            &mut tl,
        );
        assert_eq!(tp.instance_rects().len(), 1, "纯文本每字 1 实例");
        assert_eq!(tb.instance_rects().len(), 1, "加粗每字 1 实例（不再双绘）");
        // 同批参考字形（图集键 = 族/字/号）：加粗字面必须与显式 MonoBold 同 UV。
        let px = bold.base_px;
        tb.push_text_in(FontFamily::Mono, "粗", 0.0, 20.0, px, Color::BLACK);
        tb.push_text_in(FontFamily::MonoBold, "粗", 0.0, 20.0, px, Color::BLACK);
        let uvs = tb.instance_uv_rects();
        assert_eq!(uvs[0], uvs[2], "加粗字面应来自等宽 Bold 脸");
        assert_ne!(uvs[0], uvs[1], "加粗字面不得是 SemiBold 脸");
        assert!(!rl.is_empty(), "链接应有下划线矩形");
    }

    #[test]
    fn selection_captures_rendered_text_not_raw_markdown() {
        let mut md = Markdown::new("**粗**和[链](u)");
        let mut texts = TextBatch::new();
        let size = md.layout(Constraints::loose(Size::new(400.0, 900.0)), &mut texts);
        let area = Rect::from_xywh(0.0, 0.0, size.width, size.height);
        let mut msgs: MsgQueue = Vec::new();
        // 整行拖选（按下在行内、拖过右缘按宽松命中回钳到行尾）→
        // 选中渲染文本而非源码。
        let y = md.rows[0].top + md.rows[0].height * 0.5;
        assert!(matches!(
            md.event(
                &Event::MouseInput {
                    button: MouseButton::Left,
                    pressed: true,
                    position: Point::new(1.0, y),
                },
                area,
                &mut msgs
            ),
            EventResult::Consumed
        ));
        md.event(&Event::CursorMoved(Point::new(9999.0, y)), area, &mut msgs);
        md.event(
            &Event::MouseInput {
                button: MouseButton::Left,
                pressed: false,
                position: Point::new(9999.0, y),
            },
            area,
            &mut msgs,
        );
        assert_eq!(md.selected_text().as_deref(), Some("粗和链"));
        assert_eq!(md.rendered_text(), "粗和链");
    }

    /// 2026-12-08 条 8：空白（段落 gap / 短行右侧）双击不选词。
    #[test]
    fn double_click_on_blank_selects_nothing() {
        let mut md = Markdown::new("hello world");
        let mut texts = TextBatch::new();
        let size = md.layout(Constraints::loose(Size::new(400.0, 200.0)), &mut texts);
        let area = Rect::from_xywh(0.0, 0.0, size.width, size.height);
        let mut msgs = MsgQueue::new();
        let press = |p| Event::MouseInput {
            button: MouseButton::Left,
            pressed: true,
            position: p,
        };
        // 段落上方间隙。
        md.event(&press(Point::new(2.0, 0.0)), area, &mut msgs);
        md.event(&press(Point::new(2.0, 0.0)), area, &mut msgs);
        assert!(md.selected_text().is_none(), "gap 双击不得选词");
        // 行尾右侧空白。
        let y = md.rows[0].top + md.rows[0].height * 0.5;
        md.event(&press(Point::new(390.0, y)), area, &mut msgs);
        md.event(&press(Point::new(390.0, y)), area, &mut msgs);
        assert!(md.selected_text().is_none(), "行尾右侧空白双击不得选词");
    }

    /// 2026-12-08 条 8：悬停文字 → I 型光标；空白 → 不表态。
    #[test]
    fn hover_text_reports_text_cursor() {
        let mut md = Markdown::new("hello world");
        let mut texts = TextBatch::new();
        let size = md.layout(Constraints::loose(Size::new(400.0, 200.0)), &mut texts);
        let area = Rect::from_xywh(0.0, 0.0, size.width, size.height);
        let mut msgs = MsgQueue::new();
        let y = md.rows[0].top + md.rows[0].height * 0.5;
        md.event(&Event::CursorMoved(Point::new(2.0, y)), area, &mut msgs);
        assert_eq!(md.cursor_icon(), Some(CursorIcon::Text));
        md.event(&Event::CursorMoved(Point::new(2.0, 0.0)), area, &mut msgs);
        assert_eq!(md.cursor_icon(), None);
    }

    /// 报修 4：链接悬停出手型（优先于文本 I 型）；非链接文字仍是 I 型。
    #[test]
    fn hover_link_reports_pointer_cursor() {
        let mut md = Markdown::new("[链](https://example.com) 后文");
        let mut texts = TextBatch::new();
        let size = md.layout(Constraints::loose(Size::new(400.0, 200.0)), &mut texts);
        let area = Rect::from_xywh(0.0, 0.0, size.width, size.height);
        let mut msgs = MsgQueue::new();
        let (x0, y, starts, widths) = {
            let row = &md.rows[0];
            (
                row.x0,
                row.top + row.height * 0.5,
                row.starts.clone(),
                row.widths.clone(),
            )
        };
        // 第 1 个字符「链」属于链接。
        let link_x = x0 + starts[0] + widths[0] * 0.5;
        md.event(&Event::CursorMoved(Point::new(link_x, y)), area, &mut msgs);
        assert_eq!(
            md.cursor_icon(),
            Some(CursorIcon::Pointer),
            "链接悬停应出手型"
        );
        // 「后」是普通正文（链 / 空格 / 后 → 下标 2）。
        let text_x = x0 + starts[2] + widths[2] * 0.5;
        md.event(&Event::CursorMoved(Point::new(text_x, y)), area, &mut msgs);
        assert_eq!(
            md.cursor_icon(),
            Some(CursorIcon::Text),
            "普通正文仍是 I 型"
        );
    }

    /// 报修 4 / review R1：点击链接在**抬起**产出 open-url 消息（href 从排版
    /// 期贯通到点击）；按下不得开链（否则抢掉从链接起点的拖选）。
    #[test]
    fn click_link_emits_open_url() {
        #[derive(Debug, PartialEq)]
        struct Open(String);
        let mut md = Markdown::new("[链](https://example.com) 后文").on_open_link(Open);
        let mut texts = TextBatch::new();
        let size = md.layout(Constraints::loose(Size::new(400.0, 200.0)), &mut texts);
        let area = Rect::from_xywh(0.0, 0.0, size.width, size.height);
        let (x0, y, starts, widths) = {
            let row = &md.rows[0];
            (
                row.x0,
                row.top + row.height * 0.5,
                row.starts.clone(),
                row.widths.clone(),
            )
        };
        let link_x = x0 + starts[0] + widths[0] * 0.5;
        let p = Point::new(link_x, y);
        let mut msgs = MsgQueue::new();
        let pressed = md.event(
            &Event::MouseInput {
                button: MouseButton::Left,
                pressed: true,
                position: p,
            },
            area,
            &mut msgs,
        );
        assert_eq!(pressed, EventResult::Consumed, "按下链接必须消费事件");
        assert!(
            !msgs.iter().any(|m| m.downcast_ref::<Open>().is_some()),
            "按下不得开链（拖选要先于开链）"
        );
        // 同点抬起：开链。
        let released = md.event(
            &Event::MouseInput {
                button: MouseButton::Left,
                pressed: false,
                position: p,
            },
            area,
            &mut msgs,
        );
        assert_eq!(released, EventResult::Consumed, "抬起链接必须消费事件");
        let url = msgs
            .iter()
            .find_map(|m| m.downcast_ref::<Open>().map(|o| o.0.clone()));
        assert_eq!(
            url.as_deref(),
            Some("https://example.com"),
            "URL 应原样产出"
        );
        assert!(md.selected_text().is_none(), "点链接不得把按下点落成选区");
    }

    /// review R1：从链接起点按下后拖动 → 进入选区、不开链（浏览器不会被
    /// 提前拉起）。旧实现按下即发 URL，此测须红。
    #[test]
    fn dragging_from_a_link_selects_instead_of_opening() {
        #[derive(Debug, PartialEq)]
        struct Open(String);
        let mut md = Markdown::new("[链](https://example.com) 后文").on_open_link(Open);
        let mut texts = TextBatch::new();
        let size = md.layout(Constraints::loose(Size::new(400.0, 200.0)), &mut texts);
        let area = Rect::from_xywh(0.0, 0.0, size.width, size.height);
        let (x0, y, starts, widths) = {
            let row = &md.rows[0];
            (
                row.x0,
                row.top + row.height * 0.5,
                row.starts.clone(),
                row.widths.clone(),
            )
        };
        let link_x = x0 + starts[0] + widths[0] * 0.5;
        // 拖到行尾最后一个字符（「文」）上。
        let end_x = x0
            + starts.last().copied().unwrap_or(0.0)
            + widths.last().copied().unwrap_or(0.0) * 0.5;
        let mut msgs = MsgQueue::new();
        md.event(
            &Event::MouseInput {
                button: MouseButton::Left,
                pressed: true,
                position: Point::new(link_x, y),
            },
            area,
            &mut msgs,
        );
        md.event(&Event::CursorMoved(Point::new(end_x, y)), area, &mut msgs);
        md.event(
            &Event::MouseInput {
                button: MouseButton::Left,
                pressed: false,
                position: Point::new(end_x, y),
            },
            area,
            &mut msgs,
        );
        assert!(
            !msgs.iter().any(|m| m.downcast_ref::<Open>().is_some()),
            "拖选不得开链"
        );
        assert!(md.selected_text().is_some(), "从链接起点拖选应正常产生选区");
    }

    /// 报修 2：表格按组件可用宽铺满，正文仍按 `prose_width` 收窄。
    /// A/B：把 render_blocks 的表格调用改回 text_width 须精确红。
    #[test]
    fn table_fills_available_width_while_prose_is_capped() {
        let mut md = Markdown::new(
            "这是一段很长很长的正文，用来验证正文在窄预算下换行而不是跟表格一起铺满整块面板。\n\n\
             | 甲 | 乙 | 丙 |\n|---|---|---|\n| 一 | 二 | 三 |\n",
        )
        .prose_width(300.0);
        let mut texts = TextBatch::new();
        md.layout(Constraints::loose(Size::new(600.0, 900.0)), &mut texts);
        let (_, rendered) = md.cached.as_ref().expect("应已排版");
        let paragraph = rendered
            .blocks
            .iter()
            .find(|b| matches!(b.kind, BlockKind::Paragraph))
            .expect("应有段落");
        let p_w = paragraph
            .lines
            .iter()
            .map(|l| l.width)
            .fold(0.0f32, f32::max);
        assert!(p_w <= 300.5, "正文行宽应受 prose_width 约束，实得 {p_w}");
        let table = rendered
            .blocks
            .iter()
            .find(|b| b.kind == BlockKind::Table)
            .expect("应有表格");
        let t_w = table.lines.iter().map(|l| l.width).fold(0.0f32, f32::max);
        assert!(
            t_w > 400.0,
            "表格应按可用宽铺满（≈600），实得 {t_w}（仍被正文宽钳住？）"
        );
    }

    #[test]
    fn click_without_drag_clears_selection() {
        let mut md = Markdown::new("一行文本");
        let mut texts = TextBatch::new();
        let size = md.layout(Constraints::loose(Size::new(400.0, 900.0)), &mut texts);
        let area = Rect::from_xywh(0.0, 0.0, size.width, size.height);
        let mut msgs: MsgQueue = Vec::new();
        let y = md.rows[0].top + md.rows[0].height * 0.5;
        let press = Event::MouseInput {
            button: MouseButton::Left,
            pressed: true,
            position: Point::new(1.0, y),
        };
        let release = Event::MouseInput {
            button: MouseButton::Left,
            pressed: false,
            position: Point::new(1.0, y),
        };
        md.event(&press, area, &mut msgs);
        md.event(&release, area, &mut msgs);
        assert!(md.selected_text().is_none());
    }

    // ---- 字族（SPEC-reading-font）：正文比例 / 代码恒等宽 ----

    /// 默认字族 = Mono：不调 `font_family` 与显式 Mono 逐值一致
    ///（布局尺寸、逐字几何、字形落点全同——「默认 Mono 逐值不变」回归锁）。
    #[test]
    fn default_family_is_mono_and_layouts_verbatim() {
        let content = "段落`码`行";
        let mut def = Markdown::new(content);
        let mut mono = Markdown::new(content).font_family(FontFamily::Mono);
        let (mut td, mut tm) = (TextBatch::new(), TextBatch::new());
        let sd = def.layout(Constraints::loose(Size::new(300.0, 900.0)), &mut td);
        let sm = mono.layout(Constraints::loose(Size::new(300.0, 900.0)), &mut tm);
        assert_eq!(sd, sm, "布局尺寸必须逐值一致");
        assert_eq!(
            def.rows[0].widths, mono.rows[0].widths,
            "逐字几何必须逐值一致"
        );
        let (mut rd, mut rm) = (RectBatch::new(), RectBatch::new());
        def.paint(
            Rect::from_xywh(0.0, 0.0, sd.width, sd.height),
            &mut rd,
            &mut td,
        );
        mono.paint(
            Rect::from_xywh(0.0, 0.0, sm.width, sm.height),
            &mut rm,
            &mut tm,
        );
        assert_eq!(
            td.instance_rects(),
            tm.instance_rects(),
            "字形落点必须逐值一致"
        );
    }

    /// 逐字几何按字族路由：prose 用 Reading 度量，行内码恒 Mono。
    #[test]
    fn reading_family_routes_prose_and_code_measures() {
        let mut md = Markdown::new("W `W` W").font_family(FontFamily::Reading);
        let mut texts = TextBatch::new();
        md.layout(Constraints::loose(Size::new(400.0, 900.0)), &mut texts);
        let px = md.base_px;
        let w_read = texts.measure_in(FontFamily::Reading, "W", px);
        let w_mono = texts.measure_in(FontFamily::Mono, "W", px);
        assert!((w_read - w_mono).abs() > 0.5, "前提: 两族 W 前进宽应不同");
        let row = &md.rows[0];
        assert_eq!(row.text, "W W W");
        assert_eq!(row.widths[0], w_read, "首字 prose 按 Reading 度量");
        assert_eq!(row.widths[2], w_mono, "行内码按 Mono 度量");
        assert_eq!(row.widths[4], w_read, "尾字 prose 按 Reading 度量");
    }

    /// Reading 行高带 1.6× 下限随文档行盒走；Mono 行高不变。
    #[test]
    fn reading_rows_carry_family_line_height() {
        let mut texts = TextBatch::new();
        let mut md = Markdown::new("甲甲").font_family(FontFamily::Reading);
        md.layout(Constraints::loose(Size::new(400.0, 900.0)), &mut texts);
        let lh = md.rows[0].height;
        assert_eq!(
            lh,
            texts.line_height_in(FontFamily::Reading, f32::from(md.base_px)),
            "行盒高取 Reading 行高"
        );
        assert!(lh >= 1.55 * f32::from(md.base_px), "阅读行高 ≥1.55×字号");
        let mut mono = Markdown::new("甲甲");
        mono.layout(Constraints::loose(Size::new(400.0, 900.0)), &mut texts);
        assert_eq!(
            mono.rows[0].height,
            texts.line_height(f32::from(mono.base_px)),
            "Mono 行高取自然度量"
        );
    }

    /// 字形落点按族路由：prose 用比例脸位图、行内码恒等宽脸位图。
    #[test]
    fn paint_routes_glyph_faces_by_style() {
        fn first_glyph(content: &str, family: Option<FontFamily>) -> Rect {
            let mut md = Markdown::new(content);
            if let Some(f) = family {
                md = md.font_family(f);
            }
            let mut texts = TextBatch::new();
            let size = md.layout(Constraints::loose(Size::new(400.0, 900.0)), &mut texts);
            let mut rects = RectBatch::new();
            md.paint(
                Rect::from_xywh(0.0, 0.0, size.width, size.height),
                &mut rects,
                &mut texts,
            );
            texts.instance_rects()[0]
        }
        // prose "W"：两族位图宽不同（比例 vs 等宽字面）。
        let p_read = first_glyph("W", Some(FontFamily::Reading));
        let p_mono = first_glyph("W", Some(FontFamily::Mono));
        assert!(
            (p_read.size.width - p_mono.size.width).abs() > 0.5,
            "prose 位图宽应随族变化"
        );
        // 行内码 "`W`"：两族位图完全一致（恒 Mono）。
        let c_read = first_glyph("`W`", Some(FontFamily::Reading));
        let c_mono = first_glyph("`W`", Some(FontFamily::Mono));
        assert_eq!(c_read.size, c_mono.size, "代码字形必须恒等宽脸");
        assert_eq!(c_mono.size, p_mono.size, "代码字形与 Mono prose 同脸");
    }

    /// Reading 基线带 half-leading：字形 y == 行顶 + ascent_in(Reading) − bearing。
    #[test]
    fn reading_paint_baseline_uses_family_ascent() {
        let mut md = Markdown::new("你").font_family(FontFamily::Reading);
        let mut texts = TextBatch::new();
        let size = md.layout(Constraints::loose(Size::new(400.0, 900.0)), &mut texts);
        let mut rects = RectBatch::new();
        let mut painted = TextBatch::new();
        md.paint(
            Rect::from_xywh(0.0, 0.0, size.width, size.height),
            &mut rects,
            &mut painted,
        );
        let inst = painted.instance_rects()[0];
        let px = f32::from(md.base_px);
        let baseline = md.rows[0].top + texts.ascent_in(FontFamily::Reading, px);
        let font = crate::text::Font::embedded_reading();
        let m = font.inner().metrics('你', px);
        let bearing = (m.ymin + m.height as i32) as f32;
        let expect_y = (baseline - bearing).round();
        assert!(
            (inst.origin.y - expect_y).abs() <= 0.5,
            "Reading 基线应含 half-leading: 实得 y={} 期望 {}",
            inst.origin.y,
            expect_y
        );
    }

    // ---- 真 Bold（SPEC-reading-bold-2026-12-15）：Reading 粗体/标题走 ReadingBold ----

    /// Reading 文档的 `**strong**` 逐字几何按真 Bold 脸前进宽度量
    /// （与 Reading SemiBold 前进宽可区分）。
    #[test]
    fn reading_bold_routes_to_real_bold_face_measures() {
        let mut md = Markdown::new("**WW**").font_family(FontFamily::Reading);
        let mut texts = TextBatch::new();
        md.layout(Constraints::loose(Size::new(400.0, 900.0)), &mut texts);
        let px = md.base_px;
        let w_bold = texts.measure_in(FontFamily::ReadingBold, "W", px);
        let w_read = texts.measure_in(FontFamily::Reading, "W", px);
        assert!(
            (w_bold - w_read).abs() > 0.01,
            "前提: ReadingBold 与 Reading 的 W 前进宽应不同: {w_bold} vs {w_read}"
        );
        let row = &md.rows[0];
        assert_eq!(row.text, "WW");
        assert_eq!(row.widths[0], w_bold, "粗体逐字宽应按真 Bold 度量");
        assert_eq!(row.widths[1], w_bold);
    }

    /// Reading 粗体不再错位双绘（每字 1 实例），位图取真 Bold 脸。
    #[test]
    fn reading_bold_paints_once_with_real_bold_glyph() {
        let mut md = Markdown::new("**WW**").font_family(FontFamily::Reading);
        let mut texts = TextBatch::new();
        let size = md.layout(Constraints::loose(Size::new(400.0, 900.0)), &mut texts);
        let mut rects = RectBatch::new();
        let mut painted = TextBatch::new();
        md.paint(
            Rect::from_xywh(0.0, 0.0, size.width, size.height),
            &mut rects,
            &mut painted,
        );
        let inst = painted.instance_rects();
        assert_eq!(
            inst.len(),
            2,
            "Reading 真 Bold 每字只绘一遍（不再双绘）: {inst:?}"
        );
        let bold_font = crate::text::Font::embedded_reading_bold();
        let m = bold_font.inner().metrics('W', f32::from(md.base_px));
        assert_eq!(
            inst[0].size.width, m.width as f32,
            "绘制字形位图应来自真 Bold 脸"
        );
    }

    /// Mono 真 Bold 每字 1 实例、字面取等宽 Bold 脸（SPEC-mono-bold：
    /// faux-bold 错位双绘整体拆除）。字面身份借同批 UV 参考对照断言——
    /// 等宽配对下 advance/位图尺寸都相同，度量分不出两脸。
    #[test]
    fn mono_bold_paints_once_with_real_bold_glyph() {
        let mut md = Markdown::new("**一一**");
        let mut texts = TextBatch::new();
        let size = md.layout(Constraints::loose(Size::new(400.0, 900.0)), &mut texts);
        let mut rects = RectBatch::new();
        let mut painted = TextBatch::new();
        md.paint(
            Rect::from_xywh(0.0, 0.0, size.width, size.height),
            &mut rects,
            &mut painted,
        );
        let inst = painted.instance_rects();
        assert_eq!(inst.len(), 2, "Mono 真 Bold 每字只绘一遍: {inst:?}");
        // 同批参考字形（图集键 = 族/字/号）：绘制字面必须与显式 MonoBold 同 UV。
        let px = md.base_px;
        painted.push_text_in(FontFamily::Mono, "一", 0.0, 20.0, px, Color::BLACK);
        painted.push_text_in(FontFamily::MonoBold, "一", 0.0, 20.0, px, Color::BLACK);
        let uvs = painted.instance_uv_rects();
        assert_eq!(uvs[0], uvs[3], "绘制字面应来自等宽 Bold 脸");
        assert_eq!(uvs[1], uvs[3], "第二字同走等宽 Bold 脸");
        assert_ne!(uvs[0], uvs[2], "绘制字面不得是 SemiBold 脸");
    }

    /// 文档字族误传 MonoBold 时按 Mono 归一（对称 ReadingBold 归一）：
    /// 非粗体 prose 不得变粗，粗体 span 仍走 MonoBold。
    #[test]
    fn mono_bold_as_doc_family_normalizes_to_mono() {
        let mut md = Markdown::new("一 **一**").font_family(FontFamily::MonoBold);
        let mut texts = TextBatch::new();
        let size = md.layout(Constraints::loose(Size::new(400.0, 900.0)), &mut texts);
        let mut rects = RectBatch::new();
        let mut painted = TextBatch::new();
        md.paint(
            Rect::from_xywh(0.0, 0.0, size.width, size.height),
            &mut rects,
            &mut painted,
        );
        let inst = painted.instance_rects();
        assert_eq!(inst.len(), 2, "每字 1 实例");
        // 同批参考字形：prose 字面对照 Mono、粗体字面对照 MonoBold。
        let px = md.base_px;
        painted.push_text_in(FontFamily::Mono, "一", 0.0, 20.0, px, Color::BLACK);
        painted.push_text_in(FontFamily::MonoBold, "一", 0.0, 20.0, px, Color::BLACK);
        let uvs = painted.instance_uv_rects();
        assert_eq!(uvs[0], uvs[2], "非粗体 prose 应按 Mono 脸（不得整篇变粗）");
        assert_eq!(uvs[1], uvs[3], "粗体 span 仍走 MonoBold");
    }

    /// Mono 文档标题（样式带 bold）同样走真 Bold 脸：单绘 + 等宽 Bold 字面。
    #[test]
    fn mono_heading_routes_to_real_bold_face() {
        let mut md = Markdown::new("## 一");
        let mut texts = TextBatch::new();
        let size = md.layout(Constraints::loose(Size::new(400.0, 900.0)), &mut texts);
        let (_, rendered) = md.cached.as_ref().expect("应有排版缓存");
        let heading_style = rendered.styles[rendered.blocks[0].lines[0].spans[0].style];
        assert!(heading_style.bold, "前提: 标题样式带 bold");
        let px = md.px_of(heading_style);
        let mut rects = RectBatch::new();
        let mut painted = TextBatch::new();
        md.paint(
            Rect::from_xywh(0.0, 0.0, size.width, size.height),
            &mut rects,
            &mut painted,
        );
        let inst = painted.instance_rects();
        assert_eq!(inst.len(), 1, "标题真 Bold 只绘一遍");
        // 同批参考字形按标题字号对照（图集键含物理字号）。
        painted.push_text_in(FontFamily::Mono, "一", 0.0, 20.0, px, Color::BLACK);
        painted.push_text_in(FontFamily::MonoBold, "一", 0.0, 20.0, px, Color::BLACK);
        let uvs = painted.instance_uv_rects();
        assert_eq!(uvs[0], uvs[2], "标题字面应来自等宽 Bold 脸");
        assert_ne!(uvs[0], uvs[1], "标题字面不得是 SemiBold 脸");
    }

    /// 文档字族误传 ReadingBold 时按 Reading 归一（review Nit）：
    /// 非粗体 prose 不变粗，粗体 span 仍走 ReadingBold。
    #[test]
    fn reading_bold_as_doc_family_normalizes_to_reading() {
        let mut md = Markdown::new("W **W**").font_family(FontFamily::ReadingBold);
        let mut texts = TextBatch::new();
        md.layout(Constraints::loose(Size::new(400.0, 900.0)), &mut texts);
        let px = md.base_px;
        let w_read = texts.measure_in(FontFamily::Reading, "W", px);
        let w_bold = texts.measure_in(FontFamily::ReadingBold, "W", px);
        assert!(
            (w_read - w_bold).abs() > 0.01,
            "前提: 两脸 W 前进宽应不同: {w_read} vs {w_bold}"
        );
        let row = &md.rows[0];
        assert_eq!(
            row.widths[0], w_read,
            "非粗体 prose 应按 Reading 度量（不得整篇变粗）"
        );
        assert_eq!(row.widths[2], w_bold, "粗体 span 仍走 ReadingBold");
    }

    /// Reading 文档标题（样式带 bold）同样走真 Bold 脸：度量 + 单绘。
    #[test]
    fn reading_heading_routes_to_real_bold_face() {
        let mut md = Markdown::new("## W").font_family(FontFamily::Reading);
        let mut texts = TextBatch::new();
        let size = md.layout(Constraints::loose(Size::new(400.0, 900.0)), &mut texts);
        let (_, rendered) = md.cached.as_ref().expect("应有排版缓存");
        let heading_style = rendered.styles[rendered.blocks[0].lines[0].spans[0].style];
        assert!(heading_style.bold, "前提: 标题样式带 bold");
        let px = md.px_of(heading_style);
        let w_bold = texts.measure_in(FontFamily::ReadingBold, "W", px);
        let w_read = texts.measure_in(FontFamily::Reading, "W", px);
        assert!(
            (w_bold - w_read).abs() > 0.01,
            "前提: 标题字号下两脸 W 宽应不同: {w_bold} vs {w_read}"
        );
        assert_eq!(md.rows[0].widths[0], w_bold, "标题字形宽应按真 Bold 度量");
        let mut rects = RectBatch::new();
        let mut painted = TextBatch::new();
        md.paint(
            Rect::from_xywh(0.0, 0.0, size.width, size.height),
            &mut rects,
            &mut painted,
        );
        assert_eq!(
            painted.instance_rects().len(),
            1,
            "标题真 Bold 只绘一遍（不再双绘）"
        );
    }

    // ---- 真斜体（SPEC-reading-italic-2026-12-16）：ReadingItalic / ReadingBoldItalic ----

    /// `family_of` 四态路由锁：斜体→ReadingItalic；粗斜→ReadingBoldItalic；
    /// 粗→ReadingBold；Mono 文档斜体→MonoItalic、**粗斜→MonoBoldItalic**；
    /// Mono 样式（代码/行内码）忽略 italic 恒直立；斜体态/粗斜态作文档族按基族归一。
    #[test]
    fn family_of_routes_italic_and_bold_italic() {
        let plain = TextStyle::BODY;
        let italic = TextStyle {
            italic: true,
            ..plain
        };
        let bold = TextStyle {
            bold: true,
            ..plain
        };
        let bold_italic = TextStyle {
            bold: true,
            italic: true,
            ..plain
        };
        let code_italic = TextStyle {
            mono: true,
            italic: true,
            ..plain
        };
        assert_eq!(family_of(FontFamily::Reading, plain), FontFamily::Reading);
        assert_eq!(
            family_of(FontFamily::Reading, italic),
            FontFamily::ReadingItalic
        );
        assert_eq!(
            family_of(FontFamily::Reading, bold),
            FontFamily::ReadingBold
        );
        assert_eq!(
            family_of(FontFamily::Reading, bold_italic),
            FontFamily::ReadingBoldItalic
        );
        assert_eq!(family_of(FontFamily::Mono, plain), FontFamily::Mono);
        assert_eq!(
            family_of(FontFamily::Mono, italic),
            FontFamily::MonoItalic,
            "Mono 文档斜体走真斜体脸 MonoItalic（SPEC-mono-italic）"
        );
        assert_eq!(
            family_of(FontFamily::Mono, bold_italic),
            FontFamily::MonoBoldItalic,
            "Mono 文档粗斜走真粗斜体脸 MonoBoldItalic（SPEC-mono-italic-completion）"
        );
        assert_eq!(
            family_of(FontFamily::Reading, code_italic),
            FontFamily::Mono,
            "行内码/代码带 italic 也恒直立 Mono"
        );
        assert_eq!(
            family_of(FontFamily::Mono, code_italic),
            FontFamily::Mono,
            "Mono 文档内的行内码/代码带 italic 也恒直立 Mono"
        );
        assert_eq!(
            family_of(FontFamily::MonoItalic, plain),
            FontFamily::Mono,
            "斜体态误作文档字族应按 Mono 基族归一"
        );
        assert_eq!(
            family_of(FontFamily::MonoBoldItalic, plain),
            FontFamily::Mono,
            "粗斜体态误作文档字族应按 Mono 基族归一"
        );
        assert_eq!(
            family_of(FontFamily::MonoRegularItalic, plain),
            FontFamily::Mono,
            "常规斜体态误作文档字族应按 Mono 基族归一"
        );
        assert_eq!(
            family_of(FontFamily::ReadingItalic, plain),
            FontFamily::Reading,
            "斜体态误作文档字族应按 Reading 基族归一"
        );
        assert_eq!(
            family_of(FontFamily::ReadingBoldItalic, plain),
            FontFamily::Reading,
            "粗斜体态误作文档字族应按 Reading 基族归一"
        );
        assert_eq!(
            family_of(FontFamily::ReadingBoldItalic, italic),
            FontFamily::ReadingItalic
        );
        assert_eq!(
            family_of(FontFamily::ReadingBoldItalic, bold_italic),
            FontFamily::ReadingBoldItalic
        );
    }

    /// `*W*` 逐字单绘且字面来自 ReadingItalic 脸（UV 同批参考对照——
    /// 斜体与直立 advance 逐值相同，度量分不出两脸）。
    #[test]
    fn reading_italic_routes_to_real_italic_face() {
        let mut md = Markdown::new("*W*").font_family(FontFamily::Reading);
        let mut texts = TextBatch::new();
        let size = md.layout(Constraints::loose(Size::new(400.0, 900.0)), &mut texts);
        let mut rects = RectBatch::new();
        let mut painted = TextBatch::new();
        md.paint(
            Rect::from_xywh(0.0, 0.0, size.width, size.height),
            &mut rects,
            &mut painted,
        );
        let inst = painted.instance_rects();
        assert_eq!(inst.len(), 1, "斜体每字只绘一遍: {inst:?}");
        let px = md.base_px;
        painted.push_text_in(FontFamily::Reading, "W", 0.0, 20.0, px, Color::BLACK);
        painted.push_text_in(FontFamily::ReadingItalic, "W", 0.0, 20.0, px, Color::BLACK);
        let uvs = painted.instance_uv_rects();
        assert_eq!(uvs[0], uvs[2], "绘制字面应来自 Reading 斜体脸");
        assert_ne!(uvs[0], uvs[1], "绘制字面不得是直立 Reading 脸");
    }

    /// `***W***` 粗斜并存 → 画到 ReadingBoldItalic 脸（既不丢粗也不丢斜）。
    #[test]
    fn reading_bold_italic_routes_to_real_bold_italic_face() {
        let mut md = Markdown::new("***W***").font_family(FontFamily::Reading);
        let mut texts = TextBatch::new();
        let size = md.layout(Constraints::loose(Size::new(400.0, 900.0)), &mut texts);
        let mut rects = RectBatch::new();
        let mut painted = TextBatch::new();
        md.paint(
            Rect::from_xywh(0.0, 0.0, size.width, size.height),
            &mut rects,
            &mut painted,
        );
        let inst = painted.instance_rects();
        assert_eq!(inst.len(), 1, "粗斜每字只绘一遍: {inst:?}");
        let px = md.base_px;
        painted.push_text_in(FontFamily::ReadingBold, "W", 0.0, 20.0, px, Color::BLACK);
        painted.push_text_in(
            FontFamily::ReadingBoldItalic,
            "W",
            0.0,
            20.0,
            px,
            Color::BLACK,
        );
        painted.push_text_in(FontFamily::ReadingItalic, "W", 0.0, 20.0, px, Color::BLACK);
        let uvs = painted.instance_uv_rects();
        assert_eq!(uvs[0], uvs[2], "粗斜应画 ReadingBoldItalic 脸");
        assert_ne!(uvs[0], uvs[1], "不得落 ReadingBold 直立粗脸");
        assert_ne!(uvs[0], uvs[3], "不得落 ReadingItalic 非粗斜脸");
    }

    /// Mono 文档 `*W*` 逐字单绘且字面来自 MonoItalic 脸（UV 同批参考对照——
    /// 斜体与直立 advance 逐值相同，度量分不出两脸；SPEC-mono-italic）。
    #[test]
    fn mono_italic_routes_to_real_italic_face() {
        let mut md = Markdown::new("*W*");
        let mut texts = TextBatch::new();
        let size = md.layout(Constraints::loose(Size::new(400.0, 900.0)), &mut texts);
        let mut rects = RectBatch::new();
        let mut painted = TextBatch::new();
        md.paint(
            Rect::from_xywh(0.0, 0.0, size.width, size.height),
            &mut rects,
            &mut painted,
        );
        let inst = painted.instance_rects();
        assert_eq!(inst.len(), 1, "斜体每字只绘一遍: {inst:?}");
        let px = md.base_px;
        painted.push_text_in(FontFamily::Mono, "W", 0.0, 20.0, px, Color::BLACK);
        painted.push_text_in(FontFamily::MonoItalic, "W", 0.0, 20.0, px, Color::BLACK);
        let uvs = painted.instance_uv_rects();
        assert_eq!(uvs[0], uvs[2], "绘制字面应来自 Mono 斜体脸");
        assert_ne!(uvs[0], uvs[1], "绘制字面不得是直立 Mono 脸");
    }

    /// Mono 文档 `***W***` 逐字单绘且字面来自 MonoBoldItalic 脸（既不丢粗也不丢斜；
    /// UV 同批参考对照——斜体与直立 advance 逐值相同，度量分不出两脸；
    /// SPEC-mono-italic-completion）。
    #[test]
    fn mono_bold_italic_routes_to_real_bold_italic_face() {
        let mut md = Markdown::new("***W***");
        let mut texts = TextBatch::new();
        let size = md.layout(Constraints::loose(Size::new(400.0, 900.0)), &mut texts);
        let mut rects = RectBatch::new();
        let mut painted = TextBatch::new();
        md.paint(
            Rect::from_xywh(0.0, 0.0, size.width, size.height),
            &mut rects,
            &mut painted,
        );
        let inst = painted.instance_rects();
        assert_eq!(inst.len(), 1, "粗斜每字只绘一遍: {inst:?}");
        let px = md.base_px;
        painted.push_text_in(FontFamily::MonoBold, "W", 0.0, 20.0, px, Color::BLACK);
        painted.push_text_in(FontFamily::MonoBoldItalic, "W", 0.0, 20.0, px, Color::BLACK);
        painted.push_text_in(FontFamily::MonoItalic, "W", 0.0, 20.0, px, Color::BLACK);
        let uvs = painted.instance_uv_rects();
        assert_eq!(uvs[0], uvs[2], "粗斜应画 MonoBoldItalic 脸");
        assert_ne!(uvs[0], uvs[1], "不得落 MonoBold 直立粗脸");
        assert_ne!(uvs[0], uvs[3], "不得落 MonoItalic 非粗斜脸");
    }

    // ---- Mono Regular 产品消费（SPEC-mono-regular-consumption-2026-12-19） ----

    /// 默认路由保持原样；显式开启后只有非粗体代码注释降 Regular，
    /// 普通代码、字符串、关键字、粗体、非代码上下文与行内码均不受影响。
    #[test]
    fn code_comment_regular_routes_only_nonbold_code_comments() {
        let comment = TextStyle {
            mono: true,
            class: TokenClass::Comment,
            ..TextStyle::BODY
        };
        assert_eq!(family_of(FontFamily::Reading, comment), FontFamily::Mono);
        assert_eq!(
            family_of_with_code_comment(FontFamily::Reading, comment, false),
            FontFamily::Mono
        );
        assert_eq!(
            family_of_with_code_comment(FontFamily::Reading, comment, true),
            FontFamily::MonoRegular
        );

        let italic_comment = TextStyle {
            italic: true,
            ..comment
        };
        assert_eq!(
            family_of_with_code_comment(FontFamily::Reading, italic_comment, true),
            FontFamily::MonoRegular,
            "代码注释只降字重，仍须保持直立"
        );
        let bold_comment = TextStyle {
            bold: true,
            ..comment
        };
        assert_eq!(
            family_of_with_code_comment(FontFamily::Reading, bold_comment, true),
            FontFamily::MonoBold,
            "粗体优先，不得跌成 Regular"
        );
        let prose_comment = TextStyle {
            mono: false,
            ..comment
        };
        assert_eq!(
            family_of_with_code_comment(FontFamily::Reading, prose_comment, true),
            FontFamily::Reading,
            "不能脱离 mono 上下文按 token 类降档"
        );
        for class in [TokenClass::Plain, TokenClass::String, TokenClass::Keyword] {
            let style = TextStyle {
                mono: true,
                class,
                ..TextStyle::BODY
            };
            assert_eq!(
                family_of_with_code_comment(FontFamily::Reading, style, true),
                FontFamily::Mono,
                "非注释代码 token 不得降档: {class:?}"
            );
        }
        let inline_italic = TextStyle {
            mono: true,
            italic: true,
            class: TokenClass::Plain,
            ..TextStyle::BODY
        };
        assert_eq!(
            family_of_with_code_comment(FontFamily::Reading, inline_italic, true),
            FontFamily::Mono,
            "行内码继续忽略 italic 并保持 SemiBold"
        );
    }

    /// builder 默认关闭、重复设置最后值生效，且与字族/字号设置顺序无关。
    #[test]
    fn code_comment_regular_builder_default_order_and_repeat() {
        assert!(!Markdown::new("W").code_comment_regular);
        assert!(
            !Markdown::new("W")
                .code_comment_regular(false)
                .code_comment_regular
        );
        assert!(
            !Markdown::new("W")
                .code_comment_regular(true)
                .code_comment_regular(false)
                .code_comment_regular
        );

        let knob_first = Markdown::new("W")
            .code_comment_regular(true)
            .font_size(18)
            .font_family(FontFamily::Reading);
        let knob_last = Markdown::new("W")
            .font_family(FontFamily::Reading)
            .font_size(18)
            .code_comment_regular(true);
        assert!(knob_first.code_comment_regular);
        assert!(knob_last.code_comment_regular);
        assert_eq!(knob_first.font_family, knob_last.font_family);
        assert_eq!(knob_first.base_px, knob_last.base_px);
    }

    /// 真实代码块中，普通 W 保持 Mono，注释 W 只在开启后切 MonoRegular。
    /// 同批单字 UV 参考锁字面身份；advance/位图尺寸相同不能代替此断言。
    #[test]
    fn code_comment_regular_paints_only_comment_with_regular_uv() {
        fn paint_code(regular: Option<bool>) -> (TextBatch, usize, usize, u16) {
            let mut md = Markdown::new("```\nW // W\n```");
            if let Some(regular) = regular {
                md = md.code_comment_regular(regular);
            }
            let mut measured = TextBatch::new();
            let size = md.layout(Constraints::loose(Size::new(400.0, 900.0)), &mut measured);
            let mut painted = TextBatch::new();
            md.paint(
                Rect::from_xywh(0.0, 0.0, size.width, size.height),
                &mut RectBatch::new(),
                &mut painted,
            );
            let count = painted.instance_rects().len();
            assert!(count >= 6, "语言标签 + W // W 应产生足够字形: {count}");
            // 无语言标签画「代码」两字；末四个字形依次是 W、/、/、W。
            let plain_w = count - 4;
            let comment_w = count - 1;
            let px = md.base_px;
            (painted, plain_w, comment_w, px)
        }

        for regular in [None, Some(false)] {
            let (mut painted, plain_w, comment_w, px) = paint_code(regular);
            let count = painted.instance_rects().len();
            painted.push_text_in(FontFamily::Mono, "W", 0.0, 20.0, px, Color::BLACK);
            painted.push_text_in(FontFamily::MonoRegular, "W", 0.0, 20.0, px, Color::BLACK);
            let uvs = painted.instance_uv_rects();
            assert_eq!(uvs[plain_w], uvs[count], "默认普通代码应画 Mono");
            assert_eq!(uvs[comment_w], uvs[count], "默认/显式 false 注释仍画 Mono");
            assert_ne!(uvs[comment_w], uvs[count + 1], "前提：两脸 UV 必须可分");
        }

        let (mut painted, plain_w, comment_w, px) = paint_code(Some(true));
        let count = painted.instance_rects().len();
        painted.push_text_in(FontFamily::Mono, "W", 0.0, 20.0, px, Color::BLACK);
        painted.push_text_in(FontFamily::MonoRegular, "W", 0.0, 20.0, px, Color::BLACK);
        let uvs = painted.instance_uv_rects();
        assert_eq!(uvs[plain_w], uvs[count], "普通代码不得跟注释降档");
        assert_ne!(uvs[plain_w], uvs[count + 1]);
        assert_eq!(uvs[comment_w], uvs[count + 1], "注释应画 MonoRegular");
        assert_ne!(uvs[comment_w], uvs[count], "注释不得继续画 Mono");
    }

    /// 窄宽真实折行 + 全选绘制 A/B：轻脸只换字面，不改排版、行模型、
    /// 代码块、选区矩形、字形实例数或复制文本。
    #[test]
    fn code_comment_regular_preserves_wrap_selection_and_copy_geometry() {
        fn assert_same_row(expected: &Row, actual: &Row) {
            assert_eq!(expected.top, actual.top);
            assert_eq!(expected.height, actual.height);
            assert_eq!(expected.x0, actual.x0);
            assert_eq!(expected.text, actual.text);
            assert_eq!(expected.starts, actual.starts);
            assert_eq!(expected.widths, actual.widths);
        }

        let source = "```rust\nlet W = \"四十二\"; // 注释 comment W 继续说明更多内容\n```";
        let constraints = Constraints::loose(Size::new(150.0, 900.0));
        let mut default = Markdown::new(source);
        let mut off = Markdown::new(source).code_comment_regular(false);
        let mut on = Markdown::new(source).code_comment_regular(true);
        let default_size = default.layout(constraints, &mut TextBatch::new());
        let off_size = off.layout(constraints, &mut TextBatch::new());
        let on_size = on.layout(constraints, &mut TextBatch::new());
        assert_eq!(default_size, off_size, "未调用与显式 false 布局必须一致");
        assert_eq!(off_size, on_size);
        assert!(off.rows.len() > 1, "前提：窄宽必须产生真实折行");
        assert_eq!(default.rows.len(), off.rows.len());
        assert_eq!(off.rows.len(), on.rows.len());
        for ((default_row, before), after) in default.rows.iter().zip(&off.rows).zip(&on.rows) {
            assert_same_row(default_row, before);
            assert_same_row(before, after);
        }
        assert_eq!(&default.code_blocks, &off.code_blocks);
        assert_eq!(&off.code_blocks, &on.code_blocks);
        let default_doc = &default.cached.as_ref().expect("default 应有缓存").1;
        let off_doc = &off.cached.as_ref().expect("off 应有缓存").1;
        let on_doc = &on.cached.as_ref().expect("on 应有缓存").1;
        assert_eq!(
            default_doc, off_doc,
            "未调用与显式 false RenderDoc 必须一致"
        );
        assert_eq!(off_doc, on_doc, "RenderDoc 行/span 几何应逐值一致");

        off.select_all();
        on.select_all();
        assert_eq!(off.selected_text(), on.selected_text());
        let area = Rect::from_xywh(0.0, 0.0, off_size.width, off_size.height);
        let (mut off_rects, mut on_rects) = (RectBatch::new(), RectBatch::new());
        let (mut off_text, mut on_text) = (TextBatch::new(), TextBatch::new());
        off.paint(area, &mut off_rects, &mut off_text);
        on.paint(area, &mut on_rects, &mut on_text);
        assert!(off_rects.instance_rects().len() > 1, "应含代码底与选区矩形");
        assert_eq!(off_rects.instance_rects(), on_rects.instance_rects());
        assert_eq!(
            off_text.instance_rects().len(),
            on_text.instance_rects().len(),
            "字形实例数一致；字面包围盒允许随真实字重变化"
        );
    }

    // ---- 代码块语言标签轻脸（SPEC-aux-mono-regular-2026-12-20）----

    /// builder 默认关闭、重复设置最后值生效，且与其它 builder 顺序无关。
    #[test]
    fn code_label_regular_builder_default_order_and_repeat() {
        assert!(!Markdown::new("W").code_label_regular);
        assert!(
            !Markdown::new("W")
                .code_label_regular(false)
                .code_label_regular
        );
        assert!(
            !Markdown::new("W")
                .code_label_regular(true)
                .code_label_regular(false)
                .code_label_regular
        );
        let knob_first = Markdown::new("W")
            .code_label_regular(true)
            .font_size(18)
            .font_family(FontFamily::Reading)
            .code_comment_regular(false);
        let knob_last = Markdown::new("W")
            .code_comment_regular(false)
            .font_family(FontFamily::Reading)
            .font_size(18)
            .code_label_regular(true);
        assert!(knob_first.code_label_regular);
        assert!(knob_last.code_label_regular);
        assert_eq!(knob_first.font_family, knob_last.font_family);
        assert_eq!(knob_first.base_px, knob_last.base_px);
        assert_eq!(
            knob_first.code_comment_regular,
            knob_last.code_comment_regular
        );
        let mut laid = Markdown::new("```\nW\n```");
        let _ = laid.layout(
            Constraints::loose(Size::new(400.0, 900.0)),
            &mut TextBatch::new(),
        );
        assert!(laid.cached.is_some());
        let laid = laid.code_label_regular(true);
        assert!(laid.cached.is_none(), "builder 应使排版缓存失效");
    }

    /// 代码块标题栏语言标签：默认/显式 false 保持 Mono；仅开启
    /// `code_label_regular` 时标签切 MonoRegular；代码正文保持 Mono。
    /// 同时覆盖带 lang（rust）与空 lang（默认「代码」）两种标签路径。
    #[test]
    fn code_label_regular_paints_label_with_regular_uv() {
        fn paint_label(source: &str, regular: Option<bool>) -> (TextBatch, u16, u16, usize) {
            let mut md = Markdown::new(source);
            if let Some(regular) = regular {
                md = md.code_label_regular(regular);
            }
            let mut measured = TextBatch::new();
            let size = md.layout(Constraints::loose(Size::new(400.0, 900.0)), &mut measured);
            let mut painted = TextBatch::new();
            md.paint(
                Rect::from_xywh(0.0, 0.0, size.width, size.height),
                &mut RectBatch::new(),
                &mut painted,
            );
            let label_px = md.base_px.saturating_sub(2).max(10);
            let count = painted.instance_rects().len();
            (painted, label_px, md.base_px, count)
        }

        for (source, label_char, label_glyphs) in
            [("```rust\nW\n```", "r", 4), ("```\nW\n```", "代", 2)]
        {
            for regular in [None, Some(false)] {
                let (mut painted, label_px, base_px, count) = paint_label(source, regular);
                assert_eq!(count, label_glyphs + 1, "语言标签 + 代码 W: {source:?}");
                painted.push_text_in(
                    FontFamily::Mono,
                    label_char,
                    0.0,
                    20.0,
                    label_px,
                    Color::BLACK,
                );
                painted.push_text_in(
                    FontFamily::MonoRegular,
                    label_char,
                    0.0,
                    20.0,
                    label_px,
                    Color::BLACK,
                );
                painted.push_text_in(FontFamily::Mono, "W", 0.0, 20.0, base_px, Color::BLACK);
                let uvs = painted.instance_uv_rects();
                assert_eq!(
                    uvs[0], uvs[count],
                    "默认/显式 false 语言标签应画 Mono: {source:?}"
                );
                assert_ne!(uvs[0], uvs[count + 1], "前提：两脸 UV 必须可分");
                assert_eq!(
                    uvs[label_glyphs],
                    uvs[count + 2],
                    "代码正文应保持 Mono: {source:?}"
                );
            }

            let (mut painted, label_px, base_px, count) = paint_label(source, Some(true));
            assert_eq!(count, label_glyphs + 1, "语言标签 + 代码 W: {source:?}");
            painted.push_text_in(
                FontFamily::Mono,
                label_char,
                0.0,
                20.0,
                label_px,
                Color::BLACK,
            );
            painted.push_text_in(
                FontFamily::MonoRegular,
                label_char,
                0.0,
                20.0,
                label_px,
                Color::BLACK,
            );
            painted.push_text_in(FontFamily::Mono, "W", 0.0, 20.0, base_px, Color::BLACK);
            let uvs = painted.instance_uv_rects();
            assert_eq!(
                uvs[0],
                uvs[count + 1],
                "语言标签应切 MonoRegular: {source:?}"
            );
            assert_ne!(uvs[0], uvs[count], "语言标签不得继续画 Mono");
            assert_eq!(
                uvs[label_glyphs],
                uvs[count + 2],
                "代码正文不得跟标签降档: {source:?}"
            );
        }
    }

    /// 与 `code_comment_regular` 正交：只开标签旋钮时注释仍 Mono；
    /// 两者都开时标签与注释 Regular、普通代码 Mono。
    #[test]
    fn code_label_regular_and_comment_regular_are_independent() {
        fn paint(label_regular: bool, comment_regular: bool) -> (TextBatch, u16, u16) {
            let mut md = Markdown::new("```rust\nW // W\n```")
                .code_label_regular(label_regular)
                .code_comment_regular(comment_regular);
            let mut measured = TextBatch::new();
            let size = md.layout(Constraints::loose(Size::new(400.0, 900.0)), &mut measured);
            let mut painted = TextBatch::new();
            md.paint(
                Rect::from_xywh(0.0, 0.0, size.width, size.height),
                &mut RectBatch::new(),
                &mut painted,
            );
            let label_px = md.base_px.saturating_sub(2).max(10);
            (painted, label_px, md.base_px)
        }
        fn assert_uv(
            mut painted: TextBatch,
            label_px: u16,
            base_px: u16,
            label_regular: bool,
            comment_regular: bool,
        ) {
            assert_eq!(painted.instance_rects().len(), 8, "rust + W // W");
            let count = painted.instance_rects().len();
            painted.push_text_in(FontFamily::Mono, "r", 0.0, 20.0, label_px, Color::BLACK);
            painted.push_text_in(
                FontFamily::MonoRegular,
                "r",
                0.0,
                20.0,
                label_px,
                Color::BLACK,
            );
            painted.push_text_in(FontFamily::Mono, "W", 0.0, 20.0, base_px, Color::BLACK);
            painted.push_text_in(
                FontFamily::MonoRegular,
                "W",
                0.0,
                20.0,
                base_px,
                Color::BLACK,
            );
            let uvs = painted.instance_uv_rects();
            let label = if label_regular { count + 1 } else { count };
            let mono_w = count + 2;
            let reg_w = count + 3;
            assert_eq!(uvs[0], uvs[label], "语言标签族与旋钮不符");
            assert_eq!(uvs[4], uvs[mono_w], "普通代码始终 Mono");
            if comment_regular {
                assert_eq!(uvs[7], uvs[reg_w], "注释应切 MonoRegular");
            } else {
                assert_eq!(uvs[7], uvs[mono_w], "只开标签旋钮不得改注释");
            }
        }
        let (p, lp, bp) = paint(true, false);
        assert_uv(p, lp, bp, true, false);
        let (p, lp, bp) = paint(false, true);
        assert_uv(p, lp, bp, false, true);
        let (p, lp, bp) = paint(true, true);
        assert_uv(p, lp, bp, true, true);
    }

    /// 长语言标签截断与窄宽排版 A/B：只换字面，不改布局/行模型/
    /// 代码块几何/复制文本/选区矩形。
    #[test]
    fn code_label_regular_preserves_truncation_and_layout() {
        let source = "```superlonglanguagename\nlet W = \"四十二\"; // 注释\n```";
        let constraints = Constraints::loose(Size::new(150.0, 900.0));
        let mut metrics = TextBatch::new();
        let px = 14u16;
        assert_eq!(
            metrics.line_height_in(FontFamily::Mono, f32::from(px)),
            metrics.line_height_in(FontFamily::MonoRegular, f32::from(px)),
            "前提：两脸行高度量一致"
        );
        assert_eq!(
            metrics.ascent_in(FontFamily::Mono, f32::from(px)),
            metrics.ascent_in(FontFamily::MonoRegular, f32::from(px)),
            "前提：两脸基线度量一致"
        );
        assert_eq!(
            metrics.measure_in(FontFamily::Mono, "W", px),
            metrics.measure_in(FontFamily::MonoRegular, "W", px),
            "前提：两脸 advance 一致"
        );
        let mut default = Markdown::new(source);
        let mut off = Markdown::new(source).code_label_regular(false);
        let mut on = Markdown::new(source).code_label_regular(true);
        let default_size = default.layout(constraints, &mut TextBatch::new());
        let off_size = off.layout(constraints, &mut TextBatch::new());
        let on_size = on.layout(constraints, &mut TextBatch::new());
        assert_eq!(default_size, off_size);
        assert_eq!(off_size, on_size);
        assert_eq!(default.rows.len(), off.rows.len());
        assert_eq!(off.rows.len(), on.rows.len());
        assert_eq!(&default.code_blocks, &off.code_blocks);
        assert_eq!(&off.code_blocks, &on.code_blocks);
        let default_doc = &default.cached.as_ref().expect("default 缓存").1;
        let off_doc = &off.cached.as_ref().expect("off 缓存").1;
        let on_doc = &on.cached.as_ref().expect("on 缓存").1;
        assert_eq!(default_doc, off_doc);
        assert_eq!(off_doc, on_doc);
        off.select_all();
        on.select_all();
        assert_eq!(off.selected_text(), on.selected_text());
        let area = Rect::from_xywh(0.0, 0.0, off_size.width, off_size.height);
        let (mut off_rects, mut on_rects) = (RectBatch::new(), RectBatch::new());
        let (mut off_text, mut on_text) = (TextBatch::new(), TextBatch::new());
        off.paint(area, &mut off_rects, &mut off_text);
        on.paint(area, &mut on_rects, &mut on_text);
        assert_eq!(off_rects.instance_rects(), on_rects.instance_rects());
        let off_glyphs = off_text.instance_rects();
        let on_glyphs = on_text.instance_rects();
        assert_eq!(
            off_glyphs.len(),
            on_glyphs.len(),
            "字形实例数一致；标签截断字符数不变"
        );
        for (off_glyph, on_glyph) in off_glyphs.iter().zip(&on_glyphs) {
            assert_eq!(
                off_glyph.origin, on_glyph.origin,
                "只换字面不得改变字形落点/基线"
            );
        }
    }

    /// 文档字族误传 ReadingItalic 时按 Reading 归一：非斜体 prose 直立、
    /// 斜体 span 仍走 ReadingItalic。
    #[test]
    fn reading_italic_as_doc_family_normalizes_to_reading() {
        let mut md = Markdown::new("W *W*").font_family(FontFamily::ReadingItalic);
        let mut texts = TextBatch::new();
        let size = md.layout(Constraints::loose(Size::new(400.0, 900.0)), &mut texts);
        let mut rects = RectBatch::new();
        let mut painted = TextBatch::new();
        md.paint(
            Rect::from_xywh(0.0, 0.0, size.width, size.height),
            &mut rects,
            &mut painted,
        );
        let inst = painted.instance_rects();
        assert_eq!(inst.len(), 2, "prose + 斜体各 1 实例: {inst:?}");
        let px = md.base_px;
        painted.push_text_in(FontFamily::Reading, "W", 0.0, 20.0, px, Color::BLACK);
        painted.push_text_in(FontFamily::ReadingItalic, "W", 0.0, 20.0, px, Color::BLACK);
        let uvs = painted.instance_uv_rects();
        assert_eq!(uvs[0], uvs[2], "非斜体 prose 应按 Reading 直立脸");
        assert_eq!(uvs[1], uvs[3], "斜体 span 走 ReadingItalic 脸");
    }

    /// 选区编程 API（SPEC-message-chunking-followups）：全选取全文、
    /// 锚点保持只动光标、指针正反向选区语义正确。
    #[test]
    fn selection_programming_api_covers_document_range() {
        let mut md = Markdown::new("第一段。\n\n第二段内容。");
        let mut texts = TextBatch::new();
        let size = md.layout(Constraints::loose(Size::new(400.0, 900.0)), &mut texts);
        let area = Rect::from_xywh(0.0, 0.0, size.width, size.height);
        // 指针落在第二行「段」字中心（跨块拖选的目标块指针定位同源）。
        let row1 = &md.rows[1];
        let mid_x = row1.x0 + row1.starts[2] + row1.widths[2] * 0.5;
        let pos = Point::new(mid_x, row1.top + 2.0);
        // 全选 = 文档首→末，取文为全文渲染文本。
        md.select_all();
        assert_eq!(
            md.selected_text().as_deref(),
            Some(md.rendered_text().as_str())
        );
        // 正向：文档首→指针；再保持锚点推到末（跨块向下拖选源块语义）。
        md.clear_selection();
        md.select_start_to_pointer(area, pos);
        let anchor = md.selection_anchor();
        assert_eq!(anchor, Some((0, 0)), "锚点应为文档首");
        assert_eq!(md.selected_text().as_deref(), Some("第一段。\n第二"));
        md.select_anchor_to_end();
        assert_eq!(
            md.selection_anchor(),
            anchor,
            "select_anchor_to_end 不得动锚点"
        );
        assert_eq!(
            md.selected_text().as_deref(),
            Some(md.rendered_text().as_str())
        );
        // 反向：指针→文档末；再保持锚点收回头（跨块向上拖选源块语义）。
        md.clear_selection();
        md.select_pointer_to_end(area, pos);
        let anchor2 = md.selection_anchor();
        assert_eq!(anchor2, Some((1, 6)), "锚点应为指针所在字符");
        assert_eq!(md.selected_text().as_deref(), Some("段内容。"));
        md.select_anchor_to_start();
        assert_eq!(
            md.selection_anchor(),
            anchor2,
            "select_anchor_to_start 不得动锚点"
        );
        assert_eq!(md.selected_text().as_deref(), Some("第一段。\n第二"));
    }

    /// 未排版（rows 空）时选区编程 API 全部安全 no-op。
    #[test]
    fn selection_programming_api_is_safe_when_unlaid_out() {
        let mut md = Markdown::new("内容");
        md.select_all();
        assert!(md.selected_text().is_none(), "未排版不得产生坏选区");
        md.select_anchor_to_end();
        md.select_anchor_to_start();
        md.select_start_to_pointer(Rect::default(), Point::ZERO);
        md.select_pointer_to_end(Rect::default(), Point::ZERO);
        assert!(md.selection_anchor().is_none());
    }

    /// `clear_hover` 只清 hover 不动拖选；`end_drag` 收拖选并保留选区。
    #[test]
    fn clear_hover_and_end_drag_are_orthogonal() {
        let mut md = Markdown::new("第一段内容。\n\n第二段内容。");
        let mut texts = TextBatch::new();
        let size = md.layout(Constraints::loose(Size::new(400.0, 900.0)), &mut texts);
        let area = Rect::from_xywh(0.0, 0.0, size.width, size.height);
        let (p0, p1, p3) = {
            let row = &md.rows[0];
            (
                Point::new(row.x0 + row.starts[0] + 1.0, row.top + 2.0),
                Point::new(row.x0 + row.starts[3] + 1.0, row.top + 2.0),
                Point::new(row.x0 + row.starts[1] + 1.0, row.top + 2.0),
            )
        };
        let p2 = {
            let row = &md.rows[1];
            Point::new(row.x0 + row.starts[2] + 1.0, row.top + 2.0)
        };
        md.event(
            &Event::MouseInput {
                button: MouseButton::Left,
                pressed: true,
                position: p0,
            },
            area,
            &mut Vec::new(),
        );
        md.event(&Event::CursorMoved(p1), area, &mut Vec::new());
        let before = md.selected_text();
        assert!(before.is_some(), "前提：按下拖动已产生选区");
        md.clear_hover();
        assert!(md.hover_pos.get().is_none(), "clear_hover 清 hover 位置");
        assert!(md.dragging, "clear_hover 不得解拖");
        md.event(&Event::CursorMoved(p2), area, &mut Vec::new());
        let dragged = md.selected_text();
        assert_ne!(dragged, before, "仍拖动时指针移动应继续扩选");
        md.end_drag();
        assert!(!md.dragging, "end_drag 解拖");
        assert_eq!(md.selected_text(), dragged, "end_drag 保留选区");
        md.event(&Event::CursorMoved(p3), area, &mut Vec::new());
        assert_eq!(md.selected_text(), dragged, "解拖后移动不得继续改选区");
    }
}
