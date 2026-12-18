//! @author 十四叔
//! @date 2026/07/19

//! 集成测试:验证仓库 `assets/` 下的视觉与音频资产已就位。

use std::path::PathBuf;

fn assets_dir() -> PathBuf {
    PathBuf::from("assets")
}

#[test]
fn logo_svg_exists() {
    let path = assets_dir().join("logo").join("logo.svg");
    assert!(path.exists(), "LOGO SVG 源文件应存在: {}", path.display());
    let meta = std::fs::metadata(&path).unwrap();
    assert!(
        meta.len() > 0,
        "LOGO SVG 源文件不应为空: {}",
        path.display()
    );
}

#[test]
fn logo_pngs_exist() {
    let logo_dir = assets_dir().join("logo");
    for size in [16_u32, 24, 32, 48, 256] {
        let path = logo_dir.join(format!("logo_{size}.png"));
        assert!(path.exists(), "LOGO PNG 应存在: {}", path.display());
        let meta = std::fs::metadata(&path).unwrap();
        assert!(meta.len() > 0, "LOGO PNG 不应为空: {}", path.display());
    }
}

#[test]
fn logo_ico_exists() {
    let path = assets_dir().join("logo").join("logo.ico");
    assert!(path.exists(), "logo.ico 应存在: {}", path.display());
    let meta = std::fs::metadata(&path).unwrap();
    assert!(meta.len() > 0, "logo.ico 不应为空");
}

#[test]
fn background_images_exist() {
    let bg_dir = assets_dir().join("background");
    for name in ["gradient.png", "glow.png", "noise.png"] {
        let path = bg_dir.join(name);
        assert!(path.exists(), "背景图应存在: {}", path.display());
        let meta = std::fs::metadata(&path).unwrap();
        assert!(meta.len() > 0, "背景图不应为空: {}", path.display());
    }
}

#[test]
fn ofl_mono_font_exists() {
    let path = assets_dir().join("fonts").join("ofl-mono.ttf");
    assert!(path.exists(), "内嵌等宽字体应存在: {}", path.display());
    let meta = std::fs::metadata(&path).unwrap();
    assert!(meta.len() > 0, "内嵌等宽字体不应为空");
    assert!(
        meta.len() <= 3 * 1024 * 1024,
        "内嵌等宽字体应控制在 3 MB 以内, 实际 {} 字节",
        meta.len()
    );
}

#[test]
fn ofl_reading_font_exists_and_within_size_budget() {
    let path = assets_dir().join("fonts").join("ofl-reading.ttf");
    assert!(path.exists(), "内嵌正文字体应存在: {}", path.display());
    let meta = std::fs::metadata(&path).unwrap();
    assert!(meta.len() > 0, "内嵌正文字体不应为空");
    assert!(
        meta.len() <= 3 * 1024 * 1024,
        "内嵌正文字体应控制在 3 MB 以内, 实际 {} 字节",
        meta.len()
    );
}

/// 读字体文件某 SFNT 表内指定偏移处的 u16（大端）。
///
/// SFNT 头 0..4 版本、4..6 numTables，表记录自 12 起每条 16 字节
/// （tag 4 + checksum 4 + offset 4 + length 4）；field_off 为表内字节偏移。
fn sfnt_u16(path: &std::path::Path, table: &[u8; 4], field_off: usize) -> u16 {
    let data = std::fs::read(path).unwrap();
    let u16_at = |off: usize| u16::from_be_bytes([data[off], data[off + 1]]);
    let u32_at = |off: usize| {
        u32::from_be_bytes([data[off], data[off + 1], data[off + 2], data[off + 3]]) as usize
    };
    let num_tables = u16_at(4) as usize;
    let table_off = (0..num_tables)
        .map(|i| 12 + i * 16)
        .find(|&rec| &data[rec..rec + 4] == table)
        .map(|rec| u32_at(rec + 8))
        .unwrap_or_else(|| panic!("字体应含 {} 表", String::from_utf8_lossy(table)));
    u16_at(table_off + field_off)
}

/// 读字体文件 OS/2 表的 `usWeightClass`（字重档，400 = Regular，600 = SemiBold，
/// 700 = Bold）。
///
/// OS/2 表内 version 0..2、xAvgCharWidth 2..4、usWeightClass 4..6、fsSelection 62..64。
fn os2_weight_class(path: &std::path::Path) -> u16 {
    sfnt_u16(path, b"OS/2", 4)
}

