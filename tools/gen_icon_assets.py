#!/usr/bin/env python3
# @author 十四叔
# @date 2026/12/08
"""Generate src/widget/base/icon_assets.rs from the IconPark manifest.

Usage:
    python tools/gen_icon_assets.py
"""
from pathlib import Path


def main() -> int:
    root = Path(__file__).resolve().parents[1]
    manifest = root / "assets" / "icons" / "iconpark" / "manifest.txt"
    entries = []
    for line in manifest.read_text(encoding="utf-8").splitlines():
        line = line.strip()
        if not line or line.startswith("#"):
            continue
        kind, _, icon_id = line.partition("=")
        if not kind or not icon_id:
            raise SystemExit(f"bad manifest line: {line!r}")
        entries.append((kind.strip(), icon_id.strip()))

    lines = [
        "//! @author 十四叔",
        "//! @date 2026/12/08",
        "//!",
        "//! 生成文件：64px A8 掩码映射（含 `!` 自绘窗口图标）。",
        "//! 由 `tools/gen_icon_assets.py` 从 `assets/icons/iconpark/manifest.txt` 生成，勿手改。",
        "",
        "use super::IconKind;",
        "",
        "/// 掩码源边长（64×64 A8）。",
        "pub(crate) const MASK_SIZE: u32 = 64;",
        "",
        f"static MASKS: [&[u8]; {len(entries)}] = [",
    ]
    for _kind, icon_id in entries:
        if icon_id.startswith("!"):
            rel = icon_id[1:]
            lines.append(
                f'    include_bytes!("../../../../assets/icons/{rel}.a8"),'
            )
        else:
            lines.append(
                f'    include_bytes!("../../../../assets/icons/iconpark/masks/{icon_id}.a8"),'
            )
    lines += [
        "];",
        "",
        "/// 按 `IconKind` 取 64×64 A8 掩码。",
        "pub(crate) fn mask(kind: IconKind) -> &'static [u8] {",
        "    MASKS[kind.id() as usize]",
        "}",
        "",
    ]

    out = root / "src" / "widget" / "base" / "icon" / "icon_assets.rs"
    out.parent.mkdir(parents=True, exist_ok=True)
    out.write_text("\n".join(lines), encoding="utf-8")
    print(f"generated {out} ({len(entries)} masks)")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
