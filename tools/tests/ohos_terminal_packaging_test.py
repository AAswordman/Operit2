import io
import hashlib
import json
import struct
import sys
import tarfile
import unittest
import zipfile
from pathlib import Path
from tempfile import TemporaryDirectory
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / 'build_scripts'))
import build_flutter_ohos as build


# Builds a target-specific ELF64 fixture with a dynamic dependency table.
def elf64(needed: tuple[str, ...], machine: int = 183) -> bytes:
    strings = bytearray(b'\0')
    dynamic = bytearray()
    for name in needed:
        dynamic.extend(struct.pack('<qQ', 1, len(strings)))
        strings.extend(name.encode() + b'\0')
    dynamic.extend(struct.pack('<qQ', 0, 0))
    dynamic_offset = 64 + len(strings)
    section_offset = dynamic_offset + len(dynamic)
    identity = b'\x7fELF\x02\x01\x01' + bytes(9)
    header = struct.pack(
        '<16sHHIQQQIHHHHHH', identity, 3, machine, 1, 0, 0,
        section_offset, 0, 64, 56, 0, 64, 3, 0,
    )
    sections = bytes(64)
    sections += struct.pack('<IIQQQQIIQQ', 0, 3, 0, 0, 64, len(strings), 0, 0, 1, 0)
    sections += struct.pack('<IIQQQQIIQQ', 0, 6, 0, 0, dynamic_offset, len(dynamic), 1, 0, 8, 16)
    return header + strings + dynamic + sections


class OhosHapArchitectureTests(unittest.TestCase):
    """Rejects mixed architectures and missing engines before signing."""

    # Supplies verified miniature ELF payloads in place of the published libraries.
    def setUp(self):
        payload = elf64(('libc.so',), machine=62)
        checksum = hashlib.sha256(payload).hexdigest()
        self.speech = {
            'libonnxruntime.so': checksum,
            'libsherpa-onnx-c-api.so': checksum,
        }
        artifact = (0, '', self.speech)
        self.patch = patch.dict(build.OHOS_SHERPA_ARTIFACTS, {'x86_64': artifact})
        self.patch.start()
        self.addCleanup(self.patch.stop)

    # Writes all libraries required for a complete emulator HAP.
    def write_hap(self, path: Path, mode: str = 'release', omitted: str = '') -> None:
        with zipfile.ZipFile(path, 'w') as hap:
            for name in ('libapp.so', 'libflutter.so', 'libc++_shared.so',
                         'liboperit_runtime_ohos.so', 'liboperit_linux_terminal.so', build.OHOS_BRIDGE_LIBRARY_NAME,
                         build.OHOS_ENGINE_LIBRARY_NAME, *self.speech):
                if name != omitted and (name != 'libapp.so' or mode == 'release'):
                    hap.writestr(f'libs/x86_64/{name}', elf64(('libc.so',), machine=62))

    # Accepts a complete HAP whose native libraries all target the emulator.
    def test_complete_x64_hap_is_accepted(self):
        with TemporaryDirectory() as temporary:
            path = Path(temporary) / 'app.hap'
            self.write_hap(path)
            build.verify_ohos_hap_native_libraries(build.OhosTargetPlatform.X64, path, 'release')

    # Checks the debug variant using its distinct native payload requirements.
    def test_complete_debug_hap_is_accepted(self):
        with TemporaryDirectory() as temporary:
            path = Path(temporary) / 'app.hap'
            self.write_hap(path, mode='debug')
            build.verify_ohos_hap_native_libraries(build.OhosTargetPlatform.X64, path, 'debug')

    # Requires both speech libraries for release and debug packages.
    def test_missing_speech_library_is_rejected_for_both_modes(self):
        for mode in ('release', 'debug'):
            with self.subTest(mode=mode), TemporaryDirectory() as temporary:
                path = Path(temporary) / 'app.hap'
                self.write_hap(path, mode=mode, omitted='libsherpa-onnx-c-api.so')
                with self.assertRaisesRegex(RuntimeError, 'libsherpa-onnx-c-api.so'):
                    build.verify_ohos_hap_native_libraries(build.OhosTargetPlatform.X64, path, mode)

    # Rejects stale libraries from a previous architecture build.
    def test_mixed_hap_is_rejected(self):
        with TemporaryDirectory() as temporary:
            path = Path(temporary) / 'app.hap'
            self.write_hap(path)
            with zipfile.ZipFile(path, 'a') as hap:
                hap.writestr('libs/arm64-v8a/old.so', elf64(('libc.so',)))
            with self.assertRaisesRegex(RuntimeError, 'Unexpected native ABI'):
                build.verify_ohos_hap_native_libraries(build.OhosTargetPlatform.X64, path, 'release')

    # Rejects a same-architecture speech library with the wrong content.
    def test_speech_digest_is_required(self):
        self.speech['libonnxruntime.so'] = '0' * 64
        for mode in ('release', 'debug'):
            with self.subTest(mode=mode), TemporaryDirectory() as temporary:
                path = Path(temporary) / 'app.hap'
                self.write_hap(path, mode=mode)
                with self.assertRaisesRegex(RuntimeError, 'speech library failed SHA-256'):
                    build.verify_ohos_hap_native_libraries(build.OhosTargetPlatform.X64, path, mode)


