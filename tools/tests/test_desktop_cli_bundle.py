"""Verify desktop packaging uses the CMake shared-runtime launcher payload."""

from pathlib import Path
import sys
import tempfile
import unittest
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "build_scripts"))
import build_flutter_windows as windows


class DesktopCliBundleTests(unittest.TestCase):
    """Exercise real MSI staging without compiling Flutter or Rust."""

    # Package the existing CMake payload without building or copying a standalone CLI.
    def test_windows_packages_the_shared_runtime_launcher(self):
        with tempfile.TemporaryDirectory(prefix="operit-desktop-cli-") as temporary:
            root = Path(temporary)
            installer = root / "app.msi"
            files = {"operit2.exe": b"GUI", "operit2-cli.exe": b"small launcher",
                     "operit2-cli.runtime": b".\n", "operit-core.exe": b"small launcher",
                     "operit-core.runtime": b".\n", "operit_flutter_bridge.dll": b"shared Core"}

            # Model the CMake install component containing both launchers and one Core.
            def install_payload(command):
                self.assertEqual(command[1], "--install")
                release = Path(command[command.index("--prefix") + 1])
                for name, content in files.items():
                    (release / name).write_bytes(content)

            # Verify the exact staged files supplied to the real MSI packaging boundary.
            def inspect_payload(release, destination):
                self.assertEqual(destination, installer)
                self.assertEqual({p.name: p.read_bytes() for p in release.iterdir()}, files)

            with patch.object(windows, "RELEASE_DIR", root / "release"), \
                    patch.object(windows, "require_command", return_value="cmake"), \
                    patch.object(windows, "run", side_effect=install_payload) as run, \
                    patch.object(windows, "build_windows_msi", side_effect=inspect_payload) as build_msi:
                windows.package_windows_app(installer)
                run.assert_called_once()
                build_msi.assert_called_once()


if __name__ == "__main__":
    unittest.main()
