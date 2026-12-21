"""Build a paired, local-only test catalog from a reviewed source checkout.

Do not sign untrusted pull requests. This runs Rust build scripts, preview
renderers and each pack's prepare.py. Contributor checks never get a release key.
"""
import argparse
import hashlib
import json
import os
import re
from pathlib import Path
import runpy
import subprocess
import tempfile

from sdk import ROOT, cargo_target_dir, prepare

WASM = "wasm32-unknown-unknown"


def run(root, *args):
    subprocess.run(args, cwd=root, check=True)


def encoded(obj):
    return json.dumps(obj, ensure_ascii=False, separators=(",", ":"), sort_keys=True).encode()


class Builder:
    def __init__(self, root, info, scratch, library):
        self.library = library
        self.root, self.info, self.scratch = root, info, scratch
        self.program = None
        self.size = 0
        self.assets, self.artwork, self.preload = {}, {}, []

    def blob(self, data):
        digest = hashlib.sha256(data).hexdigest()
        path = self.library / "blobs" / digest
        if not path.exists() or hashlib.sha256(path.read_bytes()).hexdigest() != digest:
            temp = self.scratch / digest
            temp.write_bytes(data)
            temp.replace(path)
        self.size += len(data)
        return {"sha256": digest, "size": len(data)}

    def module(self, package, alternate=False):
        opts = ["--features", "alternate"] if alternate else []
        run(ROOT, "cargo", "build", "--locked", "--release", "--target", WASM,
            "--lib", "-p", package, *opts)
        name = package.replace("-", "_") + ".wasm"
        file = cargo_target_dir(ROOT) / WASM / "release" / name
        self.program = {"type": "wasm", "file": self.blob(file.read_bytes())}

    def render(self, package, program):
        run(ROOT, "cargo", "run", "--release", "--locked", "-p", package, "--bin",
            program, "--", self.scratch)
        return self.scratch

    def audio(self, name, file, fmt, title=("", "")):
        self.assets[name] = {"format": fmt, "title": {"en": title[0], "zh": title[1]},
                             "source": {"type": "library", "file": self.blob(file.read_bytes())}}

    def art(self, name, stem):
        self.artwork[name] = {}
        for key, suffix in [("wide", ""), ("tall", "-tall")]:
            # Keep PNG for existing packs. A WebP pack must advertise its decoder.
            extension = "webp" if "webp-art-1" in self.info.get("required", ()) else "png"
            file = self.root / "artwork" / f"{stem}{suffix}.{extension}"
            if (not file.resolve().is_relative_to(self.root.resolve()) or file.is_symlink()
                    or not 0 < file.stat().st_size <= 8 * 1024 * 1024):
                raise ValueError("Invalid image")
            self.artwork[name][key] = self.blob(file.read_bytes())

    def playlist(self, spec):
        """Configuration-only path. Only named files inside this package may be read."""
        if not isinstance(spec, dict) or spec.keys() - {"tracks", "gap_ms", "artwork"}:
            raise ValueError("Unsupported playlist option")
        tracks = spec.get("tracks")
        gap = spec.get("gap_ms", 0)
        if not isinstance(tracks, list) or not 1 <= len(tracks) <= 2048:
            raise ValueError("A playlist needs at least one track")
        if type(gap) is not int or not 0 <= gap <= 86_400_000:
            raise ValueError("Invalid gap in milliseconds")
        for track in tracks:
            if not isinstance(track, dict) or track.keys() - {"file", "title"}:
                raise ValueError("Unsupported track option")
            name = track.get("file", "")
            if not re.fullmatch(r"[A-Za-z0-9_-]{1,80}\.(ogg|wav|flac|mp3)", name):
                raise ValueError("Use a package-relative track filename")
            key = name.rsplit(".", 1)[0]
            path = self.root / "audio" / name
            if (key in self.assets or not path.resolve().is_relative_to(self.root.resolve())
                    or path.is_symlink() or not 0 < path.stat().st_size <= 64 * 1024 * 1024):
                raise ValueError("Duplicate, invalid or oversized track")
            title = track.get("title", {})
            self.audio(key, path, "encoded", (title.get("en", key), title.get("zh", "")))
        background = spec.get("artwork", "")
        if background:
            if not re.fullmatch(r"[a-z0-9_-]{1,80}", background):
                raise ValueError("Invalid artwork name")
            self.art(background, background)
        self.preload.extend(self.assets)
        self.program = dict(type="playlist", tracks=list(self.assets), gap_ms=gap,
                            background=background)

    def build(self):
        info = dict(self.info)
        if "playlist" in info:
            if (self.root / "prepare.py").exists():
                raise ValueError("A playlist cannot also run a preparation script")
            self.playlist(info.pop("playlist"))
            info.setdefault("required", ["playlist-1"])
            info.setdefault("optional", [])
            info.setdefault("next", {"en": "Next", "zh": "下一首"})
            info.setdefault("settings", [])
            info.setdefault("reads", [])
            info.setdefault("save_version", 0)
        else:
            runpy.run_path(str(self.root / "prepare.py"))["prepare"](self)
        if self.program is None:
            raise ValueError("Missing program")
        manifest = {k: info.pop(k) for k in ("settings", "next", "save_version", "reads")}
        if "preview_for" in info:
            older = info.pop("preview_for")
            if ("preview-fallback-1" not in info["required"] or not isinstance(older, list)
                    or not 1 <= len(older) <= 16
                    or not all(isinstance(h, str) and re.fullmatch(r"[0-9a-f]{64}", h) for h in older)
                    or len(set(older)) != len(older)):
                raise ValueError("Expected distinct previous manifest digests for preview fallback")
            manifest["preview_for"] = older
        if "attribution" in info:
            if "attribution-1" not in info["required"]:
                raise ValueError("Require attribution-1 when the About page must show a credit")
            manifest["attribution"] = info.pop("attribution")
        manifest.update(id=info["id"], revision=info["revision"], program=self.program,
                        assets=self.assets, artwork=self.artwork, preload=self.preload)
        info.update(api=1, manifest=self.blob(encoded(manifest)))
        info["download_bytes"] = self.size
        print(info["id"], info["revision"], len(self.assets), "resources,", self.size, "bytes", flush=True)
        return info


