//! @author 十四叔
//! @date 2026/12/08

//! 把 IconPark outline SVG 与框架自绘窗口 SVG 栅格化成 64×64 A8 掩码，并输出预览图。
//!
//! ```bash
//! cargo run --example gen_icon_masks
//! ```
//!
//! 输出：
//! - `assets/icons/iconpark/masks/<id>.a8`（64×64，行主序 alpha）
//! - `assets/icons/window/<id>.a8`（框架自绘窗口图标，同口径）
//! - `target/tmp/iconpark-preview.png`（全量图标预览，浅底黑图标）

use std::path::PathBuf;

use image::{Rgba, RgbaImage};
use resvg::tiny_skia::{Pixmap, Transform};
use resvg::usvg::{Options, Tree};

const MASK_PX: u32 = 64;
const PREVIEW_COLS: u32 = 10;
const PREVIEW_PAD: u32 = 8;
const PREVIEW_BG: u8 = 245;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let icons_root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("assets/icons");
    let iconpark = icons_root.join("iconpark");
    std::fs::create_dir_all(iconpark.join("masks"))?;

    // (SVG 源, 掩码输出)：IconPark 图标 + 框架自绘窗口图标。
    let mut jobs: Vec<(PathBuf, PathBuf)> = Vec::new();
    for (svg_dir, mask_dir) in [
        (iconpark.join("svg"), iconpark.join("masks")),
        (icons_root.join("window"), icons_root.join("window")),
    ] {
        if !svg_dir.is_dir() {
            continue;
        }
        std::fs::create_dir_all(&mask_dir)?;
        let mut svgs: Vec<PathBuf> = std::fs::read_dir(&svg_dir)?
            .filter_map(|entry| entry.ok())
            .map(|entry| entry.path())
            .filter(|path| path.extension().and_then(|ext| ext.to_str()) == Some("svg"))
            .collect();
        svgs.sort();
        for svg in svgs {
            let stem = svg
                .file_stem()
                .and_then(|stem| stem.to_str())
                .expect("SVG 文件名")
                .to_string();
            jobs.push((svg, mask_dir.join(format!("{stem}.a8"))));
        }
    }

    let rows = (jobs.len() as u32).div_ceil(PREVIEW_COLS);
    let preview_w = PREVIEW_COLS * (MASK_PX + PREVIEW_PAD) + PREVIEW_PAD;
    let preview_h = rows * (MASK_PX + PREVIEW_PAD) + PREVIEW_PAD;
    let mut preview = RgbaImage::from_pixel(
        preview_w,
        preview_h,
        Rgba([PREVIEW_BG, PREVIEW_BG, PREVIEW_BG, 255]),
    );

    for (index, (svg_path, mask_path)) in jobs.iter().enumerate() {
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
        std::fs::write(mask_path, &mask)?;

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
        "generated {} masks -> {} (+ assets/icons/window)",
        jobs.len(),
        iconpark.join("masks").display()
    );
    println!("preview -> {}", preview_path.display());
    Ok(())
}
