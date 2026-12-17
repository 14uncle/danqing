//! @author 十四叔
//! @date 2026/07/17

//! 字形图集：把栅格化字形缓存到一张大位图 (shelf/bucket 分配)。
//!
//! 纯逻辑模块：图集只是一块 CPU 位图; 上传 GPU 由渲染层负责。
//! 缓存键为 (字符，像素字号); 同一键只栅格化一次。

use std::collections::HashMap;

use etagere::{BucketedAtlasAllocator, size2};

use super::font::FontFamily;

/// 单个字形在图集中的信息。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct GlyphInfo {
    /// 图集内左上角 (纹素坐标，含 1px 内边距后的实际字形起点)。
    pub uv_min: (u32, u32),
    /// 图集内右下角 (不含)。
    pub uv_max: (u32, u32),
    /// 字形位图宽度 (像素，空格等为 0)。
    pub width: u32,
    /// 字形位图高度 (像素)。
    pub height: u32,
    /// 水平 bearing: 位图左边相对笔迹原点的偏移 (fontdue xmin)。
    pub bearing_x: i32,
    /// 垂直 bearing: 基线到位图顶边的距离 (fontdue 坐标系中 y 向上，
    /// 等于 `ymin + height`,即 ymax)。
    pub bearing_y: i32,
    /// 笔迹前进宽度 (栅格化 px 域: HiDPI 下 = 物理像素, 见 render/text.rs 的 scale 换算)。
    pub advance: f32,
    /// 所在图集页号（单页 `GlyphAtlas` 恒 0；`GlyphAtlasSet` 为实际页）。
    pub page: u16,
}

/// 图集错误。
#[derive(Debug, thiserror::Error)]
pub enum AtlasError {
    /// 图集已满，无法分配新字形。
    #[error("字形图集已满，无法放入 '{ch}' ({px}px)")]
    Full {
        /// 无法放入的字符。
        ch: char,
        /// 像素字号。
        px: u16,
    },
    /// 图标掩码尺寸非法（空 / 数据长度不足）。
    #[error("图标掩码尺寸非法: id={id} {px}px {width}×{height}, data {len} bytes")]
    InvalidMask {
        /// 图标 id（`IconKind` 稳定编号）。
        id: u16,
        /// 物理像素边长。
        px: u16,
        /// 掩码宽。
        width: u32,
        /// 掩码高。
        height: u32,
        /// 实际数据长度。
        len: usize,
    },
    /// 图标图集已满，无法分配新掩码。
    #[error("图标图集已满，无法放入 id={id} ({px}px)")]
    FullMask {
        /// 图标 id（`IconKind` 稳定编号）。
        id: u16,
        /// 物理像素边长。
        px: u16,
    },
}

/// 双线性缩放单通道 alpha 掩码。
///
/// `src` 为 `src_w × src_h` 行主序 alpha；尺寸非法/数据不足返回空 Vec。
/// 用于把 64px IconPark 掩码缩到目标物理像素。
pub fn resize_alpha(src: &[u8], src_w: u32, src_h: u32, dst_w: u32, dst_h: u32) -> Vec<u8> {
    if src_w == 0 || src_h == 0 || dst_w == 0 || dst_h == 0 {
        return Vec::new();
    }
    let expected = (src_w as usize) * (src_h as usize);
    if src.len() < expected {
        return Vec::new();
    }
    if src_w == dst_w && src_h == dst_h {
        return src[..expected].to_vec();
    }

    let mut out = vec![0u8; (dst_w as usize) * (dst_h as usize)];
    let scale_x = src_w as f32 / dst_w as f32;
    let scale_y = src_h as f32 / dst_h as f32;
    for y in 0..dst_h {
        let sy = (y as f32 + 0.5) * scale_y - 0.5;
        let y0 = sy.floor().max(0.0) as u32;
        let y1 = (y0 + 1).min(src_h - 1);
        let fy = (sy - y0 as f32).clamp(0.0, 1.0);
        for x in 0..dst_w {
            let sx = (x as f32 + 0.5) * scale_x - 0.5;
            let x0 = sx.floor().max(0.0) as u32;
            let x1 = (x0 + 1).min(src_w - 1);
            let fx = (sx - x0 as f32).clamp(0.0, 1.0);

            let p00 = f32::from(src[(y0 * src_w + x0) as usize]);
            let p10 = f32::from(src[(y0 * src_w + x1) as usize]);
            let p01 = f32::from(src[(y1 * src_w + x0) as usize]);
            let p11 = f32::from(src[(y1 * src_w + x1) as usize]);
            let top = p00 + (p10 - p00) * fx;
            let bottom = p01 + (p11 - p01) * fx;
            out[(y * dst_w + x) as usize] =
                (top + (bottom - top) * fy).round().clamp(0.0, 255.0) as u8;
        }
    }
    out
}

/// 字形图集 (u8 alpha 单通道位图 + bucket 分配器)。
pub struct GlyphAtlas {
    packer: BucketedAtlasAllocator,
    /// 正方形图集边长。
    width: u32,
    /// 行主序 alpha 位图。
    pixels: Vec<u8>,
    /// (字族，字符，像素字号) → 图集信息。
    glyphs: HashMap<(FontFamily, char, u16), GlyphInfo>,
    /// (图标 id，物理像素边长) → 图集信息。
    masks: HashMap<(u16, u16), GlyphInfo>,
    /// 尚未上传 GPU 的脏区域 (min_x, min_y, max_x, max_y), 纹素坐标。
    dirty: Option<(u32, u32, u32, u32)>,
}

