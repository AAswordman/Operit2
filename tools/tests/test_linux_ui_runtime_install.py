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


class LinuxVideoCodecPackagingTests(unittest.TestCase):
    """Keep the linked codec SONAMEs and their dependencies private to the FVP plugin."""

    def test_bundles_linked_codec_versions_and_transitive_dependencies(self):
        """Copy real library files under their loader names and leave unrelated app libraries alone."""
        with tempfile.TemporaryDirectory(prefix="operit-fvp-runtime-") as temporary:
            root = Path(temporary)
            source = root / "system"
            source.mkdir()
            destination = root / "bundle/lib/fvp-codecs"
            plugin = root / "bundle/lib/libfvp.so"
            plugin.parent.mkdir(parents=True)
            plugin.touch()
            names = ["libavcodec.so.60", "libavutil.so.58", "libva.so.2", "libcodec-helper.so.1", "libgtk-3.so.0"]
            libs = {name: source / name for name in names}
            for name, path in libs.items():
                path.write_text(name, encoding="utf-8")
            linked = [(name, libs[name]) for name in names[:3] + names[4:]]
            resolved = [(name, destination / name) for name in names[:3]]
            with patch.object(runtime, "dependencies", side_effect=[
                linked, [(names[1], libs[names[1]]), (names[3], libs[names[3]])], [], [], resolved,
            ]), patch.object(runtime, "collect_notices") as notices:
                runtime.bundle_video_codec_runtime(plugin, destination)
            for name in names[:4]:
                self.assertEqual((destination / name).read_text(encoding="utf-8"), name)
            self.assertFalse((destination / names[4]).exists())
            notices.assert_called_once()
            self.assertEqual(set(notices.call_args.args[0]), {path.resolve() for name, path in libs.items() if name != names[4]})

    def test_excludes_webp_family_from_codec_bundle(self):
        """libfvp's old-style RPATH lets a bundled webp family hijack the host libavif resolver."""
        with tempfile.TemporaryDirectory(prefix="operit-fvp-runtime-") as temporary:
            root = Path(temporary)
            source = root / "system"
            source.mkdir()
            destination = root / "bundle/lib/fvp-codecs"
            plugin = root / "bundle/lib/libfvp.so"
            plugin.parent.mkdir(parents=True)
            plugin.touch()
            names = ["libavcodec.so.60", "libavutil.so.58", "libva.so.2", "libwebp.so.7", "libsharpyuv.so.0", "libwebpdemux.so.2"]
            libs = {name: source / name for name in names}
            for name, path in libs.items():
                path.write_text(name, encoding="utf-8")
            linked = [(name, libs[name]) for name in names[:3]]
            with patch.object(runtime, "dependencies", side_effect=[
                linked,
                [(names[1], libs[names[1]]), *[(name, libs[name]) for name in names[3:]]],
                [], [],
                [(name, destination / name) for name in names[:3]],
            ]), patch.object(runtime, "collect_notices"):
                runtime.bundle_video_codec_runtime(plugin, destination)
            for name in names[:3]:
                self.assertTrue((destination / name).is_file())
            for name in names[3:]:
                self.assertFalse((destination / name).exists())

    def test_rejects_missing_codec_libraries(self):
        """Fail packaging if the linked plugin does not provide every required codec dependency."""
        with patch.object(runtime, "dependencies", return_value=[("libavcodec.so.60", Path("/usr/lib/libavcodec.so.60"))]):
            with self.assertRaisesRegex(RuntimeError, "Incomplete video codec dependencies"):
                runtime.bundle_video_codec_runtime(Path("libfvp.so"), Path("fvp-codecs"))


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
