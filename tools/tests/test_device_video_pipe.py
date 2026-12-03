"""Round-trip the production native Linux video framing through the shared protocol reader."""
import io
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import unittest

from fixtures.device_video_pipe import read_response

ROOT = Path(__file__).resolve().parents[2]


class Fragmented(io.BytesIO):
    """Simulate arbitrary OS pipe fragmentation at protocol and access-unit boundaries."""
    def read(self, size=-1):
        """Return at most three bytes so decoding cannot depend on complete pipe reads."""
        return super().read(min(size, 3) if size >= 0 else 3)


@unittest.skipUnless(sys.platform == "linux" and shutil.which("g++"), "native Linux wire fixture requires a C++ compiler")
class DeviceVideoPipeTests(unittest.TestCase):
    """Verify actual native output and full-width metadata without starting capture."""
    @classmethod
    def setUpClass(cls):
        """Compile only the dependency-free production framing fixture."""
        cls.temporary = tempfile.TemporaryDirectory(prefix="operit-ui-wire-")
        binary = Path(cls.temporary.name) / "wire"
        subprocess.run(["g++", "-std=c++17", "-I", str(ROOT / "hosts/linux/native"),
                        str(ROOT / "tools/tests/fixtures/linux_ui_wire.cc"), "-o", str(binary)], check=True)
        cls.wire = subprocess.check_output([binary])

    @classmethod
    def tearDownClass(cls):
        """Remove only the temporary fixture build."""
        cls.temporary.cleanup()

    def test_binary_packet_and_utf8_error(self):
        """Preserve all payload bytes, uint64 timestamps, epoch and native encoder diagnostics."""
        source = Fragmented(self.wire)
        result = read_response(source)["result"]
        self.assertEqual(result, dict(sourceWidth=1920, sourceHeight=1080, epoch=2**63, thermalStatus=0,
            packets=[dict(data=bytes(range(256)), sequence=2**64-1, ptsUs=2**60, keyFrame=True)]))
        self.assertEqual(read_response(source), dict(error="native encoder 中文"))
        self.assertEqual(source.read(), b"")

    def test_truncated_packet_is_rejected(self):
        """Reject truncation in the native header and encoded access unit rather than hanging."""
        for length in (0, 3, 11, 12, 35, 59, 60, 100):
            with self.subTest(length=length), self.assertRaises(EOFError):
                read_response(Fragmented(self.wire[:length]))


if __name__ == "__main__":
    unittest.main()