impl GlyphAtlas {
    /// 默认图集边长 (2048×2048, 约可存 1 万个 16px 中文字形；1024² 实测
    /// 约 2400 个就被打满)。
    ///
    /// 2026-12-16 报修：1024² 在 8 张内嵌脸 + 长会话累积下会被打满，图集满后
    /// 新字形永久缺失（隐私页缺字、切历史会话正文空白）。扩到 2048²（面积 ×4）；
    /// 2026-12-17 起由 [`GlyphAtlasSet`] 多页 + LRU 页驱逐接管容量（单页不再
    /// 触发整页重建）。
    pub const DEFAULT_SIZE: u32 = 2048;
    /// 字形四周内边距 (防采样串色)。
    const PADDING: u32 = 1;

    /// 创建默认大小图集。
    pub fn new() -> Self {
        Self::with_size(Self::DEFAULT_SIZE)
    }

    /// 创建指定边长的正方形图集 (测试用小图集)。
    pub fn with_size(size: u32) -> Self {
        Self {
            packer: BucketedAtlasAllocator::new(size2(size as i32, size as i32)),
            width: size,
            pixels: vec![0; (size * size) as usize],
            glyphs: HashMap::new(),
            masks: HashMap::new(),
            dirty: None,
        }
    }

    /// 图集边长。
    pub fn size(&self) -> u32 {
        self.width
    }

    /// 取字形信息; 未缓存则栅格化并放入图集。
    ///
    /// 缓存键含字族(`SPEC-reading-font`): 同字同号两族各缓存一条,
    /// 防止正文比例字形与等宽字形串脸。`font` 必须与 `family` 对应脸一致。
    ///
    /// 返回的字形信息 Copy 出图集借用，避免与后续 &mut 调用冲突。
    pub fn get_or_rasterize(
        &mut self,
        family: FontFamily,
        font: &fontdue::Font,
        ch: char,
        px: u16,
    ) -> Result<GlyphInfo, AtlasError> {
        let key = (family, ch, px);
        if let Some(info) = self.lookup_glyph(key) {
            return Ok(info);
        }
        let (metrics, bitmap) = font.rasterize(ch, f32::from(px));
        self.insert_rasterized(key, &metrics, &bitmap)
    }

    /// 查已缓存字形（不插入；`page` 恒 0）。
    fn lookup_glyph(&self, key: (FontFamily, char, u16)) -> Option<GlyphInfo> {
        self.glyphs.get(&key).copied()
    }

    /// 把已栅格化字形写入本页（查缓存由调用方负责；满了返回 `Full`）。
    fn insert_rasterized(
        &mut self,
        key: (FontFamily, char, u16),
        metrics: &fontdue::Metrics,
        bitmap: &[u8],
    ) -> Result<GlyphInfo, AtlasError> {
        let (_, ch, px) = key;
        let info = if metrics.width == 0 || metrics.height == 0 {
            // 空格等无位图字形：只占缓存，不占图集
            GlyphInfo {
                uv_min: (0, 0),
                uv_max: (0, 0),
                width: 0,
                height: 0,
                bearing_x: metrics.xmin,
                bearing_y: metrics.ymin + metrics.height as i32,
                advance: metrics.advance_width,
                page: 0,
            }
        } else {
            let alloc_w = metrics.width as i32 + Self::PADDING as i32 * 2;
            let alloc_h = metrics.height as i32 + Self::PADDING as i32 * 2;
            let allocation = self
                .packer
                .allocate(size2(alloc_w, alloc_h))
                .ok_or(AtlasError::Full { ch, px })?;
            let (x0, y0) = (
                allocation.rectangle.min.x as u32 + Self::PADDING,
                allocation.rectangle.min.y as u32 + Self::PADDING,
            );
            // 拷贝字形位图到图集 (行主序)
            for row in 0..metrics.height {
                let dst = ((y0 + row as u32) * self.width + x0) as usize;
                let src = row * metrics.width;
                self.pixels[dst..dst + metrics.width]
                    .copy_from_slice(&bitmap[src..src + metrics.width]);
            }
            self.expand_dirty(
                x0 - Self::PADDING,
                y0 - Self::PADDING,
                x0 + metrics.width as u32 + Self::PADDING,
                y0 + metrics.height as u32 + Self::PADDING,
            );
            GlyphInfo {
                uv_min: (x0, y0),
                uv_max: (x0 + metrics.width as u32, y0 + metrics.height as u32),
                width: metrics.width as u32,
                height: metrics.height as u32,
                bearing_x: metrics.xmin,
                bearing_y: metrics.ymin + metrics.height as i32,
                advance: metrics.advance_width,
                page: 0,
            }
        };
        self.glyphs.insert(key, info);
        Ok(info)
    }

    /// 取图标掩码信息；未缓存则把 alpha 掩码放入图集。
    ///
    /// `data` 是 `width × height` 行主序 u8 alpha（0 = 透明，255 = 覆盖）。
    /// 键 `(id, px)` 由调用方负责语义：`id` 是 `IconKind` 的稳定编号，
    /// `px` 是物理像素边长；同一键只占一次图集空间。
    pub fn get_or_insert_mask(
        &mut self,
        id: u16,
        px: u16,
        width: u32,
        height: u32,
        data: &[u8],
    ) -> Result<GlyphInfo, AtlasError> {
        let key = (id, px);
        if let Some(info) = self.lookup_mask(key) {
            return Ok(info);
        }
        self.insert_mask_at(key, width, height, data)
    }

