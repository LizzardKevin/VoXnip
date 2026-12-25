"""Run with python -m unittest discover -s plugins -p test_pack.py."""

import base64
import hashlib
import json
import os
import struct
import subprocess
import sys
import tempfile
import tomllib
import unittest
import zipfile
from pathlib import Path

import pack

ROOT = Path(__file__).resolve().parent
OFFICIAL = {
    "recognition": ("recognition", "recognition/1", "selection.image", "ink.strokes"),
    "translate": ("translate", "selection-action/1", "selection.image", "agent.translate", "selection.text"),
    "redact": ("redact", "selection-action/1", "selection.image"),
    "palette": ("palette", "selection-action/1", "selection.image"),
    "table": ("table", "selection-action/1", "selection.image"),
    "stitch": ("stitch", "images-png/1", "history.images"),
    "qwen": ("compact", "agent-text/3", "annotation.text", "selection.image"),
}


def pe_header():
    # Only a PE header. None of the package contents are executed by these tests.
    data = bytearray(512)
    data[:2] = b"MZ"
    struct.pack_into("<I", data, 60, 128)
    struct.pack_into("<4sHH12xHHH", data, 128, b"PE\0\0", 0x8664, 1, 240, 0x22, 0x20B)
    return data


class PackageTests(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.work = Path(temp.name) / "外部 作者"
        self.work.mkdir()
        self.out = self.work / "dist" / "test.vxplugin"
        self.exe = self.work / "engine.exe"
        self.exe.write_bytes(pe_header())
        (self.work / "LICENSE").write_bytes(b"Test license\n")
        self.spec = self.work / "plugin.json"
        self.example = dict(
            format=1, id="org.example.reader", name={"zh": "示例", "en": "Reader"},
            version="1.2.3-rc.1+build.3", publisher={"name": "Example"},
            host={"min": "0.1.0", "api": 1, "maxExclusive": "2.0.0"},
            target="windows-x86_64", entry="bin/windows-x86_64/reader.exe", capability="ocr",
            protocol="selection-png/1", access=["selection.image"], license="LICENSE",
        )

    def cli(self, spec, *extra):
        subprocess.run([
            sys.executable, ROOT / "pack.py", "--spec", spec, "--exe", self.exe,
            "--out", self.out, *extra,
        ], cwd=self.work, check=True)

    def write_spec(self, **changes):
        self.spec.write_text(json.dumps(self.example | changes), encoding="utf8")

    def verify_unsigned_package(self):
        with zipfile.ZipFile(self.out) as package:
            manifest = json.loads(package.read("manifest.json").decode("utf8"))
            self.assertEqual(set(manifest["publisher"]), {"name"})
            names = ["manifest.json"] + [f["path"] for f in manifest["files"]]
            self.assertEqual(package.namelist(), names)
            self.assertEqual(len(names), len(set(names)))
            self.assertEqual(package.read(manifest["entry"]), self.exe.read_bytes())
            for item in manifest["files"]:
                data = package.read(item["path"])
                self.assertEqual(item["size"], len(data))
                self.assertEqual(item["sha256"], hashlib.sha256(data).hexdigest())
            return manifest

    def test_012_stable_catalog(self):
        desktop = ROOT.parent / "desktop"
        app = tomllib.loads((desktop / "src-tauri/Cargo.toml").read_text("utf8"))["package"]
        if app["version"] != "0.1.2":
            self.skipTest("Checks the coordinated 0.1.2 release only")
        for name in json.loads((desktop / "official-plugins.json").read_text("utf8")):
            with self.subTest(plugin=name):
                spec = json.loads((ROOT / name / "plugin.json").read_text("utf8"))
                self.assertEqual(spec["version"], app["version"], "Use the stable release version for each 0.1.2 plugin")

    def test_independent_official_packages(self):
        license_text = (ROOT / "LICENSE.txt").read_text("utf8")
        self.assertTrue(license_text.startswith((ROOT.parent / "LICENSE").read_text("utf8").strip()))
        self.assertEqual(set(OFFICIAL), set(json.loads((ROOT.parent / "desktop/official-plugins.json").read_text("utf8"))))
        for kind, (cap, protocol, *access) in OFFICIAL.items():
            with self.subTest(kind=kind):
                directory = ROOT / kind
                spec = directory / "plugin.json"
                source = json.loads(spec.read_text("utf8"))
                self.assertEqual(source["publisher"], {"name": "VoXnip", "keyId": "voxnip-release-1"})
                self.cli(spec)
                manifest = self.verify_unsigned_package()
                self.assertEqual(manifest["format"], 2)
                self.assertEqual(manifest["settings"], source["settings"])
                self.assertEqual(manifest["publisher"], {"name": "VoXnip"})
                self.assertEqual(manifest["id"], "org.voxnip." + kind)
                self.assertEqual(manifest["capability"], cap)
                self.assertEqual(manifest["protocol"], protocol)
                self.assertEqual(manifest["access"], access)
                if kind == "translate":
                    self.assertEqual(manifest["inputs"], ["selection-text/1"])
                else:
                    self.assertNotIn("inputs", manifest)
                self.assertEqual(set(manifest["name"]), {"zh", "en", "fr", "ja", "es", "ko"})
                crate = tomllib.loads((directory / "Cargo.toml").read_text("utf8"))["package"]
                self.assertEqual(manifest["entry"], f"bin/windows-x86_64/{crate['name']}.exe")
                self.assertEqual(manifest["version"], crate["version"])
                with zipfile.ZipFile(self.out) as package:
                    self.assertEqual(package.read("LICENSE.txt"), license_text.encode("utf8"))
                for dep in tomllib.loads((directory / "Cargo.lock").read_text("utf8"))["package"]:
                    if "source" in dep:
                        self.assertIn(f"{dep['name']}-{dep['version']}", license_text,
                                      "请同步更新 plugins/LICENSE.txt 中的上游依赖许可")

    def test_selection_text_requires_matching_input_and_access(self):
        for cap in ("translate", "selection"):
            base = ["selection.image"] + (["agent.translate"] if cap == "translate" else [])
            old = dict(format=2, capability=cap, protocol="selection-action/1", settings=[], access=base)
            new = old | dict(inputs=["selection-text/1"], access=[*base, "selection.text"])
            for spec in (old, new):
                self.write_spec(**spec)
                pack.build(self.spec, self.exe, self.out)
                manifest = self.verify_unsigned_package()
                self.assertEqual(manifest.get("inputs"), spec.get("inputs"))
                self.assertEqual(manifest["access"], spec["access"])
            previous = self.out.read_bytes()
            for bad in [
                old | {"access": new["access"]}, old | {"inputs": new["inputs"]},
                new | {"access": [*new["access"], "selection.text"]},
                new | {"access": ["selection.text", *base]},
                new | {"protocol": "selection-text/1"}, new | {"capability": "redact"},
                *(new | {"inputs": value} for value in
                  [None, "selection-text/1", [], ["selection-text/2"], new["inputs"] * 2]),
            ]:
                with self.subTest(spec=bad), self.assertRaises(ValueError):
                    self.write_spec(**bad)
                    pack.build(self.spec, self.exe, self.out)
            self.assertEqual(previous, self.out.read_bytes())

    def test_community_resources_and_reproducibility(self):
        resources = self.work / "assets"
        (resources / "子目录").mkdir(parents=True)
        (resources / "子目录" / "data.txt").write_bytes(b"test")
        (resources / "model.bin").write_bytes(b"\0\1")
        self.write_spec(resources="assets")
        self.cli(self.spec)
        first = self.out.read_bytes()
        os.utime(self.exe, (1234567890, 1234567890))
        (self.work / "LICENSE").write_bytes(b"Test license\r\n")
        self.cli(self.spec)
        self.assertEqual(first, self.out.read_bytes())
        manifest = self.verify_unsigned_package()
        self.assertEqual({k: v for k, v in manifest.items() if k != "files"},
                         {k: v for k, v in self.example.items() if k != "license"})
        self.assertEqual([item["path"] for item in manifest["files"]], [
            self.example["entry"], "LICENSE.txt", "resources/model.bin", "resources/子目录/data.txt",
        ])

    def test_agent_protocol_and_large_packages_require_official_identity(self):
        from unittest.mock import patch
        spec = dict(format=2, id="org.voxnip.qwen", capability="compact", protocol="agent-text/3",
                    access=["annotation.text", "selection.image"], settings=[], resources="assets",
                    publisher={"name": "VoXnip", "keyId": "voxnip-release-1"})
        directory = self.work / "assets" / "llama"
        directory.mkdir(parents=True)
        (directory / "llama-server.exe").write_bytes(pe_header())
        for change in [{"protocol": "compact-text/1"}, {"protocol": "agent-text/2"},
                       {"id": "org.example.agent", "publisher": {"name": "Example"}},
                       {"access": ["annotation.text"]}, {"access": ["selection.image", "annotation.text"]}]:
            self.write_spec(**(spec | change))
            with self.assertRaises(ValueError):
                pack.build(self.spec, self.exe, self.out)
        self.write_spec(**spec)
        blob = directory / "engine.dll"
        with blob.open("wb") as stream:
            stream.truncate(pack.MAX_BYTES + 1)
        with self.assertRaises(ValueError):
            pack.build(self.spec, self.exe, self.out)
        fixture = self.work / "test-key-placeholder"
        fixture.touch()
        with patch.object(pack, "sign", return_value=base64.b64encode(bytes(64))) as sign:
            dll = pe_header()
            dll[128 + 23] |= 0x20
            for name in ("msvcp140.dll", "vcruntime140.dll", "vcruntime140_1.dll"):
                with self.assertRaisesRegex(ValueError, name):
                    pack.build(self.spec, self.exe, self.out, fixture)
                (directory / name).write_bytes(pe_header())
                with self.assertRaisesRegex(ValueError, "x64 DLL"):
                    pack.build(self.spec, self.exe, self.out, fixture)
                (directory / name).write_bytes(dll)
            sign.assert_not_called()
            with self.assertRaisesRegex(ValueError, "正式签名"):
                pack.build(self.spec, self.exe, self.out, fixture)
            sign.assert_called_once()
            with blob.open("wb") as stream:
                stream.truncate(pack.AGENT_FILE + 1)
            with self.assertRaisesRegex(ValueError, "大小限制"):
                pack.build(self.spec, self.exe, self.out, fixture)
            sign.assert_called_once()
        self.assertFalse(self.out.exists())

    def test_settings_are_data_in_the_manifest(self):
        labels = {"zh": "语言", "en": "Language", "fr": "Langue"}
        choice = dict(type="choice", key="lang", label=labels, default="auto", options=[
            dict(value="auto", label={"zh": "自动", "en": "Auto"}),
            dict(value="en-US", label={"zh": "英语", "en": "English"}),
        ])
        toggle = dict(type="toggle", key="show_hints", label={"zh": "提示", "en": "Hints"}, default=True)
        v2 = dict(format=2, protocol="selection-png/2")
        for schema in [[], [choice, toggle]]:
            self.write_spec(**v2, settings=schema)
            pack.build(self.spec, self.exe, self.out)
            self.assertEqual(self.verify_unsigned_package()["settings"], schema)
        previous = self.out.read_bytes()
        for change in [
            {"settings": []}, v2, {"format": 2, "settings": []},
            v2 | {"capability": "qr", "settings": []},
            v2 | {"host": {"min": "0.1.0", "api": 2}, "settings": []},
        ]:
            with self.subTest(change=change), self.assertRaises(ValueError):
                self.write_spec(**change)
                pack.build(self.spec, self.exe, self.out)
        for schema in [
            {}, None, [toggle, toggle], [toggle | {"key": str(i)} for i in range(17)],
            [choice | {"default": "fr"}], [choice | {"default": True}],
            [choice | {"options": choice["options"][:1]}], [choice | {"options": choice["options"] * 2}],
            [choice | {"options": [dict(value=str(i), label=labels) for i in range(33)], "default": "0"}],
            [choice | {"options": [*choice["options"], dict(value="../x", label=labels)]}],
            [choice | {"options": [*choice["options"], dict(value="zh", label=labels, path="foo")]}],
            [choice | {"script": "run.exe"}], [toggle | {"options": []}], [toggle | {"default": 1}],
            [toggle | {"key": "a" * 65}], [toggle | {"key": "颜色"}], [toggle | {"type": "script"}],
            [toggle | {"label": {"en": "Hints"}}], [toggle | {"label": labels | {"de": "Sprache"}}],
            [toggle | {"label": labels | {"en": "a" * 129}}], [toggle | {"label": labels | {"zh": " "}}],
        ]:
            with self.subTest(schema=schema), self.assertRaises(ValueError):
                self.write_spec(**v2, settings=schema)
                pack.build(self.spec, self.exe, self.out)
        self.assertEqual(previous, self.out.read_bytes())

    def test_bad_declarations_do_not_replace_a_working_package(self):
        self.write_spec()
        pack.build(self.spec, self.exe, self.out)
        previous = self.out.read_bytes()
        for field, value in [
            ("id", "org..reader"), ("id", "org.-example.reader"), ("id", "org.voxnip.ocr"),
            ("publisher", {"name": "VoXnip Labs"}), ("publisher", {"name": "截语团队"}),
            ("entry", "bin/windows-x86_64/NUL.exe"), ("entry", "../reader.exe"),
            ("entry", "bin/windows-x86_64/a:b.exe"), ("entry", r"bin/windows-x86_64/a\b.exe"),
            ("target", "windows-arm64"), ("version", "1.0.0-01"), ("version", "1.2"),
            ("host", {"min": "0.1.0", "api": 1, "maxExclusive": "0.1.0-rc"}),
            ("protocol", "strokes/1"), ("access", ["selection.image", "screen.region"]),
            ("format", True), ("files", []),
        ]:
            with self.subTest(field=field, value=value), self.assertRaises(ValueError):
                self.write_spec(**{field: value})
                pack.build(self.spec, self.exe, self.out)
        self.spec.write_text('{"name":{"en":"A","en":"B"}}', encoding="utf8")
        with self.assertRaisesRegex(ValueError, "重复"):
            pack.build(self.spec, self.exe, self.out)
        self.assertEqual(self.out.read_bytes(), previous)

    def test_bad_executable_and_size_limits(self):
        self.write_spec()
        for content in [b"not an exe", pe_header()[:128], pe_header() + bytes(pack.MAX_BYTES)]:
            self.exe.write_bytes(content)
            with self.assertRaises(ValueError):
                pack.build(self.spec, self.exe, self.out)
        self.exe.write_bytes(pe_header())
        data = self.work / "files"
        data.mkdir()
        self.write_spec(resources="files")
        (data / "expanded.bin").write_bytes(bytes(pack.MAX_BYTES - 600))
        with self.assertRaisesRegex(ValueError, "展开后"):
            pack.build(self.spec, self.exe, self.out)
        (data / "expanded.bin").write_bytes(b"")
        for index in range(125):
            (data / str(index)).touch()
        with self.assertRaisesRegex(ValueError, "条目"):
            pack.build(self.spec, self.exe, self.out)
        self.assertFalse(self.out.exists())

    @unittest.skipUnless(os.name == "nt", "Windows DPAPI")
    def test_signed_bytes_with_public_rfc8032_vector(self):
        import ctypes as ct
        from cryptography.hazmat.primitives.asymmetric.ed25519 import Ed25519PublicKey

        # RFC 8032 §7.1 TEST 1. Public fixture, never a trusted publisher.
        seed = bytes.fromhex("9d61b19deffd5a60ba844af492ec2cc44449c5697b326919703bac031cae7f60")
        public = bytes.fromhex("d75a980182b10ab7d54bfed3c964073a0ee172f3daa62325af021a68f707511a")
        key_file = self.work / "rfc8032-test.dpapi"

        class Blob(ct.Structure):
            _fields_ = [("length", ct.c_uint32), ("data", ct.c_void_p)]

        buffer = ct.create_string_buffer(seed)
        source, protected = Blob(len(seed), ct.addressof(buffer)), Blob()
        self.assertTrue(ct.windll.crypt32.CryptProtectData(
            ct.byref(source), None, None, None, None, 1, ct.byref(protected)))
        try:
            key_file.write_bytes(ct.string_at(protected.data, protected.length))
        finally:
            ct.windll.kernel32.LocalFree(ct.c_void_p(protected.data))
        self.write_spec(publisher={"name": "Example", "keyId": "rfc8032-test"})
        self.cli(self.spec, "--key-file", key_file)
        with zipfile.ZipFile(self.out) as package:
            manifest = package.read("manifest.json")
            self.assertEqual(json.loads(manifest)["publisher"]["keyId"], "rfc8032-test")
            signature = base64.b64decode(package.read("manifest.sig"), validate=True)
            Ed25519PublicKey.from_public_bytes(public).verify(signature, manifest)
            self.assertEqual(len(package.namelist()), 4)
        self.write_spec(license=key_file.name, publisher={"name": "Example", "keyId": "rfc8032-test"})
        with self.assertRaisesRegex(ValueError, "密钥"):
            pack.build(self.spec, self.exe, self.out, key_file)


if __name__ == "__main__":
    unittest.main()
