"""Run after fetching the locked desktop and Agent crates for Windows x64."""
import hashlib
from pathlib import Path
import re
import tempfile
import unittest
from unittest.mock import patch

import third_party as notices


class NoticesTest(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.text = notices.generate()
        cls.index, cls.bodies = cls.text.split("\nLicense texts and notices\n")
        cls.packages = dict(re.findall(r"^([\w-]+) \d[\w.\-+]* \| ([^|]+) \|", cls.index, re.M))

    def test_runtime_scope(self):
        for name in ("tauri", "jpeg-encoder", "ed25519-dalek", "zip", "option-ext"):
            self.assertIn("Desktop, Portable", self.packages[name])
        self.assertIn("Agent", self.packages["regex"])
        for name in ("resvg", "tauri-build", "serde_derive", "tokio-macros", "objc2", "gtk",
                     "wasm-bindgen", "voxnip-updater"):
            self.assertNotIn(name, self.packages)

    def test_supplemental_notices(self):
        for path in notices.NOTICES.glob("*.txt"):
            self.assertIn(path.read_text("utf-8").strip(), self.bodies, path.name)
        for text in ("Copyright (c) 2021 Bill Avery", "Copyright (c) 2016 Dropbox, Inc.",
                     "NOTICES AND INFORMATION", "UNICODE LICENSE V3", "Mozilla Public License Version 2.0",
                     "Copyright 2006 The Android Open Source Project", "END OF W3C SHORT NOTICE",
                     "Dmitry Vyukov", "Copyright 2020 Actyx AG", "END OF TERMS AND CONDITIONS"):
            self.assertIn(text, self.bodies)
        self.assertIn("This software is based in part on the work of the Independent JPEG Group.", self.index)
        self.assertIn("https://static.crates.io/crates/option-ext/option-ext-0.2.0.crate", self.index)
        self.assertIn("WebView2LoaderStatic.lib", self.index)
        self.assertIn("src/unicode_tables/LICENSE-UNICODE", self.index)

    def test_references_and_no_local_paths(self):
        refs = set(re.findall(r"^  \[(\d+)\] ", self.index, re.M))
        bodies = re.findall(r"^\[(\d+)\] =+", self.bodies, re.M)
        self.assertEqual(sorted(refs), bodies)
        self.assertNotIn(str(notices.ROOT), self.text)
        self.assertNotIn(str(Path.home()), self.text)
        self.assertNotIn("\x00", self.text)

    def test_fails_on_missing_required_license(self):
        for expression in ("MIT AND BSD-3-Clause", "MPL-2.0", "unknown"):
            with self.assertRaisesRegex(ValueError, "license"):
                notices.validate("example", expression, {"LICENSE": "Permission is hereby granted, free of charge"})

    def test_archive_must_match_lock(self):
        with tempfile.TemporaryDirectory() as temp, patch.dict("os.environ", {"CARGO_HOME": temp}):
            path = Path(temp) / "registry/cache/example/demo-1.0.0.crate"
            path.parent.mkdir(parents=True)
            path.write_bytes(b"expected")
            digest = hashlib.sha256(path.read_bytes()).hexdigest()
            self.assertEqual(notices.cached_archive("demo", "1.0.0", digest), path)
            path.write_bytes(b"changed")
            with self.assertRaisesRegex(ValueError, "demo-1.0.0"):
                notices.cached_archive("demo", "1.0.0", digest)

    def test_deterministic_cli(self):
        with tempfile.TemporaryDirectory() as temp:
            path = Path(temp) / "release" / "THIRD-PARTY-NOTICES.txt"
            with patch("sys.argv", ["third_party.py", "--out", str(path)]):
                notices.main()
            self.assertEqual(path.read_bytes(), self.text.encode("utf-8"))


if __name__ == "__main__":
    unittest.main()