    /// 把图标掩码写入本页（校验 + 分配 + 拷贝；满返回 `FullMask`）。
    fn insert_mask_at(
        &mut self,
        key: (u16, u16),
        width: u32,
        height: u32,
        data: &[u8],
    ) -> Result<GlyphInfo, AtlasError> {
        let (id, px) = key;
        let expected = (width as usize) * (height as usize);
        if width == 0 || height == 0 || data.len() < expected {
            return Err(AtlasError::InvalidMask {
                id,
                px,
                width,
                height,
                len: data.len(),
            });
        }

        let alloc_w = width as i32 + Self::PADDING as i32 * 2;
        let alloc_h = height as i32 + Self::PADDING as i32 * 2;
        let allocation = self
            .packer
            .allocate(size2(alloc_w, alloc_h))
            .ok_or(AtlasError::FullMask { id, px })?;
        let (x0, y0) = (
            allocation.rectangle.min.x as u32 + Self::PADDING,
            allocation.rectangle.min.y as u32 + Self::PADDING,
        );

        for row in 0..height as usize {
            let dst = ((y0 + row as u32) * self.width + x0) as usize;
            let src = row * width as usize;
            self.pixels[dst..dst + width as usize]
                .copy_from_slice(&data[src..src + width as usize]);
        }
        self.expand_dirty(
            x0 - Self::PADDING,
            y0 - Self::PADDING,
            x0 + width + Self::PADDING,
            y0 + height + Self::PADDING,
        );

        let info = GlyphInfo {
            uv_min: (x0, y0),
            uv_max: (x0 + width, y0 + height),
            width,
            height,
            bearing_x: 0,
            bearing_y: 0,
            advance: width as f32,
            page: 0,
        };
        self.masks.insert(key, info);
        Ok(info)
    }

    /// 查已缓存图标掩码（不插入）。
    pub fn get_mask(&self, id: u16, px: u16) -> Option<GlyphInfo> {
        self.lookup_mask((id, px))
    }

    /// 查已缓存图标掩码（不插入；`page` 恒 0）。
    fn lookup_mask(&self, key: (u16, u16)) -> Option<GlyphInfo> {
        self.masks.get(&key).copied()
    }

    /// 已缓存字形数量。
    pub fn glyph_count(&self) -> usize {
        self.glyphs.len()
    }

    /// 已缓存图标掩码数量。
    pub fn mask_count(&self) -> usize {
        self.masks.len()
    }

    /// 当前图集已缓存图标掩码的 id 列表（升序去重；测试观测用）。
    #[doc(hidden)]
    pub fn mask_ids(&self) -> Vec<u16> {
        let mut ids: Vec<u16> = self.masks.keys().map(|(id, _)| *id).collect();
        ids.sort_unstable();
        ids.dedup();
        ids
    }

    /// 图集位图数据 (行主序 u8 alpha)。
    pub fn pixels(&self) -> &[u8] {
        &self.pixels
    }

    /// 取走脏区域 (上传后调用); 无脏区域返回 None。
    pub fn take_dirty(&mut self) -> Option<(u32, u32, u32, u32)> {
        self.dirty.take()
    }

    fn expand_dirty(&mut self, min_x: u32, min_y: u32, max_x: u32, max_y: u32) {
        self.dirty = Some(match self.dirty {
            Some((a, b, c, d)) => (a.min(min_x), b.min(min_y), c.max(max_x), d.max(max_y)),
            None => (min_x, min_y, max_x, max_y),
        });
    }
}

impl Default for GlyphAtlas {
    fn default() -> Self {
        Self::new()
    }
}

/// 多页字形图集池：页级 LRU 驱逐 + 帧内保护（SPEC-glyph-atlas-pages-2026-12-17）。
///
/// 单页满自动开页（≤ `max_pages`）；到上限后在「当前帧未被触碰」的页里驱逐
/// 最久未用页整页复用（当前帧已推实例引用的页绝不重置，防采到新内容）。
/// 全页本帧触碰且满时返回 `Full/FullMask`（本帧跳过，下一帧可回收自愈）。
///
/// 返回值有效期：返回的 [`GlyphInfo`] 只在该页未被驱逐/替换前有效——页回收会
/// 整页重置复用，调用方须每帧重新获取，不要跨帧缓存 `GlyphInfo`（UV 可能指向
/// 新内容）。
pub struct GlyphAtlasSet {
    pages: Vec<AtlasPage>,
    page_size: u32,
    max_pages: usize,
    frame: u64,
    seq: u64,
}

struct AtlasPage {
    atlas: GlyphAtlas,
    last_frame: u64,
    last_seq: u64,
}

fn is_full(err: &AtlasError) -> bool {
    matches!(err, AtlasError::Full { .. } | AtlasError::FullMask { .. })
}

impl GlyphAtlasSet {
    /// 默认页上限：4 页 × 2048²（约 4 万 16px 中文字形需求）。
    pub const DEFAULT_MAX_PAGES: usize = 4;

    /// 默认多页池（每页 2048²、最多 4 页；页位图按需创建）。
    pub fn new() -> Self {
        Self::with_limits(GlyphAtlas::DEFAULT_SIZE, Self::DEFAULT_MAX_PAGES)
    }

    /// 指定页边长与页上限（测试/诊断用；页上限至少 1）。
    pub fn with_limits(page_size: u32, max_pages: usize) -> Self {
        Self {
            pages: Vec::new(),
            page_size,
            max_pages: max_pages.clamp(1, u16::MAX as usize),
            frame: 0,
            seq: 0,
        }
    }

