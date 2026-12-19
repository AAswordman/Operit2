"""Compile and exercise the production macOS input and permission implementations."""
import json
from pathlib import Path
import platform
import shutil
import subprocess
import sys
import tempfile
import unittest

ROOT = Path(__file__).resolve().parents[2]


@unittest.skipUnless(sys.platform == "darwin" and shutil.which("xcrun"), "requires macOS Swift toolchain")
class MacOSSurfaceInputTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.temporary = tempfile.TemporaryDirectory(prefix="operit-macos-input-")
        cls.binary = Path(cls.temporary.name) / "input-tests"
        subprocess.run([
            "xcrun", "swiftc", "-parse-as-library", "-swift-version", "5",
            "-target", f"{platform.machine()}-apple-macos12.3",
            str(ROOT / "hosts/macos/src/SurfaceInput.swift"),
            str(ROOT / "hosts/macos/src/UiAutomation.swift"),
            str(ROOT / "apps/flutter/app/macos/Runner/MacOSControlPermissions.swift"),
            str(ROOT / "tools/tests/fixtures/macos_surface_input.swift"), "-o", str(cls.binary),
        ], check=True, timeout=90)
        cls.worker = Path(cls.temporary.name) / "surface-worker"
        subprocess.run([
            "xcrun", "swiftc", "-parse-as-library", "-swift-version", "5",
            "-target", f"{platform.machine()}-apple-macos12.3",
            str(ROOT / "hosts/macos/src/WindowPreview.swift"), str(ROOT / "hosts/macos/src/SurfaceInput.swift"),
            str(ROOT / "hosts/macos/src/UiAutomation.swift"), "-o", str(cls.worker),
        ], check=True, timeout=90)

    @classmethod
    def tearDownClass(cls):
        cls.temporary.cleanup()

    def test_quartz_input_and_cleanup_without_desktop_injection(self):
        result = subprocess.run([str(self.binary)], capture_output=True, text=True, timeout=20)
        self.assertEqual(result.returncode, 0, result.stdout + result.stderr)
        self.assertIn("PASS:", result.stdout)

    def test_real_worker_inventory_preflight_and_owner_eof(self):
        requests = [
            ("surface_worker", {}), ("list_displays", {}), ("list_surface_windows", {}),
            ("interact_surface", {"check_permissions": True, "inputs": [{"type": "release"}]}),
            ("interact_surface", {"inputs": [{"type": "release"}]}),
            ("list_windows", {}),
            ("get_page_info", {"window_id": "invalid"}),
            ("list_displays", {}),
        ]
        source = "".join(json.dumps({"operation": op, "parameters": params}) + "\n" for op, params in requests)
        result = subprocess.run([str(self.worker)], input=source, capture_output=True, text=True, timeout=20)
        self.assertEqual(result.returncode, 0, result.stderr)
        replies = [json.loads(line) for line in result.stdout.splitlines()]
        self.assertEqual(len(replies), len(requests) - 1)
        for display in replies[0]["result"]["displays"]:
            self.assertGreater(display["width"], 0)
            self.assertGreater(display["height"], 0)
        self.assertIsInstance(replies[1]["result"], list)
        if "error" in replies[2]:
            self.assertIn("Accessibility", replies[2]["error"])
        else:
            self.assertEqual(replies[2]["result"], {})
        self.assertEqual(replies[3], {"result": {}})
        if "error" in replies[4]:
            self.assertIn("Accessibility", replies[4]["error"])
        else:
            for window in replies[4]["result"]:
                self.assertRegex(window["windowId"], r"^\d+:\d+$")
                self.assertIsInstance(window["isActive"], bool)
        self.assertIn("error", replies[5])
        self.assertIn("displays", replies[6]["result"])


if __name__ == "__main__":
    unittest.main()
