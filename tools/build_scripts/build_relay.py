#!/usr/bin/env python3
"""Build and package the standalone relay with the shared release version."""
from __future__ import annotations

import argparse
import json
from pathlib import Path
import shutil
import subprocess
import sys
import time
import tomllib

from cargo_build import cargo_build_environment
from common import DIST_DIR, REPO_ROOT, compress_tar_gz, compress_zip, host_arch, host_platform
from release_artifacts import file_sha256, release_asset_name, release_version


def main() -> int:
    """Build one native relay target and stage a credential-free deployment archive."""
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--target', help='Explicit Rust target triple for this host')
    parser.add_argument('--target-dir', type=Path,
                        default=REPO_ROOT / 'tools/release/work/relay-target')
    args = parser.parse_args()
    platform, arch = host_platform(), host_arch()
    if platform not in ('windows', 'linux') or arch != 'x86_64':
        raise ValueError('This packaging entry point currently supports Windows and Linux x86_64')
    target = args.target or {'windows': 'x86_64-pc-windows-msvc',
                             'linux': 'x86_64-unknown-linux-musl'}[platform]
    allowed = {'windows': ('x86_64-pc-windows-msvc',),
               'linux': ('x86_64-unknown-linux-musl',)}
    if target not in allowed[platform]:
        raise ValueError(f'Unsupported relay release target for {platform}: {target}')
    version = release_version()
    relay_root = REPO_ROOT / 'tools/apps/external/relay'
    target_dir = args.target_dir.resolve()
    command = ['cargo', 'build', '--release', '--locked', '--manifest-path',
               str(relay_root / 'Cargo.toml'), '--target', target, '--target-dir', str(target_dir)]
    env = cargo_build_environment(command, cwd=REPO_ROOT)
    if target.endswith('-musl'):
        env['CARGO_ENCODED_RUSTFLAGS'] += '\x1f-C\x1flinker=rust-lld'
    print('+ ' + ' '.join(command), flush=True)
    subprocess.run(command, cwd=REPO_ROOT, env=env, check=True)
    binary_name = 'operit-relay.exe' if platform == 'windows' else 'operit-relay'
    binary = target_dir / target / 'release' / binary_name
    package = REPO_ROOT / 'tools/release/work' / f'relay-{platform}-{arch}-{version}'
    package.mkdir(parents=True, exist_ok=False)
    shutil.copy2(binary, package / binary_name)
    shutil.copy2(REPO_ROOT / 'LICENSE', package / 'LICENSE')
    shutil.copy2(relay_root / 'README.md', package / 'README.md')
    files = ['start.ps1'] if platform == 'windows' else ['install.sh', 'operit-relay.service']
    for filename in files:
        destination = package / filename
        destination.write_bytes((relay_root / filename).read_bytes().replace(b'\r\n', b'\n'))
        if filename.endswith('.sh'):
            destination.chmod(0o755)
    quickstart = ('.\\start.ps1 -Binary .\\operit-relay.exe' if platform == 'windows'
                  else 'sudo sh ./install.sh ./operit-relay')
    platform_note = ('The Linux binary is statically linked with musl and does not require glibc.\n'
                     if platform == 'linux' else 'Keep the PowerShell terminal open while using the relay.\n')
    (package / 'START-HERE.txt').write_text(
        f'Operit2 standalone relay {version}\nTarget: {target}\nProtocol: v3\n\n'
        f'Extract this archive, then run from the extracted directory:\n{quickstart}\n\n'
        'Allow inbound TCP and UDP port 37197. The launcher/installer generates a private\n'
        'server access token on first use. Set up WSS and configure one trusted device.\n'
        'Other devices enroll by scanning its Operit pairing code. See README.md.\n'
        + platform_note,
        encoding='utf-8')
    revision = subprocess.check_output(['git', 'rev-parse', 'HEAD'], cwd=REPO_ROOT, text=True).strip()
    with (relay_root / 'Cargo.toml').open('rb') as source:
        crate_version = tomllib.load(source)['package']['version']
    manifest = {'version': version, 'crateVersion': crate_version, 'protocolVersion': 3,
                'target': target, 'sourceRevision': revision,
                'builtAt': time.strftime('%Y-%m-%dT%H:%M:%S%z'),
                'binary': {'name': binary_name, 'size': binary.stat().st_size,
                           'sha256': file_sha256(binary)}}
    (package / 'build-manifest.json').write_text(json.dumps(manifest, indent=2) + '\n', encoding='utf-8')
    extension = 'zip' if platform == 'windows' else 'tar.gz'
    archive = DIST_DIR / release_asset_name('relay', platform, arch, extension)
    if archive.exists():
        raise FileExistsError(f'Relay release package already exists: {archive}')
    (compress_zip if platform == 'windows' else compress_tar_gz)(package, archive)
    manifest['archive'] = {'name': archive.name, 'size': archive.stat().st_size,
                           'sha256': file_sha256(archive)}
    (package.parent / f'{package.name}-manifest.json').write_text(
        json.dumps(manifest, indent=2) + '\n', encoding='utf-8')
    print(archive, flush=True)
    return 0


if __name__ == '__main__':
    try:
        raise SystemExit(main())
    except (OSError, ValueError, subprocess.CalledProcessError) as error:
        print(f'error: {error}', file=sys.stderr)
        raise SystemExit(1)
