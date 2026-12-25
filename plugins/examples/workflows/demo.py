"""生成表格与七色样本。指定 --bin-dir 后验证表格、色卡和拼接。

需要 Windows、微软雅黑和 Pillow，表格验证需要 Windows 中英文文字识别。
例如 python plugins/examples/workflows/demo.py --out .local/demo --bin-dir .local/target/release
只给 --out 即可生成图片，不执行插件。请只选自己编译或已验证来源的程序目录。
"""

import argparse
import base64
import io
import json
import os
from pathlib import Path
import struct
import subprocess

from PIL import Image, ImageDraw, ImageFont


ITEMS = "商品\tPrice\t数量\tTotal\r\nNote Book\t12\t3\t36\r\nPen\t6\t\t\r\n\t\t\t\r\n文件夹\t8\t10\t80"
INPUTS = "Task\tValue\tTest\r\nBob\t=2+2\t@red\r\nAnn\t-23\t-7+4"
SAFE = "Task\tValue\tTest\r\nBob\t'=2+2\t'@red\r\nAnn\t-23\t'-7+4"


def font(size):
    return ImageFont.truetype("msyh.ttc", size)


def table(text):
    rows = [row.split("\t") for row in text.split("\r\n")]
    w, h = len(rows[0]) * 208, len(rows) * 62
    image = Image.new("RGB", (w + 25, h + 25), "white")
    draw = ImageDraw.Draw(image)
    for y in range(12, h + 13, 62):
        draw.line((12, y, w + 12, y), "#8691a8", 2)
    for x in range(12, w + 13, 208):
        draw.line((x, 12, x, h + 12), "#8691a8", 2)
    for i, row in enumerate(rows):
        for j, cell in enumerate(row):
            draw.text((24 + j * 208, 43 + i * 62), cell, "#1c2330", font(26), anchor="lm")
    return image


SWATCHES = [(28, 43, 95), (47, 87, 154), (99, 151, 199), (158, 189, 207),
            (231, 195, 207), (213, 118, 154), (150, 69, 131)]


def palette(count):
    image = Image.new("RGB", (count * 90, 180))
    for i, color in enumerate(SWATCHES[:count]):
        image.paste(color, (90 * i, 0, 90 * i + 90, 180))
    return image


def verify(folder, samples):
    def run(name, data, **settings):
        env = dict(os.environ, VOXNIP_PLUGIN_SETTINGS=json.dumps(settings), VOXNIP_UI_LANGUAGE="zh")
        result = subprocess.run([folder / f"voxnip-{name}.exe"], input=data, env=env,
                                capture_output=True, check=True, timeout=30)
        return result.stdout if name == "stitch" else json.loads(result.stdout)

    def check(ok, message):
        if not ok:
            raise ValueError(message)

    for image, expected in zip(samples[:2], [ITEMS, SAFE]):
        reply = run("table", image, language="auto")
        check(reply == {"type": "text", "text": expected}, f"请核对空单元格、负号与公式。收到 {reply!r}")

    for n, image in enumerate(samples[2:], 5):
        for style in ["strip", "pill"]:
            result = run("palette", image, style=style, count=str(n))
            png = base64.b64decode(result["png"], validate=True)
            with Image.open(io.BytesIO(png)) as sheet:
                check(result["type"] == "image" and sheet.mode == "RGB", "色卡应为不透明的 PNG。")
                if style == "strip":
                    points = [(60 + 840 * (2 * i + 1) // n, 800) for i in range(n)]
                else:
                    points = [(180, 159 + i * 196) for i in range(n)]
                check({sheet.getpixel(p) for p in points} == set(SWATCHES[:n]), "色块应与样本精确吻合。")

    records = b"".join(struct.pack("<I", len(png)) + png for png in samples[-2:])
    for fit, width, height in [("original", 630, 364), ("uniform", 540, 338)]:
        result = run("stitch", records, layout="vertical", fit=fit, gap="4", background="black")
        with Image.open(io.BytesIO(result)) as image:
            check(image.size == (width, height), f"拼接尺寸有误 {image.size}")
            check(image.getpixel((width // 2, 181)) == (0, 0, 0), "请核对图片间距。")
    print("表格、色卡和拼接验证通过。")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--out", type=Path, required=True, help="演示图目录")
    parser.add_argument("--bin-dir", type=Path, help="三个插件可执行文件所在目录")
    args = parser.parse_args()
    args.out.mkdir(parents=True, exist_ok=True)
    files = []
    examples = [("01-表格-中英与空行", table(ITEMS)), ("02-表格-负数与公式", table(INPUTS))]
    examples.extend((f"0{i-2}-色卡-{i}色", palette(i)) for i in range(5, 8))
    for name, image in examples:
        path = args.out / f"{name}.png"
        image.save(path)
        files.append(path.read_bytes())
    if args.bin_dir:
        verify(args.bin_dir.resolve(), files)