/// 读 OS/2 表 `fsSelection`（bit0 = ITALIC）。
fn os2_fs_selection(path: &std::path::Path) -> u16 {
    sfnt_u16(path, b"OS/2", 62)
}

/// 读 head 表 `macStyle`（bit1 = italic）。
fn head_mac_style(path: &std::path::Path) -> u16 {
    sfnt_u16(path, b"head", 44)
}

/// 字重锁（SPEC-reading-weight-2026-12-15）：正文 Reading 脸须为 SemiBold
/// （OS/2 usWeightClass = 600）——与默认 UI 等宽脸（ofl-mono.ttf，同为
/// SemiBold）字重齐平，消除「左粗右细」。
#[test]
fn ofl_reading_font_weight_is_semibold() {
    let path = assets_dir().join("fonts").join("ofl-reading.ttf");
    let weight = os2_weight_class(&path);
    assert_eq!(
        weight, 600,
        "正文 Reading 脸应为 SemiBold (usWeightClass 600)，实际 {weight}"
    );
}

/// 资产就位（SPEC-reading-bold-2026-12-15）：正文真 Bold 脸存在且 ≤3MB。
#[test]
fn ofl_reading_bold_font_exists_and_within_size_budget() {
    let path = assets_dir().join("fonts").join("ofl-reading-bold.ttf");
    assert!(path.exists(), "内嵌正文粗体应存在: {}", path.display());
    let meta = std::fs::metadata(&path).unwrap();
    assert!(meta.len() > 0, "内嵌正文粗体不应为空");
    assert!(
        meta.len() <= 3 * 1024 * 1024,
        "内嵌正文粗体应控制在 3 MB 以内, 实际 {} 字节",
        meta.len()
    );
}

/// 字重锁（SPEC-reading-bold-2026-12-15）：正文粗体脸须为 Bold
/// （OS/2 usWeightClass = 700），替换 faux-bold 双绘。
#[test]
fn ofl_reading_bold_font_weight_is_bold() {
    let path = assets_dir().join("fonts").join("ofl-reading-bold.ttf");
    let weight = os2_weight_class(&path);
    assert_eq!(
        weight, 700,
        "正文粗体脸应为 Bold (usWeightClass 700)，实际 {weight}"
    );
}

/// 资产就位（SPEC-ui-type-hierarchy-2026-12-15）：次要信息轻脸存在且 ≤3MB。
#[test]
fn ofl_reading_regular_font_exists_and_within_size_budget() {
    let path = assets_dir().join("fonts").join("ofl-reading-regular.ttf");
    assert!(path.exists(), "内嵌正文轻脸应存在: {}", path.display());
    let meta = std::fs::metadata(&path).unwrap();
    assert!(meta.len() > 0, "内嵌正文轻脸不应为空");
    assert!(
        meta.len() <= 3 * 1024 * 1024,
        "内嵌正文轻脸应控制在 3 MB 以内, 实际 {} 字节",
        meta.len()
    );
}

/// 字重锁（SPEC-ui-type-hierarchy-2026-12-15）：轻脸须为 Regular
/// （OS/2 usWeightClass = 400），UI 三层字重的最低档。
#[test]
fn ofl_reading_regular_font_weight_is_regular() {
    let path = assets_dir().join("fonts").join("ofl-reading-regular.ttf");
    let weight = os2_weight_class(&path);
    assert_eq!(
        weight, 400,
        "正文轻脸应为 Regular (usWeightClass 400)，实际 {weight}"
    );
}

/// 资产就位（SPEC-reading-italic-2026-12-16）：正文斜体脸存在且 ≤3MB。
#[test]
fn ofl_reading_italic_font_exists_and_within_size_budget() {
    let path = assets_dir().join("fonts").join("ofl-reading-italic.ttf");
    assert!(path.exists(), "内嵌正文斜体应存在: {}", path.display());
    let meta = std::fs::metadata(&path).unwrap();
    assert!(meta.len() > 0, "内嵌正文斜体不应为空");
    assert!(
        meta.len() <= 3 * 1024 * 1024,
        "内嵌正文斜体应控制在 3 MB 以内, 实际 {} 字节",
        meta.len()
    );
}

