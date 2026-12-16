#!/usr/bin/env python3
# @author 十四叔
# @date 2026/12/14
"""从 Sarasa Gothic SC (静态 TTF) 导出五张正文子集：
- assets/fonts/ofl-reading-italic.ttf = SemiBold Italic (600) 正文斜体，
  配 SemiBold 正文（`*斜体*` 真倾斜，SPEC-reading-italic-2026-12-16）
- assets/fonts/ofl-reading-bold-italic.ttf = Bold Italic (700) 正文粗斜体，
  配 Bold 粗体（`***粗斜***`，SPEC-reading-italic-2026-12-16）
- assets/fonts/ofl-reading-regular.ttf = Regular (400) 次要信息轻脸
  （UI 字重分层第三档，SPEC-ui-type-hierarchy-2026-12-15）
- assets/fonts/ofl-reading.ttf       = SemiBold (600) 正文字重（与默认 UI 等宽脸
  Sarasa Mono SC SemiBold 字重齐平，SPEC-reading-weight-2026-12-15）
- assets/fonts/ofl-reading-bold.ttf  = Bold (700) 正文粗体，替换 Markdown 的
  faux-bold 错位双绘（SPEC-reading-bold-2026-12-15）

与 subset-mono-font.py 同一工艺；三张脸同字符集、同参数、同 3MB 上限。

用法:
    python tools/subset-reading-font.py [源字体目录]

源字体默认目录: _font_tmp/sarasa-gothic-sc-1.0.44/
（SarasaGothicSC-SemiBold.ttf + SarasaGothicSC-Bold.ttf）。下载来源:
    https://github.com/be5invis/Sarasa-Gothic/releases
    v1.0.44 的 SarasaGothicSC-TTF-Unhinted-1.0.44.7z (OFL)

字符集: tools/gb2312-charset.txt (6763 常用字 + 95 ASCII + 标点)
      + tools/glyph-extras.txt (GB2312 外 24 个常用符号, SPEC-symbol-coverage-2026-12-16)
      + 补空格。
依赖: pip install fonttools
"""

import sys
from pathlib import Path

from fontTools import subset
from fontTools.ttLib import TTFont

REPO_ROOT = Path(__file__).resolve().parent.parent
DEFAULT_SOURCE_DIR = REPO_ROOT.parent / "_font_tmp" / "sarasa-gothic-sc-1.0.44"
CHARSET_FILE = REPO_ROOT / "tools" / "gb2312-charset.txt"
EXTRA_FILE = REPO_ROOT / "tools" / "glyph-extras.txt"
OUTPUT_DIR = REPO_ROOT / "assets" / "fonts"
SIZE_LIMIT = 3 * 1024 * 1024  # 3 MB, 与 tests/assets.rs 断言一致
# (源字体文件名, 输出文件名, 用途) —— 五张正文脸一起重出。
FACES = [
    ("SarasaGothicSC-SemiBoldItalic.ttf", "ofl-reading-italic.ttf", "正文斜体 SemiBold Italic (600)"),
    ("SarasaGothicSC-BoldItalic.ttf", "ofl-reading-bold-italic.ttf", "正文粗斜体 Bold Italic (700)"),
    ("SarasaGothicSC-Regular.ttf", "ofl-reading-regular.ttf", "正文 Regular (400)"),
    ("SarasaGothicSC-SemiBold.ttf", "ofl-reading.ttf", "正文 SemiBold (600)"),
    ("SarasaGothicSC-Bold.ttf", "ofl-reading-bold.ttf", "正文粗体 Bold (700)"),
]


def main() -> None:
    source_dir = Path(sys.argv[1]) if len(sys.argv) > 1 else DEFAULT_SOURCE_DIR

    charset = CHARSET_FILE.read_text(encoding="utf-8")
    # 符号补缺 (SPEC-symbol-coverage-2026-12-16): GB2312 外 24 个常用符号,
    # 去空白后追加; 与 gb2312-charset.txt 分开维护, 原字符集不动。
    extras = EXTRA_FILE.read_text(encoding="utf-8")
    charset += "".join(ch for ch in extras if not ch.isspace())
    # 补 blank: 正文段首/词间空格常见, charset 未含; 一并纳入子集。
    charset += " \t"
    print(f"字符集: {len(charset)} 字, 源字体目录: {source_dir}")

    for source_name, output_name, role in FACES:
        source = source_dir / source_name
        if not source.exists():
            sys.exit(f"源字体不存在: {source} (先解出 {source_name})")
        output = OUTPUT_DIR / output_name

        # 静态字体验证 (可被 fontdue 打开的前提: 合法 TTF)。
        TTFont(source)
        subset.main(
            [
                str(source),
                f"--text={charset}",
                f"--output-file={output}",
                "--no-hinting",
                "--desubroutinize",
            ]
        )

        size = output.stat().st_size
        print(f"{role}: {output.name} ({size / 1024 / 1024:.2f} MB)")
        if size > SIZE_LIMIT:
            sys.exit(f"{output.name} 超过 3 MB 上限, 请收缩字符集")


if __name__ == "__main__":
    main()
