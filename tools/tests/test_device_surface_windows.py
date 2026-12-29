"""Exercise native GPU video and physical input against an isolated Windows test window."""
import base64
import json
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest
import ctypes
from ctypes import wintypes
import queue
import threading
import time
from fixtures.device_video_pipe import read_response

ROOT = Path(__file__).resolve().parents[2]


class TestWindow:
    """Owns the only native window that the device input test can modify."""

    def __init__(self):
        """Creates a visible isolated target and records its physical input messages."""
        self.events = []
        self.ready = queue.Queue()
        self.paused = threading.Event()
        self.resume = threading.Event()
        self.thread = threading.Thread(target=self.run, daemon=True)
        self.thread.start()
        self.hwnd = self.ready.get(timeout=5)

    def run(self):
        """Dispatches native messages only for the fixture's private window class."""
        user = ctypes.WinDLL("user32", use_last_error=True)
        user.SetThreadDpiAwarenessContext(ctypes.c_void_p(-4))
        kernel = ctypes.WinDLL("kernel32", use_last_error=True)
        procedure = ctypes.WINFUNCTYPE(ctypes.c_ssize_t, wintypes.HWND, wintypes.UINT, wintypes.WPARAM, wintypes.LPARAM)
        user.DefWindowProcW.restype = ctypes.c_ssize_t
        user.DefWindowProcW.argtypes = [wintypes.HWND, wintypes.UINT, wintypes.WPARAM, wintypes.LPARAM]

        @procedure
        def receive(window, message, wparam, lparam):
            """Records pointer, physical key and Unicode input without forwarding it elsewhere."""
            if message in (0x100, 0x101, 0x102, 0x200, 0x201, 0x202, 0x204, 0x205, 0x20a):
                self.events.append((message, wparam, lparam))
            if message == 0x8001:
                self.paused.set()
                self.resume.wait(timeout=30)
                return 0
            if message == 2:
                user.PostQuitMessage(0)
                return 0
            return user.DefWindowProcW(window, message, wparam, lparam)

        class WindowClass(ctypes.Structure):
            """Matches the native WNDCLASSW ABI for this process-owned input target."""
            _fields_ = [("style", wintypes.UINT), ("procedure", procedure), ("class_extra", ctypes.c_int),
                        ("window_extra", ctypes.c_int), ("instance", wintypes.HINSTANCE), ("icon", wintypes.HICON),
                        ("cursor", wintypes.HANDLE), ("brush", wintypes.HBRUSH), ("menu", wintypes.LPCWSTR),
                        ("name", wintypes.LPCWSTR)]
        kernel.GetModuleHandleW.restype = wintypes.HMODULE
        instance = kernel.GetModuleHandleW(None)
        name = f"OperitVideoDeviceTest{threading.get_ident()}"
        definition = WindowClass(0, receive, 0, 0, instance, None, None, 6, None, name)
        user.RegisterClassW.argtypes = [ctypes.POINTER(WindowClass)]
        if not user.RegisterClassW(ctypes.byref(definition)):
            raise ctypes.WinError(ctypes.get_last_error())
        user.CreateWindowExW.restype = wintypes.HWND
        user.CreateWindowExW.argtypes = [wintypes.DWORD, wintypes.LPCWSTR, wintypes.LPCWSTR, wintypes.DWORD,
            ctypes.c_int, ctypes.c_int, ctypes.c_int, ctypes.c_int, wintypes.HWND, wintypes.HMENU, wintypes.HINSTANCE, ctypes.c_void_p]
        window = user.CreateWindowExW(0, name, "Operit remote video/input test", 0x00CF0000,
            100, 120, 420, 300, None, None, instance, None)
        if not window: raise ctypes.WinError(ctypes.get_last_error())
        user.ShowWindow(wintypes.HWND(window), 4)  # SW_SHOWNOACTIVATE
        self.ready.put(window)
        message = wintypes.MSG()
        while user.GetMessageW(ctypes.byref(message), None, 0, 0) > 0:
            user.TranslateMessage(ctypes.byref(message)); user.DispatchMessageW(ctypes.byref(message))
        user.UnregisterClassW.argtypes = [wintypes.LPCWSTR, wintypes.HINSTANCE]
        user.UnregisterClassW(name, instance)

    def close(self):
        """Closes only this test-owned window after releasing provider input."""
        self.resume.set()
        ctypes.windll.user32.PostMessageW(wintypes.HWND(self.hwnd), 0x10, 0, 0)
        self.thread.join(timeout=5)


