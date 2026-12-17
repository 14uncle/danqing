//! @author 十四叔
//! @date 2026/07/17

//! 文本渲染管线：图集纹理 + 实例化字形 quad。
//!
//! [`TextBatch`] 是 CPU 侧：持有字体与图集，负责按字排版并收集实例;
//! [`TextPipeline`] 是 GPU 侧：负责把图集脏区域上传纹理并绘制实例。

use std::ops::Range;

use crate::Color;
use crate::render::DrawTarget;
use crate::render::LinearRgba;
use crate::text::{AtlasError, FontFamily, FontSet, GlyphAtlasSet};

/// 无裁剪时使用的极大安全矩形 (像素坐标)。
const NO_CLIP_MIN: [f32; 2] = [-1_000_000.0; 2];
const NO_CLIP_MAX: [f32; 2] = [1_000_000.0; 2];

/// 逐字字形来源（SPEC-glyph-fallback-2026-12-16）：主族覆盖的字恒走主族
/// （不触发回退脸加载）；主族缺字时查系统回退脸，回退脸覆盖则用它，否则
/// 仍回主族（现状 `.notdef` 空白，行为不变）。measure 与 paint 共用这一处
/// 决策，保证宽度与绘制同源。
fn glyph_font(fonts: &FontSet, family: FontFamily, ch: char) -> &fontdue::Font {
    let primary = fonts.get(family);
    if primary.has_glyph(ch) {
        return primary.inner();
    }
    if let Some(fallback) = fonts.fallback() {
        if fallback.has_glyph(ch) {
            return fallback.inner();
        }
    }
    primary.inner()
}

/// 单个字形实例的 GPU 数据布局。
#[repr(C)]
#[derive(Debug, Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct GlyphInstance {
    /// 目标左上角像素坐标。
    dst_pos: [f32; 2],
    /// 目标像素尺寸。
    dst_size: [f32; 2],
    /// 图集 uv 左上角 (0..1)。
    uv_min: [f32; 2],
    /// 图集 uv 右下角 (0..1)。
    uv_max: [f32; 2],
    /// RGBA 颜色 (线性空间 —— 由 [`LinearRgba`] 保证, 见 `render/linear.rs`)。
    color: LinearRgba,
    /// 裁剪矩形左上角。
    clip_min: [f32; 2],
    /// 裁剪矩形右下角 (不含)。
    clip_max: [f32; 2],
    /// 所在图集页号（纹理数组层；SPEC-glyph-atlas-pages）。
    page: u32,
}

/// 文本收集器：字族字体集 + 图集 + 一帧内的字形实例。
///
/// 持久存在 (字体与图集跨帧复用); 每帧 [`Self::clear`] 清空实例列表。
pub struct TextBatch {
    fonts: FontSet,
    atlas: GlyphAtlasSet,
    instances: Vec<GlyphInstance>,
    /// 裁剪矩形栈;`None` 表示当前裁剪区为空 (完全裁剪)。
    clip_stack: Vec<Option<crate::Rect>>,
    /// 层边界: 与 RectBatch::push_layer 配套; 渲染按层分段交替,
    /// 本层的矩形先画 (可盖低层文本), 本层文本后画。
    layer_marks: Vec<usize>,
    /// 本帧实际推入实例的图标掩码 id (随 `clear()` 清空; 测试观测用)。
    icon_ids: Vec<u16>,
    /// DPI 缩放因子 (逻辑 → 物理像素; 1.0 = 100% 缩放)。
    ///
    /// 框架内部坐标统一为逻辑像素 (spec: docs/specs/hidpi-scale-factor.md):
    /// 文字按 `round(px×scale)` 物理字号栅格化以保住物理像素格锐度
    /// (memory/font-cjk-mono 的清晰字方案), 测量/行高返回逻辑值 (物理指标 ÷scale)。
    /// 实例 (落点/尺寸/裁剪) 全部是物理域, 与 text.wgsl 的 screen_size 同域。
    scale: f32,
    /// 本帧是否出现过图集容量不足（`AtlasError::Full`/`FullMask`）。
    /// 仅作诊断标记（`clear` 复位）；容量恢复由多页池的按页 LRU 驱逐承担
    /// （SPEC-glyph-atlas-pages-2026-12-17），不再整页重建。
    atlas_full: bool,
}

impl TextBatch {
    /// 新建：加载双字族字体集 (等宽 + 正文比例), 建默认图集。
    pub fn new() -> Self {
        Self {
            fonts: FontSet::load(),
            atlas: GlyphAtlasSet::new(),
            instances: Vec::new(),
            clip_stack: Vec::new(),
            layer_marks: Vec::new(),
            icon_ids: Vec::new(),
            scale: 1.0,
            atlas_full: false,
        }
    }

    /// 测试构造：自定义图集页边长与页上限（多页/驱逐单测用；不参与公开契约；
    /// 页上限钳到 `DEFAULT_MAX_PAGES`，与管线纹理数组层数常数一致）。
    #[doc(hidden)]
    pub fn with_atlas_limits(page_size: u32, max_pages: usize) -> Self {
        let mut batch = Self::new();
        batch.atlas =
            GlyphAtlasSet::with_limits(page_size, max_pages.min(GlyphAtlasSet::DEFAULT_MAX_PAGES));
        batch
    }

    /// 设置 DPI 缩放因子 (窗口创建时取 `Window::scale_factor`, `ScaleFactorChanged` 时更新)。
    ///
    /// 变化时清空字形缓存: 缓存键是物理像素字号, scale 一变全部失效,
    /// 留着只白占图集空间 (高分屏图集压力本就 ×s², 见 spec R1)。
    /// 非正数/非有限值拒绝: 平台层不该给出, 给了也不能炸排版。
    pub fn set_scale_factor(&mut self, scale: f32) {
        if !scale.is_finite() || scale <= 0.0 {
            log::warn!("拒绝非法缩放因子: {scale}");
            return;
        }
        if (self.scale - scale).abs() <= f32::EPSILON {
            return;
        }
        self.scale = scale;
        self.atlas.reset();
        self.atlas_full = false;
    }

    /// 当前缩放因子。
    pub fn scale_factor(&self) -> f32 {
        self.scale
    }

    /// 测试观测面: 图集已缓存字形数 (scale 变更清缓存的断言点;
    /// 也可供 R1 图集容量诊断用)。
    #[doc(hidden)]
    pub fn atlas_glyph_count(&self) -> usize {
        self.atlas.glyph_count()
    }

    /// 测试观测面: 本批字形实例的图集页号序列（多页映射断言用）。
    #[doc(hidden)]
    pub fn instance_pages(&self) -> Vec<u32> {
        self.instances.iter().map(|g| g.page).collect()
    }

    /// 逻辑字号 → 物理像素字号 (栅格化与行指标共用同一值, 保证内部自洽)。
    fn phys_px(&self, px: f32) -> f32 {
        (px * self.scale).round().max(1.0)
    }

    /// 压入一个裁剪矩形 (**逻辑像素**, 与组件坐标同域)。
    ///
    /// 内部 ×scale 转物理域存储 (字形实例是物理域, text.wgsl 同域剔除)。
    /// 后续 push 的字形会被裁剪到该矩形与所有祖先裁剪矩形的交集。
    /// 必须在子组件 paint 前调用，并在 paint 后调用 [`Self::pop_clip`]。
    pub fn push_clip(&mut self, rect: crate::Rect) {
        let rect = crate::Rect::from_xywh(
            rect.origin.x * self.scale,
            rect.origin.y * self.scale,
            rect.size.width * self.scale,
            rect.size.height * self.scale,
        );
        let next = match self.current_clip() {
            Some(parent) => parent.intersect(&rect),
            None => Some(rect),
        };
        self.clip_stack.push(next);
    }

    /// 弹出当前裁剪矩形，恢复上一层裁剪状态。
    pub fn pop_clip(&mut self) {
        self.clip_stack.pop();
    }