    /// 页边长（纹素）。
    pub fn page_size(&self) -> u32 {
        self.page_size
    }

    /// 页上限。
    pub fn max_pages(&self) -> usize {
        self.max_pages
    }

    /// 已创建页数。
    pub fn page_count(&self) -> usize {
        self.pages.len()
    }

    /// 已缓存字形数（跨页汇总）。
    pub fn glyph_count(&self) -> usize {
        self.pages.iter().map(|p| p.atlas.glyph_count()).sum()
    }

    /// 已缓存图标掩码数（跨页汇总）。
    pub fn mask_count(&self) -> usize {
        self.pages.iter().map(|p| p.atlas.mask_count()).sum()
    }

    /// 当前已缓存图标掩码 id 列表（跨页汇总、升序去重；测试观测用）。
    #[doc(hidden)]
    pub fn mask_ids(&self) -> Vec<u16> {
        let mut ids: Vec<u16> = self.pages.iter().flat_map(|p| p.atlas.mask_ids()).collect();
        ids.sort_unstable();
        ids.dedup();
        ids
    }

    /// 推进帧号（`TextBatch::clear` 每帧帧边界调用）。
    pub fn next_frame(&mut self) {
        self.frame = self.frame.wrapping_add(1);
    }

    /// 清空整池（scale 变更等；下次分配重新惰性建页）。
    pub fn reset(&mut self) {
        self.pages.clear();
    }

    /// 第 `page` 页位图（行主序 alpha）。
    pub fn page_pixels(&self, page: usize) -> Option<&[u8]> {
        self.pages.get(page).map(|p| p.atlas.pixels())
    }

    /// 取走第 `page` 页脏区（上传后清空）。
    pub fn take_dirty(&mut self, page: usize) -> Option<(u32, u32, u32, u32)> {
        self.pages.get_mut(page)?.atlas.take_dirty()
    }

    fn touch(&mut self, page: usize) {
        let (frame, seq) = self.stamp();
        if let Some(p) = self.pages.get_mut(page) {
            p.last_frame = frame;
            p.last_seq = seq;
        }
    }

    fn find_glyph(&self, key: (FontFamily, char, u16)) -> Option<(usize, GlyphInfo)> {
        self.pages
            .iter()
            .enumerate()
            .find_map(|(i, p)| p.atlas.lookup_glyph(key).map(|info| (i, info)))
    }

    fn find_mask(&self, key: (u16, u16)) -> Option<(usize, GlyphInfo)> {
        self.pages
            .iter()
            .enumerate()
            .find_map(|(i, p)| p.atlas.lookup_mask(key).map(|info| (i, info)))
    }

    /// 为一次写入选页：已有页按最近使用优先试插 → 未达上限开新页 → 达上限
    /// 驱逐「本帧未触碰」的最旧页整页复用。成功即刷新该页使用时间（命中路径
    /// 走 [`Self::touch`]）。全页本帧触碰返回满页错误。
    fn place(
        &mut self,
        mut try_insert: impl FnMut(&mut GlyphAtlas) -> Result<GlyphInfo, AtlasError>,
    ) -> Result<(usize, GlyphInfo), AtlasError> {
        let mut order: Vec<usize> = (0..self.pages.len()).collect();
        order.sort_by_key(|&i| {
            std::cmp::Reverse((self.pages[i].last_frame, self.pages[i].last_seq))
        });
        let mut last_full: Option<AtlasError> = None;
        for i in order {
            match try_insert(&mut self.pages[i].atlas) {
                Ok(info) => {
                    self.touch(i);
                    return Ok((i, info));
                }
                Err(e) if is_full(&e) => last_full = Some(e),
                Err(e) => return Err(e),
            }
        }
        if self.pages.len() < self.max_pages {
            let mut atlas = GlyphAtlas::with_size(self.page_size);
            let info = try_insert(&mut atlas)?;
            let (frame, seq) = self.stamp();
            self.pages.push(AtlasPage {
                atlas,
                last_frame: frame,
                last_seq: seq,
            });
            return Ok((self.pages.len() - 1, info));
        }
        let victim = self
            .pages
            .iter()
            .enumerate()
            .filter(|(_, p)| p.last_frame < self.frame)
            .min_by_key(|(_, p)| (p.last_frame, p.last_seq))
            .map(|(i, _)| i);
        let Some(victim) = victim else {
            return Err(last_full.expect("满页路径必已捕获 Full/FullMask 错误"));
        };
        let mut atlas = GlyphAtlas::with_size(self.page_size);
        let info = try_insert(&mut atlas)?;
        let (frame, seq) = self.stamp();
        self.pages[victim] = AtlasPage {
            atlas,
            last_frame: frame,
            last_seq: seq,
        };
        Ok((victim, info))
    }

    /// 取当前帧号与递增序号（不写入页；新页/换页时直接盖章）。
    fn stamp(&mut self) -> (u64, u64) {
        let seq = self.seq;
        self.seq = seq.wrapping_add(1);
        (self.frame, seq)
    }

