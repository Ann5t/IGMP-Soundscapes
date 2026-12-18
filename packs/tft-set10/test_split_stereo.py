import struct
import tempfile
import unittest
import wave
from pathlib import Path

from split_stereo import RATE, split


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
