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
    /// 新字形永久缺失（隐私页缺字、切历史会话正文空白）。扩到 2048²（面积 ×4）
    /// 并配合 `TextBatch` 的溢出帧边界重建兜底（hidpi-scale R1 预案）。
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
        if let Some(info) = self.glyphs.get(&key) {
            return Ok(*info);
        }

        let (metrics, bitmap) = font.rasterize(ch, f32::from(px));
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
        if let Some(info) = self.masks.get(&key) {
            return Ok(*info);
        }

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
        };
        self.masks.insert(key, info);
        Ok(info)
    }

    /// 查已缓存图标掩码（不插入）。
    pub fn get_mask(&self, id: u16, px: u16) -> Option<GlyphInfo> {
        self.masks.get(&(id, px)).copied()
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
}
