"""Assemble the Windows x64 offline component from speech/prepare.py's cache."""

import argparse
import hashlib
import os
from pathlib import Path
import shutil
import sys
import tempfile


HERE = Path(__file__).resolve().parent
SPEC = HERE / "src-tauri" / "src" / "voice"


def install(local: Path, output: Path) -> None:
    if output.exists() or output.is_symlink():
        sys.exit(f"目标文件夹已存在，请指定一个新文件夹。{output}")
    output.parent.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(dir=output.parent) as temp:
        folder = Path(temp) / "voice"
        folder.mkdir()
        for row in (SPEC / "files.txt").read_text(encoding="utf-8").splitlines():
            name, size, checksum = row.split()
            dest = folder / name
            license_file = SPEC / "licenses" / name
            if license_file.is_file():
                dest.write_bytes(license_file.read_text(encoding="utf-8").encode("utf-8"))
            else:
                source = (
                    local / "speech-packages" / "sherpa_onnx" / "lib"
                    if name.endswith(".dll")
                    else local / "sensevoice"
                )
                shutil.copyfile(source / name, dest)
            with dest.open("rb") as content:
                if (
                    dest.stat().st_size != int(size)
                    or hashlib.file_digest(content, "sha256").hexdigest() != checksum
                ):
                    sys.exit(f"组件文件校验失败，请重新运行 speech/prepare.py。{name}")
        folder.rename(output)


def main():
    parser = argparse.ArgumentParser(description="使用已准备好的本地文件安装离线语音组件。")
    parser.add_argument("--local", type=Path, default=HERE.parent / ".local",
                        help="speech/prepare.py 生成的 .local 缓存目录")
    parser.add_argument("--output", type=Path, help="指定新文件夹，供其他电脑离线导入")
    args = parser.parse_args()
    if not args.output and (os.name != "nt" or not os.environ.get("LOCALAPPDATA")):
        parser.error("请在 Windows 上安装，或使用 --output 指定离线导入目录。")
    output = args.output or Path(os.environ["LOCALAPPDATA"]) / "VoXnip" / "voice" / "sensevoice-v1"
    try:
        install(args.local, output.absolute())
    except OSError as exc:
        sys.exit(f"无法安装，请检查本地组件是否齐全、目标文件夹是否可写。{exc}")
    print(f"离线语音组件已准备好。{output}")


if __name__ == "__main__":
    main()
