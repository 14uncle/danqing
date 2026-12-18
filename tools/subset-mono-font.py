#!/usr/bin/env python3
# @author 十四叔
# @date 2026/09/06
"""从 Sarasa Mono SC (静态 TTF) 导出六张 UI 子集：
- assets/fonts/ofl-mono.ttf          = SemiBold (600) UI/代码字重（默认等宽脸）
- assets/fonts/ofl-mono-regular.ttf  = Regular (400) 等宽轻脸，等宽三档字重最低档
  （SPEC-mono-regular-2026-12-16）
- assets/fonts/ofl-mono-bold.ttf     = Bold (700) UI 粗体，替换 Mono 文档
  faux-bold 错位双绘（SPEC-mono-bold-2026-12-15）
- assets/fonts/ofl-mono-italic.ttf   = SemiBold Italic (600) 等宽真斜体，Mono 文档
  `*斜体*` 用（SPEC-mono-italic-2026-12-16）
- assets/fonts/ofl-mono-bold-italic.ttf    = Bold Italic (700) 等宽粗斜体，
  Mono 文档 `***粗斜***` 用（SPEC-mono-italic-completion-2026-12-18）
- assets/fonts/ofl-mono-regular-italic.ttf = Regular Italic (400) 等宽轻斜体，
  配 MonoRegular 显式选用（SPEC-mono-italic-completion-2026-12-18）

与 subset-reading-font.py 同一工艺；六张脸同字符集、同参数、同 3MB 上限。
现库 ofl-mono*.ttf 以已提交字节为准（重出若不一致只入库新脸）。

用法:
    python tools/subset-mono-font.py [源字体目录]

源字体默认目录: _font_tmp/sarasa-mono-sc-1.0.41/
（SarasaMonoSC-SemiBold.ttf + SarasaMonoSC-Regular.ttf + SarasaMonoSC-Bold.ttf
 + SarasaMonoSC-SemiBoldItalic.ttf + SarasaMonoSC-BoldItalic.ttf
 + SarasaMonoSC-Italic.ttf，与现 ofl-mono.ttf 源同版）。下载来源:
    https://github.com/be5invis/Sarasa-Gothic/releases
    v1.0.41 的 SarasaMonoSC-TTF-Unhinted-1.0.41.7z (OFL)

字重 SemiBold (2026-09-06 pivot):
fontdue 解析式 AA 超出小字号锐化能力, 超采样不兑现 → 改粗字重增笔画对比
(Medium 在 Sarasa 无此档, 用 SemiBold 替)。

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
DEFAULT_SOURCE_DIR = REPO_ROOT.parent / "_font_tmp" / "sarasa-mono-sc-1.0.41"
CHARSET_FILE = REPO_ROOT / "tools" / "gb2312-charset.txt"
EXTRA_FILE = REPO_ROOT / "tools" / "glyph-extras.txt"
OUTPUT_DIR = REPO_ROOT / "assets" / "fonts"
SIZE_LIMIT = 3 * 1024 * 1024  # 3 MB, 与 tests/assets.rs 断言一致
# (源字体文件名, 输出文件名, 用途) —— 六张 UI 脸一起重出。
FACES = [
    ("SarasaMonoSC-SemiBold.ttf", "ofl-mono.ttf", "UI SemiBold (600)"),
    ("SarasaMonoSC-Bold.ttf", "ofl-mono-bold.ttf", "UI 粗体 Bold (700)"),
    ("SarasaMonoSC-Regular.ttf", "ofl-mono-regular.ttf", "UI Regular (400)"),
    (
        "SarasaMonoSC-SemiBoldItalic.ttf",
        "ofl-mono-italic.ttf",
        "UI 斜体 SemiBold Italic (600)",
    ),
    (
        "SarasaMonoSC-BoldItalic.ttf",
        "ofl-mono-bold-italic.ttf",
        "UI 粗斜体 Bold Italic (700)",
    ),
    (
        "SarasaMonoSC-Italic.ttf",
        "ofl-mono-regular-italic.ttf",
        "UI 轻斜体 Regular Italic (400)",
    ),
]


def main() -> None:
    source_dir = Path(sys.argv[1]) if len(sys.argv) > 1 else DEFAULT_SOURCE_DIR

    charset = CHARSET_FILE.read_text(encoding="utf-8")
    # 符号补缺 (SPEC-symbol-coverage-2026-12-16): GB2312 外 24 个常用符号,
    # 去空白后追加; 与 gb2312-charset.txt 分开维护, 原字符集不动。
    extras = EXTRA_FILE.read_text(encoding="utf-8")
    charset += "".join(ch for ch in extras if not ch.isspace())
    # 补 blank: 日志行空格常见, charset 未含; 一并纳入子集。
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
