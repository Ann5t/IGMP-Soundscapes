"""No installed player or game data is read by these tests."""
import hashlib
import json
from pathlib import Path
import tempfile
from types import SimpleNamespace
from unittest.mock import Mock, patch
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
        obj = hashlib.sha1(b"object", usedforsecurity=False).hexdigest()
        for name, text in {"rules": "151", "game": "1", "notice-v1": "1", "music-percent": "75",
                           "autostart": "1", "world-v1.json": json.dumps(world),
                           "music/demo.ogg": "demo", "s10/late-D-2.pcm": "sample",
                           "diagnostics/100-10-0.jsonl": "{}", "diagnostics/installation.id": "ff-a",
                           f"assets/objects/{obj[:2]}/{obj}": "object", "assets/debug.jks": "skip",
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
            self.assertIs(payload["zh"], True)
            self.assertTrue(payload["auto_open"])
            self.assertNotIn("consent", json.dumps(payload))
            self.assertEqual(json.loads(payload["pending"][WORLD]["state"]), world)
            data.mkdir()
            return key

        migrate(root, self.output, False, None, stage)
        lib = self.output / "libraries" / key
        self.assertEqual((lib / "imports" / STAGE / "late-D-2.pcm").read_bytes(), b"sample")
        self.assertEqual((lib / "imports" / WORLD / "demo.ogg").read_bytes(), b"demo")
        self.assertEqual((lib / "objects" / obj[:2] / obj).read_bytes(), b"object")
        self.assertEqual(json.loads((self.output / MARKER).read_bytes())["copied"], 5)
        self.assertFalse(any(p.suffix in [".key", ".jks"] for p in self.output.rglob("*")))
        self.assertIn("Already imported", migrate(root, self.output, False, None, None))
        self.assertEqual(original, {p: p.read_bytes() for p in root.rglob("*") if p.is_file()})

    def test_only_exact_minecraft_tracks_return_to_the_object_cache(self):
        music = self.root / "music"
        music.mkdir()
        for name, content in {"renamed.OGG": b"track", "duplicate.ogg": b"track",
                              "personal.wav": b"other", "wrong-size.mp3": b"wrong"}.items():
            (music / name).write_bytes(content)
        track = hashlib.sha1(b"track", usedforsecurity=False).hexdigest()
        wrong = hashlib.sha1(b"wrong", usedforsecurity=False).hexdigest()
        repo = self.root.parent / "repo"
        table = repo / "packs" / WORLD / "rules/pools.tsv"
        table.parent.mkdir(parents=True)
        table.write_text(f"0 1 {track} 5 1 1\n0 2 {wrong} 6 1 1\n", encoding="ascii")
        key = "a" * 64

        def stage(_source, _catalog, data):
            data.mkdir()
            return key

        with patch("import_legacy.ROOT", repo):
            migrate(self.root, self.output, False, None, stage)
        lib = self.output / "libraries" / key
        personal = lib / "imports" / WORLD
        self.assertEqual({p.name: p.read_bytes() for p in personal.iterdir()},
                         {"personal.wav": b"other", "wrong-size.mp3": b"wrong"})
        self.assertEqual((lib / "objects" / track[:2] / track).read_bytes(), b"track")
        self.assertEqual(json.loads((self.output / MARKER).read_bytes())["copied"], 3)

    def test_pcm_limit_applies_per_stem_before_creating_a_profile(self):
        (self.root / "no_backup").mkdir()
        stems = self.root / "external/s10"
        stems.mkdir(parents=True)
        limit = 24 * 1024 * 1024
        output = self.output / "profile"
        key = "b" * 64

        def stage(_source, _catalog, data):
            data.mkdir()
            return key

        with (stems / "early-D-1.pcm").open("wb") as stream:
            stream.truncate(limit)
        seed = Mock(side_effect=stage)
        for size in (limit + 1, limit + 2):
            with (stems / "late-D-2.pcm").open("wb") as stream:
                stream.truncate(size)
            with self.assertRaisesRegex(ValueError, r"late-D-2\.pcm.*24 MiB.*late-D-2\.wav"):
                migrate(self.root, output, True, None, seed)
            seed.assert_not_called()
            self.assertFalse(output.parent.exists())
            self.assertEqual((stems / "late-D-2.pcm").stat().st_size, size)
        with (stems / "late-D-2.pcm").open("wb") as stream:
            stream.truncate(48000)

        migrate(self.root, output, True, None, stage)
        imports = output / "libraries" / key / "imports" / STAGE
        self.assertEqual((imports / "early-D-1.pcm").stat().st_size, limit)
        self.assertEqual((imports / "late-D-2.pcm").stat().st_size, 48000)

    def test_desktop_recovers_the_old_listening_cache_without_duplicates(self):
        key = "a" * 64
        audio = [b"base", b"both", b"listen", b"recover", b"corrupt"]

        def put(folder, data, corrupt=False):
            name = hashlib.sha1(data, usedforsecurity=False).hexdigest()
            dest = self.root / folder / "assets/objects" / name[:2] / name
            dest.parent.mkdir(parents=True, exist_ok=True)
            dest.write_bytes(b"bad" if corrupt else data)

        for item in audio[:2]:
            put(".", item)
        for item in audio[1:4]:
            put("listen-26.4", item)
        put(".", audio[3], True)
        put("listen-26.4", audio[4], True)
        put("unrelated", b"not a player cache")

        def stage(_source, _catalog, data):
            data.mkdir()
            return key

        migrate(self.root, self.output, False, None, stage)
        objects = self.output / "libraries" / key / "objects"
        self.assertCountEqual([p.read_bytes() for p in objects.glob("*/*")], audio[:4])
        self.assertEqual(json.loads((self.output / MARKER).read_bytes())["copied"], 4)
        self.assertEqual(len(list(self.root.glob("**/objects/*/*"))), 8)

    def test_staging_can_cross_the_windows_path_limit_inside_a_checkout(self):
        data = b"test audio"
        obj = hashlib.sha1(data, usedforsecurity=False).hexdigest()
        relative = Path("objects") / obj[:2] / obj
        src = self.root / "assets" / relative
        src.parent.mkdir(parents=True)
        src.write_bytes(data)
        key = "a" * 64
        # Only the temporary staging name makes this path exceed 260 chars.
        suffix = Path("libraries") / key / relative
        padding = 248 - len(str(self.output / suffix)) - 1
        if padding <= 0:
            self.skipTest("the temporary parent is already too long")
        out = self.output.parent / ("x" * padding) / self.output.name

        def stage(_source, _catalog, directory):
            directory.mkdir()
            return key

        migrate(self.root, out, False, None, stage)
        self.assertEqual((out / suffix).read_bytes(), data)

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
        self.assertIsNone(data["zh"])
        self.assertNotIn("consent", json.dumps(data))

    def test_explicit_language_preferences_survive_import(self):
        (self.root / "no_backup").mkdir()
        pref = self.root / "shared_prefs/Main.xml"
        pref.parent.mkdir()
        for value in (True, False):
            pref.write_text(f'<map><boolean name="zh" value="{str(value).lower()}"/></map>')
            (self.root / "zh").write_text(str(int(value)))
            self.assertIs(preferences(self.root, True)["zh"], value)
            self.assertIs(preferences(self.root, False)["zh"], value)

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