    /// 取字形信息；跨页查缓存命中刷新页使用时间；未命中栅格化一次后选页写入。
    pub fn get_or_rasterize(
        &mut self,
        family: FontFamily,
        font: &fontdue::Font,
        ch: char,
        px: u16,
    ) -> Result<GlyphInfo, AtlasError> {
        let key = (family, ch, px);
        if let Some((i, mut info)) = self.find_glyph(key) {
            self.touch(i);
            info.page = i as u16;
            return Ok(info);
        }
        let (metrics, bitmap) = font.rasterize(ch, f32::from(px));
        let (page, mut info) =
            self.place(|atlas| atlas.insert_rasterized(key, &metrics, &bitmap))?;
        info.page = page as u16;
        Ok(info)
    }

    /// 取图标掩码信息（跨页查缓存/选页，语义同 [`Self::get_or_rasterize`]）。
    pub fn get_or_insert_mask(
        &mut self,
        id: u16,
        px: u16,
        width: u32,
        height: u32,
        data: &[u8],
    ) -> Result<GlyphInfo, AtlasError> {
        let key = (id, px);
        if let Some((i, mut info)) = self.find_mask(key) {
            self.touch(i);
            info.page = i as u16;
            return Ok(info);
        }
        let (page, mut info) =
            self.place(|atlas| atlas.insert_mask_at(key, width, height, data))?;
        info.page = page as u16;
        Ok(info)
    }

    /// 查已缓存图标掩码（不插入；命中刷新该页使用时间，与字形命中同口径）。
    pub fn get_mask(&mut self, id: u16, px: u16) -> Option<GlyphInfo> {
        self.find_mask((id, px)).map(|(i, mut info)| {
            self.touch(i);
            info.page = i as u16;
            info
        })
    }
}

impl Default for GlyphAtlasSet {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::text::Font;

    fn test_font() -> fontdue::Font {
        Font::embedded_mono().inner().clone()
    }

    /// 容量锁（2026-12-16 报修：隐私页缺字、切历史会话正文空白）：默认图集
    /// 不得退回 1024²（8 张内嵌脸 + 长会话累积下很快打满）。
    #[test]
    fn default_atlas_size_is_2048() {
        assert_eq!(GlyphAtlas::DEFAULT_SIZE, 2048);
        assert_eq!(GlyphAtlas::new().size(), 2048);
    }

    #[test]
    fn two_glyphs_no_overlap() {
        let font = test_font();
        let mut atlas = GlyphAtlas::new();
        let a = atlas
            .get_or_rasterize(FontFamily::Mono, &font, '你', 16)
            .unwrap();
        let b = atlas
            .get_or_rasterize(FontFamily::Mono, &font, '好', 16)
            .unwrap();
        // 矩形不相交
        let overlap = a.uv_min.0 < b.uv_max.0
            && b.uv_min.0 < a.uv_max.0
            && a.uv_min.1 < b.uv_max.1
            && b.uv_min.1 < a.uv_max.1;
        assert!(!overlap, "两个字形的图集区域不得重叠：{a:?} {b:?}");
        assert!(a.width > 0 && b.width > 0);
    }

    #[test]
    fn cache_hit_rasterizes_once() {
        let font = test_font();
        let mut atlas = GlyphAtlas::new();
        let first = atlas
            .get_or_rasterize(FontFamily::Mono, &font, '世', 16)
            .unwrap();
        let second = atlas
            .get_or_rasterize(FontFamily::Mono, &font, '世', 16)
            .unwrap();
        assert_eq!(first, second);
        assert_eq!(atlas.glyph_count(), 1);
        // 不同字号是不同缓存项
        atlas
            .get_or_rasterize(FontFamily::Mono, &font, '世', 24)
            .unwrap();
        assert_eq!(atlas.glyph_count(), 2);
    }

    #[test]
    fn family_keyed_cache_keeps_faces_apart() {
        // 同一字形、同一字号, 两族必须各缓存一条 —— 键漏族会让正文串回等宽脸。
        let mono = Font::embedded_mono().inner().clone();
        let reading = Font::embedded_reading().inner().clone();
        let mut atlas = GlyphAtlas::new();
        let m = atlas
            .get_or_rasterize(FontFamily::Mono, &mono, 'W', 16)
            .unwrap();
        let r = atlas
            .get_or_rasterize(FontFamily::Reading, &reading, 'W', 16)
            .unwrap();
        assert_eq!(atlas.glyph_count(), 2, "两族各一条缓存");
        assert!(
            (m.advance - r.advance).abs() > 0.5,
            "两族 W 前进宽应不同: mono {} vs reading {}",
            m.advance,
            r.advance
        );
        // 同族再取是缓存命中, 不新增
        let again = atlas
            .get_or_rasterize(FontFamily::Reading, &reading, 'W', 16)
            .unwrap();
        assert_eq!(again, r);
        assert_eq!(atlas.glyph_count(), 2);
    }

    #[test]
    fn dirty_region_tracked_and_cleared() {
        let font = test_font();
        let mut atlas = GlyphAtlas::new();
        assert_eq!(atlas.take_dirty(), None);
        let a = atlas
            .get_or_rasterize(FontFamily::Mono, &font, '你', 16)
            .unwrap();
        let dirty = atlas.take_dirty().expect("栅格化后必须有脏区域");
        assert!(dirty.0 <= a.uv_min.0 && dirty.2 >= a.uv_max.0);
        assert_eq!(atlas.take_dirty(), None, "脏区域取走后必须清空");
    }

    #[test]
    fn atlas_full_reports_error() {
        let font = test_font();
        let mut atlas = GlyphAtlas::with_size(8); // 微型图集
        let result = atlas.get_or_rasterize(FontFamily::Mono, &font, '你', 16);
        assert!(matches!(result, Err(AtlasError::Full { .. })));
    }

