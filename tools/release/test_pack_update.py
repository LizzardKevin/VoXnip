"""仅用模拟程序和 RFC 8032 §7.1 TEST 1 公开向量验收更新打包。"""

import base64
import ctypes as ct
import hashlib
import json
import os
import struct
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

import pack_update as pack

HERE = Path(__file__).resolve().parent
SEED = bytes.fromhex("9d61b19deffd5a60ba844af492ec2cc44449c5697b326919703bac031cae7f60")
PUBLIC = bytes.fromhex("d75a980182b10ab7d54bfed3c964073a0ee172f3daa62325af021a68f707511a")


def protect_fixture(path):
    class Blob(ct.Structure):
        _fields_ = [("length", ct.c_uint32), ("data", ct.c_void_p)]

    data = ct.create_string_buffer(SEED)
    source, protected = Blob(len(SEED), ct.addressof(data)), Blob()
    if not ct.windll.crypt32.CryptProtectData(
            ct.byref(source), None, None, None, None, 1, ct.byref(protected)):
        raise ct.WinError()
    try:
        path.write_bytes(ct.string_at(protected.data, protected.length))
    finally:
        ct.windll.kernel32.LocalFree(ct.c_void_p(protected.data))


def fake_binary(directory):
    # 用系统编译器生成带真实 Windows 版本资源的测试文件，不启动该程序。
    code = directory / "fixture.cs"
    exe = directory / "fixture.exe"
    marker = ",".join(map(str, b"VoXnip update v1: desktop\0\0"))
    code.write_text(f"""
        [assembly: System.Reflection.AssemblyProduct("VoXnip")]
        [assembly: System.Reflection.AssemblyInformationalVersion("0.1.1")]
        class Sample {{
            static void Main() {{ System.Console.Write(new byte[] {{ {marker} }}); }}
        }}
    """, encoding="ascii")
    compiler = Path(os.environ["WINDIR"]) / "Microsoft.NET/Framework64/v4.0.30319/csc.exe"
    subprocess.run([compiler, "/nologo", "/target:winexe", "/platform:x64", f"/out:{exe}", code],
                   check=True)
    return exe.read_bytes()


@unittest.skipUnless(os.name == "nt", "需要 Windows 版本资源和 DPAPI")
class ReleaseTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        with tempfile.TemporaryDirectory(dir=HERE) as directory:
            cls.binary = fake_binary(Path(directory))

    def setUp(self):
        temp = tempfile.TemporaryDirectory(dir=HERE)
        self.addCleanup(temp.cleanup)
        root = Path(temp.name)
        self.key = root / "rfc8032-test.dpapi"
        self.desktop = root / "普通.exe"
        self.portable = root / "便携.exe"
        self.out = root / "发布 文件"
        self.desktop.write_bytes(self.binary)
        self.portable.write_bytes(self.binary.replace(b"desktop\0\0", b"portable\0"))
        protect_fixture(self.key)

    def test_signed_cli(self):
        from cryptography.exceptions import InvalidSignature
        from cryptography.hazmat.primitives.asymmetric.ed25519 import Ed25519PublicKey

        subprocess.run([sys.executable, "-B", HERE / "pack_update.py", "--version", "0.1.1",
                        "--portable", self.portable, "--desktop", self.desktop,
                        "--key-file", self.key, "--out", self.out], check=True)
        manifest = (self.out / "voxnip-update.json").read_bytes()
        signature = base64.b64decode((self.out / "voxnip-update.sig").read_bytes(), validate=True)
        public = Ed25519PublicKey.from_public_bytes(PUBLIC)
        public.verify(signature, b"VoXnip desktop update v1\0" + manifest)
        with self.assertRaises(InvalidSignature):
            public.verify(signature, manifest)
        with self.assertRaises(InvalidSignature):
            public.verify(signature, b"VoXnip desktop update v1\0" + manifest + b"\n")
        self.assertEqual(len(list(self.out.iterdir())), 4)
        artifacts = {}
        for kind, source in (("desktop", self.desktop), ("portable", self.portable)):
            name = f"VoXnip-0.1.1-windows-x64-{kind}.exe"
            data = source.read_bytes()
            self.assertEqual((self.out / name).read_bytes(), data)
            artifacts[kind] = {"name": name, "size": len(data), "sha256": hashlib.sha256(data).hexdigest()}
        self.assertEqual(json.loads(manifest.decode("utf-8")), {
            "format": 1, "product": "VoXnip", "version": "0.1.1",
            "target": "windows-x86_64", "artifacts": artifacts,
        })

    def reject(self, version="0.1.1"):
        with patch.object(pack, "sign") as signer, self.assertRaises(ValueError):
            pack.build(version, self.desktop, self.portable, self.out, self.key)
        signer.assert_not_called()
        self.assertFalse(self.out.exists())

    def test_only_correct_stable_version(self):
        for version in ("v0.1.1", "0.1.01", "0.1.1-beta", "0.1.1+build", "0.1.2", "0.1.65536"):
            with self.subTest(version=version):
                self.reject(version)

    def test_wrong_product_marker_or_architecture(self):
        data = self.binary
        pe = struct.unpack_from("<I", data, 60)[0]
        for case, invalid in {
            "产品名": data.replace("VoXnip".encode("utf-16le"), "Other!".encode("utf-16le")),
            "无发布标记": data.replace(b"VoXnip update", b"VoXnip sample"),
            "两个标记": data + b"VoXnip update v1: portable\0",
            "同一版": self.portable.read_bytes(),
            "截断": data[:pe + 12],
            "非 x64": data[:pe + 4] + b"\x4c\x01" + data[pe + 6:],
        }.items():
            with self.subTest(case=case):
                self.desktop.write_bytes(invalid)
                self.reject()

    def test_swapped_channels_and_conflicting_paths(self):
        self.desktop, self.portable = self.portable, self.desktop
        self.reject()
        self.desktop = self.portable
        self.reject()
        self.desktop = self.key
        self.reject()

    def test_signing_failure_and_existing_output(self):
        with patch.object(pack, "sign", side_effect=ValueError("签名失败")), self.assertRaisesRegex(
                ValueError, "签名失败"):
            pack.build("0.1.1", self.desktop, self.portable, self.out, self.key)
        self.assertFalse(self.out.exists())
        self.out.mkdir()
        old = self.out / "voxnip-update.json"
        old.write_bytes(b"keep")
        with self.assertRaisesRegex(ValueError, "新目录"):
            pack.build("0.1.1", self.desktop, self.portable, self.out, self.key)
        self.assertEqual(old.read_bytes(), b"keep")


if __name__ == "__main__":
    unittest.main()