    /// 测试观测面: 每个字形实例的 (落点, 裁剪下界, 裁剪上界)。
    ///
    /// `#[doc(hidden)] pub` 而非 `cfg(test)`: 产品侧回归锁也要用
    /// (如 danqing-log 断言「侧栏直方图真的画出来了」—— 那是宽度折叠
    /// 判定失效时会静默消失的特征)。与 `TextInput::text_color` 同一处置。
    #[doc(hidden)]
    pub fn glyph_clips(&self) -> impl Iterator<Item = ([f32; 2], [f32; 2], [f32; 2])> + '_ {
        self.instances
            .iter()
            .map(|g| (g.dst_pos, g.clip_min, g.clip_max))
    }

    /// 测试观测面: 本帧实际推入实例的图标掩码 id（升序去重）。
    ///
    /// 与 [`Self::glyph_clips`] 同一处置（`#[doc(hidden)] pub`），供组件测试
    /// 锁定「画出的确实是哪一枚图标掩码」而不只是「画了 1 个实例」。
    /// 只统计真正入了实例的图标（被完全裁剪的不计），`clear()` 后清空。
    #[doc(hidden)]
    pub fn icon_mask_ids(&self) -> Vec<u16> {
        let mut ids = self.icon_ids.clone();
        ids.sort_unstable();
        ids.dedup();
        ids
    }

    fn current_clip(&self) -> Option<crate::Rect> {
        self.clip_stack.iter().rev().find_map(|r| *r)
    }

    /// 字体来源描述 (诊断用; 默认等宽脸)。
    pub fn font_source(&self) -> &str {
        self.fonts.get(FontFamily::Mono).source()
    }

    /// 字体来源描述 (诊断用; 指定字族)。
    pub fn font_source_in(&self, family: FontFamily) -> &str {
        self.fonts.get(family).source()
    }

    /// 字族自然行高 (无行距下限, **逻辑像素**)。
    fn natural_line_height(&self, family: FontFamily, px: f32) -> f32 {
        self.fonts.get(family).line_height(self.phys_px(px)) / self.scale
    }

    /// 字族自然 ascent(字体度量原值, **逻辑像素**)。
    fn natural_ascent(&self, family: FontFamily, px: f32) -> f32 {
        let phys = self.phys_px(px);
        self.fonts
            .get(family)
            .inner()
            .horizontal_line_metrics(phys)
            .map(|m| m.ascent)
            .unwrap_or(phys * 0.8)
            / self.scale
    }

    /// 指定字族的建议行高 (**逻辑像素**; `px` 为逻辑字号, 预期整数值 —— 主题字号档皆整数;
    /// 分数值在 s=1.0 下会经 phys_px 取整, 与引入前行为不等价)。
    ///
    /// [`FontFamily::Reading`] 带 1.6× 字号的行距下限 (`FontFamily::READING_LINE_HEIGHT_MUL`,
    /// CSS line-height 口径): 长文阅读的行间呼吸, 靠它而非字体自带度量。
    /// [`FontFamily::Mono`] 无下限, 取字体自然行高 (日志对齐行为不变)。
    pub fn line_height_in(&self, family: FontFamily, px: f32) -> f32 {
        let natural = self.natural_line_height(family, px);
        match family.line_height_min_mul() {
            Some(mul) => natural.max(px * mul),
            None => natural,
        }
    }

    /// 建议行高 (默认等宽字族; **逻辑像素**, 同 [`Self::line_height_in`])。
    pub fn line_height(&self, px: f32) -> f32 {
        self.line_height_in(FontFamily::Mono, px)
    }

    /// 指定字族下基线相对行盒顶的偏移 (**逻辑像素**; `px` 预期整数值, 同 [`Self::line_height_in`])。
    ///
    /// 行高被字族下限抬高时 (如 Reading 的 1.6×), 多余行距对半分到基线上下
    /// (CSS half-leading 口径) —— 文字落行盒中带, 不贴顶。
    pub fn ascent_in(&self, family: FontFamily, px: f32) -> f32 {
        let natural = self.natural_ascent(family, px);
        let leading = self.line_height_in(family, px) - self.natural_line_height(family, px);
        natural + leading / 2.0
    }

    /// 指定逻辑字号下的 ascent(默认等宽字族; **逻辑像素**; `px` 预期整数值, 同 [`Self::line_height`])。
    pub fn ascent(&self, px: f32) -> f32 {
        self.ascent_in(FontFamily::Mono, px)
    }

    /// 单行文本在高度 `box_h` 的盒子里**垂直居中**时, 基线相对盒子顶的偏移
    /// (**逻辑像素**, 不含盒子自身的 y)。
    ///
    /// 即 `(box_h - line_height(px)) / 2 + ascent(px)` —— 全家 3 仓 7 处手抄过同一式
    /// (2026-10-10 下沉, 复盘 S6); 逐处迁移后像素级等价。
    ///
    /// 返回**偏移**而非绝对坐标: 调用方自己加 `y`(`plainsight`/`dropshelf` 原本就取偏移,
    /// `log::analysis_panel::vcenter_base` 原本返回绝对基线, 迁移时补 `y +`)。
    pub fn vcenter_baseline(&self, box_h: f32, px: f32) -> f32 {
        (box_h - self.line_height(px)) / 2.0 + self.ascent(px)
    }

    /// 标题类文字的基线偏移: `box_h / 2 + ascent(px) / 2`。
    ///
    /// [`TitleBar`](crate::widget::TitleBar) 的标题一直用这一式 (基线抬到
    /// 盒子中线, 不考虑 descent); 与标题同级的文字 (嵌进标题栏的页签条) 必须
    /// 共用, 否则两处各写一套口径, 页签比标题高半个 descent (2026-12-04 围炉
    /// 实机)。与 [`Self::vcenter_baseline`] 并排放 —— 两种居中口径摆在一起,
    /// 抄错时才看得见。
    pub fn title_baseline(&self, box_h: f32, px: f32) -> f32 {
        self.title_baseline_in(FontFamily::Mono, box_h, px)
    }

    /// 标题文字基线(垂直居中口径, 指定字族; 同 [`Self::title_baseline`])。
    pub fn title_baseline_in(&self, family: FontFamily, box_h: f32, px: f32) -> f32 {
        box_h / 2.0 + self.ascent_in(family, px) / 2.0
    }

    /// 指定逻辑字号下的 descent(基线到行底的距离, **逻辑像素**; `px` 预期整数值, 同 [`Self::line_height`])。
    pub fn descent(&self, px: f32) -> f32 {
        self.descent_in(FontFamily::Mono, px)
    }

    /// 指定字族下的 descent(同 [`Self::descent`])。
    pub fn descent_in(&self, family: FontFamily, px: f32) -> f32 {
        let phys = self.phys_px(px);
        self.fonts
            .get(family)
            .inner()
            .horizontal_line_metrics(phys)
            .map(|m| m.descent.abs())
            .unwrap_or(phys * 0.2)
            / self.scale
    }

    /// 测量单行文本宽度 (指定字族; **逻辑像素**; 逐字前进宽度之和 ÷scale; 顺带预热图集缓存)。
    pub fn measure_in(&mut self, family: FontFamily, text: &str, px: u16) -> f32 {
        let phys = self.phys_px(f32::from(px)) as u16;
        let mut width = 0.0;
        for ch in text.chars() {
            match self
                .atlas
                .get_or_rasterize(family, glyph_font(&self.fonts, family, ch), ch, phys)
            {
                Ok(info) => width += info.advance,
                Err(err) => {
                    self.note_atlas_full(&err);
                    log::warn!("测量时栅格化失败，按 0 宽计：{err}");
                }
            }
        }
        width / self.scale
    }

    /// 测量单行文本宽度 (默认等宽字族; **逻辑像素**, 同 [`Self::measure_in`])。
    pub fn measure(&mut self, text: &str, px: u16) -> f32 {
        self.measure_in(FontFamily::Mono, text, px)
    }

    /// 按字排版一段单行文本 (指定字族)：从 (x, baseline) 起逐字放置 (**逻辑像素**坐标)。
    ///
    /// 内部 ×scale 转物理域: 按 `round(px×scale)` 物理字号栅格化、
    /// 落点吸附物理像素格。排版失败的字形 (如图集已满) 记录日志并跳过，不中断整行。
    pub fn push_text_in(
        &mut self,
        family: FontFamily,
        text: &str,
        x: f32,
        baseline: f32,
        px: u16,
        color: Color,
    ) {
        let phys = self.phys_px(f32::from(px)) as u16;
        let mut pen_x = x * self.scale;
        let baseline = baseline * self.scale;
        let atlas_size = self.atlas.page_size() as f32;
        for ch in text.chars() {
            let info = match self.atlas.get_or_rasterize(
                family,
                glyph_font(&self.fonts, family, ch),
                ch,
                phys,
            ) {
                Ok(info) => info,
                Err(err) => {
                    self.note_atlas_full(&err);
                    // err 必须带上: 图集已满 (AtlasError::Full) 与 fontdue 栅格化失败
                    // 在日志里靠它区分, 与 measure 路径对称 (R1 预警线, 2026-09-22 评审)。
                    log::warn!("字形栅格化失败，跳过：{ch:?} ({phys}px 物理)：{err}");
                    continue;
                }
            };
            if info.width > 0 {
                // 字形落点吸附整数像素: dst 矩形与物理像素格对齐后, 线性采样
                // 退化为逐纹素取值 —— 分数位置会让每个字形向邻像素渗色,
                // 小字号正文整片发灰发虚 (与竞品 ClearType 观感的差距主因)。
                // pen_x 仍按真实 advance 累加, 只吸附落点, 行间/词间距离不变。
                let gx = (pen_x + info.bearing_x as f32).round();
                let gy = (baseline - info.bearing_y as f32).round();
                let glyph_rect =
                    crate::Rect::from_xywh(gx, gy, info.width as f32, info.height as f32);
                let (clip_min, clip_max) = match self.current_clip() {
                    Some(clip) => match clip.intersect(&glyph_rect) {
                        Some(intersection) => (
                            [intersection.origin.x, intersection.origin.y],
                            [
                                intersection.origin.x + intersection.size.width,
                                intersection.origin.y + intersection.size.height,
                            ],
                        ),
                        None => {
                            pen_x += info.advance;
                            continue;
                        }
                    },
                    None => (NO_CLIP_MIN, NO_CLIP_MAX),
                };
                self.instances.push(GlyphInstance {
                    dst_pos: [gx, gy],
                    dst_size: [info.width as f32, info.height as f32],
                    uv_min: [
                        info.uv_min.0 as f32 / atlas_size,
                        info.uv_min.1 as f32 / atlas_size,
                    ],
                    uv_max: [
                        info.uv_max.0 as f32 / atlas_size,
                        info.uv_max.1 as f32 / atlas_size,
                    ],
                    // sRGB → linear: 字形覆盖率是 alpha, 颜色分量同样会被再编码。
                    color: LinearRgba::from(color),
                    clip_min,
                    clip_max,
                    page: info.page as u32,
                });
            }
            pen_x += info.advance;
        }
    }

    /// 按字排版一段单行文本 (默认等宽字族; **逻辑像素**坐标, 同 [`Self::push_text_in`])。
    pub fn push_text(&mut self, text: &str, x: f32, baseline: f32, px: u16, color: Color) {
        self.push_text_in(FontFamily::Mono, text, x, baseline, px, color)
    }

    /// 按逻辑矩形绘制一个图标掩码（IconPark A8）。
    ///
    /// `src` 是 `src_px × src_px` 的 alpha 掩码；内部缩放到物理像素后入图集，
    /// 以实例色 tint。落点吸附物理像素格，避免线性采样发虚。
    pub fn push_icon(&mut self, id: u16, src: &[u8], src_px: u32, rect: crate::Rect, color: Color) {
        let phys = (rect.size.width.min(rect.size.height) * self.scale)
            .round()
            .max(0.0) as u32;
        if phys == 0 {
            return;
        }

        // 先查图集缓存：命中时不再缩放 64px 掩码（每帧每图标的热路径）。
        let info = if let Some(info) = self.atlas.get_mask(id, phys as u16) {
            info
        } else {
            let resized = crate::text::resize_alpha(src, src_px, src_px, phys, phys);
            match self
                .atlas
                .get_or_insert_mask(id, phys as u16, phys, phys, &resized)
            {
                Ok(info) => info,
                Err(err) => {
                    self.note_atlas_full(&err);
                    log::warn!("图标掩码入图集失败，跳过：id={id} ({phys}px)：{err}");
                    return;
                }
            }
        };

        let atlas_size = self.atlas.page_size() as f32;
        let gx = (rect.origin.x * self.scale).round();
        let gy = (rect.origin.y * self.scale).round();
        let glyph_rect = crate::Rect::from_xywh(gx, gy, phys as f32, phys as f32);
        let (clip_min, clip_max) = match self.current_clip() {
            Some(clip) => match clip.intersect(&glyph_rect) {
                Some(intersection) => (
                    [intersection.origin.x, intersection.origin.y],
                    [
                        intersection.origin.x + intersection.size.width,
                        intersection.origin.y + intersection.size.height,
                    ],
                ),
                None => return,
            },
            None => (NO_CLIP_MIN, NO_CLIP_MAX),
        };

        self.instances.push(GlyphInstance {
            dst_pos: [gx, gy],
            dst_size: [phys as f32, phys as f32],
            uv_min: [
                info.uv_min.0 as f32 / atlas_size,
                info.uv_min.1 as f32 / atlas_size,
            ],
            uv_max: [
                info.uv_max.0 as f32 / atlas_size,
                info.uv_max.1 as f32 / atlas_size,
            ],
            color: LinearRgba::from(color),
            clip_min,
            clip_max,
            page: info.page as u32,
        });
        self.icon_ids.push(id);
    }

    /// 图集容量不足时记诊断溢出标记（不是重建触发；多页池下一帧按页 LRU 回收）。
    fn note_atlas_full(&mut self, err: &AtlasError) {
        if matches!(err, AtlasError::Full { .. } | AtlasError::FullMask { .. }) {
            self.atlas_full = true;
        }
    }

    /// 清空本帧实例与层标记 (字体与多页图集保留)。
    ///
    /// 帧边界只推进图集帧号并复位溢出标记：多页图集已接管容量（新页/按页
    /// LRU 驱逐），不再整页重建（SPEC-glyph-atlas-pages-2026-12-17）。
    pub fn clear(&mut self) {
        self.atlas.next_frame();
        self.atlas_full = false;
        self.instances.clear();
        self.layer_marks.clear();
        self.icon_ids.clear();
    }

    /// 开新层：之后 push 的文本属于新层 (与 RectBatch::push_layer 配对调用)。
    pub fn push_layer(&mut self) {
        self.layer_marks.push(self.instances.len());
    }

    /// 逐层实例区间 (恒 ≥1 段; 未 push_layer 时为单层全量)。
    pub fn layer_spans(&self) -> Vec<Range<usize>> {
        let mut spans = Vec::with_capacity(self.layer_marks.len() + 1);
        let mut start = 0;
        for &mark in &self.layer_marks {
            spans.push(start..mark);
            start = mark;
        }
        spans.push(start..self.instances.len());
        spans
    }

    /// 实例数量。
    pub fn len(&self) -> usize {
        self.instances.len()
    }

    /// 是否为空。
    pub fn is_empty(&self) -> bool {
        self.instances.is_empty()
    }

    /// 测试用：读取所有字形实例的颜色 —— **GPU 实际收到的分量, 已是线性空间**
    /// (不参与公开 API 契约)。
    ///
    /// 与 `RectBatch::instance_colors` 同一约定: 想与主题 token 比对,
    /// 必须先把 token 解码 (`LinearRgba::from`)。
    #[doc(hidden)]
    pub fn instance_colors(&self) -> Vec<LinearRgba> {
        self.instances.iter().map(|i| i.color).collect()
    }

    /// 测试用：读取所有字形实例的**目标矩形** (`dst_pos` + `dst_size`) ——
    /// 即 GPU 实际收到的落点与尺寸 (不参与公开 API 契约)。
    ///
    /// 与 `RectBatch::instance_rects` 同一约定、同一形状 —— 两边对称。
    ///
    /// **为什么需要它**: `measure` 给的是**前进宽度之和 (advance)**, 而眼睛看的是
    /// **字形实际着墨的范围 (ink)**。两者不相等 —— 字形有左右侧边距, 而且
    /// `push_text` 是按 `round(pen_x + bearing_x)` 落点、按 `info.width` 定宽的。
    /// 于是「按 advance 居中」在屏上**不等于**「看着居中」。
    /// 2026-09-15 的实例: 一个不在内嵌字体子集里的字符 (`✕` U+2715, 0×0 空字形)
    /// 照样占着 6px 的 advance, 把整串文本顶偏 —— 那时没有任何一把尺能量到它,
    /// 只能靠人眼在手写的基准里比。有了这个访问器, 「画出来居中不居中」
    /// 才第一次成为**可断言**的事。
    #[doc(hidden)]
    pub fn instance_rects(&self) -> Vec<crate::Rect> {
        self.instances
            .iter()
            .map(|i| {
                crate::Rect::from_xywh(i.dst_pos[0], i.dst_pos[1], i.dst_size[0], i.dst_size[1])
            })
            .collect()
    }

    /// 测试用：读取所有字形实例的**图集 UV 矩形** (`uv_min`/`uv_max`) ——
    /// 图集键是 (字族, 字符, 物理字号)，同键必同 UV、异键必异 UV。
    ///
    /// **为什么需要它**: 等宽配对下 Bold 与 SemiBold 的 advance 逐值相同、
    /// 位图尺寸常被 AA 边距抹平，「画的是不是 Bold 脸」度量不出来。借 UV 把
    /// 字面身份变成可断言的事：同批 push 参考字形（显式指定族）对照即可
    /// （SPEC-mono-bold，2026-12-15；同 `instance_rects` 的「可断言」先例）。
    /// (不参与公开 API 契约)。
    #[doc(hidden)]
    pub fn instance_uv_rects(&self) -> Vec<((f32, f32), (f32, f32))> {
        self.instances
            .iter()
            .map(|i| ((i.uv_min[0], i.uv_min[1]), (i.uv_max[0], i.uv_max[1])))
            .collect()
    }
}