    #[test]
    fn space_glyph_uses_no_atlas_space() {
        let font = test_font();
        let mut atlas = GlyphAtlas::new();
        let info = atlas
            .get_or_rasterize(FontFamily::Mono, &font, ' ', 16)
            .unwrap();
        assert_eq!(info.width, 0);
        assert!(info.advance > 0.0, "空格必须有前进宽度");
        assert_eq!(atlas.take_dirty(), None, "无位图字形不产生脏区域");
    }

    #[test]
    fn glyph_bearing_y_points_to_bitmap_top() {
        let font = test_font();
        let mut atlas = GlyphAtlas::new();
        let info = atlas
            .get_or_rasterize(FontFamily::Mono, &font, 'A', 16)
            .unwrap();
        let (metrics, _) = font.rasterize('A', 16.0);
        assert_eq!(
            info.bearing_y,
            metrics.ymin + metrics.height as i32,
            "bearing_y 必须指向位图顶边 (基线以上)"
        );
        assert!(info.bearing_y > 0, "顶边必须在基线之上");
    }

    // ---- 图标掩码 (IconPark) ----

    #[test]
    fn mask_inserts_caches_and_copies_pixels() {
        let mut atlas = GlyphAtlas::with_size(64);
        let mut data = vec![0u8; 16 * 16];
        data[0] = 255;
        data[16 * 16 - 1] = 128;

        let first = atlas.get_or_insert_mask(7, 16, 16, 16, &data).unwrap();
        assert_eq!(first.width, 16);
        assert_eq!(first.height, 16);
        assert_eq!(first.bearing_x, 0);
        assert_eq!(first.bearing_y, 0);
        assert_eq!(first.advance, 16.0);
        assert_eq!(atlas.mask_count(), 1);

        // 缓存命中：同键同信息，不重复占图集
        let second = atlas.get_or_insert_mask(7, 16, 16, 16, &data).unwrap();
        assert_eq!(first, second);
        assert_eq!(atlas.mask_count(), 1);
    }

    #[test]
    fn mask_uv_keeps_one_pixel_padding_and_copies_rows() {
        let mut atlas = GlyphAtlas::with_size(64);
        let data = vec![64u8; 12 * 12];
        let info = atlas.get_or_insert_mask(3, 12, 12, 12, &data).unwrap();
        assert!(
            info.uv_min.0 >= 1 && info.uv_min.1 >= 1,
            "UV 必须留 1px 内边距"
        );
        let atlas_w = atlas.size() as usize;
        for row in 0..12usize {
            let start = (info.uv_min.1 as usize + row) * atlas_w + info.uv_min.0 as usize;
            assert!(
                atlas.pixels()[start..start + 12].iter().all(|&p| p == 64),
                "第 {row} 行掩码像素必须原样拷入图集"
            );
        }
    }

    #[test]
    fn mask_dirty_region_covers_padding() {
        let mut atlas = GlyphAtlas::with_size(64);
        let data = vec![255u8; 10 * 10];
        let info = atlas.get_or_insert_mask(1, 10, 10, 10, &data).unwrap();
        let (min_x, min_y, max_x, max_y) = atlas.take_dirty().expect("掩码插入必须有脏区");
        assert!(min_x < info.uv_min.0);
        assert!(min_y < info.uv_min.1);
        assert!(max_x > info.uv_max.0);
        assert!(max_y > info.uv_max.1);
    }

    #[test]
    fn mask_full_atlas_reports_full_mask_error() {
        let mut atlas = GlyphAtlas::with_size(8);
        let data = vec![255u8; 16 * 16];
        let result = atlas.get_or_insert_mask(1, 16, 16, 16, &data);
        assert!(matches!(result, Err(AtlasError::FullMask { .. })));
    }

    #[test]
    fn mask_with_wrong_data_len_is_rejected() {
        let mut atlas = GlyphAtlas::with_size(64);
        let data = vec![255u8; 10];
        let result = atlas.get_or_insert_mask(1, 16, 16, 16, &data);
        assert!(matches!(result, Err(AtlasError::InvalidMask { .. })));
    }

    #[test]
    fn get_mask_returns_none_then_some() {
        let mut atlas = GlyphAtlas::with_size(64);
        assert!(atlas.get_mask(1, 16).is_none());
        let data = vec![255u8; 16 * 16];
        let info = atlas.get_or_insert_mask(1, 16, 16, 16, &data).unwrap();
        assert_eq!(atlas.get_mask(1, 16), Some(info));
    }

    // ---- 掩码缩放 ----

    #[test]
    fn resize_alpha_scales_2x2_to_4x4() {
        let src = [0u8, 255, 255, 0];
        let out = resize_alpha(&src, 2, 2, 4, 4);
        assert_eq!(out.len(), 16);
        assert!(out.iter().any(|&p| p > 0), "缩放后必须有覆盖");
    }

    #[test]
    fn resize_alpha_same_size_is_identity() {
        let src = [1u8, 2, 3, 4, 5, 6, 7, 8, 9];
        let out = resize_alpha(&src, 3, 3, 3, 3);
        assert_eq!(out, src);
    }

    #[test]
    fn resize_alpha_zero_size_is_empty() {
        assert!(resize_alpha(&[1, 2, 3, 4], 2, 2, 0, 4).is_empty());
        assert!(resize_alpha(&[1, 2, 3, 4], 2, 2, 4, 0).is_empty());
    }

    #[test]
    fn resize_alpha_rejects_short_input() {
        assert!(resize_alpha(&[1, 2, 3], 2, 2, 4, 4).is_empty());
    }

