"""Materialize a read-only copy of the player protocol for a paired local build."""
import argparse
import json
from pathlib import Path
import shutil
import subprocess

ROOT = Path(__file__).resolve().parents[1]


def cargo_target_dir(workspace):
    """Use the same working directory as cargo build, including local config."""
    data = subprocess.check_output(
        ["cargo", "metadata", "--format-version", "1", "--no-deps", "--locked", "--offline"],
        cwd=workspace,
    )
    return Path(json.loads(data)["target_directory"])


def prepare(player=None):
    candidates = [Path(player)] if player else [
        ROOT.parent / name for name in ("IGMP", "immersive-minecraft-music-player")
    ]
    for repo in candidates:
        protocol = repo / "crates/protocol"
        files = ("Cargo.toml", "src/lib.rs", "src/score.rs")
        if not all((protocol / name).is_file() for name in files):
            continue
        for name in files:
            to = ROOT / "sdk" / name
            to.parent.mkdir(parents=True, exist_ok=True)
            if not to.exists() or to.read_bytes() != (protocol / name).read_bytes():
                shutil.copyfile(protocol / name, to)
        return repo.resolve()
    raise FileNotFoundError("Use --player with a matching IGMP checkout containing crates/protocol/src/score.rs")


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("--player")
    print(prepare(parser.parse_args().player))
