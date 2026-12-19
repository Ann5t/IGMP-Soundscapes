import os
import shutil
import subprocess
import tempfile
import unittest
import wave
from pathlib import Path

from split_stereo import OPENING_SECONDS, OPENING_TRIM, SHOTS, split

HZ = 44100
FFMPEG = os.environ.get("FFMPEG") or shutil.which("ffmpeg")


def frame(width, left=-128, right=259):
    return b"".join(x.to_bytes(width, "little", signed=True) for x in (left, right))


class SplitTest(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.src = Path(tmp.name) / "stems"
        self.src.mkdir()
        self.dst = self.src.parent / "imports"

    def write(self, name, n=HZ, channels=2, hz=HZ, width=2, values=(-128, 259)):
        path = self.src / f"{name}.wav"
        with wave.open(str(path), "wb") as f:
            f.setparams((channels, width, hz, 0, "NONE", ""))
            f.writeframes(frame(width, *values)[:channels * width] * n)
        return path

    def read(self, name, hz=HZ, width=2):
        with wave.open(str(self.dst / f"{name}.wav"), "rb") as src:
            self.assertEqual(src.getparams()[:3], (2, width, hz))
            return src.readframes(src.getnframes())

    def test_native_rate_precision_and_channel_order_across_blocks(self):
        cases = [("early-0-1", HZ, 3), ("early-J-0", 48000, 4),
                 ("early-I-2", 96000, 2), ("early-D-1", 24000, 2)]
        for name, hz, width in cases:
            self.write(name, 2 * hz, hz=hz, width=width)
        self.write("late-I-2", 65537)
        self.assertEqual(split(self.src, self.dst), 5)
        self.assertEqual(len(list(self.dst.iterdir())), 5)
        for name, hz, width in cases:
            self.assertEqual(self.read(name, hz, width), frame(width) * (2 * hz))
        self.assertEqual(self.read("late-I-2"), frame(2) * 65537)
        with self.assertRaises(FileExistsError):
            split(self.src, self.dst)

    @unittest.skipUnless(FFMPEG, "FFmpeg is optional")
    def test_lossless_flac_decodes_at_its_own_rate(self):
        path = self.write("early-K-0", 96000, hz=96000, width=3, values=(-8000123, 4321444))
        subprocess.run([FFMPEG, "-v", "error", "-i", str(path), str(path.with_suffix(".flac"))],
                       check=True)
        path.unlink()
        split(self.src, self.dst, FFMPEG)
        self.assertEqual(self.read("early-K-0", 96000, 4),
                         frame(4, -8000123 << 8, 4321444 << 8) * 96000)

    def test_opening_alignment_and_exact_piano_tail_in_24_bit(self):
        self.write("early-0-1", 56 * HZ, width=3)
        with wave.open(str(self.src / "opening.wav"), "wb") as f:
            f.setparams((2, 3, HZ, 0, "NONE", ""))
            f.writeframes(bytes(6 * round(OPENING_TRIM * HZ)))
            f.writeframes(frame(3, 1000000, -2000000) * OPENING_SECONDS * HZ)
        self.assertEqual(split(self.src, self.dst), 2)
        intro = self.read("opening", width=3)
        normal = self.read("early-0-1", width=3)
        self.assertEqual(len(intro), 6 * 55 * HZ)
        self.assertEqual(intro[:6], frame(3, 550000, -1100000))
        self.assertEqual(intro[6 * 46 * HZ:6 * 46 * HZ + 6], frame(3, 1300000, -2600000))
        self.assertEqual(normal, frame(3) * 56 * HZ)
        self.assertEqual(intro[6 * 53 * HZ:], normal[6 * 53 * HZ:len(intro)])

    def test_opening_needs_a_matching_piano_and_headroom_before_publishing(self):
        hz = 8000
        length = round(OPENING_TRIM * hz) + OPENING_SECONDS * hz
        self.write("opening", length, hz=hz)
        for n, rate in [(0, hz), (55 * hz - 1, hz), (55 * HZ, HZ)]:
            if n:
                self.write("early-0-1", n, hz=rate)
            with self.assertRaisesRegex(ValueError, "early-0-1"):
                split(self.src, self.dst)
            self.assertFalse(self.dst.exists())
        self.write("early-0-1", 55 * hz, hz=hz)
        self.write("opening", length - 1, hz=hz)
        with self.assertRaisesRegex(ValueError, "opening"):
            split(self.src, self.dst)
        self.write("opening", length, hz=hz, values=(32767, 0))
        with self.assertRaisesRegex(ValueError, "clip"):
            split(self.src, self.dst)
        self.assertFalse(self.dst.exists())

    def test_shots_include_short_tails_up_to_their_time_limits(self):
        for name, duration in SHOTS.items():
            n = round(duration * HZ)
            self.write(name, n + 1)
            with self.assertRaisesRegex(ValueError, str(n)):
                split(self.src, self.dst)
            self.assertFalse(self.dst.exists())
            self.write(name, n)
        self.assertEqual(split(self.src, self.dst), 4)
        for name, duration in SHOTS.items():
            self.assertEqual(len(self.read(name)), round(duration * HZ) * 4)

    def test_no_partial_folder_after_an_invalid_input(self):
        self.write("early-D-1", HZ * 2)
        for name, n, channels, hz in [
            ("early-J-0", HZ * 2 + 1, 2, HZ),
            ("early-K-1", HZ * 2, 2, 48000),
            ("early-D-0", HZ, 2, HZ),
            ("early-D-2", HZ, 1, HZ),
            ("late-S-2", HZ - 1, 2, HZ),
            ("late-S-2", HZ, 2, 4000),
        ]:
            with self.subTest(name=name):
                path = self.write(name, n, channels, hz)
                with self.assertRaises(ValueError):
                    split(self.src, self.dst)
                self.assertFalse(self.dst.exists())
                path.unlink()

    def test_duplicate_or_incomplete_stem_is_rejected(self):
        path = self.write("early-D-1")
        duplicate = path.with_suffix(".flac")
        duplicate.touch()
        with self.assertRaisesRegex(ValueError, "duplicate"):
            split(self.src, self.dst)
        duplicate.unlink()
        path.write_bytes(path.read_bytes()[:-2])
        with self.assertRaisesRegex(ValueError, "Incomplete"):
            split(self.src, self.dst)
        self.assertFalse(self.dst.exists())


if __name__ == "__main__":
    unittest.main()
