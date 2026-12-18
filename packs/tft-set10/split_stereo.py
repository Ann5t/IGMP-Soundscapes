"""Split already aligned stereo stems for TFT Set 10's API 1 stereo pairs."""

import argparse
import array
import contextlib
from pathlib import Path
import re
import subprocess
import tempfile
import wave

RATE = 24_000
MAX_FRAMES = 24 * 1024 * 1024 // 2
ROLES = ("HKPTMUJ", "HKPTABCDEF0", "HKPTABCDEFIS")
FORMATS = {".wav", ".flac", ".ogg", ".m4a", ".mp3", ".aac"}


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
            if not m or m[2] not in ROLES[int(m[3])] or path.stem in names:
                raise ValueError(f"Invalid or duplicate stem: {path.name}")
            names.add(path.stem)
            with frames(path, tmp, ffmpeg) as src:
                n = src.getnframes()
                if src.getnchannels() != 2 or not RATE <= n <= MAX_FRAMES:
                    raise ValueError(f"Expected stereo and 1 to {MAX_FRAMES / RATE:.2f} s: {path.name}")
                if lengths.setdefault(m[1], n) != n:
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
