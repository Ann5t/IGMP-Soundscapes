"""Side-by-side, offline import of a *stopped* 0.1.16 desktop or Android export.

Only the legacy adapter understands the old game numbers. Build a fresh data
directory, never patch the old profile, never infer acceptance of new terms.
"""
import argparse
import hashlib
import json
import os
from pathlib import Path
import re
import shutil
import stat
import subprocess
import tempfile
from xml.etree import ElementTree

from sdk import ROOT, cargo_target_dir, prepare

WORLD = "minecraft-java"
STAGE = "tft-set10"
MARKER = "imported-0.1.16.json"


def rule_settings(code, nature):
    if not 0 <= code < 180:
        code = 108
    if code < 108:
        group, scene = code // 12, 1 + code // 3 % 4
    elif code < 135:
        group, scene = (code - 108) // 3, 0
    else:
        group, scene = 9 + (code - 135) // 15, (code - 135) % 15 // 3
    return {"version": str(group), "scene": str(scene), "interval": str(code % 3),
            "nature": "on" if nature else "off"}


def ordinary(path):
    # Python 3.11 has no Path.is_junction(). Check the entry without following it.
    try:
        entry = path.lstat()
    except FileNotFoundError:
        return False
    if stat.S_ISLNK(entry.st_mode) or (
            getattr(entry, "st_file_attributes", 0) & stat.FILE_ATTRIBUTE_REPARSE_POINT):
        raise ValueError(f"Linked path in export: {path.name}")
    return True


def read(path, limit=65536):
    if not ordinary(path):
        return None
    if not path.is_file() or path.stat().st_size > limit:
        raise ValueError(f"Invalid input: {path.name}")
    return path.read_text(encoding="utf-8-sig").strip()


def xml_preferences(path):
    text = read(path)
    if not text:
        return {}
    if "<!DOCTYPE" in text.upper() or "<!ENTITY" in text.upper():
        raise ValueError("Unexpected XML declaration in preferences")
    return {item.get("name"): item.get("value") for item in ElementTree.fromstring(text)
            if item.tag in ("boolean", "int")}


def world_save(base):
    text = read(base / "world-v1.json")
    if text is None:
        return None
    state = json.loads(text)
    limits = {"time_ms": (0, 1199999), "scene": (0, 11), "rain_in": (1, 180000),
              "thunder_in": (1, 180000), "move_in": (1, 14400), "seed": (0, 2**64 - 1)}
    for key, upper in (("site", 2**64 - 1), ("elapsed", 2**64 - 1), ("rain_decay", 90)):
        if key in state and not (key == "site" and state[key] is None):
            limits[key] = (0, upper)
    if (any(type(state.get(k)) is not int or not lo <= state[k] <= hi
            for k, (lo, hi) in limits.items()) or state["scene"] == 1
            or any(type(state.get(k)) is not bool for k in ("rain", "thunder"))):
        raise ValueError("Cannot safely resume this world")
    return text


def preferences(root, android):
    base = root / "no_backup" if android else root
    if not ordinary(base) or not base.is_dir():
        raise ValueError("Missing legacy data directory")
    fields = {}
    if android:
        ordinary(root / "shared_prefs")
        fields = xml_preferences(root / "shared_prefs/Main.xml")
        fields["game"] = xml_preferences(root / "shared_prefs/scenes.xml").get("remix", "false")

    def number(key, default, mobile=None):
        value = fields.get(mobile or key) if android else read(base / key, 32)
        if value == "true":
            return 1
        if value == "false":
            return 0
        return int(value) if value and value.isdecimal() and len(value) <= 3 else default

    level = number("music-percent", 100, "musicPercent")
    settings = rule_settings(number("rules", 108), number("nature", 1) != 0)
    zh = None if android and "zh" not in fields else number("zh", 1) != 0
    # Old notice-v1 / noticeV1 must never authorize an independent notice.
    return {"active": STAGE if number("game", 0) == 1 else WORLD, "installed": {},
            "volume": level if level in (25, 50, 75, 100) else 100, "effects": 100,
            "zh": zh, "keep_open": number("background", 1) != 0,
            "auto_open": number("autostart", 0, "autoPlay") == 1,
            "pending": {WORLD: {"settings": settings, "state": world_save(base), "save_version": 1},
                        STAGE: {"settings": {}, "state": None, "save_version": 0}}}


def digest(path):
    with path.open("rb") as stream:
        return hashlib.file_digest(stream, "sha256").digest()


def object_id(path):
    with path.open("rb") as stream:
        return hashlib.file_digest(stream, lambda: hashlib.sha1(usedforsecurity=False)).hexdigest()


def matching_files(source, pattern):
    if ordinary(source) and source.is_dir():
        for file in sorted(source.iterdir()):
            if re.fullmatch(pattern, file.name) and ordinary(file) and file.is_file():
                yield file


def copy_checked(file, dest):
    dest.parent.mkdir(parents=True, exist_ok=True)
    shutil.copyfile(file, dest)
    if digest(file) != digest(dest):
        raise ValueError("Import readback mismatch")


