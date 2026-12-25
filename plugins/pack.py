"""将插件声明、Windows x64 程序和本地资源打包成 .vxplugin 文件。"""

import argparse
import base64
import hashlib
import io
import json
import os
import re
import stat
import struct
import tempfile
import zipfile
from pathlib import Path, PureWindowsPath

MAX_BYTES = 8 * 1024 * 1024
AGENT_ZIP = 40 * 1024 * 1024
AGENT_EXPANDED = 80 * 1024 * 1024
AGENT_FILE = 20 * 1024 * 1024
MAX_MANIFEST = 64 * 1024
MAX_ENTRIES = 128
INTERFACES = {
    "recognition": ("recognition/1", "selection.image", "ink.strokes"),
    "translate": ("selection-action/1", "selection.image", "agent.translate"),
    "redact": ("selection-action/1", "selection.image"),
    "stitch": ("images-png/1", "history.images"),
    "table": ("selection-action/1", "selection.image"),
    "palette": ("selection-action/1", "selection.image"),
    "selection": ("selection-action/1", "selection.image"),
    "handwriting": ("strokes/1", "ink.strokes"),
    "ocr": ("selection-png/1", "selection.image"),
    "qr": ("selection-png/1", "selection.image"),
    "scroll": ("scroll-png/1", "screen.region"),
    "pinPlus": ("pin-window/1", "pin.window"),
    "compact": ("agent-text/3", "annotation.text", "selection.image"),
}
FIELDS = {
    "format", "id", "name", "version", "publisher", "host", "target",
    "entry", "capability", "protocol", "access", "license",
}


def check(condition, message):
    if not condition:
        raise ValueError(message)


def unique_object(pairs):
    result = {}
    for key, value in pairs:
        check(key not in result, f"JSON 字段重复：{key}")
        result[key] = value
    return result


def label(value):
    return isinstance(value, str) and 0 < len(value) <= 128 and value == value.strip() and value.isprintable()


def version(value):
    check(isinstance(value, str) and len(value) <= 255, "版本号长度无效")
    match = re.fullmatch(
        r"(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)"
        r"(?:-([a-zA-Z0-9-]+(?:\.[a-zA-Z0-9-]+)*))?"
        r"(?:\+[a-zA-Z0-9-]+(?:\.[a-zA-Z0-9-]+)*)?", value,
    )
    check(match, f"请使用语义化版本号：{value}")
    core = tuple(map(int, match.groups()[:3]))
    check(max(core) < 2**64, "版本号超出支持范围")
    pre = []
    for part in match[4].split(".") if match[4] else []:
        check(not part.isdigit() or str(int(part)) == part, "预发布版本的数字标识不能以零开头")
        pre.append((0, int(part)) if part.isdigit() else (1, part))
    return core, not pre, pre


def validate_path(path):
    parts = path.split("/")
    check(len(parts) <= 32 and len(path.encode()) <= 4096, "插件路径过长")
    for part in parts:
        stem = part.partition(".")[0].rstrip(" ").upper()
        check(part and not part.endswith((" ", ".")) and len(part.encode("utf-16-le")) <= 510
              and not re.search(r'[<>:"\\|?*\x00-\x1f]', part)
              and not re.fullmatch(r"CON|PRN|AUX|NUL|CONIN\$|CONOUT\$|(?:COM|LPT)[1-9¹²³]", stem),
              f"不支持的 Windows 文件名：{part}")


