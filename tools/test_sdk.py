"""Exercise Cargo's output lookup without installing any dependencies."""
import os
from pathlib import Path
import shutil
import subprocess
import tempfile
import unittest
from unittest.mock import patch

from sdk import cargo_target_dir, prepare


class MatchingPlayer(unittest.TestCase):
    def test_a_partial_or_older_protocol_cannot_overwrite_the_paired_sdk(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            protocol = root / "IGMP/crates/protocol"
            (protocol / "src").mkdir(parents=True)
            (protocol / "src/lib.rs").write_text("lib")
            (protocol / "Cargo.toml").write_text("package")
            with patch("sdk.ROOT", root):
                with self.assertRaisesRegex(FileNotFoundError, "score.rs"):
                    prepare(root / "IGMP")
                self.assertFalse((root / "sdk").exists())
                (protocol / "src/score.rs").write_text("score")
                prepare(root / "IGMP")
                self.assertEqual((root / "sdk/src/score.rs").read_text(), "score")


@unittest.skipUnless(shutil.which("cargo"), "requires Cargo")
class BuildOutputs(unittest.TestCase):
    def test_cargo_configuration_and_environment_resolve_in_the_build_workspace(self):
        with tempfile.TemporaryDirectory() as tmp:
            base = Path(tmp).resolve()
            workspace = base / "soundscapes"
            (workspace / ".cargo").mkdir(parents=True)
            (workspace / "Cargo.toml").write_text(
                '[workspace]\nmembers = []\nresolver = "3"\n', encoding="utf8")
            with patch.dict(os.environ, {"CARGO_HOME": str(base / "cargo-home")}):
                os.environ.pop("CARGO_TARGET_DIR", None)
                os.environ.pop("CARGO_BUILD_TARGET_DIR", None)
                subprocess.run(["cargo", "generate-lockfile", "--offline"],
                               cwd=workspace, check=True)
                self.assertEqual(cargo_target_dir(workspace), workspace / "target")
                (workspace / ".cargo/config.toml").write_text(
                    '[build]\ntarget-dir = "configured output"\n', encoding="utf8")
                self.assertEqual(cargo_target_dir(workspace), workspace / "configured output")
                os.environ["CARGO_TARGET_DIR"] = "relative output"
                self.assertEqual(cargo_target_dir(workspace), workspace / "relative output")
                os.environ["CARGO_TARGET_DIR"] = str(base / "独立构建")
                self.assertEqual(cargo_target_dir(workspace), base / "独立构建")


if __name__ == "__main__":
    unittest.main()