/// 斜体锁（SPEC-reading-italic-2026-12-16）：正文斜体须为 SemiBold Italic
/// （usWeightClass 600 + OS/2 fsSelection ITALIC 位 + head macStyle italic 位）。
#[test]
fn ofl_reading_italic_font_is_italic_semibold() {
    let path = assets_dir().join("fonts").join("ofl-reading-italic.ttf");
    let weight = os2_weight_class(&path);
    assert_eq!(
        weight, 600,
        "正文斜体应为 SemiBold (usWeightClass 600)，实际 {weight}"
    );
    assert_ne!(
        os2_fs_selection(&path) & 1,
        0,
        "正文斜体的 OS/2 fsSelection ITALIC 位应为真"
    );
    assert_ne!(
        head_mac_style(&path) & 2,
        0,
        "正文斜体的 head macStyle italic 位应为真"
    );
}

/// 资产就位（SPEC-reading-italic-2026-12-16）：正文粗斜体脸存在且 ≤3MB。
#[test]
fn ofl_reading_bold_italic_font_exists_and_within_size_budget() {
    let path = assets_dir()
        .join("fonts")
        .join("ofl-reading-bold-italic.ttf");
    assert!(path.exists(), "内嵌正文粗斜体应存在: {}", path.display());
    let meta = std::fs::metadata(&path).unwrap();
    assert!(meta.len() > 0, "内嵌正文粗斜体不应为空");
    assert!(
        meta.len() <= 3 * 1024 * 1024,
        "内嵌正文粗斜体应控制在 3 MB 以内, 实际 {} 字节",
        meta.len()
    );
}

/// 粗斜锁（SPEC-reading-italic-2026-12-16）：正文粗斜体须为 Bold Italic
/// （usWeightClass 700 + OS/2 fsSelection ITALIC 位 + head macStyle italic 位）。
#[test]
fn ofl_reading_bold_italic_font_is_italic_bold() {
    let path = assets_dir()
        .join("fonts")
        .join("ofl-reading-bold-italic.ttf");
    let weight = os2_weight_class(&path);
    assert_eq!(
        weight, 700,
        "正文粗斜体应为 Bold (usWeightClass 700)，实际 {weight}"
    );
    assert_ne!(
        os2_fs_selection(&path) & 1,
        0,
        "正文粗斜体的 OS/2 fsSelection ITALIC 位应为真"
    );
    assert_ne!(
        head_mac_style(&path) & 2,
        0,
        "正文粗斜体的 head macStyle italic 位应为真"
    );
}

/// 资产就位（SPEC-mono-bold-2026-12-15）：UI/代码真 Bold 脸存在且 ≤3MB。
#[test]
fn ofl_mono_bold_font_exists_and_within_size_budget() {
    let path = assets_dir().join("fonts").join("ofl-mono-bold.ttf");
    assert!(path.exists(), "内嵌等宽粗体应存在: {}", path.display());
    let meta = std::fs::metadata(&path).unwrap();
    assert!(meta.len() > 0, "内嵌等宽粗体不应为空");
    assert!(
        meta.len() <= 3 * 1024 * 1024,
        "内嵌等宽粗体应控制在 3 MB 以内, 实际 {} 字节",
        meta.len()
    );
}

/// 字重锁（SPEC-mono-bold-2026-12-15）：等宽粗体脸须为 Bold
/// （OS/2 usWeightClass = 700），替换 Mono 文档 faux-bold 双绘。
#[test]
fn ofl_mono_bold_font_weight_is_bold() {
    let path = assets_dir().join("fonts").join("ofl-mono-bold.ttf");
    let weight = os2_weight_class(&path);
    assert_eq!(
        weight, 700,
        "等宽粗体脸应为 Bold (usWeightClass 700)，实际 {weight}"
    );
}

/// 资产就位（SPEC-mono-regular-2026-12-16）：等宽轻脸存在且 ≤3MB。
#[test]
fn ofl_mono_regular_font_exists_and_within_size_budget() {
    let path = assets_dir().join("fonts").join("ofl-mono-regular.ttf");
    assert!(path.exists(), "内嵌等宽轻脸应存在: {}", path.display());
    let meta = std::fs::metadata(&path).unwrap();
    assert!(meta.len() > 0, "内嵌等宽轻脸不应为空");
    assert!(
        meta.len() <= 3 * 1024 * 1024,
        "内嵌等宽轻脸应控制在 3 MB 以内, 实际 {} 字节",
        meta.len()
    );
}

