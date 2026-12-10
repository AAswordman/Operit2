"""Check the actual Unix CLI runtime-copy script without starting or stopping Operit."""
import os
from pathlib import Path
import re
import subprocess
import sys
import tempfile
import unittest
from unittest.mock import patch

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "tools/build_scripts"))
import linux_ui_runtime as runtime


@unittest.skipUnless(sys.platform == "linux", "requires Unix file-descriptor and shell semantics")
class LinuxRuntimeInstallTests(unittest.TestCase):
    """Ensure shipping the native runtime preserves mapped libraries and rejects links."""
    @classmethod
    def setUpClass(cls):
        """Read the production raw shell function body and validate its shell grammar."""
        source = (ROOT / "apps/cli/src/cli/host_ops.rs").read_text(encoding="utf-8")
        match = re.search(r'fn unix_cli_update_functions\(\) -> String \{\s+r#"(.*?)"#', source, re.S)
        assert match is not None
        cls.functions = match.group(1)
        subprocess.run(["sh", "-n"], input=cls.functions, text=True, check=True)

    def copy_runtime(self, source: Path, destination: Path):
        """Invoke only the production directory-copy function with separately passed paths."""
        return subprocess.run(["sh", "-s", "--", str(source), str(destination)],
            input="set -eu\n" + self.functions + '\ncopy_operit_directory "$1" "$2"\n',
            text=True, capture_output=True)

    def test_loader_paths_cannot_escape_the_bundle(self):
        """Exclude loader aliases and system libraries while preserving application sonames."""
        listing = "/lib64/ld-linux.so.2 => /usr/lib64/ld-linux.so.2 (0)\nlibc.so.6 => /lib/libc.so.6 (0)\nlibapp.so => /usr/lib/libapp.so (0)"
        with patch.object(runtime, "command", return_value=listing):
            self.assertEqual(runtime.dependencies(Path("fixture")), [("libapp.so", Path("/usr/lib/libapp.so"))])
        with patch.object(runtime, "command", return_value="libapp.so => not found"):
            with self.assertRaises(RuntimeError): runtime.dependencies(Path("fixture"))

    def test_updates_libraries_atomically_while_old_file_is_open(self):
        """An existing mapped library must retain its bytes until its owner releases the inode."""
        with tempfile.TemporaryDirectory(prefix="operit-runtime-install-") as temporary:
            source = Path(temporary) / "source runtime's files"
            destination = Path(temporary) / "installed runtime"
            (source / "lib").mkdir(parents=True)
            (destination / "lib").mkdir(parents=True)
            (source / "lib/codec.so").write_bytes(b"new native codec")
            installed = destination / "lib/codec.so"
            installed.write_bytes(b"old mapped codec")
            with installed.open("rb") as previous:
                result = self.copy_runtime(source, destination)
                self.assertEqual(result.returncode, 0, result.stderr)
                self.assertEqual(previous.read(), b"old mapped codec")
            self.assertEqual(installed.read_bytes(), b"new native codec")

    def test_rejects_symlink_and_missing_runtime_sources(self):
        """Do not install files outside the declared runtime or silently accept an absent package."""
        with tempfile.TemporaryDirectory(prefix="operit-runtime-install-") as temporary:
            root = Path(temporary)
            source = root / "runtime"
            source.mkdir()
            outside = root / "outside"
            outside.write_text("outside the runtime")
            os.symlink(outside, source / "linked.so")
            self.assertNotEqual(self.copy_runtime(source, root / "destination").returncode, 0)
            self.assertNotEqual(self.copy_runtime(root / "missing", root / "destination").returncode, 0)
            self.assertEqual(outside.read_text(), "outside the runtime")


if __name__ == "__main__":
    unittest.main()