def validate_settings(settings):
    def token(value):
        return isinstance(value, str) and re.fullmatch(r"[A-Za-z0-9_-]{1,64}", value)

    def localized(names):
        check(isinstance(names, dict) and {"zh", "en"} <= names.keys() <= {"zh", "en", "fr", "ja", "es", "ko"}
              and all(label(text) for text in names.values()), "设置标题须包含中英文，每种语言最多 128 个字符")

    check(isinstance(settings, list) and len(settings) <= 16, "settings 须为数组，最多 16 项")
    keys = set()
    for item in settings:
        check(isinstance(item, dict) and item.get("type") in ("choice", "toggle"),
              "仅支持 choice 和 toggle 设置")
        choice = item["type"] == "choice"
        fields = {"key", "type", "label", "default"}
        if choice:
            fields.add("options")
        check(item.keys() == fields, "设置字段缺失或多余")
        localized(item["label"])
        key = item["key"]
        check(token(key) and key not in keys, "设置标识须唯一，限 1 到 64 个英文字母、数字、下划线或短横线")
        keys.add(key)
        if not choice:
            check(type(item["default"]) is bool, f"{key} 的默认值须为布尔值")
            continue
        options = item["options"]
        check(isinstance(options, list) and 2 <= len(options) <= 32, f"{key} 须提供 2 到 32 个选项")
        values = set()
        for option in options:
            check(isinstance(option, dict) and option.keys() == {"value", "label"}, f"{key} 的选项字段错误")
            localized(option["label"])
            value = option["value"]
            check(token(value) and value not in values,
                  f"{key} 的选项值须唯一，限 1 到 64 个英文字母、数字、下划线或短横线")
            values.add(value)
        check(isinstance(item["default"], str) and item["default"] in values, f"{key} 的默认值须在选项中")


def validate(spec, signed):
    check(isinstance(spec, dict) and FIELDS <= spec.keys() <= FIELDS | {"resources", "settings", "inputs"},
          "请按插件规范填写声明，files 由打包器生成")
    check(type(spec["format"]) is int and spec["format"] in (1, 2) and spec["target"] == "windows-x86_64",
          "仅支持格式 1 和 2 的 Windows x64 插件")
    if spec["format"] == 2:
        validate_settings(spec.get("settings"))
    else:
        check("settings" not in spec, "请使用格式 2 声明插件设置")
    host = spec["host"]
    check(isinstance(host, dict) and {"min", "api"} <= host.keys() <= {"min", "api", "maxExclusive"}
          and type(host["api"]) is int and host["api"] == 1, "请声明最低主程序版本和 api 1")
    version(spec["version"])
    minimum = version(host["min"])
    if "maxExclusive" in host:
        check(minimum < version(host["maxExclusive"]), "主程序版本范围为空")
    plugin = spec["id"]
    check(isinstance(plugin, str) and len(plugin) <= 255
          and re.fullmatch(r"[a-z0-9-]+(?:\.[a-z0-9-]+)+", plugin)
          and all(part == part.strip("-") for part in plugin.split(".")), "请使用小写反向域名作为插件标识")
    validate_path(plugin)
    names = spec["name"]
    check(isinstance(names, dict) and names and all(label(k) and label(v) for k, v in names.items()),
          "请填写插件名称和对应语言")
    publisher = spec["publisher"]
    check(isinstance(publisher, dict) and publisher.keys() <= {"name", "keyId"}
          and label(publisher.get("name")), "请填写发布者名称")
    if signed:
        check(label(publisher.get("keyId")), "签名包须填写 publisher.keyId")
    else:
        publisher.pop("keyId", None)
    cap = spec["capability"]
    check(isinstance(cap, str) and cap in INTERFACES, "不支持该插件能力")
    check(cap not in {"recognition", "translate", "redact", "stitch", "table", "palette", "selection"} or spec["format"] == 2,
          "新插件须使用格式 2")
    check(cap != "compact" or (spec["format"] == 2 and plugin == "org.voxnip.qwen"),
          "Agent 专用协议仅适用于格式 2 的官方 Agent")
    protocol, *access = INTERFACES[cap]
    inputs = spec.get("inputs", [])
    if inputs != []:
        check(cap in {"translate", "selection"} and inputs == ["selection-text/1"],
              '只有 translate 或 selection 插件可声明 inputs 为 ["selection-text/1"]')
        access.append("selection.text")
    if cap == "ocr" and spec["format"] == 2:
        protocol = "selection-png/2"
    check(spec["protocol"] == protocol and spec["access"] == access,
          f"{cap} 仅支持 {protocol} 协议和 {', '.join(access)} 访问范围")
    if plugin.startswith("org.voxnip."):
        provider = "qwen" if cap == "compact" else cap.lower()
        check(plugin == "org.voxnip." + provider and publisher["name"] == "VoXnip"
              and (not signed or publisher["keyId"] == "voxnip-release-1"), "官方声明与能力不符")
    else:
        check("voxnip" not in publisher["name"].casefold() and "截语" not in publisher["name"]
              and publisher.get("keyId") != "voxnip-release-1",
              "请填写自己的发布者名称和密钥标识")
    entry = spec["entry"]
    check(isinstance(entry, str) and re.fullmatch(r"bin/windows-x86_64/[^/]+\.exe", entry),
          "请将入口设为 bin/windows-x86_64/文件名.exe")
    validate_path(entry)
    for key in ("license", "resources"):
        if key in spec:
            check(isinstance(spec[key], str) and spec[key] and not PureWindowsPath(spec[key]).anchor,
                  f"{key} 须为相对于声明文件的路径")