/// 字重锁（SPEC-mono-regular-2026-12-16）：等宽轻脸须为 Regular
/// （OS/2 usWeightClass = 400），等宽三档字重最低档。
#[test]
fn ofl_mono_regular_font_weight_is_regular() {
    let path = assets_dir().join("fonts").join("ofl-mono-regular.ttf");
    let weight = os2_weight_class(&path);
    assert_eq!(
        weight, 400,
        "等宽轻脸应为 Regular (usWeightClass 400)，实际 {weight}"
    );
}

/// 资产就位（SPEC-mono-italic-2026-12-16）：等宽斜体脸存在且 ≤3MB。
#[test]
fn ofl_mono_italic_font_exists_and_within_size_budget() {
    let path = assets_dir().join("fonts").join("ofl-mono-italic.ttf");
    assert!(path.exists(), "内嵌等宽斜体应存在: {}", path.display());
    let meta = std::fs::metadata(&path).unwrap();
    assert!(meta.len() > 0, "内嵌等宽斜体不应为空");
    assert!(
        meta.len() <= 3 * 1024 * 1024,
        "内嵌等宽斜体应控制在 3 MB 以内, 实际 {} 字节",
        meta.len()
    );
}

/// 斜体锁（SPEC-mono-italic-2026-12-16）：等宽斜体须为 SemiBold Italic
/// （usWeightClass 600 + OS/2 fsSelection ITALIC 位 + head macStyle italic 位）。
#[test]
fn ofl_mono_italic_font_is_italic_semibold() {
    let path = assets_dir().join("fonts").join("ofl-mono-italic.ttf");
    let weight = os2_weight_class(&path);
    assert_eq!(
        weight, 600,
        "等宽斜体应为 SemiBold (usWeightClass 600)，实际 {weight}"
    );
    assert_ne!(
        os2_fs_selection(&path) & 1,
        0,
        "等宽斜体的 OS/2 fsSelection ITALIC 位应为真"
    );
    assert_ne!(
        head_mac_style(&path) & 2,
        0,
        "等宽斜体的 head macStyle italic 位应为真"
    );
}

/// 资产就位（SPEC-mono-italic-completion-2026-12-18）：等宽粗斜体脸存在且 ≤3MB。
#[test]
fn ofl_mono_bold_italic_font_exists_and_within_size_budget() {
    let path = assets_dir().join("fonts").join("ofl-mono-bold-italic.ttf");
    assert!(path.exists(), "内嵌等宽粗斜体应存在: {}", path.display());
    let meta = std::fs::metadata(&path).unwrap();
    assert!(meta.len() > 0, "内嵌等宽粗斜体不应为空");
    assert!(
        meta.len() <= 3 * 1024 * 1024,
        "内嵌等宽粗斜体应控制在 3 MB 以内, 实际 {} 字节",
        meta.len()
    );
}

/// 粗斜锁（SPEC-mono-italic-completion-2026-12-18）：等宽粗斜体须为 Bold Italic
/// （usWeightClass 700 + OS/2 fsSelection ITALIC 位 + head macStyle italic 位）。
#[test]
fn ofl_mono_bold_italic_font_is_italic_bold() {
    let path = assets_dir().join("fonts").join("ofl-mono-bold-italic.ttf");
    let weight = os2_weight_class(&path);
    assert_eq!(
        weight, 700,
        "等宽粗斜体应为 Bold (usWeightClass 700)，实际 {weight}"
    );
    assert_ne!(
        os2_fs_selection(&path) & 1,
        0,
        "等宽粗斜体的 OS/2 fsSelection ITALIC 位应为真"
    );
    assert_ne!(
        head_mac_style(&path) & 2,
        0,
        "等宽粗斜体的 head macStyle italic 位应为真"
    );
}

