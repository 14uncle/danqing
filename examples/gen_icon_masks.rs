//! @author 十四叔
//! @date 2026/12/08

//! 把 IconPark outline SVG 栅格化成 64×64 A8 掩码，并输出预览图。
//!
//! ```bash
//! cargo run --example gen_icon_masks
//! ```
//!
//! 输出：
//! - `assets/icons/iconpark/masks/<id>.a8`（64×64，行主序 alpha）
//! - `target/tmp/iconpark-preview.png`（60 图标预览，浅底黑图标）

use std::path::PathBuf;

use image::{Rgba, RgbaImage};
use resvg::tiny_skia::{Pixmap, Transform};
use resvg::usvg::{Options, Tree};

const MASK_PX: u32 = 64;
const PREVIEW_COLS: u32 = 10;
const PREVIEW_PAD: u32 = 8;
const PREVIEW_BG: u8 = 245;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let iconpark = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("assets/icons/iconpark");
    let svg_dir = iconpark.join("svg");
    let mask_dir = iconpark.join("masks");
    std::fs::create_dir_all(&mask_dir)?;

    let mut svg_paths: Vec<PathBuf> = std::fs::read_dir(&svg_dir)?
        .filter_map(|entry| entry.ok())
        .map(|entry| entry.path())
        .filter(|path| path.extension().and_then(|ext| ext.to_str()) == Some("svg"))
        .collect();
    svg_paths.sort();

    let rows = (svg_paths.len() as u32).div_ceil(PREVIEW_COLS);
    let preview_w = PREVIEW_COLS * (MASK_PX + PREVIEW_PAD) + PREVIEW_PAD;
    let preview_h = rows * (MASK_PX + PREVIEW_PAD) + PREVIEW_PAD;
    let mut preview = RgbaImage::from_pixel(
        preview_w,
        preview_h,
        Rgba([PREVIEW_BG, PREVIEW_BG, PREVIEW_BG, 255]),
    );

    for (index, svg_path) in svg_paths.iter().enumerate() {
        let id = svg_path
            .file_stem()
            .and_then(|stem| stem.to_str())
            .expect("SVG 文件名");
        let svg = std::fs::read_to_string(svg_path)?;
        let tree = Tree::from_str(&svg, &Options::default())?;

        let mut pixmap = Pixmap::new(MASK_PX, MASK_PX).expect("创建 64×64 pixmap");
        let scale = MASK_PX as f32 / tree.size().width();
        resvg::render(
            &tree,
            Transform::from_scale(scale, scale),
            &mut pixmap.as_mut(),
        );

        let data = pixmap.data();
        let mut mask = Vec::with_capacity((MASK_PX * MASK_PX) as usize);
        for pixel in data.chunks_exact(4) {
            mask.push(pixel[3]);
        }
        std::fs::write(mask_dir.join(format!("{id}.a8")), &mask)?;

        let col = index as u32 % PREVIEW_COLS;
        let row = index as u32 / PREVIEW_COLS;
        let ox = PREVIEW_PAD + col * (MASK_PX + PREVIEW_PAD);
        let oy = PREVIEW_PAD + row * (MASK_PX + PREVIEW_PAD);
        for y in 0..MASK_PX {
            for x in 0..MASK_PX {
                let alpha = u32::from(mask[(y * MASK_PX + x) as usize]);
                let value = (u32::from(PREVIEW_BG) * (255 - alpha) / 255) as u8;
                preview.put_pixel(ox + x, oy + y, Rgba([value, value, value, 255]));
            }
        }
    }

    let preview_path =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("target/tmp/iconpark-preview.png");
    if let Some(parent) = preview_path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    preview.save(&preview_path)?;

    println!(
        "generated {} masks -> {}",
        svg_paths.len(),
        mask_dir.display()
    );
    println!("preview -> {}", preview_path.display());
    Ok(())
}