def check_revisions(previous, releases, archive=()):
    # Fail before making a signed catalog the client would reject.
    known = {(r["id"], r["revision"]): r for r in previous.get("releases", [])}
    retired = {(r["id"], r["revision"]): r for r in archive}
    seen = set()
    for release in releases:
        key = (release["id"], release["revision"])
        if key in seen or known.get(key, release) != release or retired.get(key, release) != release:
            raise ValueError(f"Choose a new revision for {key[0]} (current {key[1]})")
        seen.add(key)
    # Keep compatible older revisions available for clients without new capabilities.
    # A retired id is omitted from discovery. Existing installs have signed receipts.
    active = {r["id"] for r in releases}
    return releases + [r for key, r in known.items() if key not in seen and key[0] in active]


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--player")
    parser.add_argument("--probe", type=int, choices=(0, 1, 2), default=0,
                        help="Include the indicated local test revisions")
    parser.add_argument("--profile", choices=("preview", "tests"),
                        help="Keep the two-game build and laboratory indexes independent")
    parser.add_argument("--current-only", action="store_true",
                        help="List only this build's revisions for a self-contained app bundle")
    args = parser.parse_args()
    if args.profile == "preview" and args.probe:
        parser.error("The test probe does not belong in a listening preview")
    out = ROOT / "out" / (args.profile or "")
    assemble(prepare(args.player), out, args.probe, current_only=args.current_only)


def assemble(player, out, probe, *, current_only=False):
    """Create a reviewed local catalog, preserving all previously signed revisions."""
    if probe not in (0, 1, 2):
        raise ValueError("Unexpected test revision")
    library = out / "library"
    (library / "blobs").mkdir(parents=True, exist_ok=True)
    folders = sorted((ROOT / "packs").glob("*/pack.json"))
    if probe:
        folders.append(ROOT / "tests/probe/pack.json")
    releases = []
    for file in folders:
        info = json.loads(file.read_text(encoding="utf8"))
        if file.parent.name != info["id"]:
            raise ValueError("The reviewed folder must match the release id")
        revisions = range(1, probe + 1) if file.parent == ROOT / "tests/probe" else [info["revision"]]
        for revision in revisions:
            with tempfile.TemporaryDirectory(dir=out) as temp:
                releases.append(Builder(file.parent, dict(info, revision=revision), Path(temp), library).build())
    body = out / "body.json"
    old = json.loads(body.read_bytes()) if body.exists() else {}
    # Keep withdrawn rows outside the signed discovery index. A new listing
    # cannot rewrite an old revision or silently reactivate other old rows.
    ledger = out / "revisions.json"
    archive = json.loads(ledger.read_bytes()) if ledger.exists() else []
    history = check_revisions(old, releases, archive)
    revisions = {(r["id"], r["revision"]): r for r in archive}
    for row in old.get("releases", []) + history:
        key = row["id"], row["revision"]
        if revisions.setdefault(key, row) != row:
            raise ValueError(f"Conflicting revision history for {key}")
    catalog = {"schema": 1, "sequence": old.get("sequence", 0) + 1,
               "releases": releases if current_only else history,
               "revoked": old.get("revoked", [])}
    run(player, "cargo", "build", "--release", "--locked", "-p", "igmp-player", "--example", "seal")
    tool = cargo_target_dir(player) / "release/examples" / ("seal.exe" if os.name == "nt" else "seal")
    with tempfile.TemporaryDirectory(dir=out) as tmp:
        stage = Path(tmp)
        (stage / "body.json").write_bytes(encoded(catalog))
        run(player, tool, out / "development.pk8", stage / "body.json", stage / "catalog.json",
            stage / "public.hex", "--create-dev-key")
        if probe == 2:
            # Exercise discovery and explicit opt-in updates in one running host.
            for name, chosen, seq in [("base", releases[:-2], 1), ("add", releases[:-1], 2),
                                      ("update", releases, 3)]:
                fixture = dict(catalog, sequence=seq, releases=chosen)
                (stage / "fixture.json").write_bytes(encoded(fixture))
                run(player, tool, out / "development.pk8", stage / "fixture.json",
                    out / f"fixture-{name}.json", stage / "public.hex")
        (stage / "revisions.json").write_bytes(encoded(list(revisions.values())))
        (stage / "revisions.json").replace(ledger)
        (stage / "public.hex").replace(out / "public.hex")
        (stage / "body.json").replace(body)
        (stage / "catalog.json").replace(library / "catalog.json")
    print(f"Development library {catalog['sequence']} at {library}")


if __name__ == "__main__":
    main()
