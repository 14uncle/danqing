#!/usr/bin/env python3
# @author 十四叔
# @date 2026/12/14
"""从 Sarasa Gothic SC (静态 TTF) 导出 assets/fonts/ofl-reading.ttf (GB2312 子集)。

与 subset-mono-font.py 同一工艺；正文字体取 **SemiBold** 字重（与默认 UI
等宽脸 Sarasa Mono SC SemiBold 字重齐平，消除「左粗右细」割裂——
SPEC-reading-weight-2026-12-15；Sarasa 无 Medium 档，用 SemiBold 替）。

用法:
    python tools/subset-reading-font.py [源字体路径]

源字体默认: _font_tmp/sarasa-gothic-sc-1.0.44/SarasaGothicSC-SemiBold.ttf。下载来源:
    https://github.com/be5invis/Sarasa-Gothic/releases
    v1.0.44 的 SarasaGothicSC-TTF-Unhinted-1.0.44.7z (OFL)

字符集: tools/gb2312-charset.txt (6763 常用字 + 95 ASCII + 标点) + 补空格。
依赖: pip install fonttools
"""

import sys
from pathlib import Path

from fontTools import subset
from fontTools.ttLib import TTFont

REPO_ROOT = Path(__file__).resolve().parent.parent
DEFAULT_SOURCE = (
    REPO_ROOT.parent
    / "_font_tmp"
    / "sarasa-gothic-sc-1.0.44"
    / "SarasaGothicSC-SemiBold.ttf"
)
CHARSET_FILE = REPO_ROOT / "tools" / "gb2312-charset.txt"
OUTPUT_FILE = REPO_ROOT / "assets" / "fonts" / "ofl-reading.ttf"
SIZE_LIMIT = 3 * 1024 * 1024  # 3 MB, 与 tests/assets.rs 断言一致


def main() -> None:
    source = Path(sys.argv[1]) if len(sys.argv) > 1 else DEFAULT_SOURCE
    if not source.exists():
        sys.exit(f"源字体不存在: {source} (先解出 SarasaGothicSC-SemiBold.ttf)")

    charset = CHARSET_FILE.read_text(encoding="utf-8")
    # 补 blank: 正文段首/词间空格常见, charset 未含; 一并纳入子集。
    charset += " \t"
    print(f"字符集: {len(charset)} 字, 源字体: {source}")

    # 静态字体验证 (可被 fontdue 打开的前提: 合法 TTF)。
    TTFont(source)
    subset.main(
        [
            str(source),
            f"--text={charset}",
            f"--output-file={OUTPUT_FILE}",
            "--no-hinting",
            "--desubroutinize",
        ]
    )

    size = OUTPUT_FILE.stat().st_size
    print(f"输出: {OUTPUT_FILE} ({size / 1024 / 1024:.2f} MB)")
    if size > SIZE_LIMIT:
        sys.exit("超过 3 MB 上限, 请收缩字符集")


if __name__ == "__main__":
    main()
