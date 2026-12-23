"""为 VoXnip 的 GitHub 稳定版准备两份 Windows 程序、更新清单和签名。"""

import argparse
import ctypes as ct
import hashlib
import json
import os
import struct
import sys
import tempfile
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[2] / "plugins"))
from pack import check, read, sign, validate_exe, version

PREFIX = b"VoXnip desktop update v1\0"
MAX_EXE = 256 * 1024 * 1024
MARKERS = {
    "portable": b"VoXnip update v1: portable\0",
    "desktop": b"VoXnip update v1: desktop\0\0",
}


def identity(path: Path) -> tuple[str, str]:
    """从待发布副本读取 Windows 版本资源，不运行程序。"""
    api = ct.WinDLL("version.dll", winmode=0x800)  # LOAD_LIBRARY_SEARCH_SYSTEM32
    name = str(path.resolve())
    size = api.GetFileVersionInfoSizeW(name, None)
    check(size > 0, f"{path.name} 缺少 Windows 版本信息")
    info = ct.create_string_buffer(size)
    check(api.GetFileVersionInfoW(name, 0, size, info), f"无法读取 {path.name} 的版本信息")

    def query(field):
        pointer, length = ct.c_void_p(), ct.c_uint()
        check(api.VerQueryValueW(info, field, ct.byref(pointer), ct.byref(length))
              and pointer.value and length.value, f"{path.name} 缺少版本字段 {field}")
        return pointer, length.value

    translations, length = query(r"\VarFileInfo\Translation")
    check(length >= 4, f"{path.name} 的版本语言表无效")
    lang, codepage = struct.unpack("<HH", ct.string_at(translations, 4))

    def field(key):
        pointer, count = query(fr"\StringFileInfo\{lang:04x}{codepage:04x}\{key}")
        return ct.wstring_at(pointer, count).rstrip("\0")

    return field("ProductName"), field("ProductVersion")


def stage(source: Path, directory: Path, channel: str, release: str) -> dict:
    check(source.suffix.lower() == ".exe", f"请为 {channel} 提供 EXE 文件")
    data = read(source, MAX_EXE)
    validate_exe(data)
    pe = struct.unpack_from("<I", data, 60)[0]
    check(data[pe + 24 + 68:pe + 24 + 70] == b"\x02\x00", f"{source.name} 不是 Windows 图形应用")
    channels = [kind for kind, marker in MARKERS.items() if marker in data]
    check(channels == [channel], f"{source.name} 缺少唯一的 {channel} 正式版标记，请核对两版构建")
    target = directory / f"VoXnip-{release}-windows-x64-{channel}.exe"
    target.write_bytes(data)
    product, actual = identity(target)
    check(product == "VoXnip", f"{source.name} 的产品名不是 VoXnip")
    check(actual == release, f"{source.name} 的版本是 {actual}，需要 {release}")
    return {"name": target.name, "size": len(data), "sha256": hashlib.sha256(data).hexdigest()}


def build(release: str, desktop: Path, portable: Path, out: Path, key_file: Path):
    core, stable, _ = version(release)
    check(stable and release == ".".join(map(str, core)) and max(core) <= 65535,
          "请使用不带 v、预发布标记或构建标记的 Windows 稳定版本号 X.Y.Z")
    check(not os.path.lexists(out), "请指定尚不存在的新目录，以免混入旧文件")
    check(not desktop.samefile(portable), "普通版和便携版不能是同一文件")
    check(not any(source.samefile(key_file) for source in (desktop, portable)), "程序不能是签名密钥")
    out.parent.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(dir=out.parent) as staging:
        directory = Path(staging)
        artifacts = {
            "portable": stage(portable, directory, "portable", release),
            "desktop": stage(desktop, directory, "desktop", release),
        }
        check(artifacts["portable"]["sha256"] != artifacts["desktop"]["sha256"], "两版程序内容相同")
        manifest = json.dumps({
            "format": 1, "product": "VoXnip", "version": release,
            "target": "windows-x86_64", "artifacts": artifacts,
        }, separators=(",", ":")).encode("utf-8")
        signature = sign(PREFIX + manifest, key_file)
        (directory / "voxnip-update.json").write_bytes(manifest)
        (directory / "voxnip-update.sig").write_bytes(signature)
        directory.rename(out)


def main():
    sys.stdout.reconfigure(encoding="utf-8")
    sys.stderr.reconfigure(encoding="utf-8")
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--version", required=True, help="稳定版本号，如 0.1.1")
    parser.add_argument("--desktop", type=Path, required=True, help="普通版 EXE")
    parser.add_argument("--portable", type=Path, required=True, help="便携版 EXE")
    parser.add_argument("--out", type=Path, required=True, help="新建的更新资源目录")
    parser.add_argument("--key-file", type=Path, required=True, help="现有的 Windows DPAPI 保护签名文件")
    args = parser.parse_args()
    try:
        check(os.name == "nt", "请在 Windows 上打包")
        build(args.version, args.desktop, args.portable, args.out, args.key_file)
    except (OSError, ValueError) as error:
        parser.error(str(error))
    print(f"请将 {args.out} 中的四个文件原样附到 v{args.version} 的稳定发布。")


if __name__ == "__main__":
    main()
