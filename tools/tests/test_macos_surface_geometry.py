"""Exercise the actual ScreenCaptureKit crop without screen-recording permission."""
from pathlib import Path
import platform
import shutil
import subprocess
import sys
import tempfile
import unittest

ROOT = Path(__file__).resolve().parents[2]


@unittest.skipUnless(sys.platform == "darwin" and shutil.which("xcrun"), "requires macOS Swift toolchain")
class MacOSSurfaceGeometryTests(unittest.TestCase):
    def test_retina_capture_includes_all_screen_quadrants(self):
        source = (ROOT / "hosts/macos/src/WindowPreview.swift").read_text()
        # Keep the complete production implementation and replace only its entry point.
        source = source.replace("@main @MainActor struct WindowPreviewMain", "@MainActor struct WindowPreviewMain")
        source += (ROOT / "tools/tests/fixtures/macos_surface_geometry.swift").read_text()
        with tempfile.TemporaryDirectory(prefix="operit-capture-geometry-") as directory:
            swift = Path(directory) / "geometry.swift"
            binary = Path(directory) / "geometry"
            swift.write_text(source)
            subprocess.run([
                "xcrun", "swiftc", "-parse-as-library", "-swift-version", "5",
                "-target", f"{platform.machine()}-apple-macos12.3", str(swift),
                str(ROOT / "hosts/macos/src/SurfaceInput.swift"),
                str(ROOT / "hosts/macos/src/UiAutomation.swift"), "-o", str(binary),
            ], check=True, capture_output=True, text=True, timeout=90)
            result = subprocess.run([str(binary)], check=True, capture_output=True, text=True, timeout=20)
            self.assertIn("PASS:", result.stdout)


if __name__ == "__main__":
    unittest.main()
