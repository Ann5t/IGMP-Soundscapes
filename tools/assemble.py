"""Build a paired, local-only test catalog from a reviewed source checkout.

Do not sign untrusted pull requests. This runs Rust build scripts, preview
renderers and each pack's prepare.py. Contributor checks never get a release key.
"""
import argparse
import hashlib
import json
import os
from pathlib import Path
import runpy
import subprocess
import tempfile

from sdk import ROOT, prepare

OUT = ROOT / "out"
LIB = OUT / "library"
WASM = "wasm32-unknown-unknown"


def run(root, *args):
    subprocess.run(args, cwd=root, check=True)


def encoded(obj):
    return json.dumps(obj, ensure_ascii=False, separators=(",", ":"), sort_keys=True).encode()


class Builder:
    def __init__(self, root, info, scratch):
        self.root, self.info, self.scratch = root, info, scratch
        self.program = None
        self.size = 0
        self.assets, self.artwork, self.preload = {}, {}, []

    def blob(self, data):
        digest = hashlib.sha256(data).hexdigest()
        path = LIB / "blobs" / digest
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
        file = ROOT / "target" / WASM / "release" / name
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
            file = self.root / "artwork" / f"{stem}{suffix}.png"
            self.artwork[name][key] = self.blob(file.read_bytes())

    def build(self):
        runpy.run_path(str(self.root / "prepare.py"))["prepare"](self)
        if self.program is None:
            raise ValueError("Missing program")
        info = dict(self.info)
        manifest = {k: info.pop(k) for k in ("settings", "next", "save_version", "reads")}
        manifest.update(id=info["id"], revision=info["revision"], program=self.program,
                        assets=self.assets, artwork=self.artwork, preload=self.preload)
        info.update(api=1, manifest=self.blob(encoded(manifest)))
        info["download_bytes"] = self.size
        print(info["id"], info["revision"], len(self.assets), "resources,", self.size, "bytes", flush=True)
        return info


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--player")
    parser.add_argument("--probe", type=int, choices=(0, 1, 2), default=0,
                        help="Include the indicated local test revisions")
    args = parser.parse_args()
    player = prepare(args.player)
    (LIB / "blobs").mkdir(parents=True, exist_ok=True)
    folders = sorted((ROOT / "packs").glob("*/pack.json"))
    if args.probe:
        folders.append(ROOT / "tests/probe/pack.json")
    releases = []
    for file in folders:
        info = json.loads(file.read_text(encoding="utf8"))
        if file.parent.name != info["id"]:
            raise ValueError("The reviewed folder must match the release id")
        revisions = range(1, args.probe + 1) if file.parent == ROOT / "tests/probe" else [info["revision"]]
        for revision in revisions:
            with tempfile.TemporaryDirectory(dir=OUT) as temp:
                releases.append(Builder(file.parent, dict(info, revision=revision), Path(temp)).build())
    body = OUT / "body.json"
    old = json.loads(body.read_bytes()) if body.exists() else {}
    catalog = {"schema": 1, "sequence": old.get("sequence", 0) + 1, "releases": releases, "revoked": []}
    run(player, "cargo", "build", "--release", "--locked", "-p", "igmp-player", "--example", "seal")
    tool = player / "target/release/examples" / ("seal.exe" if os.name == "nt" else "seal")
    with tempfile.TemporaryDirectory(dir=OUT) as tmp:
        stage = Path(tmp)
        (stage / "body.json").write_bytes(encoded(catalog))
        run(player, tool, OUT / "development.pk8", stage / "body.json", stage / "catalog.json",
            stage / "public.hex", "--create-dev-key")
        if args.probe == 2:
            # Exercise discovery and explicit opt-in updates in one running host.
            for name, chosen, seq in [("base", releases[:-2], 1), ("add", releases[:-1], 2),
                                      ("update", releases, 3)]:
                fixture = dict(catalog, sequence=seq, releases=chosen)
                (stage / "fixture.json").write_bytes(encoded(fixture))
                run(player, tool, OUT / "development.pk8", stage / "fixture.json",
                    OUT / f"fixture-{name}.json", stage / "public.hex")
        (stage / "public.hex").replace(OUT / "public.hex")
        (stage / "body.json").replace(body)
        (stage / "catalog.json").replace(LIB / "catalog.json")
    print(f"Development library {catalog['sequence']} at {LIB}")


if __name__ == "__main__":
    main()
