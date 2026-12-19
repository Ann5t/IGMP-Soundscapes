import struct
import tempfile
import unittest
import wave
from pathlib import Path

from split_stereo import OPENING_FRAMES, OPENING_TRIM, RATE, SHOTS, split


class SplitTest(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.src = Path(tmp.name) / "stems"
        self.src.mkdir()
        self.dst = self.src.parent / "imports"

    def write(self, name, n=RATE, channels=2):
        with wave.open(str(self.src / f"{name}.wav"), "wb") as f:
            f.setparams((channels, 2, RATE, 0, "NONE", "not compressed"))
            f.writeframes(struct.pack("<hh", -128, 259) * (n if channels == 2 else n // 2))

    def test_exact_channel_order_across_blocks_and_distinct_phase_lengths(self):
        self.write("early-0-1", 65537)
        self.write("late-I-2")
        self.assertEqual(split(self.src, self.dst), 2)
        self.assertEqual(len(list(self.dst.iterdir())), 4)
        for suffix, value in (("l", -128), ("r", 259)):
            file = self.dst / f"early-0-1-{suffix}.pcm"
            self.assertEqual(file.read_bytes(), struct.pack("<h", value) * 65537)
        with self.assertRaises(FileExistsError):
            split(self.src, self.dst)

    def test_opening_is_aligned_to_the_running_piano_and_has_an_exact_tail(self):
        self.write("early-0-1", 56 * RATE)
        with wave.open(str(self.src / "opening.wav"), "wb") as f:
            f.setparams((2, 2, RATE, 0, "NONE", "not compressed"))
            f.writeframes(bytes(4 * OPENING_TRIM))
            f.writeframes(struct.pack("<hh", 1000, -2000) * OPENING_FRAMES)
        self.assertEqual(split(self.src, self.dst), 2)
        for side, first, late, piano in (("l", 550, 1300, -128), ("r", -1100, -2600, 259)):
            intro = (self.dst / f"opening-{side}.pcm").read_bytes()
            normal = (self.dst / f"early-0-1-{side}.pcm").read_bytes()
            self.assertEqual(len(intro), 2 * 55 * RATE)
            self.assertEqual(struct.unpack_from("<h", intro, 0)[0], first)
            self.assertEqual(struct.unpack_from("<h", intro, 2 * 46 * RATE)[0], late)
            self.assertEqual(normal, struct.pack("<h", piano) * 56 * RATE)
            self.assertEqual(intro[2 * 53 * RATE:], normal[2 * 53 * RATE:len(intro)])

    def test_opening_needs_a_full_pair_and_headroom_before_publishing(self):
        self.write("opening", OPENING_TRIM + OPENING_FRAMES)
        for n in (0, 55 * RATE - 1):
            if n:
                self.write("early-0-1", n)
            with self.assertRaisesRegex(ValueError, "early-0-1"):
                split(self.src, self.dst)
            self.assertFalse(self.dst.exists())
        self.write("early-0-1", 55 * RATE)
        self.write("opening", OPENING_TRIM + OPENING_FRAMES - 1)
        with self.assertRaisesRegex(ValueError, "opening"):
            split(self.src, self.dst)
        with wave.open(str(self.src / "opening.wav"), "wb") as f:
            f.setparams((2, 2, RATE, 0, "NONE", "not compressed"))
            f.writeframes(struct.pack("<hh", 32767, 0) * (OPENING_TRIM + OPENING_FRAMES))
        with self.assertRaisesRegex(ValueError, "clip"):
            split(self.src, self.dst)
        self.assertFalse(self.dst.exists())

    def test_shots_have_independent_lengths_and_cannot_overrun_a_bridge(self):
        for name, n in SHOTS.items():
            self.write(name, n + 1)
            with self.assertRaisesRegex(ValueError, str(n)):
                split(self.src, self.dst)
            self.assertFalse(self.dst.exists())
            self.write(name, n)
        self.assertEqual(split(self.src, self.dst), 4)
        for name, n in SHOTS.items():
            for ch in ("l", "r"):
                self.assertEqual((self.dst / f"{name}-{ch}.pcm").stat().st_size, 2 * n)

    def test_no_partial_folder_after_an_invalid_input(self):
        self.write("early-D-1")
        for name, n, channels in [
            ("early-J-0", RATE + 1, 2),
            ("early-D-0", RATE, 2),
            ("early-D-2", RATE, 1),
            ("late-S-2", RATE - 1, 2),
        ]:
            with self.subTest(name=name):
                self.write(name, n, channels)
                with self.assertRaises(ValueError):
                    split(self.src, self.dst)
                self.assertFalse(self.dst.exists())
                (self.src / f"{name}.wav").unlink()


if __name__ == "__main__":
    unittest.main()
