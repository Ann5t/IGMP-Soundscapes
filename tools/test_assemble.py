import json
from pathlib import Path
import tempfile
import unittest
import wave

from assemble import Builder, check_revisions


class ConfigOnly(unittest.TestCase):
    def setUp(self):
        self.dir = tempfile.TemporaryDirectory()
        self.addCleanup(self.dir.cleanup)
        root = Path(self.dir.name)
        self.root = root / "example"
        self.blobs = root / "public/blobs"
        self.blobs.mkdir(parents=True)
        (self.root / "audio").mkdir(parents=True)
        with wave.open(str(self.root / "audio/local.wav"), "wb") as track:
            track.setparams((1, 2, 24000, 0, "NONE", ""))
            track.writeframes(b"\x01\x10" * 2400)
        self.item = {"file": "local.wav", "title": {"en": "Example", "zh": "示例"}}
        self.info = {"id": "example", "revision": 1, "title": {"en": "Local", "zh": "本机"},
                     "playlist": {"tracks": [self.item], "gap_ms": 4000}}

    def build(self):
        return Builder(self.root, self.info, self.root.parent, self.blobs.parent).build()

    def test_a_playlist_needs_no_script_or_executable(self):
        release = self.build()
        manifest = json.loads((self.blobs / release["manifest"]["sha256"]).read_bytes())
        self.assertEqual(release["required"], ["playlist-1"])
        self.assertEqual(manifest["program"],
                         {"type": "playlist", "tracks": ["local"], "gap_ms": 4000, "background": ""})
        self.assertEqual(manifest["assets"]["local"]["title"]["zh"], "示例")
        self.assertEqual(len(list(self.blobs.iterdir())), 2)

    def test_duplicate_or_rewritten_revisions_cannot_be_signed(self):
        release = self.build()
        with self.assertRaises(ValueError):
            check_revisions({}, [release, release])
        with self.assertRaises(ValueError):
            check_revisions({"releases": [release]}, [dict(release, download_bytes=1)])
        latest = dict(release, revision=2)
        history = check_revisions({"releases": [release]}, [latest])
        self.assertEqual(history, [latest, release])
        self.assertEqual(check_revisions({"releases": history}, [latest]), history)

    def test_about_credit_remains_separate_from_consent(self):
        self.info["attribution"] = {"en": "Example author", "zh": "作者"}
        with self.assertRaises(ValueError):
            self.build()
        self.info["required"] = ["playlist-1", "attribution-1"]
        release = self.build()
        self.assertIsNone(release.get("notice"))
        manifest = json.loads((self.blobs / release["manifest"]["sha256"]).read_bytes())
        self.assertEqual(manifest["attribution"]["zh"], "作者")

    def test_relisting_checks_retired_revisions_without_making_them_discoverable(self):
        release = self.build()
        previous = {"releases": [release]}
        self.assertEqual(check_revisions(previous, []), [])
        with self.assertRaises(ValueError):
            check_revisions({"releases": []}, [dict(release, download_bytes=1)], [release])
        self.assertEqual(check_revisions({}, [release], [release]), [release])
        newer = dict(release, revision=2)
        self.assertEqual(check_revisions({}, [newer], [release]), [newer])

    def test_paths_and_scripts_are_rejected(self):
        self.item["file"] = "../elsewhere.wav"
        with self.assertRaises(ValueError):
            self.build()
        self.item["file"] = "local.wav"
        (self.root / "prepare.py").write_text("raise AssertionError('should not run')")
        with self.assertRaises(ValueError):
            self.build()


if __name__ == "__main__":
    unittest.main()
