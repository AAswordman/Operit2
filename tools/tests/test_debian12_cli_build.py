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

    def test_tracked_path_replaces_stale_workspace_tree(self):
        """An upstream file-to-symlink reshape must not be embedded into, or collide with, the leftover workspace directory."""
        with tempfile.TemporaryDirectory() as temporary:
            checkout, workspace = Path(temporary) / "checkout", Path(temporary) / "workspace"
            (checkout / "tools" / "linux" / "arm64").mkdir(parents=True)
            (checkout / "tools" / "linux" / "arm64" / "build.sh").write_text("#!/bin/sh\n")
            (checkout / "tools" / "ios" / "arm64").mkdir(parents=True)
            (checkout / "tools" / "ios" / "arm64" / "build.sh").write_text("#!/bin/sh\n")
            subprocess.run(["git", "-C", str(checkout), "init", "--quiet"], check=True)
            subprocess.run(["git", "-C", str(checkout), "add", "."], check=True)
            driver.sync_workspace(checkout, workspace)
            # Reshape the tracked directory into a symlink (git rm refuses before
            # the first commit), then leave the workspace in the corrupted shapes a
            # crashed sync produced before this fix: first an empty leftover
            # directory, later one holding a stray same-named link that the
            # workspace index never lists, so cleanup cannot remove it.
            (checkout / "tools" / "ios" / "arm64" / "build.sh").unlink()
            (checkout / "tools" / "ios" / "arm64").rmdir()
            (checkout / "tools" / "ios" / "arm64").symlink_to("../linux/arm64")
            subprocess.run(["git", "-C", str(checkout), "add", "--all", "tools/ios"], check=True)
            driver.sync_workspace(checkout, workspace)
            link = workspace / "tools" / "ios" / "arm64"
            self.assertTrue(link.is_symlink())
            # Re-corrupt the workspace into the exact shape a crashed sync left
            # behind before this fix: a real directory holding a stray same-named
            # link that the workspace index never lists.
            link.unlink()
            link.mkdir()
            (link / "arm64").symlink_to("../linux/arm64")
            driver.sync_workspace(checkout, workspace)
            self.assertTrue(link.is_symlink())
            self.assertEqual(link.readlink(), Path("../linux/arm64"))
            self.assertEqual((link / "build.sh").read_text(), "#!/bin/sh\n")
            self.assertEqual(driver.git_files(workspace), driver.git_files(checkout))


if __name__ == "__main__":
    unittest.main()