def check_file(path):
    info = path.lstat()
    check(not stat.S_ISLNK(info.st_mode)
          and not getattr(info, "st_file_attributes", 0) & stat.FILE_ATTRIBUTE_REPARSE_POINT,
          f"不能打包链接或重解析点：{path}")
    return info


def read(path, limit):
    info = check_file(path)
    check(stat.S_ISREG(info.st_mode) and info.st_size <= limit, f"需要普通文件且不能超出大小限制：{path}")
    with path.open("rb") as file:
        data = file.read(limit + 1)
    check(len(data) <= limit, f"文件过大：{path}")
    return data


def validate_exe(data, dll=False):
    check(len(data) >= 64 and data[:2] == b"MZ", "请提供 Windows 可执行文件")
    pe = struct.unpack_from("<I", data, 60)[0]
    check(64 <= pe <= len(data) - 26 and data[pe:pe + 6] == b"PE\0\0\x64\x86"
          and data[pe + 24:pe + 26] == b"\x0b\x02"
          and struct.unpack_from("<H", data, pe + 22)[0] & 0x2002 == (0x2002 if dll else 2),
          "运行库须为 Windows x64 DLL" if dll else "入口须为 Windows x64 可执行文件")


def resources(directory, prefix="resources"):
    check(stat.S_ISDIR(check_file(directory).st_mode), f"需要资源目录：{directory}")
    names = set()
    for path in sorted(directory.iterdir(), key=lambda p: p.name):
        name = prefix + "/" + path.name
        validate_path(name)
        check(path.name.casefold() not in names, f"资源名大小写冲突：{name}")
        names.add(path.name.casefold())
        if stat.S_ISDIR(check_file(path).st_mode):
            yield from resources(path, name)
        else:
            yield name, path


def sign(manifest, key_file):
    import ctypes as ct
    from ctypes import wintypes as wt

    check(os.name == "nt", "签名需要在保存密钥的 Windows 账户下运行")
    try:
        from cryptography.hazmat.primitives.asymmetric.ed25519 import Ed25519PrivateKey
    except ImportError as exc:
        raise ValueError("签名需要安装 Python 的 cryptography 软件包") from exc

    class Blob(ct.Structure):
        _fields_ = [("length", wt.DWORD), ("data", ct.c_void_p)]

    encrypted = read(key_file, MAX_MANIFEST)
    buffer = ct.create_string_buffer(encrypted)
    source = Blob(len(encrypted), ct.addressof(buffer))
    seed = Blob()
    # DPAPI, no optional entropy, CRYPTPROTECT_UI_FORBIDDEN.
    check(ct.windll.crypt32.CryptUnprotectData(ct.byref(source), None, None, None, None, 1, ct.byref(seed)),
          "无法在当前 Windows 账户解密签名密钥")
    try:
        check(seed.length == 32, "签名密钥解密后须为 32 字节")
        key = Ed25519PrivateKey.from_private_bytes(ct.string_at(seed.data, seed.length))
        return base64.b64encode(key.sign(manifest))
    finally:
        ct.memset(seed.data, 0, seed.length)
        ct.windll.kernel32.LocalFree(ct.c_void_p(seed.data))


