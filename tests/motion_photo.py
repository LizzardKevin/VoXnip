"""Check the reference still/MP4 boundary even on runners without a media decoder."""
from pathlib import Path
from tempfile import TemporaryDirectory
import sys
import unittest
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


if __name__ == "__main__":
    unittest.main()
