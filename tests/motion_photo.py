"""Check the reference still/MP4 boundary even on runners without a media decoder."""
from array import array
from pathlib import Path
from shutil import which
from tempfile import TemporaryDirectory
import sys
import unittest
import wave
from xml.etree import ElementTree as ET

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / "agents/read-motion-photo/scripts"))
import extract

SOURCE = ROOT / "VoXnip_01_MP.jpg"


class MotionPhoto(unittest.TestCase):
    def test_single_file(self):
        photo = SOURCE.read_bytes()
        start = photo.index(b"<x:xmpmeta")
        end = photo.index(b"</x:xmpmeta>") + len(b"</x:xmpmeta>")
        xml = ET.fromstring(photo[start:end])
        camera = "{http://ns.google.com/photos/1.0/camera/}"
        attrs = xml.find(".//{http://www.w3.org/1999/02/22-rdf-syntax-ns#}Description").attrib
        self.assertIn("{urn:voxnip:motion:1.0}Timeline", attrs)
        self.assertEqual(attrs[camera+"MotionPhoto"], "1")
        self.assertEqual(attrs[camera+"MotionPhotoVersion"], "1")
        self.assertEqual(int(attrs[camera+"MotionPhotoPresentationTimestampUs"]), 2700000)
        with TemporaryDirectory() as tmp:
            folder = Path(tmp)
            cues = extract.split_photo(SOURCE, folder)
            self.assertLess(cues[-1]["end_ms"], 3000)
            self.assertEqual(len(cues), 2)
            for cue in cues:
                self.assertEqual(cue.get("source"), "example-text")
                self.assertEqual(cue.get("audio"), "synthetic-tone")
            self.assertEqual([(c["start_ms"], c["end_ms"], c["text"], c["box"]) for c in cues], [
                (120, 1420, "改成七点出发。", [290, 836, 239, 120]),
                (1570, 2810, "按钮换成蓝色。", [68, 1218, 944, 144]),
            ])
            still = (folder / "cover.jpg").read_bytes()
            clip = (folder / "clip.mp4").read_bytes()
            self.assertEqual(still + clip, photo)
            pos = 0
            boxes = []
            while pos < len(clip):
                size = int.from_bytes(clip[pos:pos+4], "big")
                self.assertGreaterEqual(size, 8)
                boxes.append(clip[pos+4:pos+8])
                pos += size
            self.assertEqual(pos,len(clip))
            self.assertTrue({b"ftyp", b"moov", b"mdat"}.issubset(boxes))
            for payload in (still, photo[:-1], b"not a photo"):
                broken = folder / "invalid.jpg"
                broken.write_bytes(payload)
                with self.assertRaises(ValueError):
                    extract.split_photo(broken, folder)

    @unittest.skipUnless(which("ffmpeg") and which("ffprobe"), "需要 FFmpeg 和 FFprobe")
    def test_example_tones(self):
        with TemporaryDirectory() as tmp:
            folder = Path(tmp)
            extract.extract(SOURCE, folder)
            for name in ("brief.md", "transcript.txt"):
                self.assertIn("合成提示音", (folder / name).read_text(encoding="utf-8"))
            with wave.open(str(folder / "audio.wav")) as wav:
                self.assertEqual(wav.getframerate(), 16000)
                samples = array("h", wav.readframes(wav.getnframes()))
                if sys.byteorder != "little":
                    samples.byteswap()
            # 每毫秒 16 个采样点。在每声的前 50 毫秒稳定段数过零次数。
            for start, hz in ((120, 660), (1570, 880)):
                pulse = samples[(start + 15) * 16:(start + 65) * 16]
                self.assertGreater(max(pulse), 2000)
                cycles = sum(a <= 0 < b for a, b in zip(pulse, pulse[1:]))
                self.assertAlmostEqual(cycles, hz / 20, delta=1)
            # 编码边缘留出余量，防止语音片段混入两声之间或片尾。
            for start, end in ((0, 100), (525, 1550), (1975, 3000)):
                self.assertLess(max(map(abs, samples[start * 16:end * 16])), 16)


if __name__ == "__main__":
    unittest.main()
