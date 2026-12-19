"""Exercise Android ELF and APK alignment validation without native compilation."""
import io
from pathlib import Path
import struct
import subprocess
import sys
import tempfile
import unittest
from unittest.mock import patch
import zipfile

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "build_scripts"))
import android_native_pages as pages
import build_flutter_android as android_build


def elf_fixture(*, alignment=16384, machine=183, elf_type=3):
    """Create two LOAD segments with valid nonzero, congruent page offsets."""
    data = bytearray(320)
    struct.pack_into("<16sHHIQQQIHHHHHH", data, 0,
                     b"\x7fELF\x02\x01\x01" + bytes(9), elf_type, machine, 1,
                     0, 64, 0, 0, 64, 56, 2, 0, 0, 0)
    struct.pack_into("<IIQQQQQQ", data, 64, 1, 5, 0, 0, 0, 176, 176, alignment)
    struct.pack_into("<IIQQQQQQ", data, 120, 1, 6, 256, 16640, 0, 16, 32, alignment)
    return data


class AndroidNativePagesTests(unittest.TestCase):
    """Cover malformed ELF headers, segment alignment and ZIP extraction behavior."""

    def test_accepts_libraries_executables_and_large_virtual_addresses(self):
        """Read unsigned ELF64 values and permit congruent offsets within a page."""
        for machine in (183, 62):
            for elf_type in (2, 3):
                data = elf_fixture(machine=machine, elf_type=elf_type)
                struct.pack_into("<Q", data, 120 + 16, 0xFFFF800000004100)
                pages.verify_elf(io.BytesIO(data), len(data), machine)

    def test_accepts_larger_page_alignment(self):
        """Preserve compatibility with Flutter engines using 64 KB LOAD alignment."""
        data = elf_fixture(alignment=65536)
        struct.pack_into("<Q", data, 120 + 16, 65792)
        pages.verify_elf(io.BytesIO(data), len(data), 183)

    def test_rejects_invalid_load_segments(self):
        """Catch small alignment, non-power-of-two alignment and invalid segment bounds."""
        for field, value, message in (
            (120 + 48, 4096, "alignment"),
            (120 + 48, 24576, "alignment"),
            (120 + 16, 16896, "incongruent"),
            (120 + 32, 128, "bounds"),
            (120 + 40, 8, "bounds"),
        ):
            with self.subTest(field=field, value=value):
                data = elf_fixture()
                struct.pack_into("<Q", data, field, value)
                with self.assertRaisesRegex(ValueError, message):
                    pages.verify_elf(io.BytesIO(data), len(data), 183)

    def test_rejects_malformed_headers(self):
        """Reject damaged tables instead of interpreting them as compatible libraries."""
        cases = [(b"not ELF", "ELF64"), (elf_fixture(machine=62), "ABI")]
        for field, fmt, value in ((32, "Q", 2**40), (54, "H", 55), (56, "H", 0)):
            data = elf_fixture()
            struct.pack_into("<" + fmt, data, field, value)
            cases.append((data, "header"))
        data = elf_fixture()
        struct.pack_into("<I", data, 64, 4)
        struct.pack_into("<I", data, 120, 4)
        cases.append((data, "no LOAD"))
        for data, message in cases:
            with self.subTest(message=message, length=len(data)):
                with self.assertRaisesRegex(ValueError, message):
                    pages.verify_elf(io.BytesIO(data), len(data), 183)

    def test_directory_reports_all_incompatible_dependencies(self):
        """Report the OCR and Shizuku failures together while excluding 32-bit ABIs."""
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            for abi, name, alignment in (
                ("arm64-v8a", "libmlkit_google_ocr_pipeline.so", 4096),
                ("arm64-v8a", "liboperit_adb.so", 4096),
                ("x86_64", "liboperit_shizuku.so", 4096),
                ("arm64-v8a", "libass.so", 16384),
                ("armeabi-v7a", "lib32.so", 4096),
            ):
                library = root / abi / name
                library.parent.mkdir(exist_ok=True)
                library.write_bytes(elf_fixture(alignment=alignment, machine=62 if abi == "x86_64" else 183))
            with self.assertRaises(ValueError) as caught:
                pages.verify_directory(root)
            for name in ("libmlkit_google_ocr_pipeline.so", "liboperit_adb.so", "liboperit_shizuku.so"):
                self.assertIn(name, str(caught.exception))
            self.assertNotIn("libass.so", str(caught.exception))
            self.assertNotIn("lib32.so", str(caught.exception))

    def test_proot_document_option_in_merged_libraries_and_apk(self):
        """Reject stale PRoot even for ABIs exempt from 16 KB alignment checks."""
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            apk = root / "app.apk"
            for abi in ("arm64-v8a", "armeabi-v7a", "x86_64"):
                library = root / abi / "liboperit_proot.so"
                library.parent.mkdir()
                for option in (b"--operit-document-fs-old\0", b"--operit-document-fs\0"):
                    with self.subTest(abi=abi, option=option):
                        library.write_bytes(elf_fixture(machine=62 if abi == "x86_64" else 183) + option)
                        with zipfile.ZipFile(apk, "w", zipfile.ZIP_DEFLATED) as archive:
                            archive.write(library, f"lib/{abi}/{library.name}")
                        for verify, path in ((pages.verify_directory, root), (pages.verify_apk, apk)):
                            if option.endswith(b"-old\0"):
                                with self.assertRaisesRegex(ValueError, "liboperit_proot.so.*--operit-document-fs"):
                                    verify(path)
                            else:
                                verify(path)

    def test_sqlite_temp_store_in_merged_bridge_and_apk(self):
        """Catch memory-only VACUUM builds and recognize an option spanning two reads."""
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            apk = root / "app.apk"
            library = root / "arm64-v8a/liboperit_flutter_bridge.so"
            library.parent.mkdir()
            data = elf_fixture().ljust(1024 * 1024 - 5, b"\0")
            for option in (b"TEMP_STORE=3\0", b"TEMP_STORE=1\0"):
                library.write_bytes(data + option)
                with zipfile.ZipFile(apk, "w", zipfile.ZIP_DEFLATED) as archive:
                    archive.write(library, f"lib/arm64-v8a/{library.name}")
                for verify, path in ((pages.verify_directory, root), (pages.verify_apk, apk)):
                    if option == b"TEMP_STORE=3\0":
                        with self.assertRaisesRegex(ValueError, "liboperit_flutter_bridge.so.*TEMP_STORE=1"):
                            verify(path)
                    else:
                        self.assertEqual(verify(path), 1)

    def test_apk_compressed_and_uncompressed_libraries(self):
        """Require ZIP page alignment only for libraries loaded directly from the APK."""
        with tempfile.TemporaryDirectory() as temporary:
            apk = Path(temporary) / "app.apk"
            for compressed, aligned, passes in ((True, False, True), (False, False, False), (False, True, True)):
                with self.subTest(compressed=compressed, aligned=aligned):
                    entry = zipfile.ZipInfo("lib/arm64-v8a/libflutter.so")
                    entry.compress_type = zipfile.ZIP_DEFLATED if compressed else zipfile.ZIP_STORED
                    if aligned:
                        padding = 16384 - 30 - len(entry.filename)
                        entry.extra = struct.pack("<HH", 0xFFFF, padding - 4) + bytes(padding - 4)
                    with zipfile.ZipFile(apk, "w") as archive:
                        archive.writestr(entry, elf_fixture())
                    if passes:
                        self.assertEqual(pages.verify_apk(apk), 1)
                    else:
                        with self.assertRaisesRegex(ValueError, "ZIP data offset"):
                            pages.verify_apk(apk)

    def test_compression_cannot_hide_invalid_elf_alignment(self):
        """Fail a compressed legacy-packaging APK whose ELF still uses 4 KB pages."""
        with tempfile.TemporaryDirectory() as temporary:
            apk = Path(temporary) / "app.apk"
            with zipfile.ZipFile(apk, "w", zipfile.ZIP_DEFLATED) as archive:
                archive.writestr("lib/arm64-v8a/libocr.so", elf_fixture(alignment=4096))
            result = subprocess.run([sys.executable, pages.__file__, str(apk)],
                                    capture_output=True, text=True)
            self.assertEqual(result.returncode, 1)
            self.assertIn("libocr.so", result.stderr)
            self.assertIn("0x1000", result.stderr)

    def test_release_rejects_unaligned_apk_before_publication(self):
        """Run the real App release guard while replacing only build and asset preparation."""
        with tempfile.TemporaryDirectory() as temporary:
            app = Path(temporary)
            output = app / "build/app/outputs/flutter-apk"
            output.mkdir(parents=True)
            apk = output / "app-arm64-v8a-release.apk"
            with zipfile.ZipFile(apk, "w", zipfile.ZIP_DEFLATED) as archive:
                for asset in ("rootfs.tar.gz.bin", "rootfs.tar.gz.bin.sha256"):
                    archive.writestr("assets/android-runtime/arm64-v8a/" + asset, b"fixture")
                archive.writestr("lib/arm64-v8a/libocr.so", elf_fixture(alignment=4096))
            with (
                patch.object(sys, "argv", ["build_flutter_android.py", "--skip-signing", "--skip-proxy-generation"]),
                patch.object(android_build, "FLUTTER_APP_DIR", app),
                patch.object(android_build, "prepare_plugin_assets"),
                patch.object(android_build, "flutter_command", return_value="flutter-test"),
                patch.object(android_build, "configure_android_flutter_sdk"),
                patch.object(android_build, "flutter_pub_get"),
                patch.object(android_build, "require_command"),
                patch.object(android_build, "run"),
                patch.object(android_build, "publish_android_apk") as publish,
            ):
                with self.assertRaisesRegex(ValueError, "libocr.so"):
                    android_build.main()
                publish.assert_not_called()


if __name__ == "__main__":
    unittest.main()