    // ---- 多页池 + LRU 页驱逐（SPEC-glyph-atlas-pages-2026-12-17）----

    fn reading_font() -> fontdue::Font {
        Font::embedded_reading().inner().clone()
    }

    #[test]
    fn set_spills_to_new_pages_and_caches_keys() {
        let font = reading_font();
        let mut set = GlyphAtlasSet::with_limits(24, 3);
        let a = set
            .get_or_rasterize(FontFamily::Reading, &font, '甲', 16)
            .unwrap();
        let b = set
            .get_or_rasterize(FontFamily::Reading, &font, '乙', 16)
            .unwrap();
        assert_eq!(
            set.page_count(),
            2,
            "24px 页只能容一个 16px 字形，第二字应溢出新页"
        );
        assert_ne!(a.page, b.page, "跨页页号不同");
        assert_eq!(a.page, 0);
        assert_eq!(b.page, 1);
        assert!(
            a.uv_max.0 <= 24 && a.uv_max.1 <= 24 && b.uv_max.0 <= 24 && b.uv_max.1 <= 24,
            "UV 仍须落在页内: {a:?} {b:?}"
        );
        assert_eq!(set.glyph_count(), 2, "glyph_count 跨页汇总");
        // 同键命中同页同 UV，不重复占位。
        let a2 = set
            .get_or_rasterize(FontFamily::Reading, &font, '甲', 16)
            .unwrap();
        assert_eq!(a2, a);
        assert_eq!(set.page_count(), 2);
        assert_eq!(set.glyph_count(), 2);
    }

    #[test]
    fn lru_evicts_oldest_unused_page_and_protects_current_frame() {
        let font = reading_font();
        let mut set = GlyphAtlasSet::with_limits(24, 2);
        let a = set
            .get_or_rasterize(FontFamily::Reading, &font, '甲', 16)
            .unwrap();
        let b = set
            .get_or_rasterize(FontFamily::Reading, &font, '乙', 16)
            .unwrap();
        assert_eq!(set.page_count(), 2);
        assert_ne!(a.page, b.page);
        // 同帧全部页被触碰：不得驱逐本帧页（否则已推实例会采到新内容）。
        let full = set.get_or_rasterize(FontFamily::Reading, &font, '丙', 16);
        assert!(
            matches!(full, Err(AtlasError::Full { ch: '丙', .. })),
            "同帧满页应返回 Full 而非驱逐: {full:?}"
        );
        assert_eq!(set.page_count(), 2);
        assert_eq!(set.glyph_count(), 2, "帧内保护下旧键必须仍缓存");
        // 下一帧：驱逐最久未用页（'甲' 页），新字形落入该页；'乙' 页保留。
        set.next_frame();
        let c = set
            .get_or_rasterize(FontFamily::Reading, &font, '丙', 16)
            .unwrap();
        assert_eq!(set.page_count(), 2, "不得超页上限");
        assert_eq!(c.page, a.page, "应驱逐最旧使用的页");
        assert_eq!(set.glyph_count(), 2, "被逐页旧键失效，页内只余新字形");
        let b2 = set
            .get_or_rasterize(FontFamily::Reading, &font, '乙', 16)
            .unwrap();
        assert_eq!(b2, b, "最近页保留，同键命中同 UV");
        assert_eq!(set.page_count(), 2);
        // 再来一帧：'甲' 重新入池，页数仍封顶。
        set.next_frame();
        let a2 = set
            .get_or_rasterize(FontFamily::Reading, &font, '甲', 16)
            .unwrap();
        assert_eq!(set.page_count(), 2);
        assert_eq!(set.glyph_count(), 2);
        assert_eq!(a2.page, a.page, "仍驱逐最旧使用的页");
    }

    #[test]
    fn set_masks_share_pages_and_lru() {
        let mut set = GlyphAtlasSet::with_limits(32, 2);
        let data = vec![255u8; 28 * 28];
        let m1 = set.get_or_insert_mask(1, 28, 28, 28, &data).unwrap();
        let m2 = set.get_or_insert_mask(2, 28, 28, 28, &data).unwrap();
        assert_ne!(m1.page, m2.page, "图标掩码同样跨页");
        assert_eq!(set.page_count(), 2);
        assert_eq!(set.mask_count(), 2);
        assert_eq!(set.mask_ids(), vec![1, 2]);
        assert_eq!(set.get_mask(1, 28).map(|m| m.page), Some(m1.page));
        // 再命中页 1 使页 1 成为最近（命中均刷新 recency）→ 下一帧驱逐页 0。
        assert_eq!(set.get_mask(2, 28).map(|m| m.page), Some(m2.page));
        let full = set.get_or_insert_mask(3, 28, 28, 28, &data);
        assert!(matches!(full, Err(AtlasError::FullMask { .. })));
        set.next_frame();
        let m3 = set.get_or_insert_mask(3, 28, 28, 28, &data).unwrap();
        assert_eq!(set.page_count(), 2);
        assert_eq!(m3.page, m1.page, "驱逐最早使用的页");
        assert_eq!(set.mask_ids(), vec![2, 3], "被逐页旧掩码失效");
        // 非法掩码不建页、不驱逐。
        let mut empty = GlyphAtlasSet::with_limits(32, 2);
        assert!(matches!(
            empty.get_or_insert_mask(9, 1, 10, 10, &[0u8; 4]),
            Err(AtlasError::InvalidMask { .. })
        ));
        assert_eq!(empty.page_count(), 0);
    }