/// 资产就位（SPEC-mono-italic-completion-2026-12-18）：等宽轻斜体脸存在且 ≤3MB。
#[test]
fn ofl_mono_regular_italic_font_exists_and_within_size_budget() {
    let path = assets_dir()
        .join("fonts")
        .join("ofl-mono-regular-italic.ttf");
    assert!(path.exists(), "内嵌等宽轻斜体应存在: {}", path.display());
    let meta = std::fs::metadata(&path).unwrap();
    assert!(meta.len() > 0, "内嵌等宽轻斜体不应为空");
    assert!(
        meta.len() <= 3 * 1024 * 1024,
        "内嵌等宽轻斜体应控制在 3 MB 以内, 实际 {} 字节",
        meta.len()
    );
}

/// 轻斜锁（SPEC-mono-italic-completion-2026-12-18）：等宽轻斜体须为 Regular Italic
/// （usWeightClass 400 + OS/2 fsSelection ITALIC 位 + head macStyle italic 位）。
#[test]
fn ofl_mono_regular_italic_font_is_italic_regular() {
    let path = assets_dir()
        .join("fonts")
        .join("ofl-mono-regular-italic.ttf");
    let weight = os2_weight_class(&path);
    assert_eq!(
        weight, 400,
        "等宽轻斜体应为 Regular (usWeightClass 400)，实际 {weight}"
    );
    assert_ne!(
        os2_fs_selection(&path) & 1,
        0,
        "等宽轻斜体的 OS/2 fsSelection ITALIC 位应为真"
    );
    assert_ne!(
        head_mac_style(&path) & 2,
        0,
        "等宽轻斜体的 head macStyle italic 位应为真"
    );
}

/// 符号集契约锁（SPEC-symbol-coverage-2026-12-16）：`tools/glyph-extras.txt`
/// 必须与 `src/text/font.rs` 测试契约的 24 符号清单逐字一致。
#[test]
fn glyph_extras_file_matches_contract() {
    let path = PathBuf::from("tools").join("glyph-extras.txt");
    let content = std::fs::read_to_string(&path)
        .unwrap_or_else(|_| panic!("符号集文件应存在: {}", path.display()));
    let chars: String = content.chars().filter(|c| !c.is_whitespace()).collect();
    assert_eq!(
        chars, "•✓✗⚠▶◀▼▽↔⇒⇐−♥♠♣♦♪❤µ☎⚽☀☁･",
        "glyph-extras.txt 应与 24 符号契约逐字一致（勿增删/换序）"
    );
}

#[test]
fn ofl_license_exists() {
    let path = assets_dir().join("fonts").join("OFL.txt");
    assert!(path.exists(), "OFL 许可文件应存在: {}", path.display());
    let meta = std::fs::metadata(&path).unwrap();
    assert!(meta.len() > 0, "OFL 许可文件不应为空");
}

#[test]
fn ambient_audio_exists_and_within_size_budget() {
    let audio_dir = assets_dir().join("audio");
    // 与 examples/pomodoro/ambient.rs 的 SCENE_AUDIO 一一对应
    // (篝火/海/雨/山/森林 CC0)。
    for name in [
        "bonfire.ogg",
        "sea.ogg",
        "rain.ogg",
        "mountain.ogg",
        "forest.ogg",
    ] {
        let path = audio_dir.join(name);
        assert!(path.exists(), "环境音应存在: {}", path.display());
        let meta = std::fs::metadata(&path).unwrap();
        assert!(meta.len() > 0, "环境音不应为空: {}", path.display());
        assert!(
            meta.len() <= 2 * 1024 * 1024,
            "环境音应控制在 2 MB 以内 (spec): {} 实际 {} 字节",
            path.display(),
            meta.len()
        );
        // OGG 魔数护栏: OggS 头, 防误放非 OGG 文件。
        let head = std::fs::read(&path).unwrap();
        assert_eq!(&head[..4], b"OggS", "{} 应为 OGG 容器", path.display());
    }
}

#[test]
fn ambient_audio_attribution_exists() {
    let path = assets_dir().join("audio").join("ATTRIBUTION.md");
    assert!(path.exists(), "音源许可记录应存在: {}", path.display());
    let content = std::fs::read_to_string(&path).unwrap();
    // 5 段 CC0 音源每段都应有记录 (4 条程序化音景另有独立小节)。
    assert!(
        content.matches("CC0").count() >= 5,
        "ATTRIBUTION.md 应记录 5 段 CC0 音源"
    );
}