@unittest.skipUnless(sys.platform == "win32", "Requires the interactive Windows capture host")
class WindowsDeviceSurfaceTests(unittest.TestCase):
    """Verify native initialization, repeated JPEG capture and explicit provider errors."""

    @classmethod
    def setUpClass(cls):
        """Compile the same provider as the Windows host once for the entire test suite."""
        directory = tempfile.TemporaryDirectory()
        cls.addClassCleanup(directory.cleanup)
        cls.provider = Path(directory.name) / "operit-ui-automation.exe"
        subprocess.run(["powershell.exe", "-NoProfile", "-NonInteractive", "-File", "build_automation.ps1", cls.provider],
                       cwd=ROOT / "hosts/windows", check=True, timeout=30)

    def test_repeated_desktop_pointer_input(self):
        """Exercise desktop input on the persistent worker without clicking or moving the pointer away."""
        user = ctypes.windll.user32
        point = wintypes.POINT()
        self.assertTrue(user.GetPhysicalCursorPos(ctypes.byref(point)))
        if user.MonitorFromPoint(point, 0) != user.MonitorFromPoint(wintypes.POINT(0, 0), 0):
            self.skipTest("The pointer is outside the primary display")
        move = {"type": "pointer", "phase": "move", "x": point.x, "y": point.y}
        requests = [{"operation": "surface_worker", "parameters": {}},
                    *[{"operation": "interact_surface", "parameters": {"inputs": [move]}} for _ in range(2)]]
        result = subprocess.run([self.provider],
            input="".join(json.dumps(r) + "\n" for r in requests), capture_output=True, text=True, encoding="utf-8", timeout=15)
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual([json.loads(line) for line in result.stdout.splitlines()], [{"result": {}}] * 2)

    def test_persistent_capture_and_input_release(self):
        """Keep one initialized process across two captures and a no-op release."""
        requests = [
            {"operation": "surface_worker", "parameters": {}},
            *[{"operation": "capture_surface", "parameters": {"target_window_id": None, "max_width": 640, "quality": q}} for q in (40, 85)],
            {"operation": "interact_surface", "parameters": {"target_window_id": None, "inputs": [{"type": "release"}]}},
            {"operation": "capture_surface", "parameters": {"target_window_id": "-1", "max_width": 640, "quality": 75}},
        ]
        result = subprocess.run([self.provider],
            input="".join(json.dumps(r) + "\n" for r in requests), capture_output=True, text=True, encoding="utf-8", timeout=45)
        self.assertEqual(result.returncode, 0, result.stderr)
        replies = [json.loads(line) for line in result.stdout.splitlines() if line.strip()]
        self.assertEqual(len(replies), 4, result.stderr)
        for reply in replies[:2]:
            self.assertNotIn("error", reply)
            frame = reply["result"]
            self.assertEqual(frame["width"], 640)
            self.assertGreater(frame["sourceWidth"], 0)
            self.assertGreater(frame["sourceHeight"], 0)
            self.assertTrue(base64.b64decode(frame["jpegBase64"]).startswith(b"\xff\xd8\xff"))
        self.assertEqual(replies[2]["result"], {})
        self.assertIn("unavailable or no longer exists", replies[3]["error"])

    def capture_minimized_window(self, target, *, pause=False):
        user = ctypes.windll.user32
        handle = wintypes.HWND(target.hwnd)
        user.GetForegroundWindow.restype = wintypes.HWND
        user.ShowWindow(handle, 7)
        self.assertTrue(user.IsIconic(handle))
        foreground = user.GetForegroundWindow()
        if pause:
            user.PostMessageW(handle, 0x8001, 0, 0)
            self.assertTrue(target.paused.wait(timeout=5))
        requests = [
            {"operation": "surface_worker", "parameters": {}},
            {"operation": "list_windows", "parameters": {}},
            {"operation": "capture_surface", "parameters": {
                "target_window_id": str(target.hwnd), "max_width": 640, "quality": 76,
            }},
        ]
        result = subprocess.run(
            [self.provider],
            input="".join(json.dumps(request) + "\n" for request in requests),
            capture_output=True, text=True, encoding="utf-8", timeout=20,
        )
        self.assertEqual(result.returncode, 0, result.stderr)
        inventory, capture = [json.loads(line) for line in result.stdout.splitlines() if line.strip()]
        self.assertNotIn("error", inventory)
        window = next(item for item in inventory["result"] if item["windowId"] == str(target.hwnd))
        self.assertTrue(window["isMinimized"])
        self.assertEqual(user.GetForegroundWindow(), foreground)
        return capture

    def test_snapshot_restores_minimized_window_without_activation(self):
        target = TestWindow()
        self.addCleanup(target.close)
        capture = self.capture_minimized_window(target)
        self.assertNotIn("error", capture)
        self.assertFalse(ctypes.windll.user32.IsIconic(wintypes.HWND(target.hwnd)))
        frame = capture["result"]
        self.assertEqual((frame["sourceWidth"], frame["sourceHeight"]), (420, 300))
        self.assertTrue(base64.b64decode(frame["jpegBase64"]).startswith(b"\xff\xd8\xff"))

    def test_snapshot_reports_stalled_minimized_window(self):
        target = TestWindow()
        self.addCleanup(target.close)
        capture = self.capture_minimized_window(target, pause=True)
        self.assertIn("still minimized", capture["error"])

    def test_hardware_video_and_locked_window_input(self):
        """Checks that the captured window receives input without taking the local pointer."""
        helper = max((ROOT / "hosts/windows/target/debug/build").glob("*/out/operit-device-video.exe"), key=lambda path: path.stat().st_mtime)
        target = TestWindow()
        ctypes.windll.user32.SetThreadDpiAwarenessContext(ctypes.c_void_p(-4))
        video = subprocess.Popen([str(helper)], stdin=subprocess.PIPE, stdout=subprocess.PIPE)

        def call(operation, parameters):
            """Reads one complete native result and fails immediately on provider errors."""
            video.stdin.write((json.dumps(dict(operation=operation, parameters=parameters)) + "\n").encode("utf-8")); video.stdin.flush()
            result = read_response(video.stdout)
            self.assertNotIn("error", result)
            return result["result"]

        try:
            session = call("open_surface_video", dict(target_window_id=str(target.hwnd), config=dict(maxWidth=640, fps=30, bitrateKbps=2000)))
            video.stdin.write((json.dumps(dict(operation="start_surface_video", parameters=dict(session_id=session["sessionId"]))) + "\n").encode("utf-8")); video.stdin.flush()
            frames = []
            for index in range(10):
                video.stdin.write((json.dumps(dict(operation="update_surface_video", parameters=dict(session_id=session["sessionId"], feedback=dict(
                    acknowledgedSequence=0, requestKeyFrame=index == 0, discardPending=False, paused=False, fps=30, bitrateKbps=2000)))) + "\n").encode("utf-8")); video.stdin.flush()
                result = read_response(video.stdout)
                self.assertNotIn("error", result)
                frames.extend(result["result"]["packets"])
            self.assertTrue(frames)
            self.assertTrue(frames[0]["keyFrame"])
            self.assertTrue(frames[0]["data"].startswith(b"\0\0\0\1"))
            rect = wintypes.RECT()
            status = ctypes.windll.dwmapi.DwmGetWindowAttribute(wintypes.HWND(target.hwnd), 9, ctypes.byref(rect), ctypes.sizeof(rect))
            self.assertEqual(status, 0)
            self.assertEqual((session["sourceWidth"], session["sourceHeight"]), (rect.right - rect.left, rect.bottom - rect.top))
            events = [{"type": "pointer", "phase": phase, "button": 0, "x": session["sourceWidth"] // 2, "y": session["sourceHeight"] // 2}
                      for phase in ("move", "down", "move", "up")]
            events += [{"type": "pointer", "phase": "down", "button": 1, "x": session["sourceWidth"] // 2, "y": session["sourceHeight"] // 2}]
            events += [{"type": "scroll", "x": session["sourceWidth"] // 2, "y": session["sourceHeight"] // 2, "dx": 0, "dy": 120}]
            events += [{"type": "key", "usage": usage, "down": down} for usage, down in [(4, True), (4, False), (225, True), (5, True), (5, False)]]
            events += [{"type": "release"}, {"type": "text", "text": "Operit\u6d4b"}]
            requests = [dict(operation="surface_worker", parameters={}), dict(operation="interact_surface",
                parameters=dict(target_window_id=str(target.hwnd), inputs=events))]
            user = ctypes.windll.user32
            user.GetForegroundWindow.restype = wintypes.HWND
            foreground = user.GetForegroundWindow()
            self.assertNotEqual(foreground, target.hwnd)
            result = subprocess.run([self.provider],
                input="".join(json.dumps(request) + "\n" for request in requests), capture_output=True, text=True, encoding="utf-8", timeout=30)
            self.assertEqual(user.GetForegroundWindow(), foreground)
            replies = [json.loads(line) for line in result.stdout.splitlines() if line.strip()]
            self.assertEqual(replies, [{"result": {}}], result.stderr)
            deadline = time.monotonic() + 2
            while time.monotonic() < deadline and not any(event[0] == 0x102 and event[1] == 0x6d4b for event in target.events): time.sleep(.01)
            self.assertTrue(any(event[0] == 0x201 for event in target.events), target.events)
            moves = [event[1] for event in target.events if event[0] == 0x200]
            self.assertIn(0, moves)
            self.assertIn(1, moves)
            self.assertTrue(any(event[0] == 0x20a for event in target.events), target.events)
            self.assertTrue(any(event[0] == 0x205 for event in target.events), target.events)
            origin = wintypes.POINT(0, 0)
            ctypes.windll.user32.ClientToScreen(wintypes.HWND(target.hwnd), ctypes.byref(origin))
            click = next(event for event in target.events if event[0] == 0x201)
            self.assertEqual(click[2] & 65535, session["sourceWidth"] // 2 + rect.left - origin.x)
            self.assertEqual((click[2] >> 16) & 65535, session["sourceHeight"] // 2 + rect.top - origin.y)
            self.assertTrue(any(event[0] == 0x100 and (event[2] >> 16) & 255 == 0x1e for event in target.events), target.events)
            self.assertTrue(any(event[0] == 0x101 and (event[2] >> 16) & 255 == 0x2a for event in target.events), target.events)
            text = "".join(chr(event[1]) for event in target.events if event[0] == 0x102)
            self.assertIn("Operit\u6d4b", text)
            # The Host closes the lifetime pipe rather than waiting for a final output response.
        finally:
            video.stdin.close(); video.kill(); video.wait(timeout=10); video.stdout.close(); target.close()


if __name__ == "__main__":
    unittest.main()
