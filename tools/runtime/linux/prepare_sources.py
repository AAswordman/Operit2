"""Fetches checksum-pinned iSH and SQLite sources for the shared native runtime."""
import argparse
import hashlib
import json
import shutil
import tarfile
import tempfile
import urllib.request
import zipfile
from pathlib import Path

REPO = Path(__file__).resolve().parents[3]
RUNTIME = REPO / 'hosts/common/operit-linux-runtime'


# Downloads one immutable dependency and rejects content that differs from its lock record.
def download(url: str, path: Path, checksum: str) -> None:
    request = urllib.request.Request(url, headers={'User-Agent': 'OperitRuntimeBuild'})
    with urllib.request.urlopen(request, timeout=90) as source, path.open('wb') as output:
        shutil.copyfileobj(source, output)
    if hashlib.sha256(path.read_bytes()).hexdigest() != checksum:
        raise ValueError(f'Runtime dependency checksum mismatch: {path.name}')


# Installs only pinned dependency sources into build-owned directories.
def main() -> None:
    parser = argparse.ArgumentParser()
    parser.add_argument('--cache', type=Path, default=REPO / '.ci-tools/linux-runtime')
    parser.add_argument('--only', choices=('ish', 'sqlite'))
    args = parser.parse_args()
    args.cache.mkdir(parents=True, exist_ok=True)
    lock = json.loads((RUNTIME / 'sources.lock.json').read_text())
    for name, record in lock.items():
        if args.only and name != args.only:
            continue
        checksum = record.get('archiveSha256', record.get('sha256'))
        archive = args.cache / (name + ('.tar.gz' if name == 'ish' else '.zip'))
        if not archive.exists() or hashlib.sha256(archive.read_bytes()).hexdigest() != checksum:
            url = f"https://codeload.github.com/ish-app/ish/tar.gz/{record['commit']}" if name == 'ish' else record['url']
            download(url, archive, checksum)
        destination = RUNTIME / ('backends/ish/upstream' if name == 'ish' else 'third_party/sqlite')
        if destination.exists():
            raise ValueError(f'Refusing to replace an existing dependency checkout: {destination}')
        destination.parent.mkdir(parents=True, exist_ok=True)
        with tempfile.TemporaryDirectory(dir=destination.parent) as temporary:
            staged = Path(temporary) / 'source'
            staged.mkdir()
            if name == 'ish':
                with tarfile.open(archive) as package:
                    prefix = package.getmembers()[0].name.split('/')[0] + '/'
                    for entry in package.getmembers():
                        if entry.name + '/' == prefix: continue
                        if not entry.name.startswith(prefix): raise ValueError('Invalid iSH archive root')
                        entry.name = entry.name[len(prefix):]
                        package.extract(entry, staged, filter='data')
            else:
                with zipfile.ZipFile(archive) as package:
                    for filename in ('sqlite3.c', 'sqlite3.h', 'sqlite3ext.h'):
                        members = [entry for entry in package.namelist() if entry.endswith('/' + filename)]
                        if len(members) != 1: raise ValueError('Invalid SQLite archive')
                        (staged / filename).write_bytes(package.read(members[0]))
            staged.rename(destination)
        print(f'Prepared pinned {name} sources: {destination}')


if __name__ == '__main__': main()