def copy_music(source, library):
    # The player can use personal imports in any scene. Restore known recordings
    # to the object cache so only their original pools can choose them.
    pools = ROOT / "packs" / WORLD / "rules/pools.tsv"
    by_size = {}
    for row in pools.read_text(encoding="ascii").splitlines():
        _, _, track, size, *_ = row.split()
        by_size.setdefault(int(size), set()).add(track)
    count = 0
    for file in matching_files(source, r"(?i).+\.(ogg|wav|mp3|flac)"):
        dest = library / "imports" / WORLD / file.name
        candidates = by_size.get(file.stat().st_size)
        if candidates and (track := object_id(file)) in candidates:
            dest = library / "objects" / track[:2] / track
            if ordinary(dest):
                continue
        copy_checked(file, dest)
        count += 1
    return count


def legacy_stems(root, android):
    base = root / "external" if android else root
    ordinary(base)
    stems = list(matching_files(base / "s10", r"(early|late)-[A-Z]-[012]\.pcm"))
    for file in stems:
        if file.stat().st_size > 24 * 1024 * 1024:
            raise ValueError(
                f"{file.name} exceeds the 24 MiB PCM limit. Convert the 24 kHz mono signed "
                f"16-bit little-endian audio to {file.stem}.wav (up to 256 MiB). Retry with "
                f"an export copy excluding this PCM, then put the WAV in imports/{STAGE}/.")
    return stems


def copy_data(root, android, data, key, stems):
    base = root / "no_backup" if android else root
    library = data / "libraries" / key
    files = copy_music(base / "music", library)
    for file in stems:
        copy_checked(file, library / "imports" / STAGE / file.name)
        files += 1
    for file in matching_files(base / "diagnostics", r"installation\.id|[0-9-]+\.jsonl"):
        copy_checked(file, data / "diagnostics" / file.name)
        files += 1
    # Only these two locations belonged to the desktop app. Leave unrelated
    # launchers, installers, downloads and debug credentials alone.
    caches = (base,) if android else (base, base / "listen-26.4")
    for cache in caches:
        if not ordinary(cache) or not ordinary(cache / "assets"):
            continue
        objects = cache / "assets/objects"
        if not ordinary(objects):
            continue
        for folder in objects.iterdir():
            if not re.fullmatch("[a-f0-9]{2}", folder.name):
                continue
            for file in matching_files(folder, folder.name + "[0-9a-f]{38}"):
                dest = library / "objects" / folder.name / file.name
                if ordinary(dest) or not 0 < file.stat().st_size <= 64 * 1024 * 1024:
                    continue
                if object_id(file) == file.name:
                    copy_checked(file, dest)
                    files += 1
    return files


def extended(path):
    """Use absolute, normalized paths for long staging names on Windows."""
    if os.name != "nt":
        return path
    text = str(path)
    prefix = "\\\\?\\"
    if text.startswith(prefix):
        return path
    if text.startswith("\\\\"):
        return Path(prefix + "UNC\\" + text[2:])
    return Path(prefix + text)


def migrate(source, output, android, catalog, seed):
    ordinary(output)
    if not ordinary(source) or not source.is_dir():
        raise ValueError("Use an existing local export and a new destination")
    source, output = extended(source.resolve()), extended(output.resolve())
    if source.is_relative_to(output) or output.is_relative_to(source):
        raise ValueError("Keep old and new data in separate directories")
    if ordinary(output):
        if read(output / MARKER) is not None:
            return "Already imported. Kept the existing result and all later changes."
        raise FileExistsError("Select a new destination. This path will not be overwritten.")
    payload = preferences(source, android)
    stems = legacy_stems(source, android)
    output.parent.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(dir=output.parent, prefix=".igmp-import-") as tmp:
        data = Path(tmp) / "data"
        path = Path(tmp) / "settings.json"
        path.write_text(json.dumps(payload, ensure_ascii=False), encoding="utf8")
        key = seed(path, catalog, data)
        if not re.fullmatch("[a-f0-9]{64}", key):
            raise ValueError("Unexpected library identifier")
        count = copy_data(source, android, data, key, stems)
        (data / MARKER).write_text(json.dumps({"library": key, "copied": count}), encoding="utf8")
        if output.exists():
            raise FileExistsError("Destination appeared during import")
        data.rename(output)
    return f"Created an independent profile. Read back {count} files. No consent was copied."


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--source", type=Path, required=True)
    parser.add_argument("--output", type=Path, required=True)
    parser.add_argument("--android-export", action="store_true")
    parser.add_argument("--catalog", type=Path, default=ROOT / "out/preview")
    parser.add_argument("--player")
    args = parser.parse_args()

    def seed(path, catalog, data):
        player = prepare(args.player)
        subprocess.run(["cargo", "build", "--release", "--locked", "-p", "igmp-player",
                        "--example", "seed"], cwd=player, check=True)
        executable = cargo_target_dir(player) / "release/examples" / ("seed.exe" if os.name == "nt" else "seed")
        return subprocess.check_output([executable, path, catalog.resolve(), data],
                                       text=True, encoding="utf8").strip()

    print(migrate(args.source, args.output, args.android_export, args.catalog, seed))


if __name__ == "__main__":
    main()
