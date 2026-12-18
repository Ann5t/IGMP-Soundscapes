"""Rebuild and exercise a paired, reviewed checkout. Does not publish."""
import argparse
import os
from pathlib import Path
import subprocess
import sys

from sdk import ROOT, cargo_target_dir, prepare


def run(cwd, *command):
    subprocess.run(command, cwd=cwd, check=True)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--player")
    parser.add_argument("--seconds", type=int, default=180)
    parser.add_argument("--objects", type=Path, action="append", default=[])
    args = parser.parse_args()
    if args.seconds <= 0:
        parser.error("--seconds must be positive")
    player = prepare(args.player)
    fixtures = ROOT / "out/tests"
    run(ROOT, sys.executable, "-B", "-m", "unittest", "discover", "-s", "tools", "-p", "test_*.py")
    run(ROOT, "cargo", "test", "--locked", "--workspace")
    run(ROOT, "cargo", "clippy", "--locked", "--workspace", "--all-targets", "--", "-D", "warnings")
    run(ROOT, sys.executable, "-B", "tools/assemble.py", "--profile", "tests", "--probe", "2",
        "--player", player)
    run(ROOT, "cargo", "run", "--locked", "--release", "-p", "igmp-transcript", "--", fixtures / "trace")
    run(player, "cargo", "build", "--locked", "--release", "-p", "igmp-player", "--examples")
    suffix = ".exe" if os.name == "nt" else ""
    examples = cargo_target_dir(player) / "release/examples"
    run(player, examples / ("upgrade" + suffix), fixtures)
    # Both probe builds share Cargo's output name. Restore the baseline for
    # the native trace. The signed fixture blobs remain immutable.
    run(ROOT, "cargo", "build", "--locked", "--release", "--target", "wasm32-unknown-unknown",
        "--lib", "-p", "igmp-probe")
    modules = cargo_target_dir(ROOT) / "wasm32-unknown-unknown/release"
    for name in ["world", "stage", "probe"]:
        run(player, examples / ("replay" + suffix),
            modules / f"igmp_{name}.wasm",
            fixtures / "trace" / (name + ".jsonl"))
    origins = (player / "crates/client/origins.txt").read_text(encoding="utf8").splitlines()
    run(player, examples / ("audition" + suffix), fixtures, str(args.seconds), *origins,
        *[path.resolve() for path in args.objects])


if __name__ == "__main__":
    main()