    /// 评审 Required：`get_mask` 命中必须刷新页使用时间——同帧已推图标实例
    /// 引用的页不得被后续驱逐重置。
    #[test]
    fn get_mask_hit_refreshes_page_recency_and_protects_same_frame() {
        let mut set = GlyphAtlasSet::with_limits(32, 2);
        let data = vec![255u8; 28 * 28];
        let m1 = set.get_or_insert_mask(1, 28, 28, 28, &data).unwrap();
        let m2 = set.get_or_insert_mask(2, 28, 28, 28, &data).unwrap();
        assert_ne!(m1.page, m2.page);
        set.next_frame();
        // 同帧先命中图标 1（页 0）→ 必须刷新页 0 时间。
        assert_eq!(set.get_mask(1, 28).map(|m| m.page), Some(m1.page));
        let m3 = set.get_or_insert_mask(3, 28, 28, 28, &data).unwrap();
        assert_eq!(m3.page, m2.page, "应驱逐本帧未触碰的页 1");
        assert_eq!(
            set.get_mask(1, 28).map(|m| m.page),
            Some(m1.page),
            "已命中/已推实例的页 0 不得被驱逐"
        );
        assert!(set.get_mask(2, 28).is_none(), "被逐页 1 旧掩码失效");
    }

    /// 每页独立脏区：插入只脏对应页；被逐替换页新写入只脏新字形区域。
    #[test]
    fn set_tracks_dirty_per_page() {
        let font = reading_font();
        let mut set = GlyphAtlasSet::with_limits(24, 2);
        let a = set
            .get_or_rasterize(FontFamily::Reading, &font, '甲', 16)
            .unwrap();
        let d0 = set.take_dirty(0).expect("页 0 应有脏区");
        assert!(d0.0 <= a.uv_min.0 && d0.2 >= a.uv_max.0);
        assert!(set.take_dirty(1).is_none());
        let b = set
            .get_or_rasterize(FontFamily::Reading, &font, '乙', 16)
            .unwrap();
        assert_ne!(a.page, b.page);
        let d1 = set.take_dirty(1).expect("页 1 应有脏区");
        assert!(d1.0 <= b.uv_min.0 && d1.2 >= b.uv_max.0);
        assert!(set.take_dirty(0).is_none(), "页 0 脏区已取走");
        set.next_frame();
        let c = set
            .get_or_rasterize(FontFamily::Reading, &font, '丙', 16)
            .unwrap();
        assert_eq!(c.page, a.page, "驱逐最旧页 0");
        let d0b = set.take_dirty(0).expect("被逐替换页的新写入应有脏区");
        assert!(d0b.0 <= c.uv_min.0 && d0b.2 >= c.uv_max.0);
        assert!(set.take_dirty(1).is_none(), "未触碰页 1 不产生新脏区");
    }

    /// 评审 Optional 回归锁：同帧连续两次驱逐的置换页都必须盖当前帧戳，
    /// 第三次缺页应返回 Full（不得回逐已推实例引用的页）。
    #[test]
    fn replacement_pages_are_stamped_in_current_frame() {
        let font = reading_font();
        let mut set = GlyphAtlasSet::with_limits(24, 2);
        let a = set
            .get_or_rasterize(FontFamily::Reading, &font, '甲', 16)
            .unwrap();
        let b = set
            .get_or_rasterize(FontFamily::Reading, &font, '乙', 16)
            .unwrap();
        assert_ne!(a.page, b.page);
        set.next_frame();
        let c = set
            .get_or_rasterize(FontFamily::Reading, &font, '丙', 16)
            .unwrap();
        let d = set
            .get_or_rasterize(FontFamily::Reading, &font, '丁', 16)
            .unwrap();
        assert_ne!(c.page, d.page, "同帧两次驱逐应置换两页");
        assert_eq!(set.page_count(), 2);
        let third = set.get_or_rasterize(FontFamily::Reading, &font, '戊', 16);
        assert!(
            matches!(third, Err(AtlasError::Full { ch: '戊', .. })),
            "两页均已本帧盖戳，第三次缺页不得再逐: {third:?}"
        );
        assert_eq!(
            set.get_or_rasterize(FontFamily::Reading, &font, '丙', 16)
                .unwrap(),
            c
        );
        assert_eq!(
            set.get_or_rasterize(FontFamily::Reading, &font, '丁', 16)
                .unwrap(),
            d
        );
    }

    /// 评审 Optional 回归锁：置换页用的是临时空图集，插入失败（字形/掩码
    /// 大于空页）时受害页必须原样保留。
    #[test]
    fn failed_insert_keeps_previous_page_intact() {
        let font = reading_font();
        let mut set = GlyphAtlasSet::with_limits(24, 1);
        let a = set
            .get_or_rasterize(FontFamily::Reading, &font, '甲', 16)
            .unwrap();
        set.next_frame();
        // 64px 大字放不进 24px 空页：置换插入失败，旧页不得被清/替换。
        let big = set.get_or_rasterize(FontFamily::Reading, &font, '甲', 64);
        assert!(matches!(big, Err(AtlasError::Full { .. })), "{big:?}");
        assert_eq!(set.page_count(), 1);
        assert_eq!(set.glyph_count(), 1);
        let a2 = set
            .get_or_rasterize(FontFamily::Reading, &font, '甲', 16)
            .unwrap();
        assert_eq!(a2, a, "失败插入不得破坏受害页");
    }
}
