"""Check tracked-source isolation and Debian ABI validation without a compiler."""
import argparse
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest

sys.path.insert(0, str(Path(__file__).resolve().parents[2] / "tools/build_scripts"))
import build_cli_linux_debian12 as driver


class DebianBuildTests(unittest.TestCase):
    """Exercise real Git indexes and table-driven build settings."""
    def test_glibc_and_architectures(self):
        """Compare ABI versions numerically and reject absent or unsupported symbols."""
        self.assertEqual(driver.selected_arches("all"), ["x86_64", "aarch64"])
        self.assertIn(driver.selected_arches("host"), [["x86_64"], ["aarch64"]])
        self.assertEqual(driver.selected_arches("aarch64"), ["aarch64"])
        self.assertEqual(driver.highest_glibc_version("GLIBC_2.10\nGLIBC_2.9"), (2, 10))
        with tempfile.TemporaryDirectory() as temporary:
            binary = Path(temporary) / "operit2"
            for symbols, expected in [("GLIBC_2.36 GLIBC_2.2.5", "2.36"), ("GLIBC_2.38", None), ("none", None)]:
                binary.with_suffix(".symbols").write_text(symbols)
                if expected:
                    self.assertEqual(driver.verify_glibc_version(binary), expected)
                else:
                    with self.assertRaises(RuntimeError): driver.verify_glibc_version(binary)
        with self.assertRaisesRegex(RuntimeError, "KEY=VALUE"):
            driver.passthrough_environment(argparse.Namespace(env=["BROKEN"]))

    def test_sources_follow_git_while_builder_caches_stay_private(self):
        """Include edits and removals, exclude host caches and retain only builder-owned generated files."""
        with tempfile.TemporaryDirectory() as temporary:
            checkout, workspace = Path(temporary) / "checkout", Path(temporary) / "workspace"
            checkout.mkdir()
            subprocess.run(["git", "-C", str(checkout), "init", "--quiet"], check=True)
            (checkout / ".gitignore").write_text(".venv/\n")
            (checkout / "source.txt").write_text("tracked")
            subprocess.run(["git", "-C", str(checkout), "add", "."], check=True)
            (checkout / ".venv").mkdir()
            (checkout / ".venv/python").write_text("host interpreter")
            (checkout / "notes.txt").write_text("untracked")
            driver.sync_workspace(checkout, workspace)
            self.assertEqual(driver.git_files(workspace), {".gitignore", "source.txt"})
            self.assertFalse((workspace / ".venv").exists())
            self.assertFalse((workspace / "notes.txt").exists())
            (workspace / "generated.wasm").write_bytes(b"container-owned")
            (checkout / "source.txt").write_text("edited, not staged")
            driver.sync_workspace(checkout, workspace)
            self.assertEqual((workspace / "source.txt").read_text(), "edited, not staged")
            (checkout / "source.txt").unlink()
            driver.sync_workspace(checkout, workspace)
            self.assertEqual(driver.git_files(workspace), {".gitignore"})
            self.assertFalse((workspace / "source.txt").exists())
            self.assertEqual((workspace / "generated.wasm").read_bytes(), b"container-owned")

    def test_tracked_symlink_replaces_stale_workspace_directory(self):
        """A tracked symlink replaces an old directory even when it contains a colliding entry."""
        with tempfile.TemporaryDirectory() as temporary:
            checkout, workspace = Path(temporary) / "checkout", Path(temporary) / "workspace"
            old = checkout / "tools" / "ios" / "arm64"
            old.mkdir(parents=True)
            (old / "build.sh").write_text("#!/bin/sh\n")
            subprocess.run(["git", "-C", str(checkout), "init", "--quiet"], check=True)
            subprocess.run(["git", "-C", str(checkout), "add", "."], check=True)
            driver.sync_workspace(checkout, workspace)
            (old / "build.sh").unlink()
            old.rmdir()
            old.symlink_to("../linux/arm64", target_is_directory=True)
            subprocess.run(["git", "-C", str(checkout), "add", "--all"], check=True)
            stale = workspace / "tools" / "ios" / "arm64"
            (stale / "build.sh").unlink()
            (stale / "arm64").symlink_to("../linux/arm64", target_is_directory=True)
            driver.sync_workspace(checkout, workspace)
            self.assertTrue(stale.is_symlink())
            self.assertEqual(stale.readlink(), Path("../linux/arm64"))


if __name__ == "__main__":
    unittest.main()