class OhosSpeechPackagingTests(unittest.TestCase):
    """Protects the packaged speech engine from corrupt or cross-architecture inputs."""

    # Writes only the expected archive members with controlled target architecture.
    def write_archive(self, path: Path, machine: int, omitted: str = '') -> dict[str, str]:
        root = f'sherpa-onnx-v{build.OHOS_SHERPA_VERSION}-ohos-x86_64/lib'
        payloads = {
            'libonnxruntime.so': elf64(('libc.so',), machine=machine),
            'libsherpa-onnx-c-api.so': elf64(('libonnxruntime.so',), machine=machine),
        }
        with tarfile.open(path, 'w:bz2') as archive:
            for name, payload in payloads.items():
                if name == omitted:
                    continue
                member = tarfile.TarInfo(f'{root}/{name}')
                member.size = len(payload)
                archive.addfile(member, io.BytesIO(payload))
        return {name: hashlib.sha256(payload).hexdigest() for name, payload in payloads.items()}

    # Rejects a corrupted cached archive even when its length is unchanged.
    def test_archive_checksum_rejects_corruption(self):
        with TemporaryDirectory() as temporary:
            archive = Path(temporary) / 'speech.tar.bz2'
            self.write_archive(archive, 62)
            original = archive.read_bytes()
            expected = hashlib.sha256(original).hexdigest()
            build.verify_ohos_sherpa_archive(archive, len(original), expected)
            archive.write_bytes(bytes([original[0] ^ 1]) + original[1:])
            with self.assertRaisesRegex(RuntimeError, 'SHA-256'):
                build.verify_ohos_sherpa_archive(archive, len(original), expected)

    # Copies verified libraries to the selected HAP ABI without extracting other paths.
    def test_stages_target_libraries(self):
        with TemporaryDirectory() as temporary:
            root = Path(temporary)
            archive = root / 'speech.tar.bz2'
            hashes = self.write_archive(archive, 62)
            with patch.object(build, 'OHOS_PROJECT_DIR', root), \
                 patch.object(build, 'ohos_sherpa_archive', return_value=archive), \
                 patch.dict(build.OHOS_SHERPA_ARTIFACTS, {'x86_64': (0, '', hashes)}):
                build.stage_ohos_sherpa_libraries(build.OhosTargetPlatform.X64)
            for name, checksum in hashes.items():
                self.assertEqual(hashlib.sha256((root / 'entry/libs/x86_64' / name).read_bytes()).hexdigest(), checksum)

    # Rejects wrong-ABI payloads before publishing either library.
    def test_wrong_abi_is_rejected_before_staging(self):
        with TemporaryDirectory() as temporary:
            root = Path(temporary)
            archive = root / 'speech.tar.bz2'
            hashes = self.write_archive(archive, 183)
            with patch.object(build, 'OHOS_PROJECT_DIR', root), \
                 patch.object(build, 'ohos_sherpa_archive', return_value=archive), \
                 patch.dict(build.OHOS_SHERPA_ARTIFACTS, {'x86_64': (0, '', hashes)}):
                with self.assertRaisesRegex(RuntimeError, 'not a target-compatible x86_64 ELF'):
                    build.stage_ohos_sherpa_libraries(build.OhosTargetPlatform.X64)
            self.assertFalse((root / 'entry/libs/x86_64').exists())

    # Rejects an incomplete archive before publishing either speech library.
    def test_missing_archive_library_is_rejected_before_staging(self):
        with TemporaryDirectory() as temporary:
            root = Path(temporary)
            archive = root / 'speech.tar.bz2'
            hashes = self.write_archive(archive, 62, omitted='libsherpa-onnx-c-api.so')
            with patch.object(build, 'OHOS_PROJECT_DIR', root), \
                 patch.object(build, 'ohos_sherpa_archive', return_value=archive), \
                 patch.dict(build.OHOS_SHERPA_ARTIFACTS, {'x86_64': (0, '', hashes)}):
                with self.assertRaisesRegex(RuntimeError, 'Invalid OHOS speech library'):
                    build.stage_ohos_sherpa_libraries(build.OhosTargetPlatform.X64)
            self.assertFalse((root / 'entry/libs/x86_64').exists())

    # Rejects a manifest that declares an engine without packaging its shared library.
    def test_missing_engine_is_rejected(self):
        with TemporaryDirectory() as temporary:
            path = Path(temporary) / 'app.hap'
            with zipfile.ZipFile(path, 'w') as hap:
                hap.writestr('libs/x86_64/libapp.so', elf64(('libc.so',), machine=62))
            with self.assertRaisesRegex(RuntimeError, 'libflutter.so'):
                build.verify_ohos_hap_native_libraries(build.OhosTargetPlatform.X64, path, 'release')


if __name__ == '__main__':
    unittest.main()
