"""Checks production desktop video framing without starting capture or compiling native code."""
import ast
import io
import json
from pathlib import Path
import struct
import queue
import threading
from types import SimpleNamespace
import unittest

from fixtures.device_video_pipe import read_response

ROOT = Path(__file__).resolve().parents[2]


def production_writers():
    """Loads only pure pipe writers so these checks do not require Linux GStreamer or X11."""
    path = ROOT / "hosts/linux/src/device_video.py"
    tree = ast.parse(path.read_text(encoding="utf-8"), filename=str(path))
    functions = [node for node in tree.body if isinstance(node, ast.FunctionDef)
                 and node.name in ("write_control", "write_batch")]
    namespace = dict(json=json, struct=struct)
    exec(compile(ast.Module(body=functions, type_ignores=[]), str(path), "exec"), namespace)
    return namespace["write_control"], namespace["write_batch"]


class Fragmented(io.BytesIO):
    """Emulates pipe reads split across every protocol and payload boundary."""

    def read(self, size=-1):
        """Returns no more than three bytes per read."""
        return super().read(min(size, 3) if size >= 0 else 3)


class DeviceVideoPipeTests(unittest.TestCase):
    """Exercises binary payloads, full integer precision and interleaved control responses."""

    def test_binary_packets_and_large_timestamps(self):
        """Preserves all byte values, line delimiters and metadata above JSON double precision."""
        _, write_batch = production_writers()
        packets = [dict(data=bytes(range(256)), sequence=2**64 - 1, ptsUs=2**60, keyFrame=True),
                   dict(data=b"\x00\x00\x00\x01\r\n\xff\x1aODV2", sequence=23, ptsUs=57, keyFrame=False)]
        output = io.BytesIO()
        for packet in packets:
            write_batch(output, dict(packets=[packet], sourceWidth=1920, sourceHeight=1080, epoch=2**63, thermalStatus=3))
        wire = output.getvalue()
        self.assertEqual(len(wire), 2 * (12 + 24 + 24) + sum(len(p["data"]) for p in packets))
        source = Fragmented(wire)
        for packet in packets:
            self.assertEqual(read_response(source)["result"], dict(packets=[packet], sourceWidth=1920, sourceHeight=1080, epoch=2**63, thermalStatus=3))

    def test_control_and_empty_batch_boundaries(self):
        """Reads UTF-8 control replies and zero-frame batches from one unbroken byte stream."""
        write_control, write_batch = production_writers()
        output = io.BytesIO()
        control = dict(result=dict(encoder="GPU 编码器", sessionId="session-1"))
        empty = dict(packets=[], sourceWidth=800, sourceHeight=600, epoch=1, thermalStatus=0)
        write_control(output, control)
        write_batch(output, empty)
        write_control(output, dict(error="capture stopped"))
        source = Fragmented(output.getvalue())
        self.assertEqual(read_response(source), control)
        self.assertEqual(read_response(source)["result"], empty)
        self.assertEqual(read_response(source), dict(error="capture stopped"))
        self.assertEqual(source.read(1), b"")

    def test_truncated_responses_are_rejected(self):
        """Never presents a partial access unit after a helper disconnects mid-write."""
        _, write_batch = production_writers()
        output = io.BytesIO()
        write_batch(output, dict(packets=[dict(data=b"\x00\x00\x00\x01\xff", sequence=1, ptsUs=1, keyFrame=True)],
                                 sourceWidth=640, sourceHeight=480, epoch=1, thermalStatus=0))
        wire = output.getvalue()
        for size in range(len(wire)):
            with self.subTest(size=size), self.assertRaises(EOFError):
                read_response(Fragmented(wire[:size]))

    def test_invalid_envelopes_are_rejected(self):
        """Checks version and allocation bounds before attempting payload reads."""
        for header in (struct.pack("<4sII", b"ODV1", 1, 24),
                       struct.pack("<4sII", b"ODV2", 0, 65537),
                       struct.pack("<4sII", b"ODV2", 1, 2**32 - 1),
                       struct.pack("<4sII", b"ODV2", 2, 0)):
            with self.subTest(header=header), self.assertRaises(ValueError):
                read_response(io.BytesIO(header))

    def test_push_output_does_not_block_feedback_commands(self):
        """Starts production output without reads and applies controls while stdout is blocked."""
        commands = queue.Queue()
        blocked, release, updated = threading.Event(), threading.Event(), threading.Event()

        class Input:
            """Waits for explicit small control commands on the test-owned input lifetime."""
            def __iter__(self):
                """Exposes the same line iterator used by stdin."""
                return self

            def __next__(self):
                """Ends the helper when its owner closes the command pipe."""
                line = commands.get(timeout=5)
                if line is None:
                    raise StopIteration
                return json.dumps(line)

        class Output(io.BytesIO):
            """Simulates a full OS video pipe without blocking the control input."""
            def write(self, data):
                """Blocks only the first unsolicited video header until controls have advanced."""
                if data[:8] == struct.pack("<4sI", b"ODV2", 1):
                    blocked.set()
                    if not release.wait(5):
                        raise TimeoutError("Test video output remained blocked")
                return super().write(data)

        class Video:
            """Supplies synthetic native output without GStreamer or display hardware."""
            def __init__(self, parameters):
                """Retains a separate encoder lifetime and condition lock."""
                self.id, self.stop, self.lock = "session-1", threading.Event(), threading.Condition()
                self.emitted = False

            def description(self):
                """Returns metadata before the output subscription starts."""
                return dict(sessionId=self.id)

            def next(self):
                """Produces one access unit, then waits for cancellation."""
                if self.emitted:
                    self.stop.wait(5)
                self.emitted = True
                return dict(packets=[dict(data=b"\0\0\0\1", sequence=1, ptsUs=1, keyFrame=True)],
                            sourceWidth=640, sourceHeight=480, epoch=1, thermalStatus=0)

            def update(self, feedback):
                """Acknowledges independent feedback while output remains blocked."""
                updated.set()

            def close(self):
                """Wakes pending native output when the owner lifetime ends."""
                self.stop.set()

        path = ROOT / "hosts/linux/src/device_video.py"
        tree = ast.parse(path.read_text(encoding="utf-8"))
        functions = [node for node in tree.body if isinstance(node, ast.FunctionDef)
                     and node.name in ("write_control", "write_batch", "push_output", "main")]
        output = Output()
        namespace = dict(json=json, struct=struct, threading=threading, DeviceVideo=Video,
                         sys=SimpleNamespace(stdin=Input(), stdout=SimpleNamespace(buffer=output)))
        exec(compile(ast.Module(body=functions, type_ignores=[]), str(path), "exec"), namespace)
        worker = threading.Thread(target=namespace["main"])
        worker.start()
        try:
            commands.put(dict(operation="open_surface_video", parameters={}))
            commands.put(dict(operation="start_surface_video", parameters=dict(session_id="session-1")))
            self.assertTrue(blocked.wait(5), "No unsolicited output arrived")
            commands.put(dict(operation="update_surface_video", parameters=dict(session_id="session-1", feedback={})))
            self.assertTrue(updated.wait(5), "Feedback waited for the full video pipe")
        finally:
            release.set()
            commands.put(None)
            worker.join(5)
        self.assertFalse(worker.is_alive())


if __name__ == "__main__":
    unittest.main()
