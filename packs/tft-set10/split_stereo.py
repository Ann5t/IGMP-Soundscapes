"""Split already aligned stereo stems for TFT Set 10's API 1 stereo pairs."""

import argparse
import array
import contextlib
from pathlib import Path
import re
import subprocess
import sys
import tempfile
import wave

RATE = 24_000
MAX_FRAMES = 24 * 1024 * 1024 // 2
ROLES = ("HKPTMUJ", "HKPTABCDEF0", "HKPTABCDEFIS")
FORMATS = {".wav", ".flac", ".ogg", ".m4a", ".mp3", ".aac"}


# Source-frame offset between the opening and the early bank, measured in
# the original PC recordings. Keep the same bank time as every other stem.
OPENING_TRIM = 19_980
OPENING_FRAMES = 55 * RATE
# Never let a user-provided shot overrun the bank handoff.
SHOTS = {
    "bridge-in": 34_711,
    "bridge-back": 48_000,
    "bridge-tempo": 32_902,
    "elimination": 6 * RATE,
}
# Approximate common gain envelopes at 24 kHz. Preserve the original tail
# underneath the piano. The last two seconds are bit-identical to the piano.
# The Rust scheduler resumes the unmodified loop at 54 s.
ENVELOPE = (
    (0, .55, 0.), (35 * RATE, .55, 0.), (46 * RATE, 1.30, 0.),
    (49 * RATE + 10_320, 1.10, 0.), (50 * RATE, 1.10, .25),
    (50 * RATE + 10_320, 1.10, 1.), (53 * RATE, 0., 1.),
)


def samples(raw):
    words = array.array("h", raw)
    if sys.byteorder == "big":
        words.byteswap()
    return words


def mix_opening(work):
    """Bake only the optional first passage, never alter the regular loop."""
    for side in ("l", "r"):
        piano = work / f"early-0-1-{side}.pcm"
        if not piano.is_file() or piano.stat().st_size < 2 * OPENING_FRAMES:
            raise ValueError("opening requires early-0-1 of at least 55 s")
        opening = work / f"opening-{side}.pcm"
        with opening.open("rb") as f:
            f.seek(2 * OPENING_TRIM)
            intro = samples(f.read(2 * OPENING_FRAMES))
        with piano.open("rb") as f:
            mix = samples(f.read(2 * OPENING_FRAMES))
        for (start, a, b), (end, c, d) in zip(ENVELOPE, ENVELOPE[1:]):
            for i in range(start, end):
                t = (i - start) / (end - start)
                value = round(intro[i] * (a + (c - a) * t) + mix[i] * (b + (d - b) * t))
                if not -32768 <= value <= 32767:
                    raise ValueError("Opening mix would clip. Lower the input levels together.")
                mix[i] = value
        if sys.byteorder == "big":
            mix.byteswap()
        opening.write_bytes(mix.tobytes())


@contextlib.contextmanager
def frames(path, scratch, ffmpeg):
    if path.suffix.lower() == ".wav":
        try:
            src = wave.open(str(path), "rb")
        except wave.Error:
            pass  # For example, a floating-point WAV. Use the same decoder as FLAC.
        else:
            with src:
                if src.getframerate() == RATE and src.getsampwidth() == 2:
                    yield src
                    return
    # Decode once, keeping the original channels and a common sample zero.
    # The extra second lets us reject oversize inputs instead of truncating.
    with tempfile.TemporaryDirectory(dir=scratch) as tmp:
        wav = Path(tmp) / "stereo.wav"
        subprocess.run(
            [ffmpeg, "-v", "error", "-nostdin", "-protocol_whitelist", "file,pipe",
             "-i", str(path.resolve()), "-map", "0:a:0", "-t", str(MAX_FRAMES // RATE + 1),
             "-af", "aresample=24000:filter_size=64:cutoff=0.96", "-c:a", "pcm_s16le",
             str(wav)],
            check=True,
        )
        with wave.open(str(wav), "rb") as src:
            yield src


def split(folder, dest, ffmpeg="ffmpeg"):
    folder, dest = Path(folder), Path(dest)
    if dest.exists():
        raise FileExistsError(dest)
    if not folder.is_dir():
        raise NotADirectoryError(folder)
    dest.parent.mkdir(parents=True, exist_ok=True)
    lengths = {}
    names = set()
    with tempfile.TemporaryDirectory(dir=dest.parent) as tmp:
        work = Path(tmp) / "pairs"
        work.mkdir()
        for path in sorted(folder.iterdir()):
            if not path.is_file() or path.suffix.lower() not in FORMATS:
                continue
            m = re.fullmatch(r"(early|late)-([A-Z0])-([012])", path.stem)
            valid = (path.stem == "opening" or path.stem in SHOTS
                     or (m and m[2] in ROLES[int(m[3])]))
            if not valid or path.stem in names:
                raise ValueError(f"Invalid or duplicate stem: {path.name}")
            names.add(path.stem)
            with frames(path, tmp, ffmpeg) as src:
                n = src.getnframes()
                if src.getnchannels() != 2 or not RATE <= n <= MAX_FRAMES:
                    raise ValueError(f"Expected stereo and 1 to {MAX_FRAMES / RATE:.2f} s: {path.name}")
                if path.stem in SHOTS and n > SHOTS[path.stem]:
                    raise ValueError(f"Expected at most {SHOTS[path.stem]} frames: {path.name}")
                if path.stem == "opening" and n < OPENING_TRIM + OPENING_FRAMES:
                    raise ValueError("Expected opening of at least 55.8325 s")
                if m and lengths.setdefault(m[1], n) != n:
                    raise ValueError(f"Unequal loop lengths in {m[1]}: {path.name}")
                with (work / f"{path.stem}-l.pcm").open("xb") as left, \
                     (work / f"{path.stem}-r.pcm").open("xb") as right:
                    copied = 0
                    while data := src.readframes(65536):
                        # Treat samples as opaque 2-byte words. No per-side
                        # normalization or separate resampling of the channels.
                        words = array.array("h", data)
                        left.write(words[::2])
                        right.write(words[1::2])
                        copied += len(data)
                    if copied != n * 4:
                        raise ValueError(f"Incomplete stereo file: {path.name}")
        if "opening" in names:
            mix_opening(work)
        if not names:
            raise ValueError("No stems found")
        if dest.exists():
            raise FileExistsError(dest)
        work.rename(dest)
    return len(names)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("folder", type=Path)
    parser.add_argument("dest", type=Path)
    parser.add_argument("--ffmpeg", default="ffmpeg")
    args = parser.parse_args()
    try:
        print(f"{split(args.folder, args.dest, args.ffmpeg)} stereo pairs")
    except (OSError, ValueError, EOFError, wave.Error, subprocess.CalledProcessError) as error:
        parser.error(str(error))
