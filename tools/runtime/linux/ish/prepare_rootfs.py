"""Converts a verified i386 Alpine archive into iSH's portable fakefs format."""
import argparse
from contextlib import closing, ExitStack
import hashlib
import io
import json
import sqlite3
import stat
import struct
import tarfile
import tempfile
from pathlib import Path, PurePosixPath


# Rejects archive traversal before any paths become host filesystem paths.
def normalized(name):
    path = PurePosixPath(name)
    if path.is_absolute() or '..' in path.parts or '\\' in name or '\x00' in name:
        raise ValueError(f'Invalid rootfs member: {name}')
    return '/'.join(part for part in path.parts if part != '.')


# Stores Linux metadata in SQLite and symlink targets in ordinary host files.
def prepare(archive, digest, output):
    with archive.open('rb') as source:
        if hashlib.file_digest(source, 'sha256').hexdigest() != digest:
            raise ValueError('iSH rootfs checksum mismatch')
    if output.exists():
        raise ValueError('Rootfs output already exists; choose a new build output')
    output.parent.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(dir=output.parent) as temporary, ExitStack() as resources:
        temporary = Path(temporary)
        database = temporary / 'meta.db'
        connection = resources.enter_context(closing(sqlite3.connect(database)))
        connection.executescript('''
            create table meta (id integer unique default 0, db_inode integer);
            insert into meta (db_inode) values (0);
            create table stats (inode integer primary key, stat blob);
            create table paths (path blob primary key, inode integer references stats(inode));
            create index inode_to_path on paths (inode, path);
            pragma user_version=3;
        ''')
        names = set()
        verified = False
        with tarfile.open(archive) as source, tarfile.open(temporary / 'root.tar.gz', 'w:gz') as target:
            for entry in source:
                name = normalized(entry.name)
                if name in names:
                    raise ValueError(f'Duplicate rootfs path: {name}')
                names.add(name)
                if entry.size > 256 * 1024 * 1024 or len(names) > 200000:
                    raise ValueError('Rootfs exceeds import limits')
                if entry.isdir():
                    mode, payload = stat.S_IFDIR, None
                elif entry.issym():
                    mode, payload = stat.S_IFLNK, io.BytesIO(entry.linkname.encode())
                elif entry.isreg():
                    mode, payload = stat.S_IFREG, source.extractfile(entry)
                    if name == 'bin/busybox':
                        data = payload.read()
                        if data[:5] != b'\x7fELF\x01' or data[18:20] != b'\x03\x00':
                            raise ValueError('iSH requires an i386 ELF32 busybox')
                        verified, payload = True, io.BytesIO(data)
                elif entry.islnk():
                    link = normalized(entry.linkname)
                    inode = connection.execute('select inode from paths where path=?', (('/'+link).encode(),)).fetchone()
                    if inode is None:
                        raise ValueError('Hardlink must refer to an earlier rootfs entry')
                    # Image aliases use guest symlinks; app sandboxes need no host hardlink privilege.
                    alias = ('/'+link).encode()
                    metadata = struct.pack('<IIII', stat.S_IFLNK | 0o777, entry.uid, entry.gid, 0)
                    cursor = connection.execute('insert into stats(stat) values (?)', (metadata,))
                    connection.execute('insert into paths values (?, ?)', (('/'+name).encode(), cursor.lastrowid))
                    node = tarfile.TarInfo('data/'+name)
                    node.mode, node.size = 0o644, len(alias)
                    target.addfile(node, io.BytesIO(alias))
                    continue
                elif entry.ischr() or entry.isblk() or entry.isfifo():
                    mode = stat.S_IFCHR if entry.ischr() else stat.S_IFBLK if entry.isblk() else stat.S_IFIFO
                    payload = io.BytesIO()
                else:
                    raise ValueError(f'Unsupported rootfs member: {name}')
                metadata = struct.pack('<IIII', mode | entry.mode, entry.uid, entry.gid,
                    entry.devmajor * 256 + entry.devminor)
                cursor = connection.execute('insert into stats(stat) values (?)', (metadata,))
                connection.execute('insert into paths values (?, ?)', (('/'+name if name else '').encode(), cursor.lastrowid))
                node = tarfile.TarInfo('data/'+name if name else 'data')
                node.mode, node.mtime = 0o755 if entry.isdir() else 0o644, entry.mtime
                if entry.isdir(): node.type = tarfile.DIRTYPE
                else:
                    node.size = len(entry.linkname.encode()) if entry.issym() else entry.size if entry.isreg() else 0
                target.addfile(node, payload)
            for name in ('', '/proc', '/dev', '/dev/pts', '/mnt', '/mnt/host-root'):
                if name.lstrip('/') in names:
                    continue
                cursor = connection.execute('insert into stats(stat) values (?)', (struct.pack('<IIII', stat.S_IFDIR | 0o755, 0, 0, 0),))
                connection.execute('insert into paths values (?, ?)', (name.encode(), cursor.lastrowid))
                node = tarfile.TarInfo('data'+name)
                node.type, node.mode = tarfile.DIRTYPE, 0o755
                target.addfile(node)
            if not verified:
                raise ValueError('Rootfs has no verified i386 busybox')
            connection.commit()
            connection.close()
            target.add(database, arcname='meta.db')
        (temporary / 'root.tar.gz').rename(output)
    with output.open('rb') as source:
        output.with_suffix(output.suffix+'.sha256').write_text(hashlib.file_digest(source, 'sha256').hexdigest()+'\n')


# Requires explicit archive provenance and keeps generated roots outside maintained source.
def main():
    parser = argparse.ArgumentParser()
    parser.add_argument('--archive', type=Path, required=True)
    parser.add_argument('--sha256', required=True)
    parser.add_argument('--output', type=Path, required=True)
    options = parser.parse_args()
    prepare(options.archive, options.sha256, options.output)


if __name__ == '__main__':
    main()
