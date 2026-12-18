"""No installed player or game data is read by these tests."""
import json
from pathlib import Path
import tempfile
from types import SimpleNamespace
from unittest.mock import Mock
import unittest

from import_legacy import MARKER, STAGE, WORLD, migrate, ordinary, preferences, rule_settings


class Migration(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.root = Path(tmp.name) / "old"
        self.root.mkdir()
        self.output = self.root.parent / "new"

    def test_junctions_are_rejected_even_without_path_is_junction(self):
        entry = Mock(spec=["name", "lstat"])
        entry.lstat.return_value = SimpleNamespace(st_mode=0o40755, st_file_attributes=0x400)
        with self.assertRaisesRegex(ValueError, "Linked path"):
            ordinary(entry)

    def test_all_180_codes_round_trip(self):
        choices = {}
        for code in range(180):
            fields = rule_settings(code, True)
            version, scene, gap = (int(fields[k]) for k in ("version", "scene", "interval"))
            self.assertTrue(0 <= version < 12 and 0 <= scene < 5 and 0 <= gap < 3)
            if version >= 9:
                restored = 135 + (version - 9) * 15 + scene * 3 + gap
            elif scene == 0:
                restored = 108 + version * 3 + gap
            else:
                restored = version * 12 + (scene - 1) * 3 + gap
            self.assertEqual(code, restored)
            choices[version, scene, gap] = code
        self.assertEqual(len(choices), 180)
        self.assertEqual(rule_settings(255, False), rule_settings(108, False))

    def test_desktop_keeps_files_but_leaves_consent_pending(self):
        root = self.root
        world = {"scene": 2, "time_ms": 250, "rain": True, "thunder": False, "seed": 5,
                 "rain_in": 13000, "thunder_in": 19000, "move_in": 10625}
        obj = "ef" * 20
        for name, text in {"rules": "151", "game": "1", "notice-v1": "1", "music-percent": "75",
                           "autostart": "1", "world-v1.json": json.dumps(world),
                           "music/demo.ogg": "demo", "s10/late-D-2.pcm": "sample",
                           "diagnostics/100-10-0.jsonl": "{}", "diagnostics/installation.id": "ff-a",
                           "assets/objects/ef/" + obj: "object", "assets/debug.jks": "skip",
                           "diagnostics/profile.key": "skip", "debug.jks": "skip"}.items():
            dest = root / name
            dest.parent.mkdir(parents=True, exist_ok=True)
            dest.write_text(text, encoding="utf8")
        original = {p: p.read_bytes() for p in root.rglob("*") if p.is_file()}
        key = "a" * 64

        def stage(source, catalog, data):
            payload = json.loads(source.read_text(encoding="utf8"))
            self.assertEqual(payload["active"], STAGE)
            self.assertEqual(payload["volume"], 75)
            self.assertEqual(payload["installed"], {})
            self.assertTrue(payload["auto_open"])
            self.assertNotIn("consent", json.dumps(payload))
            self.assertEqual(json.loads(payload["pending"][WORLD]["state"]), world)
            data.mkdir()
            return key

        migrate(root, self.output, False, None, stage)
        lib = self.output / "libraries" / key
        self.assertEqual((lib / "imports" / STAGE / "late-D-2.pcm").read_bytes(), b"sample")
        self.assertEqual((lib / "imports" / WORLD / "demo.ogg").read_bytes(), b"demo")
        self.assertEqual((lib / "objects/ef" / obj).read_bytes(), b"object")
        self.assertEqual(json.loads((self.output / MARKER).read_bytes())["copied"], 5)
        self.assertFalse(any(p.suffix in [".key", ".jks"] for p in self.output.rglob("*")))
        self.assertIn("Already imported", migrate(root, self.output, False, None, None))
        self.assertEqual(original, {p: p.read_bytes() for p in root.rglob("*") if p.is_file()})

    def test_android_does_not_reuse_global_confirmation(self):
        (self.root / "no_backup").mkdir()
        pref = self.root / "shared_prefs"
        pref.mkdir()
        (pref / "Main.xml").write_text(
            '<map><boolean name="noticeV1" value="true"/><int name="rules" value="179"/>'
            '<boolean name="nature" value="false"/><int name="musicPercent" value="50"/></map>')
        (pref / "scenes.xml").write_text('<map><boolean name="remix" value="true"/></map>')
        data = preferences(self.root, True)
        self.assertEqual(data["pending"][WORLD]["settings"], rule_settings(179, False))
        self.assertEqual(data["active"], STAGE)
        self.assertEqual(data["volume"], 50)
        self.assertNotIn("consent", json.dumps(data))

    def test_failure_does_not_publish_or_replace_an_existing_directory(self):
        (self.root / "rules").write_text("108")
        with self.assertRaises(ValueError):
            migrate(self.root, self.output, False, None, lambda *_: "../unsafe")
        self.assertFalse(self.output.exists())
        (self.root / "world-v1.json").write_text("{}")
        with self.assertRaises(ValueError):
            migrate(self.root, self.output, False, None, None)
        self.assertFalse(self.output.exists())
        self.output.mkdir()
        with self.assertRaises(FileExistsError):
            migrate(self.root, self.output, False, None, None)
        with self.assertRaises(ValueError):
            migrate(self.root, self.root / "child", False, None, None)


if __name__ == "__main__":
    unittest.main()