impl Default for TextBatch {
    fn default() -> Self {
        Self::new()
    }
}

/// 把图集脏矩形 `(min_x, min_y, max_x, max_y)` 按行拷贝为紧凑缓冲（纯逻辑，便于单测）。
fn extract_dirty_rect(
    pixels: &[u8],
    page_size: u32,
    (min_x, min_y, max_x, max_y): (u32, u32, u32, u32),
) -> Vec<u8> {
    let width = max_x - min_x;
    let height = max_y - min_y;
    let mut data = Vec::with_capacity((width * height) as usize);
    for row in min_y..max_y {
        let start = (row * page_size + min_x) as usize;
        data.extend_from_slice(&pixels[start..start + width as usize]);
    }
    data
}

/// 文本渲染管线：图集纹理 + 实例缓冲 + 采样渲染。
pub struct TextPipeline {
    pipeline: wgpu::RenderPipeline,
    uniform_buf: wgpu::Buffer,
    uniform_bind: wgpu::BindGroup,
    atlas_tex: wgpu::Texture,
    atlas_bind: wgpu::BindGroup,
    instance_buf: wgpu::Buffer,
    capacity: usize,
    /// 纹理数组层数上限（与建纹理时的 max_pages 一致；越页上传会被截断保护）。
    max_pages: usize,
}