def build(spec_path, exe, out, key_file=None):
    check(out.suffix.lower() == ".vxplugin", "输出文件须使用 .vxplugin 后缀")
    spec = json.loads(read(spec_path, MAX_MANIFEST).decode("utf-8"), object_pairs_hook=unique_object)
    validate(spec, key_file is not None)
    agent = spec["capability"] == "compact" and key_file is not None
    expanded_limit = AGENT_EXPANDED if agent else MAX_BYTES
    archive_limit = AGENT_ZIP if agent else MAX_BYTES
    sources = {spec["entry"]: exe, "LICENSE.txt": spec_path.parent / spec.pop("license")}
    check(out.resolve() not in {path.resolve() for path in (spec_path, *sources.values())},
          "输出包不能覆盖插件源文件")
    if "resources" in spec:
        directory = spec_path.parent / spec.pop("resources")
        check(not out.resolve().is_relative_to(directory.resolve()), "请将输出包放在资源目录外")
        for name, path in resources(directory):
            sources[name] = path
            check(len(sources) + 1 + bool(key_file) <= MAX_ENTRIES, "ZIP 条目最多 128 个")
    payload = {}
    remaining = expanded_limit
    for name, path in sources.items():
        check(not key_file or not path.samefile(key_file), "不得将签名密钥作为插件文件")
        data = read(path, min(remaining, AGENT_FILE) if agent else remaining)
        if name == "LICENSE.txt":
            # Git checkouts can change line endings on Windows.
            data = data.replace(b"\r\n", b"\n")
        remaining -= len(data)
        payload[name] = data
    validate_exe(payload[spec["entry"]])
    if agent:
        validate_exe(payload.get("resources/llama/llama-server.exe", b""))
        for name in ("msvcp140.dll", "vcruntime140.dll", "vcruntime140_1.dll"):
            path = "resources/llama/" + name
            check(path in payload, f"Agent 缺少运行库 {path}")
            validate_exe(payload[path], dll=True)
    check(payload["LICENSE.txt"].strip(), "许可文件不能为空")
    spec["files"] = [
        {"path": name, "size": len(data), "sha256": hashlib.sha256(data).hexdigest()}
        for name, data in payload.items()
    ]
    manifest = json.dumps(spec, ensure_ascii=False, separators=(",", ":"), sort_keys=True).encode()
    check(len(manifest) <= MAX_MANIFEST, "清单超过 64 KiB")
    entries = {"manifest.json": manifest}
    if key_file:
        check(out.resolve() != key_file.resolve(), "不能覆盖签名密钥")
        entries["manifest.sig"] = sign(manifest, key_file)
        if agent:
            from cryptography.exceptions import InvalidSignature
            from cryptography.hazmat.primitives.asymmetric.ed25519 import Ed25519PublicKey
            public = Path(__file__).with_name("voxnip-release-1.pub").read_bytes().strip()
            verifier = Ed25519PublicKey.from_public_bytes(base64.b64decode(public, validate=True))
            try:
                verifier.verify(base64.b64decode(entries["manifest.sig"], validate=True), manifest)
            except InvalidSignature as exc:
                raise ValueError("Agent 插件需要官方正式签名") from exc
    check(sum(map(len, entries.values())) <= remaining, f"展开后超过 {expanded_limit >> 20} MiB")
    stream = io.BytesIO()
    with zipfile.ZipFile(stream, "w") as archive:
        for name, data in (entries | payload).items():
            info = zipfile.ZipInfo(name, date_time=(1980, 1, 1, 0, 0, 0))
            info.create_system = 3
            info.external_attr = (stat.S_IFREG | 0o644) << 16
            archive.writestr(info, data, compress_type=zipfile.ZIP_DEFLATED, compresslevel=9)
    check(stream.tell() <= archive_limit, f"压缩后超过 {archive_limit >> 20} MiB")
    out.parent.mkdir(parents=True, exist_ok=True)
    with tempfile.NamedTemporaryFile(dir=out.parent, delete_on_close=False) as temp:
        temp.write(stream.getbuffer())
        temp.close()
        os.replace(temp.name, out)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--spec", required=True, type=Path, help="plugin.json")
    parser.add_argument("--exe", required=True, type=Path, help="Windows x64 插件入口")
    parser.add_argument("--out", required=True, type=Path, help="输出 .vxplugin 文件")
    parser.add_argument("--key-file", type=Path, help="Windows DPAPI 保护的 Ed25519 种子文件，省略则不签名")
    args = parser.parse_args()
    try:
        build(args.spec, args.exe, args.out, args.key_file)
    except (ValueError, OSError) as error:
        parser.error(str(error))


if __name__ == "__main__":
    main()
