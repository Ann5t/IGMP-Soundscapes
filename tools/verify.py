"""Rebuild and exercise a paired, reviewed checkout. Does not publish."""
import argparse
import os
from pathlib import Path
import struct
import subprocess
import sys
import tempfile
import wave

from assemble import assemble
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
    run(ROOT, sys.executable, "-B", "-m", "unittest", "discover", "-s", "tools", "-p", "test_*.py")
    run(ROOT, sys.executable, "-B", "packs/tft-set10/test_split_stereo.py")
    run(ROOT, "cargo", "test", "--locked", "--workspace")
    run(ROOT, "cargo", "clippy", "--locked", "--workspace", "--all-targets", "--", "-D", "warnings")
    # The two probe revisions are deliberately fixed. A new compiler or SDK
    # changes the bytes, so each verification needs its own signing history.
    tests = ROOT / "out/tests"
    tests.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(prefix="verify-", dir=tests) as temp:
        exercise(player, Path(temp), args.seconds, args.objects)


def exercise(player, fixtures, seconds, objects):
    assemble(player, fixtures, 2)
    run(ROOT, "cargo", "run", "--locked", "--release", "-p", "igmp-transcript", "--", fixtures / "trace")
    run(player, "cargo", "test", "--locked", "--release", "-p", "igmp-player", "--example", "audition")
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
    audition = examples / ("audition" + suffix)
    # A separate, disposable profile must start both lanes from this WAV.
    # Opposite polarities and unequal levels expose swapped or folded channels.
    piano = fixtures / "early-0-1.wav"
    with wave.open(str(piano), "wb") as wav:
        wav.setparams((2, 2, 44100, 0, "NONE", ""))
        wav.writeframes(struct.pack("<hh", -4096, 8192) * 44100)
    run(player, audition, fixtures, "--import", "tft-set10", piano, "1", *origins)
    piano.unlink()
    # Keep the full-duration run on the bundled fallback with no imports.
    run(player, audition, fixtures, str(seconds), *origins,
        *[path.resolve() for path in objects])


if __name__ == "__main__":
    main()
