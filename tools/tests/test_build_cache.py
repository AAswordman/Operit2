"""Verify cache eviction respects live builds, path boundaries and reusable artifacts."""
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import time
import unittest

sys.path.insert(0, str(Path(__file__).resolve().parents[2] / "tools/build_scripts"))
from build_cache import build_lock, maintain_build_cache


class BuildCacheTests(unittest.TestCase):
    # Create one compiler session with deterministic age and byte count.
    def session(self, root, name, size, age):
        path = root / "core/target/debug/incremental" / name
        path.mkdir(parents=True)
        (path / "state.bin").write_bytes(b"x" * size)
        modified = time.time() - age
        os.utime(path / "state.bin", (modified, modified))
        os.utime(path, (modified, modified))
        return path

    # Eviction is bounded, protects recent sessions and never deletes deps or final binaries.
    def test_budget_and_age_evict_only_disposable_sessions(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            old = self.session(root, "old", 60, 3600 * 24 * 20)
            medium = self.session(root, "medium", 60, 7200)
            recent = self.session(root, "recent", 60, 0)
            deps = root / "core/target/debug/deps"
            deps.mkdir()
            (deps / "library.rlib").write_bytes(b"retained")
            binary = root / "core/target/debug/app.exe"
            binary.write_bytes(b"retained")
            self.assertEqual(maintain_build_cache(root, force=True, apply=False, limit_bytes=100), (2, 120))
            self.assertTrue(old.exists())
            self.assertEqual(maintain_build_cache(root, force=True, limit_bytes=100), (2, 120))
            self.assertFalse(old.exists())
            self.assertFalse(medium.exists())
            self.assertTrue(recent.exists())
            self.assertEqual(binary.read_bytes(), b"retained")
            self.assertEqual((deps / "library.rlib").read_bytes(), b"retained")

    # A held Cargo lock must prevent every eviction in that profile.
    def test_live_cargo_lock_is_respected_across_processes(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            session = self.session(root, "old", 60, 7200)
            with build_lock(session.parent.parent / ".cargo-lock") as acquired:
                self.assertTrue(acquired)
                script = ("import sys; from pathlib import Path; "
                          f"sys.path.insert(0, {str(Path(__file__).resolve().parents[2] / 'tools/build_scripts')!r}); "
                          "from build_cache import maintain_build_cache; "
                          f"print(maintain_build_cache(Path({str(root)!r}), force=True, limit_bytes=0))")
                result = subprocess.run([sys.executable, "-c", script], capture_output=True, text=True, timeout=10)
                self.assertEqual(result.returncode, 0, result.stderr)
                self.assertIn("busy", result.stdout)
                self.assertTrue(session.exists())
            self.assertEqual(maintain_build_cache(root, force=True, limit_bytes=0), (1, 60))

    # Refuse redirected roots instead of pruning files outside the declared target.
    def test_redirected_output_root_is_rejected(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            external = root / "source"
            external.mkdir()
            (root / "core").mkdir()
            try:
                (root / "core/target").symlink_to(external, target_is_directory=True)
            except OSError:
                self.skipTest("Symlink creation is unavailable")
            with self.assertRaisesRegex(ValueError, "redirected"):
                maintain_build_cache(root, force=True)


if __name__ == "__main__":
    unittest.main()
