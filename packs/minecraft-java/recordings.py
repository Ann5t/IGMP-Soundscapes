"""Compare only already-indexed, local Java recordings. Not needed for a normal build.

Run with one or more assets/objects roots, NumPy and SoundFile. No network. A
new pairing requires matching credits, geometry and aligned decoded signals.
Output columns: preferred ID, alternate ID, Vorbis nominal rates (bits/s).
"""

import argparse
from contextlib import ExitStack
from collections import defaultdict
import hashlib
from pathlib import Path
import struct


RULES = Path(__file__).resolve().parent / "rules"


def inspect(roots, digest, size, stack):
    import soundfile as sf

    for root in roots:
        path = root / digest[:2] / digest
        if not path.is_file() or path.stat().st_size != size:
            continue
        raw = path.read_bytes()
        if hashlib.sha1(raw).hexdigest() != digest:
            continue
        stream = stack.enter_context(sf.SoundFile(str(path)))
        if (stream.format, stream.subtype) != ("OGG", "VORBIS"):
            raise ValueError(f"Unexpected codec: {digest}")
        start = raw.index(b"\x01vorbis", 0, 256)
        nominal = struct.unpack_from("<i", raw, start + 20)[0]
        if nominal <= 0:
            raise ValueError(f"Missing Vorbis nominal rate: {digest}")
        return stream, nominal
    raise FileNotFoundError(f"No verified local object for {digest}")


def compare(files, ids):
    import numpy as np

    if len(ids) not in (1, 2) or len({
            (f.frames, f.samplerate, f.channels) for f in files}) != 1:
        raise ValueError(f"Review duration, sample rate, channels or additional takes: {ids}")
    energy = np.zeros(len(ids))
    peaks = np.zeros(len(ids))
    cross = 0.
    counts = 0
    while True:
        blocks = [f.read(65536, dtype="float32", always_2d=True) for f in files]
        if not blocks[0].size:
            break
        counts += blocks[0].size
        for i, block in enumerate(blocks):
            peaks[i] = max(peaks[i], float(np.max(np.abs(block))))
            energy[i] += np.sum(block * block, dtype="float64")
        if len(ids) == 2:
            cross += np.sum(blocks[0] * blocks[1], dtype="float64")
    if (counts != files[0].frames * files[0].channels
            or not np.all(np.isfinite(energy) & (energy > 0))):
        raise ValueError(f"Incomplete or silent recording: {ids}")
    if len(ids) == 2 and cross / np.sqrt(energy.prod()) < .99:
        raise ValueError(f"Recordings do not align: {ids}")
    return [(h, f"{h} {rms:.7f} {peak:.7f}")
            for h, rms, peak in zip(ids, np.sqrt(energy / counts), peaks)]


def generate(roots):
    titles = defaultdict(list)
    for line in (RULES / "titles.tsv").read_text(encoding="utf8").splitlines():
        digest, title = line.split(" ", 1)
        titles[title].append(digest)
    sizes = {}
    for name in ("pools", "special"):
        for line in (RULES / f"{name}.tsv").read_text().splitlines():
            _, _, digest, size, *_ = line.split()
            sizes[digest] = int(size)
    levels = {line.split()[0]: line for line in (RULES / "levels.tsv").read_text().splitlines()}
    pairs = []
    for ids in titles.values():
        with ExitStack() as stack:
            streams, rates = zip(*(inspect(roots, h, sizes[h], stack) for h in ids))
            levels.update(compare(streams, ids))
        if len(ids) == 2:
            # These are variable-rate streams. A small difference in file size
            # alone is not a reason to choose a lower encoder setting.
            (high, a), (low, b) = sorted(zip(rates, ids), reverse=True)
            if high == low:
                raise ValueError(f"Equal targets require review: {ids}")
            pairs.append(f"{a} {b} {high} {low}")
    return {"recordings.tsv": sorted(pairs), "levels.tsv": sorted(levels.values())}


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("objects", type=Path, nargs="+")
    parser.add_argument("--write", action="store_true", help="replace tables after every check passes")
    args = parser.parse_args()
    for name, rows in generate(args.objects).items():
        data = "\n".join(rows) + "\n"
        if args.write:
            (RULES / name).write_text(data, encoding="ascii", newline="\n")
        elif (RULES / name).read_text() != data:
            raise SystemExit(f"Check failed: {name}")
        print(f"{name}: {len(rows)} rows")
