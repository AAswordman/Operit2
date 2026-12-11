import importlib.util
import struct
import tempfile
import unittest
from pathlib import Path

SOURCE = Path(__file__).resolve().parents[2] / 'apps/flutter/thirdparty/fvp/ohos/src/main/cpp/prepare_mdk.py'
SPEC = importlib.util.spec_from_file_location('prepare_mdk', SOURCE)
MDK = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(MDK)


# Builds a small ELF fixture containing code, relocations, exported names and both hash formats.
def library(import_section=0, first_gnu_symbol=2):
    names = b'\0' + MDK.SYSTEM_LOOKUP + b'\0MDK_setGlobalOptionString\0'
    symbols = bytes(24) + struct.pack('<IBBHQQ', 1, 0x12, 0, import_section, 0, 0)
    symbols += struct.pack('<IBBHQQ', 2 + len(MDK.SYSTEM_LOOKUP), 0x12, 0, 5, 0x1000, 8)
    data = bytearray(1024)
    data[:7] = b'\x7fELF\x02\x01\x01'
    struct.pack_into('<Q', data, 40, 64)
    struct.pack_into('<HH', data, 58, 64, 7)
    sections = [(0, 0, 0, 0, 0, 0, 0, 0, 0, 0),
                (0, 3, 0, 0, 512, len(names), 0, 0, 1, 0),
                (0, 11, 0, 0, 640, len(symbols), 1, 0, 8, 24),
                (0, 5, 0, 0, 720, 28, 2, 0, 8, 4),
                (0, 0x6FFFFFF6, 0, 0, 760, 32, 2, 0, 8, 0),
                (0, 1, 6, 0x1000, 800, 8, 0, 0, 8, 0),
                (0, 4, 0, 0, 816, 24, 2, 0, 8, 24)]
    for index, section in enumerate(sections):
        struct.pack_into('<IIQQQQIIQQ', data, 64 + index * 64, *section)
    data[512:512 + len(names)] = names
    data[640:640 + len(symbols)] = symbols
    struct.pack_into('<7I', data, 720, 2, 3, 1, 2, 0, 0, 0)
    struct.pack_into('<4I', data, 760, 1, first_gnu_symbol, 1, 6)
    data[800:808] = b'CODEDATA'
    struct.pack_into('<QQq', data, 816, 0x1000, (1 << 32) | 7, 0)
    return bytes(data)


class FvpIdentityTests(unittest.TestCase):
    # Confirms symbol lookup remains valid while instructions, relocations and GNU hashes stay unchanged.
    def test_retargets_only_the_import_and_repairs_system_v_lookup(self):
        original = library()
        with tempfile.TemporaryDirectory() as directory:
            source, output = Path(directory) / 'original.so', Path(directory) / 'fixed.so'
            source.write_bytes(original)
            MDK.prepare(source, output)
            fixed = output.read_bytes()
            self.assertEqual(source.read_bytes(), original)
            self.assertEqual(len(fixed), len(original))
            self.assertEqual(fixed[640:720], original[640:720])
            self.assertEqual(fixed[760:], original[760:])
            self.assertNotIn(MDK.SYSTEM_LOOKUP, fixed)
            self.assertIn(MDK.OWNER_LOOKUP, fixed)
            buckets, chains = struct.unpack_from('<2I', fixed, 728), struct.unpack_from('<3I', fixed, 736)
            for expected, name in ((1, MDK.OWNER_LOOKUP), (2, b'MDK_setGlobalOptionString')):
                symbol = buckets[MDK.elf_hash(name) % 2]
                visited = set()
                while symbol:
                    self.assertNotIn(symbol, visited)
                    visited.add(symbol)
                    offset = struct.unpack_from('<I', fixed, 640 + symbol * 24)[0]
                    if fixed[512 + offset:fixed.index(0, 512 + offset)] == name:
                        break
                    symbol = chains[symbol]
                self.assertEqual(symbol, expected)

    # Rejects exports, unexpected GNU table layouts, repeated patching and non-ELF input before publication.
    def test_rejects_incompatible_inputs_without_overwriting_output(self):
        cases = [b'not ELF', library(import_section=5), library(first_gnu_symbol=1),
                 library().replace(MDK.SYSTEM_LOOKUP, MDK.OWNER_LOOKUP)]
        with tempfile.TemporaryDirectory() as directory:
            source, output = Path(directory) / 'original.so', Path(directory) / 'fixed.so'
            for case in cases:
                with self.subTest(size=len(case)):
                    source.write_bytes(case)
                    output.write_bytes(b'preserved')
                    with self.assertRaises(ValueError):
                        MDK.prepare(source, output)
                    self.assertEqual(output.read_bytes(), b'preserved')


if __name__ == '__main__':
    unittest.main()
