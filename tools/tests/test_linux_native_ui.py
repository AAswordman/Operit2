"""Exercise the native provider in a private X11/AT-SPI session, with no Python runtime provider."""
from __future__ import annotations
import argparse
import base64
import json
import os
import re
from pathlib import Path
import select
import struct
import subprocess
import sys
import tempfile
import time
import unittest
import zlib

ROOT = Path(__file__).resolve().parents[2]


def runtime_environment(binary: Path, environment: dict[str, str]) -> dict[str, str]:
    """Apply the production bundle's private library and media-plugin search paths."""
    result = environment.copy()
    root = binary.parent.parent
    if (root / "manifest.json").is_file():
        result.update(LD_LIBRARY_PATH=str(root / "lib"), GST_PLUGIN_SYSTEM_PATH_1_0="",
            GST_PLUGIN_PATH_1_0=str(root / "lib/gstreamer-1.0"), SPA_PLUGIN_DIR=str(root / "lib/spa-0.2"), GST_REGISTRY_FORK="no")
    return result


def png_pixel(png: bytes, x: int, y: int) -> tuple[int, ...]:
    """Read a real RGB/RGBA PNG pixel without adding image libraries to native provider tests."""
    width, height, depth, color = struct.unpack(">IIBB", png[16:26])
    assert depth == 8 and color in (2, 6) and x < width and y < height
    channels = 3 if color == 2 else 4
    position, chunks = 8, []
    while position < len(png):
        size = struct.unpack(">I", png[position:position + 4])[0]
        if png[position + 4:position + 8] == b"IDAT":
            chunks.append(png[position + 8:position + 8 + size])
        position += size + 12
    data = zlib.decompress(b"".join(chunks))
    stride = width * channels
    previous = bytearray(stride)
    for row in range(y + 1):
        offset = row * (stride + 1)
        filter_type = data[offset]
        current = bytearray(data[offset + 1:offset + stride + 1])
        for index in range(stride):
            left = current[index - channels] if index >= channels else 0
            above = previous[index]
            corner = previous[index - channels] if index >= channels else 0
            predicted = left + above - corner
            distances = (abs(predicted - left), abs(predicted - above), abs(predicted - corner))
            paeth = (left, above, corner)[distances.index(min(distances))]
            current[index] = (current[index] + (0, left, above, (left + above) // 2, paeth)[filter_type]) & 255
        previous = current
    return tuple(previous[x * channels:x * channels + 3])


def exact(stream, count: int) -> bytes:
    """Read native framing across arbitrary OS pipe boundaries with a bounded wait."""
    data = bytearray()
    while len(data) < count:
        if not select.select([stream], [], [], 15)[0]:
            raise AssertionError("Native provider response timed out")
        part = os.read(stream.fileno(), count - len(data))
        if not part:
            raise AssertionError("Native provider exited before completing its response")
        data.extend(part)
    return bytes(data)


class Provider:
    """Use the production native wire format against the packaged executable."""
    def __init__(self, binary: Path, environment: dict[str, str]):
        """Retain the native process and its exact stdin lifetime."""
        environment = runtime_environment(binary, environment)
        self.child = subprocess.Popen([binary], stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.PIPE, env=environment, bufsize=0)
        self.next_id = 0

    def invoke(self, operation: str, **parameters):
        """Decode one command response and surface the native diagnostic verbatim."""
        self.next_id += 1
        self.child.stdin.write((json.dumps(dict(id=self.next_id, operation=operation, parameters=parameters)) + "\n").encode())
        header = exact(self.child.stdout, 20)
        magic, kind, response_id, size = struct.unpack("<4sIQI", header)
        assert (magic, kind, response_id) == (b"OLU1", 0, self.next_id)
        value = json.loads(exact(self.child.stdout, size))
        if "error" in value:
            raise RuntimeError(value["error"])
        return value["result"]

    def close(self):
        """Require graceful native EOF cleanup rather than killing the provider."""
        self.child.stdin.close()
        code = self.child.wait(timeout=8)
        errors = self.child.stderr.read().decode(errors="replace")
        self.child.stdout.close()
        self.child.stderr.close()
        if code:
            raise AssertionError(f"Native provider exited {code}: {errors}")


class NativeDesktopTests(unittest.TestCase):
    """Verify real desktop behavior instead of mocked accessibility or source-text assertions."""
    @classmethod
    def setUpClass(cls):
        """Start isolated X11 and real GTK controls inside the test's private session bus."""
        cls.environment = {**os.environ, "XDG_SESSION_TYPE": "x11", "NO_AT_BRIDGE": "0", "GDK_BACKEND": "x11"}
        cls.environment.pop("WAYLAND_DISPLAY", None)
        cls.xvfb_errors = tempfile.TemporaryFile()
        cls.xvfb = subprocess.Popen(["Xvfb", "-displayfd", "1", "-screen", "0", "1024x768x24", "+extension", "COMPOSITE"], stdout=subprocess.PIPE, stderr=cls.xvfb_errors)
        if not select.select([cls.xvfb.stdout], [], [], 10)[0]:
            cls.xvfb.terminate()
            cls.xvfb.wait(timeout=5)
            cls.xvfb_errors.seek(0)
            raise AssertionError(cls.xvfb_errors.read().decode(errors="replace"))
        display = cls.xvfb.stdout.readline().decode().strip()
        if not display:
            cls.xvfb_errors.seek(0)
            raise AssertionError(cls.xvfb_errors.read().decode(errors="replace"))
        cls.environment["DISPLAY"] = ":" + display
        cls.compositor = subprocess.Popen(["xcompmgr"], env=cls.environment, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
        time.sleep(0.2)
        cls.source = subprocess.Popen([FIXTURE], stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.PIPE, env=cls.environment, text=True, bufsize=1)
        if not select.select([cls.source.stdout], [], [], 15)[0]:
            raise AssertionError("GTK fixture did not start")
        line = cls.source.stdout.readline()
        if not line:
            raise AssertionError(cls.source.stderr.read())
        cls.native = json.loads(line)
        cls.surface = "x11:" + str(cls.native["xid"])
        cls.provider = Provider(BINARY, cls.environment)
        deadline = time.monotonic() + 15
        while True:
            windows = cls.provider.invoke("list_windows")
            matches = [window for window in windows if window["title"] == "Operit native source fixture"]
            if matches:
                cls.identity = matches[0]["windowId"]
                break
            if time.monotonic() >= deadline:
                raise AssertionError(f"AT-SPI did not publish the GTK fixture: {windows}")
            time.sleep(0.1)

    @classmethod
    def tearDownClass(cls):
        """Check graceful provider shutdown and release every isolated test process."""
        cls.provider.close()
        cls.source.stdin.close()
        cls.source.wait(timeout=5)
        cls.source.stdout.close()
        cls.source.stderr.close()
        cls.compositor.terminate()
        cls.compositor.wait(timeout=5)
        cls.xvfb.terminate()
        cls.xvfb.wait(timeout=5)
        cls.xvfb.stdout.close()
        cls.xvfb_errors.close()

    def test_capabilities_without_python_or_desktop(self):
        """Query capabilities with an empty PATH and no X11 or Wayland session."""
        environment = {**self.environment, "PATH": "/nonexistent"}
        environment.pop("DISPLAY", None)
        provider = Provider(BINARY, environment)
        try:
            self.assertEqual(provider.invoke("surface_capabilities")["maxFps"], 120)
            with self.assertRaisesRegex(RuntimeError, "X11 display"):
                provider.invoke("list_displays")
            self.assertTrue(provider.invoke("surface_capabilities")["physicalKeyboard"])
        finally:
            provider.close()

    def test_native_tree_and_unicode_editing(self):
        """Traverse actual AT-SPI nodes and replace text through its native editable interface."""
        page = self.provider.invoke("get_page_info", window_id=self.identity)
        nodes = [page["uiElements"]]
        editable = []
        while nodes:
            node = nodes.pop()
            nodes.extend(node["children"])
            if node["properties"]["isEditable"]:
                editable.append(node)
        self.assertEqual(len(editable), 1)
        self.provider.invoke("set_input_text", window_id=self.identity, resource_id=editable[0]["resourceId"], text="Operit 中文 native")
        updated = self.provider.invoke("get_page_info", window_id=self.identity)
        self.assertIn("Operit 中文 native", json.dumps(updated, ensure_ascii=False))

    def test_xshm_stills_and_composite_occlusion(self):
        """Read the exact source while a second real window covers the desktop."""
        cover = subprocess.Popen([FIXTURE, "--cover"], stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.PIPE, env=self.environment, text=True)
        try:
            self.assertTrue(select.select([cover.stdout], [], [], 10)[0])
            json.loads(cover.stdout.readline())
            listing = self.provider.invoke("list_surface_windows")
            self.assertTrue(any(window["windowId"] == self.surface for window in listing))
            frame = self.provider.invoke("capture_surface", target_window_id=self.surface, max_width=160, quality=85)
            self.assertEqual((frame["width"], frame["height"], frame["sourceWidth"], frame["sourceHeight"]), (160, 120, 320, 240))
            self.assertTrue(base64.b64decode(frame["jpegBase64"]).startswith(b"\xff\xd8\xff"))
            png = base64.b64decode(self.provider.invoke("capture_screenshot", window_id=self.surface)["pngBase64"])
            self.assertEqual(png[:8], b"\x89PNG\r\n\x1a\n")
            self.assertEqual(struct.unpack(">II", png[16:24]), (320, 240))
            desktop = base64.b64decode(self.provider.invoke("capture_screenshot", window_id=None)["pngBase64"])
            self.assertNotEqual(png_pixel(png, 5, 200), png_pixel(desktop, 125, 300))
        finally:
            cover.stdin.close()
            self.assertEqual(cover.wait(timeout=5), 0)
            cover.stdout.close()
            cover.stderr.close()

    def test_automation_scroll(self):
        for direction in ("down", "up", "left", "right"):
            point = {} if direction in ("up", "down") else {"x": 10, "y": 10}
            self.assertEqual(self.provider.invoke("scroll", window_id=self.identity,
                                                  direction=direction, **point), {})
        with self.assertRaisesRegex(RuntimeError, "both scroll coordinates"):
            self.provider.invoke("scroll", window_id=self.identity, direction="up", x=5)

    def test_input_and_release(self):
        """Verify a complete native XTest click activates the intended GTK button."""
        self.provider.invoke("interact_surface", target_window_id=self.surface, inputs=[
            dict(type="pointer", x=130, y=100, phase="down", button=0),
            dict(type="pointer", x=130, y=100, phase="up", button=0),
            dict(type="release"),
        ])
        self.assertTrue(select.select([self.source.stdout], [], [], 5)[0])
        self.assertGreaterEqual(json.loads(self.source.stdout.readline())["count"], 1)

    def test_preview_eof_keeps_original_alive(self):
        """Close an actual GTK preview through EOF without closing or moving its source."""
        self.provider.invoke("get_page_info", window_id=self.identity)
        self.provider.invoke("check_selection", window_id=self.identity)
        self.provider.invoke("begin_surface_control")
        with self.assertRaisesRegex(RuntimeError, "preview was closed"):
            self.provider.invoke("check_selection", window_id=self.identity)
        preview = subprocess.Popen([BINARY, "--preview", self.surface], stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.PIPE,
            env=runtime_environment(BINARY, self.environment), text=True)
        try:
            self.assertTrue(select.select([preview.stdout], [], [], 12)[0])
            self.assertTrue(json.loads(preview.stdout.readline())["ready"])
            preview.stdin.close()
            self.assertEqual(preview.wait(timeout=5), 0, preview.stderr.read())
            self.assertIsNone(self.source.poll())
            frame = self.provider.invoke("capture_surface", target_window_id=self.surface, max_width=320, quality=85)
            self.assertEqual((frame["sourceWidth"], frame["sourceHeight"]), (320, 240))
        finally:
            if preview.poll() is None:
                preview.terminate()
                preview.wait(timeout=5)
            preview.stdout.close()
            preview.stderr.close()

    def test_wayland_authorization_denial_closes_session(self):
        """Exercise native portal signatures and denial cleanup without granting desktop permissions."""
        portal = subprocess.Popen([FIXTURE, "--portal-deny"], stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.PIPE,
            env=self.environment, text=True)
        provider = None
        try:
            self.assertTrue(select.select([portal.stdout], [], [], 5)[0])
            self.assertTrue(json.loads(portal.stdout.readline())["ready"])
            provider = Provider(BINARY, {**self.environment, "XDG_SESSION_TYPE": "wayland", "WAYLAND_DISPLAY": "operit-fixture"})
            self.assertEqual(provider.invoke("list_surface_windows"), [])
            with self.assertRaisesRegex(RuntimeError, "cancelled or denied"):
                provider.invoke("list_displays")
            self.assertTrue(select.select([portal.stdout], [], [], 5)[0])
            self.assertTrue(json.loads(portal.stdout.readline())["closed"])
            self.assertEqual(provider.invoke("surface_capabilities")["maxFps"], 120)
        finally:
            if provider is not None:
                provider.close()
            portal.stdin.close()
            portal.wait(timeout=5)
            portal.stdout.close()
            portal.stderr.close()

    def test_packaged_media_libraries_are_private(self):
        """Inspect actual loaded objects after encoding a still to catch undeclared codec modules."""
        root = BINARY.parent.parent
        manifest = root / "manifest.json"
        if not manifest.is_file():
            self.skipTest("requires a packaged native runtime")
        self.provider.invoke("capture_surface", target_window_id=self.surface, max_width=160, quality=85)
        declared = set(json.loads(manifest.read_text())["libraries"])
        mappings = Path(f"/proc/{self.provider.child.pid}/maps").read_text().splitlines()
        for mapping in mappings:
            path = Path(mapping.split()[-1])
            if path.name in declared or re.match(r"^lib(?:gst|gstreamer|pipewire|spa|atspi|pixbufloader).*\.so", path.name):
                self.assertTrue(path.is_relative_to(root), f"Native media library was loaded outside the bundle: {path}")


def main():
    """Build only the native fixture and run checks under a fresh AT-SPI session bus."""
    global BINARY, FIXTURE
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--binary", type=Path, required=True)
    parser.add_argument("--inside-session", action="store_true")
    args = parser.parse_args()
    BINARY = args.binary.resolve()
    if not args.inside_session:
        subprocess.run(["dbus-run-session", "--", sys.executable, __file__, "--binary", str(BINARY), "--inside-session"], check=True)
        return
    with tempfile.TemporaryDirectory(prefix="operit-linux-ui-test-") as temporary:
        FIXTURE = str(Path(temporary) / "fixture")
        flags = subprocess.check_output(["pkg-config", "--cflags", "--libs", "gtk+-3.0", "x11", "xrandr"], text=True).split()
        subprocess.run(["g++", "-std=c++17", str(ROOT / "tools/tests/fixtures/linux_ui_fixture.cc"), "-o", FIXTURE, *flags], check=True)
        suite = unittest.defaultTestLoader.loadTestsFromTestCase(NativeDesktopTests)
        if not unittest.TextTestRunner(verbosity=2).run(suite).wasSuccessful():
            raise SystemExit(1)


if __name__ == "__main__":
    main()
