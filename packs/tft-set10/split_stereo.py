"""Prepare aligned stereo WAVs for TFT Set 10 without changing the sample rate."""

import argparse
import array
import contextlib
from fractions import Fraction
from pathlib import Path
import re
import subprocess
import sys
import tempfile
import wave

MAX_BYTES = 256 * 1024 * 1024
ROLES = ("HKPTMUJ", "HKPTABCDEF0", "HKPTABCDEFIS")
FORMATS = {".wav", ".flac", ".ogg", ".m4a", ".mp3", ".aac"}

# Times are in seconds. A transition can have a short tail over the next
# bank. It never sets the clock for the handoff.
OPENING_TRIM = Fraction(333, 400)
OPENING_SECONDS = 55
SHOTS = {
    "bridge-in": Fraction(77_116, 44_100),
    "bridge-back": Fraction(118_726, 44_100),
    "bridge-tempo": Fraction(60_458, 44_100),
    "elimination": 6,
}
# Keep the last two seconds identical to the piano. The scheduler switches
# to the unmodified loop at 54 s.
ENVELOPE = (
    (0, .55, 0.), (35, .55, 0.), (46, 1.30, 0.),
    (49.43, 1.10, 0.), (50, 1.10, .25),
    (50.43, 1.10, 1.), (53, 0., 1.),
)


def samples(raw, width, target):
    """Read little-endian signed samples, extending precision only if needed."""
    data = bytearray(len(raw) // width * 4)
    for i in range(width):
        data[4 - width + i::4] = raw[i::width]
    words = array.array("i", data)
    if sys.byteorder == "big":
        words.byteswap()
    if target < 4:
        shift = 8 * (4 - target)
        for i, value in enumerate(words):
            words[i] = value >> shift
    return words


def encode(words, width):
    if sys.byteorder == "big":
        words.byteswap()
    raw = words.tobytes()
    data = bytearray(len(words) * width)
    for i in range(width):
        data[i::width] = raw[i::4]
    return data


def mix_opening(work):
    """Bake only the optional opening. Keep the loop itself unchanged."""
    piano = work / "early-0-1.wav"
    if not piano.is_file():
        raise ValueError("opening requires early-0-1 of at least 55 s")
    opening = work / "opening.wav"
    result = work / "mix.wav"
    with wave.open(str(opening), "rb") as a, wave.open(str(piano), "rb") as b, \
            wave.open(str(result), "wb") as out:
        hz = a.getframerate()
        width = max(a.getsampwidth(), b.getsampwidth())
        limit = 1 << (8 * width - 1)
        out.setparams((2, width, hz, 0, "NONE", ""))
        if hz != b.getframerate() or b.getnframes() < OPENING_SECONDS * hz:
            raise ValueError("opening requires early-0-1 of at least 55 s at the same rate")
        a.setpos(round(OPENING_TRIM * hz))
        for (t0, u, v), (t1, x, y) in zip(ENVELOPE, ENVELOPE[1:]):
            start, end = round(t0 * hz), round(t1 * hz)
            for pos in range(start, end, 32768):
                n = min(32768, end - pos)
                intro = samples(a.readframes(n), a.getsampwidth(), width)
                mix = samples(b.readframes(n), b.getsampwidth(), width)
                for i in range(n):
                    t = (pos + i - start) / (end - start)
                    intro_gain, piano_gain = u + (x - u) * t, v + (y - v) * t
                    for j in (2 * i, 2 * i + 1):
                        value = round(intro[j] * intro_gain + mix[j] * piano_gain)
                        if not -limit <= value < limit:
                            raise ValueError("Opening mix would clip. Lower both input levels.")
                        mix[j] = value
                out.writeframesraw(encode(mix, width))
        tail = b.readframes(2 * hz)
        if b.getsampwidth() != width:
            tail = encode(samples(tail, b.getsampwidth(), width), width)
        out.writeframesraw(tail)
    result.replace(opening)


@contextlib.contextmanager
def frames(path, scratch, ffmpeg):
    if path.suffix.lower() == ".wav":
        try:
            src = wave.open(str(path), "rb")
        except wave.Error:
            pass  # E.g. a floating-point WAV.
        else:
            with src:
                if src.getsampwidth() in (2, 3, 4):
                    yield src
                    return
    # No -ar, -ac or rate filter. Allow a little extra output so an
    # oversize decode is rejected instead of being silently shortened.
    with tempfile.TemporaryDirectory(dir=scratch) as tmp:
        wav = Path(tmp) / "stereo.wav"
        subprocess.run(
            [ffmpeg, "-v", "error", "-xerror", "-nostdin", "-protocol_whitelist", "file,pipe",
             "-i", str(path.resolve()), "-map", "0:a:0", "-map_metadata", "-1",
             "-fs", str(MAX_BYTES + 65536), "-c:a", "pcm_s32le", str(wav)],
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
    stems = {}
    with tempfile.TemporaryDirectory(dir=dest.parent) as tmp:
        work = Path(tmp) / "stereo"
        work.mkdir()
        for path in sorted(folder.iterdir()):
            if not path.is_file() or path.suffix.lower() not in FORMATS:
                continue
            m = re.fullmatch(r"(early|late)-([A-Z0])-([012])", path.stem)
            valid = (path.stem == "opening" or path.stem in SHOTS
                     or (m and m[2] in ROLES[int(m[3])]))
            if not valid or path.stem in stems:
                raise ValueError(f"Invalid or duplicate stem: {path.name}")
            stems[path.stem] = (path, m[1] if m else None)
        for path, phase in stems.values():
            with frames(path, tmp, ffmpeg) as src:
                n, hz, width = src.getnframes(), src.getframerate(), src.getsampwidth()
                if (src.getnchannels() != 2 or not 8000 <= hz <= 192000 or n < hz
                        or 44 + n * width * 2 > MAX_BYTES):
                    raise ValueError(f"Expected stereo, 8–192 kHz, at least 1 s, up to 256 MiB: {path.name}")
                if path.stem in SHOTS:
                    limit = round(SHOTS[path.stem] * hz)
                    if n > limit:
                        raise ValueError(f"Expected at most {limit} frames: {path.name}")
                if path.stem == "opening" and n < round(OPENING_TRIM * hz) + OPENING_SECONDS * hz:
                    raise ValueError("Expected opening of at least 55.8325 s")
                duration = Fraction(n, hz)
                if phase and lengths.setdefault(phase, duration) != duration:
                    raise ValueError(f"Unequal loop lengths in {phase}: {path.name}")
                with wave.open(str(work / f"{path.stem}.wav"), "wb") as out:
                    out.setparams((2, width, hz, n, "NONE", ""))
                    copied = 0
                    while data := src.readframes(65536):
                        out.writeframesraw(data)
                        copied += len(data)
                    if copied != n * width * 2:
                        raise ValueError(f"Incomplete stereo file: {path.name}")
        if "opening" in stems:
            mix_opening(work)
        if not stems:
            raise ValueError("No stems found")
        if dest.exists():
            raise FileExistsError(dest)
        work.rename(dest)
    return len(stems)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("folder", type=Path)
    parser.add_argument("dest", type=Path)
    parser.add_argument("--ffmpeg", default="ffmpeg")
    args = parser.parse_args()
    try:
        print(f"{split(args.folder, args.dest, args.ffmpeg)} stereo WAVs")
    except (OSError, ValueError, EOFError, wave.Error, subprocess.CalledProcessError) as error:
        parser.error(str(error))
