"""Exercises the iSH archive boundary and portable Linux metadata format."""
import hashlib
from contextlib import closing
import importlib.util
import io
import sqlite3
import struct
import tarfile
import tempfile
import unittest
from pathlib import Path

SPEC = importlib.util.spec_from_file_location('ish_rootfs', Path(__file__).resolve().parents[1] / 'runtime/linux/ish/prepare_rootfs.py')
ROOTFS = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(ROOTFS)


class IshRootfsTests(unittest.TestCase):
    # Writes only independently specified tar members and hashes the exact input.
    def archive(self, directory, entries):
        archive = directory / 'input.tar.gz'
        with tarfile.open(archive, 'w:gz') as package:
            for name, kind, payload in entries:
                entry = tarfile.TarInfo(name)
                entry.type, entry.mode = kind, 0o755
                if kind == tarfile.SYMTYPE:
                    entry.linkname = payload
                    package.addfile(entry)
                else:
                    entry.size = len(payload)
                    package.addfile(entry, io.BytesIO(payload))
        return archive, hashlib.sha256(archive.read_bytes()).hexdigest()

    # Verifies symlinks remain Linux metadata rather than escaping the host extraction tree.
    def test_guest_links_and_metadata_are_portable(self):
        with tempfile.TemporaryDirectory() as temporary:
            directory = Path(temporary)
            elf = b'\x7fELF\x01' + bytes(13) + b'\x03\0'
            archive, checksum = self.archive(directory, [('bin/busybox', tarfile.REGTYPE, elf), ('bin/sh', tarfile.SYMTYPE, '/bin/busybox')])
            output = directory / 'result.tar.gz'
            ROOTFS.prepare(archive, checksum, output)
            with tarfile.open(output) as package:
                self.assertTrue(package.getmember('data/bin/sh').isreg())
                self.assertEqual(package.extractfile('data/bin/sh').read(), b'/bin/busybox')
                database = directory / 'meta.db'
                database.write_bytes(package.extractfile('meta.db').read())
            with closing(sqlite3.connect(database)) as connection:
                row = connection.execute('select stat from stats join paths using(inode) where path=?', (b'/bin/sh',)).fetchone()
                self.assertEqual(struct.unpack('<IIII', row[0])[0], 0o120755)
                self.assertEqual(connection.execute('pragma user_version').fetchone()[0], 3)

    # Rejects incompatible guest binaries and corrupt archives before publication.
    def test_wrong_architecture_or_digest_is_rejected(self):
        with tempfile.TemporaryDirectory() as temporary:
            directory = Path(temporary)
            archive, checksum = self.archive(directory, [('bin/busybox', tarfile.REGTYPE, b'\x7fELF\x02' + bytes(13) + b'\xb7\0')])
            for digest in ('0'*64, checksum):
                with self.assertRaises(ValueError): ROOTFS.prepare(archive, digest, directory / 'output.tar.gz')
                self.assertFalse((directory / 'output.tar.gz').exists())

    # Rejects duplicate paths and all host traversal spellings.
    def test_invalid_paths_cannot_publish_a_root(self):
        for name in ('../escape', '/absolute', 'bin/../../escape', 'bin\\escape'):
            with self.subTest(name=name), self.assertRaises(ValueError): ROOTFS.normalized(name)

    # Converts image hardlink aliases into guest links without host hardlink entries.
    def test_image_aliases_do_not_require_host_hardlinks(self):
        with tempfile.TemporaryDirectory() as temporary:
            directory = Path(temporary)
            elf = b'\x7fELF\x01' + bytes(13) + b'\x03\0'
            archive, _ = self.archive(directory, [('bin/busybox', tarfile.REGTYPE, elf)])
            replacement = directory / 'linked.tar.gz'
            with tarfile.open(archive) as source, tarfile.open(replacement, 'w:gz') as target:
                for entry in source: target.addfile(entry, source.extractfile(entry))
                alias = tarfile.TarInfo('bin/alias')
                alias.type, alias.linkname = tarfile.LNKTYPE, 'bin/busybox'
                target.addfile(alias)
            output = directory / 'output.tar.gz'
            ROOTFS.prepare(replacement, hashlib.sha256(replacement.read_bytes()).hexdigest(), output)
            with tarfile.open(output) as package:
                self.assertFalse(any(entry.islnk() for entry in package))
                self.assertEqual(package.extractfile('data/bin/alias').read(), b'/bin/busybox')


if __name__ == '__main__':
    unittest.main()
