//! @author 十四叔
//! @date 2026/12/08

//! IconPark 资产完整性：manifest ↔ SVG ↔ A8 掩码。

use std::path::PathBuf;

use danqing::widget::IconKind;

fn iconpark_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("assets/icons/iconpark")
}

fn manifest_entries() -> Vec<(String, String)> {
    let text = std::fs::read_to_string(iconpark_dir().join("manifest.txt")).expect("manifest");
    text.lines()
        .map(str::trim)
        .filter(|line| !line.is_empty() && !line.starts_with('#'))
        .map(|line| {
            let (kind, id) = line.split_once('=').expect("manifest line 应为 Kind=id");
            (kind.trim().to_string(), id.trim().to_string())
        })
        .collect()
}

#[test]
fn manifest_has_sixty_eight_entries() {
    assert_eq!(manifest_entries().len(), 68, "图标清单应为 68 项");
}

#[test]
fn manifest_order_matches_icon_kind_all() {
    let manifest: Vec<String> = manifest_entries()
        .into_iter()
        .map(|(kind, _)| kind)
        .collect();
    let all: Vec<String> = IconKind::ALL
        .iter()
        .map(|kind| format!("{kind:?}"))
        .collect();
    assert_eq!(manifest, all, "manifest 顺序必须与 IconKind::ALL 一致");
}

#[test]
fn every_manifest_entry_has_svg_and_mask() {
    for (kind, id) in manifest_entries() {
        let (svg, mask_path) = if let Some(rel) = id.strip_prefix('!') {
            // 框架自绘窗口图标：assets/icons/<rel>.svg / .a8
            let base = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("assets/icons");
            (
                base.join(format!("{rel}.svg")),
                base.join(format!("{rel}.a8")),
            )
        } else {
            (
                iconpark_dir().join("svg").join(format!("{id}.svg")),
                iconpark_dir().join("masks").join(format!("{id}.a8")),
            )
        };
        assert!(svg.exists(), "{kind}: 缺少 SVG {}", svg.display());

        let data = std::fs::read(&mask_path)
            .unwrap_or_else(|err| panic!("{kind}: 缺少掩码 {}: {err}", mask_path.display()));
        assert_eq!(
            data.len(),
            64 * 64,
            "{kind}: 掩码必须是 64×64 A8（{} bytes）",
            mask_path.display()
        );
        assert!(
            data.iter().any(|&alpha| alpha > 0),
            "{kind}: 掩码全透明（{}）",
            mask_path.display()
        );
    }
}
