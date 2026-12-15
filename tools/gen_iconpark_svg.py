#!/usr/bin/env python3
# @author 十四叔
# @date 2026/12/08
"""Generate IconPark outline SVGs for danqing.

Usage:
    python tools/gen_iconpark_svg.py <iconpark-repo> [--out <dir>]

Reads assets/icons/iconpark/manifest.txt (IconKind=iconpark-id), extracts the
official outline theme from packages/svg/src/icons/<Pascal>.ts, and writes
assets/icons/iconpark/svg/<id>.svg plus LICENSE/NOTICE.

The outline mapping follows IconPark's IconConverter:
  colors[0] -> stroke, colors[1] -> none, colors[2] -> inner stroke, colors[3] -> none
"""
from __future__ import annotations

import argparse
import shutil
import sys
from pathlib import Path

REPLACEMENTS = {
    "props.size": "48",
    "props.strokeWidth": "4",
    "props.strokeLinecap": "round",
    "props.strokeLinejoin": "round",
    "props.colors[0]": "#000",
    "props.colors[1]": "none",
    "props.colors[2]": "#000",
    "props.colors[3]": "none",
}

NOTICE = """IconPark
https://github.com/bytedance/iconpark
Copyright ByteDance
Licensed under the Apache License, Version 2.0.
The outline SVGs and alpha masks in this directory are derived from IconPark.
"""


def pascal(icon_id: str) -> str:
    return "".join(part[:1].upper() + part[1:] for part in icon_id.split("-"))


def extract_svg(ts_path: Path, icon_id: str) -> str:
    replacements = dict(REPLACEMENTS)
    # clipPath 等需要唯一 id；同一图标内复用同一个 id 是允许的。
    replacements["props.id"] = f"iconpark-{icon_id}"
    text = ts_path.read_text(encoding="utf-8")
    try:
        start = text.index("=> (")
        end = text.rindex("));")
    except ValueError as err:
        raise SystemExit(f"unexpected component shape: {ts_path}") from err
    body = text[start + 4 : end]
    pieces = []
    for raw in body.split("+"):
        token = raw.strip()
        if not token:
            continue
        if token in replacements:
            pieces.append(replacements[token])
        elif token.startswith("props."):
            raise SystemExit(f"unknown placeholder {token!r} in {ts_path}")
        elif len(token) >= 2 and token[0] == "'" and token[-1] == "'":
            pieces.append(token[1:-1])
        else:
            raise SystemExit(f"unexpected token {token!r} in {ts_path}")
    svg = "".join(pieces)
    if not svg.lstrip().startswith("<?xml"):
        raise SystemExit(f"missing XML declaration: {ts_path}")
    if "<svg" not in svg or "</svg>" not in svg:
        raise SystemExit(f"incomplete SVG: {ts_path}")
    return svg


def main() -> int:
    parser = argparse.ArgumentParser()
    parser.add_argument("iconpark_repo", type=Path)
    parser.add_argument("--out", type=Path, default=None)
    args = parser.parse_args()

    repo_root = Path(__file__).resolve().parents[1]
    out_dir = args.out or (repo_root / "assets" / "icons" / "iconpark")
    manifest = out_dir / "manifest.txt"
    if not manifest.exists():
        raise SystemExit(f"manifest not found: {manifest}")

    entries = []
    for line in manifest.read_text(encoding="utf-8").splitlines():
        line = line.strip()
        if not line or line.startswith("#"):
            continue
        kind, _, icon_id = line.partition("=")
        if not kind or not icon_id:
            raise SystemExit(f"bad manifest line: {line!r}")
        entries.append((kind.strip(), icon_id.strip()))

    svg_dir = out_dir / "svg"
    svg_dir.mkdir(parents=True, exist_ok=True)

    icons_dir = args.iconpark_repo / "packages" / "svg" / "src" / "icons"
    if not icons_dir.is_dir():
        raise SystemExit(f"IconPark icons dir not found: {icons_dir}")

    written = 0
    for kind, icon_id in entries:
        if icon_id.startswith("!"):
            continue  # 框架自绘资产（assets/icons/<path>.*），不走 IconPark 提取
        ts_path = icons_dir / f"{pascal(icon_id)}.ts"
        if not ts_path.exists():
            raise SystemExit(f"{kind}: missing component {ts_path}")
        svg = extract_svg(ts_path, icon_id)
        (svg_dir / f"{icon_id}.svg").write_text(svg + "\n", encoding="utf-8")
        written += 1

    license_src = args.iconpark_repo / "LICENSE"
    if not license_src.exists():
        raise SystemExit(f"missing license: {license_src}")
    shutil.copyfile(license_src, out_dir / "LICENSE")
    (out_dir / "NOTICE").write_text(NOTICE, encoding="utf-8")

    print(f"generated {written} SVGs -> {svg_dir}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
