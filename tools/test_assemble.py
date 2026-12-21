import json
from pathlib import Path
import shutil
import tempfile
import unittest
from unittest.mock import patch
import wave

from assemble import Builder, assemble, check_revisions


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

    def test_retired_revisions_survive_repeated_catalog_builds_on_disk(self):
        root = self.root.parent
        folder = root / "packs/example"
        shutil.copytree(self.root, folder)
        pack = folder / "pack.json"
        out = root / "out"
        ledger = out / "revisions.json"
        body = out / "body.json"
        catalog = out / "library/catalog.json"

        # Exercise the real staging and replace steps without requiring a signing key.
        def fake_run(_player, tool, *args):
            if tool != "cargo":
                _, source, index, key, _ = args
                index.write_bytes(source.read_bytes())
                key.write_text("fixture")

        with (patch("assemble.ROOT", root), patch("assemble.run", fake_run),
              patch("assemble.cargo_target_dir", return_value=root)):
            pack.write_text(json.dumps(self.info))
            assemble(root, out, 0)
            first = json.loads(body.read_bytes())["releases"]
            self.assertEqual(len(first), 1)
            pack.rename(folder / "withdrawn.json")
            assemble(root, out, 0)
            self.assertEqual(json.loads(ledger.read_bytes()), first)
            self.assertEqual(json.loads(catalog.read_bytes())["releases"], [])
            self.assertFalse((out / "library/revisions.json").exists())
            before = [p.read_bytes() for p in (ledger, body, catalog)]
            self.info["title"]["en"] = "Updated"
            pack.write_text(json.dumps(self.info))
            with self.assertRaises(ValueError):
                assemble(root, out, 0)
            self.assertEqual([p.read_bytes() for p in (ledger, body, catalog)], before)
            self.info["revision"] = 2
            pack.write_text(json.dumps(self.info))
            assemble(root, out, 0)
            self.assertEqual([r["revision"] for r in json.loads(ledger.read_bytes())], [1, 2])
            current = json.loads(catalog.read_bytes())
            self.assertEqual(current["sequence"], 3)
            self.assertEqual([r["revision"] for r in current["releases"]], [2])

            self.info["revision"] = 3
            pack.write_text(json.dumps(self.info))
            assemble(root, out, 0, current_only=True)
            self.assertEqual([r["revision"] for r in json.loads(ledger.read_bytes())], [1, 2, 3])
            current = json.loads(catalog.read_bytes())
            self.assertEqual([r["revision"] for r in current["releases"]], [3])
            pack.write_text(json.dumps(dict(self.info, revision=2, title={"en": "Changed"})))
            with self.assertRaises(ValueError):
                assemble(root, out, 0, current_only=True)
            self.assertEqual(json.loads(catalog.read_bytes()), current)

    def test_preview_fallback_requires_a_pinned_manifest_and_capability(self):
        self.info["preview_for"] = ["a" * 64]
        with self.assertRaises(ValueError):
            self.build()
        self.info["required"] = ["playlist-1", "preview-fallback-1"]
        self.info["preview_for"] = ["*"]
        with self.assertRaises(ValueError):
            self.build()
        self.info["preview_for"] = ["b" * 64, "b" * 64]
        with self.assertRaises(ValueError):
            self.build()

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