impl TextPipeline {
    const INITIAL_CAPACITY: usize = 512;

    /// 创建管线，图集纹理按 atlas_size × atlas_size × `DEFAULT_MAX_PAGES` 纹理数组建
    /// (u8 alpha → R8Unorm；SPEC-glyph-atlas-pages；层数与 `GlyphAtlasSet` 页上限
    /// 同源常数，构造上消除错配）。
    pub fn new(device: &wgpu::Device, target_format: wgpu::TextureFormat, atlas_size: u32) -> Self {
        let max_pages = GlyphAtlasSet::DEFAULT_MAX_PAGES as u32;
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("text shader"),
            source: wgpu::ShaderSource::Wgsl(include_str!("text.wgsl").into()),
        });

        // group(0): 屏幕尺寸 uniform
        let uniform_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("text uniforms"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::VERTEX,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            }],
        });
        let uniform_buf = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("text uniform buffer"),
            size: 16,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let uniform_bind = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("text uniform bind group"),
            layout: &uniform_layout,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: uniform_buf.as_entire_binding(),
            }],
        });

        // group(1): 图集纹理 + 采样器
        let atlas_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("text atlas layout"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2Array,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
            ],
        });
        let atlas_tex = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("glyph atlas pages"),
            size: wgpu::Extent3d {
                width: atlas_size,
                height: atlas_size,
                depth_or_array_layers: max_pages.max(1),
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::R8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        let atlas_view = atlas_tex.create_view(&wgpu::TextureViewDescriptor {
            dimension: Some(wgpu::TextureViewDimension::D2Array),
            ..Default::default()
        });
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("atlas sampler"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        let atlas_bind = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("text atlas bind group"),
            layout: &atlas_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&atlas_view),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::Sampler(&sampler),
                },
            ],
        });

        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("text pipeline layout"),
            bind_group_layouts: &[Some(&uniform_layout), Some(&atlas_layout)],
            immediate_size: 0,
        });
        let instance_layout = wgpu::VertexBufferLayout {
            array_stride: size_of::<GlyphInstance>() as u64,
            step_mode: wgpu::VertexStepMode::Instance,
            attributes: &wgpu::vertex_attr_array![
                0 => Float32x2, // dst_pos
                1 => Float32x2, // dst_size
                2 => Float32x2, // uv_min
                3 => Float32x2, // uv_max
                4 => Float32x4, // color
                5 => Float32x2, // clip_min
                6 => Float32x2, // clip_max
                7 => Uint32,    // page
            ],
        };
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("text pipeline"),
            layout: Some(&pipeline_layout),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vs_main"),
                compilation_options: wgpu::PipelineCompilationOptions::default(),
                buffers: &[Some(instance_layout)],
            },
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("fs_main"),
                compilation_options: wgpu::PipelineCompilationOptions::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format: target_format,
                    blend: Some(wgpu::BlendState::ALPHA_BLENDING),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            primitive: wgpu::PrimitiveState {
                topology: wgpu::PrimitiveTopology::TriangleList,
                ..Default::default()
            },
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            multiview_mask: None,
            cache: None,
        });

        let instance_buf = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("glyph instance buffer"),
            size: (Self::INITIAL_CAPACITY * size_of::<GlyphInstance>()) as u64,
            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });

        Self {
            pipeline,
            uniform_buf,
            uniform_bind,
            atlas_tex,
            atlas_bind,
            instance_buf,
            capacity: Self::INITIAL_CAPACITY,
            max_pages: max_pages.max(1) as usize,
        }
    }

    /// 把各页图集脏区域上传 GPU（增量；每页一纹理数组层；不超过纹理层数）。
    fn sync_atlas(&mut self, queue: &wgpu::Queue, batch: &mut TextBatch) {
        let page_size = batch.atlas.page_size();
        debug_assert!(
            batch.atlas.page_count() <= self.max_pages,
            "TextBatch 页数 {} 超过管道纹理层数 {}",
            batch.atlas.page_count(),
            self.max_pages
        );
        for page in 0..batch.atlas.page_count().min(self.max_pages) {
            let Some(rect) = batch.atlas.take_dirty(page) else {
                continue;
            };
            let Some(pixels) = batch.atlas.page_pixels(page) else {
                continue;
            };
            let data = extract_dirty_rect(pixels, page_size, rect);
            let (min_x, min_y, max_x, max_y) = rect;
            let width = max_x - min_x;
            let height = max_y - min_y;
            queue.write_texture(
                wgpu::TexelCopyTextureInfo {
                    texture: &self.atlas_tex,
                    mip_level: 0,
                    origin: wgpu::Origin3d {
                        x: min_x,
                        y: min_y,
                        z: page as u32,
                    },
                    aspect: wgpu::TextureAspect::All,
                },
                &data,
                wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(width),
                    rows_per_image: Some(height),
                },
                wgpu::Extent3d {
                    width,
                    height,
                    depth_or_array_layers: 1,
                },
            );
        }
    }

    fn ensure_capacity(&mut self, device: &wgpu::Device, needed: usize) {
        if needed <= self.capacity {
            return;
        }
        let new_capacity = needed.next_power_of_two();
        self.instance_buf = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("glyph instance buffer"),
            size: (new_capacity * size_of::<GlyphInstance>()) as u64,
            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        self.capacity = new_capacity;
    }

    /// 上传图集脏区 + 整批字形实例 + 屏幕 uniform (每帧一次, 须在 [`Self::draw_span`] 之前)。
    ///
    /// 与 RectPipeline::upload 同理: wgpu 的 write_buffer 统一在 submit 的全部
    /// pass 之前执行, 分层渲染必须整批一次上传、各层只按区间绘制。
    pub fn upload(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        batch: &mut TextBatch,
        target: &DrawTarget,
    ) {
        self.sync_atlas(queue, batch);
        let data = [target.width, target.height, 0.0, 0.0];
        queue.write_buffer(&self.uniform_buf, 0, bytemuck::cast_slice(&data));
        self.ensure_capacity(device, batch.instances.len());
        if !batch.instances.is_empty() {
            queue.write_buffer(
                &self.instance_buf,
                0,
                bytemuck::cast_slice(&batch.instances),
            );
        }
    }

    /// 在已有内容的画面上叠加绘制批次中的一个字形区间 (LoadOp::Load, 不清屏),
    /// 须先调用 [`Self::upload`]。空区间直接跳过, 不开 pass。
    pub fn draw_span(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        target: &DrawTarget,
        span: Range<usize>,
    ) {
        if span.is_empty() {
            return;
        }
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("text pass"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: target.view,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Load,
                    store: wgpu::StoreOp::Store,
                },
                depth_slice: None,
            })],
            depth_stencil_attachment: None,
            timestamp_writes: None,
            occlusion_query_set: None,
            multiview_mask: None,
        });
        pass.set_pipeline(&self.pipeline);
        pass.set_bind_group(0, &self.uniform_bind, &[]);
        pass.set_bind_group(1, &self.atlas_bind, &[]);
        pass.set_vertex_buffer(0, self.instance_buf.slice(..));
        // 实例顶点属性按 first_instance 偏移取值: 以区间端点为实例范围。
        pass.draw(0..6, span.start as u32..span.end as u32);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Rect;

    #[test]
    fn glyph_layout_is_unchanged_by_linear_color() {
        // 与 rect 侧同一条守卫: 换了颜色类型后, 实例尺寸与字段偏移必须逐字节不变,
        // 否则顶点属性偏移错位、文字会花。
        assert_eq!(
            size_of::<LinearRgba>(),
            size_of::<[f32; 4]>(),
            "线性色必须与 [f32; 4] 同尺寸"
        );
        // dst_pos(8)+dst_size(8)+uv_min(8)+uv_max(8)+color(16)+clip_min(8)+clip_max(8)+page(4)
        assert_eq!(size_of::<GlyphInstance>(), 68, "实例总布局（含页号）不得变");
        assert_eq!(std::mem::offset_of!(GlyphInstance, dst_pos), 0);
        assert_eq!(std::mem::offset_of!(GlyphInstance, dst_size), 8);
        assert_eq!(std::mem::offset_of!(GlyphInstance, uv_min), 16);
        assert_eq!(std::mem::offset_of!(GlyphInstance, uv_max), 24);
        assert_eq!(std::mem::offset_of!(GlyphInstance, color), 32);
        assert_eq!(std::mem::offset_of!(GlyphInstance, clip_min), 48);
        assert_eq!(std::mem::offset_of!(GlyphInstance, clip_max), 56);
        assert_eq!(std::mem::offset_of!(GlyphInstance, page), 64);
    }

    /// 脏矩形按行紧凑提取（`sync_atlas` 的行拷贝算术纯逻辑锁）。
    #[test]
    fn dirty_rect_rows_are_compacted() {
        let mut pixels = vec![0u8; 4 * 4];
        for y in 0..4u32 {
            for x in 0..4u32 {
                pixels[(y * 4 + x) as usize] = (y * 10 + x) as u8;
            }
        }
        // 取 (1,1)..(3,3) 两行两列。
        let got = extract_dirty_rect(&pixels, 4, (1, 1, 3, 3));
        assert_eq!(got, vec![11, 12, 21, 22]);
    }

    #[test]
    fn push_text_decodes_color_to_linear() {
        let mut batch = TextBatch::new();
        batch.push_text("A", 0.0, 20.0, 16, Color::rgb(0.5, 0.5, 0.5));
        assert_eq!(batch.len(), 1, "先确认字形实例确实产生了");
        let c = batch.instance_colors()[0];
        assert!((c.r - 0.21404).abs() < 1e-4, "r 实得 {} (未解码?)", c.r);
        assert_eq!(c.a, 1.0, "alpha 不参与色彩空间转换");
    }

    // ---- 字族（FontFamily: 等宽 / 正文比例）----

    #[test]
    fn mono_family_matches_legacy_api_verbatim() {
        // 旧 API = Mono 薄包装, 必须逐值不变（日志产品零回退）。
        let mut batch = TextBatch::new();
        assert_eq!(
            batch.measure("你好Ab", 15),
            batch.measure_in(FontFamily::Mono, "你好Ab", 15)
        );
        assert_eq!(
            batch.line_height(15.0),
            batch.line_height_in(FontFamily::Mono, 15.0)
        );
        assert_eq!(batch.ascent(15.0), batch.ascent_in(FontFamily::Mono, 15.0));

        let mut legacy = TextBatch::new();
        legacy.push_text("你A", 1.0, 20.0, 15, Color::BLACK);
        let mut explicit = TextBatch::new();
        explicit.push_text_in(FontFamily::Mono, "你A", 1.0, 20.0, 15, Color::BLACK);
        assert_eq!(legacy.instance_rects(), explicit.instance_rects());
    }

    #[test]
    fn reading_line_height_floors_at_1_6x() {
        let batch = TextBatch::new();
        for px in [12.0_f32, 16.0, 20.0] {
            assert!(
                batch.line_height_in(FontFamily::Reading, px) >= px * 1.55,
                "阅读行高 {}@{px}px 必须 ≥1.55×字号",
                batch.line_height_in(FontFamily::Reading, px)
            );
        }
    }

    #[test]
    fn reading_ascent_splits_extra_leading_half() {
        // 行高被 1.6× 下限抬高时, 多余行距对半分到基线上下（CSS line-height 口径）。
        let batch = TextBatch::new();
        let px = 16.0;
        let lh = batch.line_height_in(FontFamily::Reading, px);
        let natural = batch.natural_line_height(FontFamily::Reading, px);
        let extra = lh - natural;
        assert!(extra > 0.0, "16px 应触发 1.6× 下限, 才测得到半行距");
        let expected = batch.natural_ascent(FontFamily::Reading, px) + extra / 2.0;
        assert!(
            (batch.ascent_in(FontFamily::Reading, px) - expected).abs() < 0.01,
            "半行距应对分到基线上下"
        );
    }

    #[test]
    fn push_text_in_reading_uses_proportional_face() {
        let mut mono = TextBatch::new();
        mono.push_text_in(FontFamily::Mono, "W", 0.0, 20.0, 16, Color::BLACK);
        let mut reading = TextBatch::new();
        reading.push_text_in(FontFamily::Reading, "W", 0.0, 20.0, 16, Color::BLACK);
        let mw = mono.instance_rects()[0].size.width;
        let rw = reading.instance_rects()[0].size.width;
        assert!(
            (mw - rw).abs() > 0.5,
            "同字两族字形宽应不同: mono {mw} vs reading {rw}"
        );
    }

    fn test_mask() -> Vec<u8> {
        let mut mask = vec![0u8; 64 * 64];
        for y in 16..48 {
            for x in 16..48 {
                mask[y * 64 + x] = 255;
            }
        }
        mask
    }

    #[test]
    fn push_icon_emits_physical_instance_and_linear_tint() {
        let mut batch = TextBatch::new();
        let mask = test_mask();
        batch.push_icon(
            7,
            &mask,
            64,
            Rect::from_xywh(10.0, 20.0, 16.0, 16.0),
            Color::rgb(0.5, 0.5, 0.5),
        );
        assert_eq!(batch.len(), 1);
        let inst = &batch.instances[0];
        assert_eq!(inst.dst_pos, [10.0, 20.0]);
        assert_eq!(inst.dst_size, [16.0, 16.0]);
        assert!(inst.uv_min[0] > 0.0 && inst.uv_max[0] <= 1.0);
        assert!(
            (inst.color.r - 0.21404).abs() < 1e-4,
            "图标颜色应解码到线性空间, 实得 {}",
            inst.color.r
        );
    }

    #[test]
    fn push_icon_scales_with_dpi() {
        let mut batch = TextBatch::new();
        batch.set_scale_factor(2.0);
        let mask = test_mask();
        batch.push_icon(
            7,
            &mask,
            64,
            Rect::from_xywh(10.0, 20.0, 16.0, 16.0),
            Color::BLACK,
        );
        let inst = &batch.instances[0];
        assert_eq!(inst.dst_pos, [20.0, 40.0]);
        assert_eq!(inst.dst_size, [32.0, 32.0]);
    }

    #[test]
    fn push_icon_caches_mask_by_id_and_px() {
        let mut batch = TextBatch::new();
        let mask = test_mask();
        let rect = Rect::from_xywh(0.0, 0.0, 16.0, 16.0);
        batch.push_icon(7, &mask, 64, rect, Color::BLACK);
        batch.push_icon(7, &mask, 64, rect, Color::BLACK);
        assert_eq!(batch.len(), 2, "两次调用应各产出一个实例");
        assert_eq!(batch.atlas.mask_count(), 1, "同 id+px 只占一次图集");
    }

    #[test]
    fn push_icon_zero_size_is_noop() {
        let mut batch = TextBatch::new();
        let mask = test_mask();
        batch.push_icon(
            7,
            &mask,
            64,
            Rect::from_xywh(0.0, 0.0, 0.0, 0.0),
            Color::BLACK,
        );
        assert!(batch.is_empty());
    }

    #[test]
    fn icon_mask_ids_are_frame_scoped_and_exclude_clipped_icons() {
        let mut batch = TextBatch::new();
        let mask = test_mask();
        let rect = Rect::from_xywh(0.0, 0.0, 16.0, 16.0);
        batch.push_icon(7, &mask, 64, rect, Color::BLACK);
        assert_eq!(batch.icon_mask_ids(), vec![7]);
        batch.clear();
        assert!(
            batch.icon_mask_ids().is_empty(),
            "clear 后上一帧图标 id 不得残留（图集缓存仍在）"
        );
        batch.push_icon(8, &mask, 64, rect, Color::BLACK);
        batch.push_clip(Rect::from_xywh(100.0, 100.0, 10.0, 10.0));
        batch.push_icon(9, &mask, 64, rect, Color::BLACK);
        assert_eq!(
            batch.icon_mask_ids(),
            vec![8],
            "完全被裁剪的图标不得计入本帧图标 id"
        );
    }

    #[test]
    fn push_icon_respects_layers() {
        let mut batch = TextBatch::new();
        let mask = test_mask();
        let rect = Rect::from_xywh(0.0, 0.0, 16.0, 16.0);
        batch.push_icon(7, &mask, 64, rect, Color::BLACK);
        let first = batch.len();
        batch.push_layer();
        batch.push_icon(8, &mask, 64, rect, Color::BLACK);
        assert_eq!(batch.layer_spans(), vec![0..first, first..batch.len()]);
    }

    #[test]
    fn vcenter_baseline_centers_the_glyph_line_in_the_box() {
        // 语义锁 (不是把公式再抄一遍): 「垂直居中」= 字形行盒的顶底中点落在盒中点。
        // 顶 = baseline − ascent; 底 = 顶 + line_height。
        let b = TextBatch::new();
        for (box_h, px) in [
            (30.0f32, 14.0f32),
            (28.0, 12.0),
            (100.0, 33.0), // 分数行高/字号一例
        ] {
            let top = b.vcenter_baseline(box_h, px) - b.ascent(px);
            let bottom = top + b.line_height(px);
            let center = (top + bottom) / 2.0;
            assert!(
                (center - box_h / 2.0).abs() < 1e-3,
                "box_h={box_h} px={px}: 行盒中点 {center} 未落在盒中点 {}",
                box_h / 2.0
            );
        }
    }

    #[test]
    fn vcenter_baseline_grows_with_box_height() {
        let b = TextBatch::new();
        assert!(b.vcenter_baseline(40.0, 14.0) > b.vcenter_baseline(20.0, 14.0));
    }

    #[test]
    fn clip_stack_skips_fully_clipped_glyphs() {
        let mut batch = TextBatch::new();
        batch.push_clip(Rect::from_xywh(0.0, 0.0, 10.0, 10.0));
        // 文本在 (20,0) 开始，完全在裁剪区外
        batch.push_text("A", 20.0, 20.0, 16, Color::BLACK);
        assert_eq!(batch.len(), 0);
    }

    #[test]
    fn clip_stack_keeps_visible_glyphs() {
        let mut batch = TextBatch::new();
        batch.push_clip(Rect::from_xywh(0.0, 0.0, 100.0, 100.0));
        batch.push_text("A", 0.0, 20.0, 16, Color::BLACK);
        assert!(!batch.is_empty());
    }

    #[test]
    fn layer_spans_and_clear_resets() {
        let mut batch = TextBatch::new();
        batch.push_text("A", 0.0, 20.0, 16, Color::BLACK);
        let n1 = batch.len();
        batch.push_layer();
        batch.push_text("B", 0.0, 20.0, 16, Color::BLACK);
        let n2 = batch.len();
        assert_eq!(batch.layer_spans(), vec![0..n1, n1..n2], "两层分段");
        batch.clear();
        assert_eq!(batch.layer_spans(), vec![0..0], "clear 后回归单层空段");
    }

    #[test]
    fn nested_clip_intersects_for_text() {
        let mut batch = TextBatch::new();
        batch.push_clip(Rect::from_xywh(0.0, 0.0, 100.0, 100.0));
        batch.push_clip(Rect::from_xywh(50.0, 0.0, 100.0, 100.0));
        batch.push_text("A", 0.0, 20.0, 16, Color::BLACK);
        assert_eq!(batch.len(), 0);
        batch.pop_clip();
        batch.pop_clip();
        batch.push_text("A", 0.0, 20.0, 16, Color::BLACK);
        assert!(!batch.is_empty());
    }

    #[test]
    fn descent_returns_loaded_font_descent() {
        // TextBatch::new() 用 Font::load()，总带真实 metrics；descent 应返回加载字体的
        // descent（px*0.2 只是无 metrics 时的防御回退，正常字体走不到）。
        // 旧版断言硬编码 0.2*px=3.2，仅因 Noto 的 descent 恰为 3.2 而通过；换 mono 后
        // 露馅(4.56)——改成与加载字体的真实 descent 比对，不再绑定字体巧合值。
        let batch = TextBatch::new();
        let d = batch.descent(16.0);
        let expected = batch
            .fonts
            .get(FontFamily::Mono)
            .inner()
            .horizontal_line_metrics(16.0)
            .unwrap()
            .descent
            .abs();
        assert!(
            (d - expected).abs() < 0.01,
            "descent 应为加载字体的 descent {expected}, 实际 {d}"
        );
    }

    /// 族化度量助手（SPEC-ui-type-hierarchy）：descent_in/title_baseline_in
    /// 按所选族取该族字体指标；默认委托 = Mono，行为不变。
    #[test]
    fn descent_in_and_title_baseline_in_follow_family() {
        let batch = TextBatch::new();
        let d_read = batch.descent_in(FontFamily::Reading, 16.0);
        let expected = batch
            .fonts
            .get(FontFamily::Reading)
            .inner()
            .horizontal_line_metrics(16.0)
            .unwrap()
            .descent
            .abs();
        assert!(
            (d_read - expected).abs() < 0.01,
            "descent_in 应为所选族的 descent {expected}, 实际 {d_read}"
        );
        let a_read = batch.ascent_in(FontFamily::Reading, 16.0);
        let tb_read = batch.title_baseline_in(FontFamily::Reading, 40.0, 16.0);
        assert!(
            (tb_read - (20.0 + a_read / 2.0)).abs() < 0.01,
            "title_baseline_in 应用所选族 ascent: {tb_read}"
        );
        assert_eq!(
            batch.descent(16.0),
            batch.descent_in(FontFamily::Mono, 16.0)
        );
        assert_eq!(
            batch.title_baseline(40.0, 16.0),
            batch.title_baseline_in(FontFamily::Mono, 40.0, 16.0),
            "默认 title_baseline 委托 Mono 口径不变"
        );
    }

    // ---- HiDPI scale 支持 (spec: docs/specs/hidpi-scale-factor.md) ----

    #[test]
    fn scale_factor_defaults_to_one() {
        let batch = TextBatch::new();
        assert_eq!(batch.scale_factor(), 1.0, "默认 scale 必须为 1.0 (恒等)");
    }

    #[test]
    fn set_scale_factor_rejects_invalid() {
        let mut batch = TextBatch::new();
        for bad in [0.0, -1.0, f32::NAN, f32::INFINITY] {
            batch.set_scale_factor(bad);
        }
        assert_eq!(batch.scale_factor(), 1.0, "非法 scale 必须被拒绝");
    }

    #[test]
    fn measure_is_scale_invariant_logical_width() {
        // 核心设计不变量: measure 返回逻辑宽度, 跨 scale 一致 (物理宽度 ÷s)。
        let mut one = TextBatch::new();
        let mut two = TextBatch::new();
        two.set_scale_factor(2.0);
        let w1 = one.measure("日志 ABC", 15);
        let w2 = two.measure("日志 ABC", 15);
        assert!(
            (w1 - w2).abs() < 0.05,
            "逻辑宽度跨 scale 必须一致: s=1 得 {w1}, s=2 得 {w2}"
        );
    }

    #[test]
    fn line_metrics_are_scale_invariant() {
        let one = TextBatch::new();
        let mut two = TextBatch::new();
        two.set_scale_factor(2.0);
        for px in [12.0, 15.0, 20.0] {
            assert!(
                (one.line_height(px) - two.line_height(px)).abs() < 0.1,
                "line_height({px}) 跨 scale 不一致"
            );
            assert!(
                (one.ascent(px) - two.ascent(px)).abs() < 0.1,
                "ascent({px}) 跨 scale 不一致"
            );
        }
    }

    #[test]
    fn glyph_geometry_scales_to_physical() {
        // 同一逻辑坐标: s=2 的落点/位图约为 s=1 的两倍 (实例是物理域)。
        let mut one = TextBatch::new();
        one.push_text("A", 10.0, 40.0, 15, Color::BLACK);
        let r1 = one.instance_rects()[0];
        let mut two = TextBatch::new();
        two.set_scale_factor(2.0);
        two.push_text("A", 10.0, 40.0, 15, Color::BLACK);
        let r2 = two.instance_rects()[0];
        let ratio = r2.size.width / r1.size.width;
        assert!(
            (1.8..=2.2).contains(&ratio),
            "位图宽度比应≈2 (物理栅格化), 实得 {ratio}"
        );
        // 落点 ×2 (±2px 容差: 不同物理 px 下 bearing 取整不同)。
        assert!(
            (r2.origin.x - r1.origin.x * 2.0).abs() <= 2.0,
            "落点 x 应≈×2: {} vs {}",
            r1.origin.x,
            r2.origin.x
        );
        assert!(
            (r2.origin.y - r1.origin.y * 2.0).abs() <= 2.0,
            "落点 y 应≈×2: {} vs {}",
            r1.origin.y,
            r2.origin.y
        );
    }

    #[test]
    fn scale_change_clears_glyph_cache() {
        let mut batch = TextBatch::new();
        batch.push_text("你", 0.0, 40.0, 15, Color::BLACK);
        assert!(batch.atlas_glyph_count() > 0);
        batch.set_scale_factor(2.0);
        assert_eq!(
            batch.atlas_glyph_count(),
            0,
            "scale 变更必须清图集缓存 (缓存键是物理字号)"
        );
        // 同值重复设置不得清 (拖拽经过同 scale 屏不抖)。
        batch.push_text("你", 0.0, 40.0, 15, Color::BLACK);
        let n = batch.atlas_glyph_count();
        batch.set_scale_factor(2.0);
        assert_eq!(batch.atlas_glyph_count(), n, "同值重复设置不得清缓存");
    }

    /// 多页图集帧边界语义（等价迁移自「溢出→整页重建」）：单页上限内图集满的
    /// 该帧跳过新字形；`clear()` 只推进帧号不清缓存，下一帧按页 LRU 驱逐旧页
    /// 后可画新字形（不永久缺字、不再整页重建）。
    #[test]
    fn atlas_full_frame_recovers_on_next_frame_clear() {
        let mut batch = TextBatch::with_atlas_limits(24, 1);
        batch.push_text_in(FontFamily::Reading, "甲", 0.0, 20.0, 16, Color::BLACK);
        assert_eq!(batch.len(), 1, "小页应能放下第一个字形");
        batch.push_text_in(FontFamily::Reading, "乙", 0.0, 20.0, 16, Color::BLACK);
        assert_eq!(batch.len(), 1, "页满且本帧已触碰时该帧跳过放不下的字形");
        assert!(batch.atlas_full, "满页应记溢出标记");
        batch.clear();
        assert_eq!(
            batch.atlas_glyph_count(),
            1,
            "帧边界不再整页重建：缓存页保留"
        );
        batch.push_text_in(FontFamily::Reading, "乙", 0.0, 20.0, 16, Color::BLACK);
        assert_eq!(batch.len(), 1, "下一帧 LRU 驱逐后可画新字形");
        assert_eq!(batch.atlas_glyph_count(), 1, "被逐旧页只余新字形");
        // 正常帧边界清实例但不丢缓存页（集实例前先清上一次的 1 条）。
        batch.clear();
        batch.push_text_in(FontFamily::Reading, "乙", 0.0, 20.0, 16, Color::BLACK);
        assert_eq!(batch.len(), 1);
        assert_eq!(batch.atlas_glyph_count(), 1, "同帧再取命中缓存页");
    }

    /// 测量路径踩满同样「本帧跳过后下一帧驱逐恢复」（measure 与 paint 同源）。
    #[test]
    fn measure_overflow_also_rebuilds_atlas_on_next_frame() {
        let mut batch = TextBatch::with_atlas_limits(24, 1);
        let w_first = batch.measure_in(FontFamily::Reading, "甲", 16);
        assert!(w_first > 0.0, "首字应测得正宽度");
        let w_full = batch.measure_in(FontFamily::Reading, "乙", 16);
        assert_eq!(
            w_full, 0.0,
            "满页且本帧已触碰时测量按 0 宽计（与现状告警一致）"
        );
        assert!(batch.atlas_full, "measure 踩满也应记溢出标记");
        batch.clear();
        assert_eq!(batch.atlas_glyph_count(), 1, "帧边界保留缓存页");
        let w_again = batch.measure_in(FontFamily::Reading, "乙", 16);
        assert!(w_again > 0.0, "下一帧驱逐后可测得正宽度");
    }

    /// 多页实例页号链：TextBatch 推到第二页的字形实例带正确 page 号；
    /// `clear` 保留多页缓存；`set_scale_factor` 清整池。
    #[test]
    fn textbatch_instances_carry_page_indices_across_pages() {
        let mut batch = TextBatch::with_atlas_limits(24, 3);
        batch.push_text_in(FontFamily::Reading, "甲乙", 0.0, 20.0, 16, Color::BLACK);
        assert_eq!(batch.len(), 2, "跨页两字都应入实例（不再因单页满缺字）");
        assert_eq!(batch.instance_pages(), vec![0, 1]);
        assert_eq!(batch.atlas_glyph_count(), 2);
        // 帧边界不清页缓存：下一帧同字仍同页命中。
        batch.clear();
        batch.push_text_in(FontFamily::Reading, "甲", 0.0, 20.0, 16, Color::BLACK);
        batch.push_text_in(FontFamily::Reading, "乙", 0.0, 20.0, 16, Color::BLACK);
        assert_eq!(batch.instance_pages(), vec![0, 1]);
        assert_eq!(batch.atlas_glyph_count(), 2);
        // scale 变更清整池（键是物理字号）。
        batch.set_scale_factor(2.0);
        assert_eq!(batch.atlas_glyph_count(), 0);
        batch.clear();
        batch.set_scale_factor(1.0);
        assert_eq!(batch.atlas_glyph_count(), 0);
        batch.push_text_in(FontFamily::Reading, "甲", 0.0, 20.0, 16, Color::BLACK);
        assert_eq!(batch.len(), 1);
        assert_eq!(batch.atlas_glyph_count(), 1);
    }

    /// 多页图集 + 图标命中同帧保护（评审 Critical 回归锁）：本帧先推图标 1 命中
    /// 页 0，再推图标 3 缺页时必须驱逐页 1，不得重置已推实例引用的页 0。
    #[test]
    fn icon_hit_protects_page_in_same_frame() {
        let mut batch = TextBatch::with_atlas_limits(32, 2);
        let data = vec![255u8; 28 * 28];
        let rect = Rect::from_xywh(0.0, 0.0, 28.0, 28.0);
        batch.push_icon(1, &data, 28, rect, Color::BLACK);
        batch.push_icon(2, &data, 28, rect, Color::BLACK);
        assert_eq!(batch.instance_pages(), vec![0, 1]);
        batch.clear(); // 下一帧
        batch.push_icon(1, &data, 28, rect, Color::BLACK);
        assert_eq!(batch.instance_pages(), vec![0], "图标 1 命中页 0");
        batch.push_icon(3, &data, 28, rect, Color::BLACK);
        assert_eq!(batch.instance_pages(), vec![0, 1], "图标 3 落被逐页 1");
        assert_eq!(
            batch.atlas.mask_ids(),
            vec![1, 3],
            "页 0（本帧已推图标 1）不得被驱逐，页 1 旧图标 2 被逐"
        );
    }

    /// 单页上限下图标路径的帧内保护 + 下一帧驱逐恢复（等价迁移）。
    #[test]
    fn icon_overflow_recovers_next_frame() {
        let mut batch = TextBatch::with_atlas_limits(32, 1);
        let data = vec![255u8; 28 * 28];
        let rect = Rect::from_xywh(0.0, 0.0, 28.0, 28.0);
        batch.push_icon(1, &data, 28, rect, Color::BLACK);
        assert_eq!(batch.len(), 1);
        batch.push_icon(2, &data, 28, rect, Color::BLACK);
        assert_eq!(batch.len(), 1, "满页且本帧已触碰时跳过");
        assert!(batch.atlas_full);
        batch.clear();
        batch.push_icon(2, &data, 28, rect, Color::BLACK);
        assert_eq!(batch.len(), 1, "下一帧驱逐后可画图标 2");
        assert_eq!(batch.icon_mask_ids(), vec![2]);
    }

    /// 多帧连续滚动模拟：每帧换不同字形对，页数稳定不超上限、每帧两字都画全。
    #[test]
    fn continuous_scroll_keeps_page_count_bounded() {
        let mut batch = TextBatch::with_atlas_limits(24, 2);
        let chars = ['甲', '乙', '丙', '丁', '戊', '己', '庚', '辛'];
        for frame in 0..20 {
            batch.clear();
            let c1 = chars[frame % chars.len()];
            let c2 = chars[(frame + 1) % chars.len()];
            batch.push_text_in(
                FontFamily::Reading,
                &c1.to_string(),
                0.0,
                20.0,
                16,
                Color::BLACK,
            );
            batch.push_text_in(
                FontFamily::Reading,
                &c2.to_string(),
                0.0,
                20.0,
                16,
                Color::BLACK,
            );
            assert_eq!(batch.len(), 2, "第 {frame} 帧窗口两字都应画全");
            assert!(
                batch.atlas.page_count() <= 2,
                "第 {frame} 帧页数不得超上限: {}",
                batch.atlas.page_count()
            );
        }
    }

    /// 静态需求持续超页容量：每帧尾字被跳过（有界内存/尾丢语义），不崩不涨页。
    #[test]
    fn static_over_capacity_drops_tail_each_frame() {
        let mut batch = TextBatch::with_atlas_limits(24, 2);
        for frame in 0..5 {
            batch.clear();
            for ch in ['甲', '乙', '丙'] {
                batch.push_text_in(
                    FontFamily::Reading,
                    &ch.to_string(),
                    0.0,
                    20.0,
                    16,
                    Color::BLACK,
                );
            }
            assert_eq!(batch.len(), 2, "第 {frame} 帧超容量尾字跳过");
            assert!(batch.atlas_full);
            assert_eq!(batch.atlas.page_count(), 2, "页数封顶");
        }
    }

    #[test]
    fn clip_rect_applies_in_logical_space() {
        let mut batch = TextBatch::new();
        batch.set_scale_factor(2.0);
        // 逻辑裁剪宽 10 = 物理 20; clip 若未 ×s, 物理 16 会被误裁。
        batch.push_clip(Rect::from_xywh(0.0, 0.0, 10.0, 100.0));
        batch.push_text("A", 8.0, 40.0, 15, Color::BLACK); // 物理 x=16 < 20: 保留
        assert_eq!(batch.len(), 1, "逻辑裁剪区内的字形必须保留");
        batch.push_text("B", 12.0, 40.0, 15, Color::BLACK); // 物理 x=24 > 20: 剔除
        assert_eq!(batch.len(), 1, "逻辑裁剪区外的字形必须剔除");
    }

    #[test]
    fn scale_one_is_identical_to_unscaled() {
        // s=1.0 回归锁: 显式设 1.0 与默认行为逐位一致。
        let mut plain = TextBatch::new();
        let mut explicit = TextBatch::new();
        explicit.set_scale_factor(1.0);
        for text in ["日志 viewer", "ERROR 42"] {
            plain.push_text(text, 7.0, 33.0, 15, Color::BLACK);
            explicit.push_text(text, 7.0, 33.0, 15, Color::BLACK);
        }
        assert_eq!(plain.instance_rects(), explicit.instance_rects());
        let mut m1 = TextBatch::new();
        let mut m2 = TextBatch::new();
        m2.set_scale_factor(1.0);
        assert_eq!(m1.measure("日志 viewer", 15), m2.measure("日志 viewer", 15));
    }

    #[test]
    fn fractional_scale_rounding_is_pinned() {
        // 取整策略钉死: phys_px(15)@1.5 必须 == 23 (round half away from zero,
        // 22.5→23)。s=2.0 下 round 是恒等操作锁不住这条 —— 用跨尺度等价把
        // 物理字号变成可断言量: s=1.5 逻辑 15px 与 s=1.0 直接 23px 必须逐位同形。
        let mut scaled = TextBatch::new();
        scaled.set_scale_factor(1.5);
        scaled.push_text("A", 0.0, 40.0, 15, Color::BLACK);
        let mut direct = TextBatch::new();
        direct.push_text("A", 0.0, 60.0, 23, Color::BLACK); // 40×1.5=60, 同基线
        assert_eq!(
            scaled.instance_rects()[0],
            direct.instance_rects()[0],
            "同物理字号同落点, 实例必须逐位相等"
        );
        // 行指标同一把物理尺: line_height(15)@1.5 == line_height(23)@1.0 ÷ 1.5
        assert_eq!(
            scaled.line_height(15.0),
            direct.line_height(23.0) / 1.5,
            "line_height 与栅格化必须共用同一物理字号"
        );
        // measure 同一把物理尺: measure(15)@1.5 == measure(23)@1.0 ÷ 1.5
        assert_eq!(
            scaled.measure("日志", 15),
            direct.measure("日志", 23) / 1.5,
            "measure 与栅格化必须共用同一物理字号"
        );
    }

    // ---- 系统符号字体回退（SPEC-glyph-fallback-2026-12-16）----

    /// 懒加载纪律：新建后回退脸未初始化；只读/只画主族覆盖文本（含 24 符号）
    /// 不得触发回退脸加载。
    #[test]
    fn glyph_fallback_loads_lazily_only_on_missing_glyph() {
        let mut batch = TextBatch::new();
        assert!(
            !batch.fonts.fallback_initialized(),
            "新建后回退脸不得预加载"
        );
        let _ = batch.measure_in(FontFamily::Reading, "你好 Ab ✓ ⚠ ▼", 16);
        batch.push_text_in(
            FontFamily::Reading,
            "你好 Ab ✓ ⚠ ▼",
            0.0,
            20.0,
            16,
            Color::BLACK,
        );
        assert!(
            !batch.fonts.fallback_initialized(),
            "主族覆盖文本（含 24 符号）不得触发回退脸加载"
        );
    }

    /// 缺字回退（SPEC-glyph-fallback，环境自适应）：主族缺的字（😀）触发回退
    /// 加载尝试；本机有 Segoe UI Symbol 时产出 1 个非空字形实例且宽度/advance
    /// 取回退脸；无回退环境不 panic、维持现状空白（0 实例）。
    #[test]
    fn missing_glyph_falls_back_to_system_symbol_font() {
        let mut measured = TextBatch::new();
        let _ = measured.measure_in(FontFamily::Reading, "😀", 16);
        assert!(
            measured.fonts.fallback_initialized(),
            "缺字应触发回退脸加载尝试"
        );
        let w = measured.measure_in(FontFamily::Reading, "😀", 16);
        let mut painted = TextBatch::new();
        painted.push_text_in(FontFamily::Reading, "😀", 0.0, 20.0, 16, Color::BLACK);
        let inst = painted.instance_rects();
        let fallback = painted.fonts.fallback();
        if let Some(fb) = fallback {
            assert_eq!(inst.len(), 1, "回退可用时 emoji 应产出 1 个字形实例");
            assert!(
                inst[0].size.width > 0.0 && inst[0].size.height > 0.0,
                "回退 emoji 字形位图不得为空"
            );
            let adv = fb.inner().metrics('😀', 16.0).advance_width;
            assert!(adv > 0.0, "前提: 回退脸 emoji advance 应 > 0");
            assert!(
                (w - adv).abs() < 0.01,
                "measure 应按回退脸 advance: {w} vs {adv}"
            );
        } else {
            assert_eq!(inst.len(), 0, "无回退环境维持现状空白（无实例）");
        }
    }

    /// 主族优先：主族覆盖的字（✓）仍用主族字形（实例宽/高 == 主族栅格），
    /// 且不触发回退加载；回退不抢主族的字。
    #[test]
    fn primary_face_still_handles_covered_chars() {
        let mut batch = TextBatch::new();
        batch.push_text_in(FontFamily::Reading, "✓", 0.0, 20.0, 16, Color::BLACK);
        let inst = batch.instance_rects();
        assert_eq!(inst.len(), 1, "✓ 应产出 1 个字形实例");
        let (m, _) = crate::text::Font::embedded_reading()
            .inner()
            .rasterize('✓', 16.0);
        assert_eq!(
            inst[0].size.width, m.width as f32,
            "✓ 字形宽应来自主族 Reading 脸"
        );
        assert_eq!(
            inst[0].size.height, m.height as f32,
            "✓ 字形高应来自主族 Reading 脸"
        );
        assert!(
            !batch.fonts.fallback_initialized(),
            "主族覆盖的字不得触发回退脸加载"
        );
    }

    /// measure / paint 同源：混排（汉字 + 回退 emoji + 汉字）measure 宽度 ==
    /// 各字实际字形 advance 之和；回退可用时 paint 产出 3 个实例且第三字
    /// 落点按前两字（含回退 emoji）advance 推进。
    #[test]
    fn mixed_text_measure_matches_paint_advances() {
        let mut batch = TextBatch::new();
        let w_total = batch.measure_in(FontFamily::Reading, "你😀好", 16);
        let w_you = batch.measure_in(FontFamily::Reading, "你", 16);
        let w_emoji = batch.measure_in(FontFamily::Reading, "😀", 16);
        let w_hao = batch.measure_in(FontFamily::Reading, "好", 16);
        assert!(
            (w_total - (w_you + w_emoji + w_hao)).abs() < 0.01,
            "混排宽应为逐字 advance 之和: {w_total} vs {w_you}+{w_emoji}+{w_hao}"
        );
        let mut painted = TextBatch::new();
        painted.push_text_in(FontFamily::Reading, "你😀好", 0.0, 20.0, 16, Color::BLACK);
        let inst = painted.instance_rects();
        let fallback = painted.fonts.fallback();
        if let Some(fb) = fallback {
            assert_eq!(inst.len(), 3, "回退可用时混排应产出 3 个实例");
            let fb_adv = fb.inner().metrics('😀', 16.0).advance_width;
            let hao_bearing_x = crate::text::Font::embedded_reading()
                .inner()
                .metrics('好', 16.0)
                .xmin;
            let expect_x = ((w_you + fb_adv) + hao_bearing_x as f32).round();
            assert!(
                (inst[2].origin.x - expect_x).abs() <= 1.0,
                "第三字落点应按回退 emoji advance 推进: 实得 {} 期望 {}",
                inst[2].origin.x,
                expect_x
            );
        } else {
            assert_eq!(inst.len(), 2, "无回退环境 emoji 不产实例（汉字 2 实例）");
        }
    }
}
