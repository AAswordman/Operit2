"""Installs the toolchain pieces BoringSSL needs under .ci-tools.

The desktop hosts build BoringSSL through ``boring-sys`` (the ``tls-profiles`` feature of
``operit-host-native-http``). Its build script runs bindgen, which loads libclang at build
time, and BoringSSL's assembly needs NASM on x86_64. Linux and macOS distributions ship both
(``nasm``, ``libclang-dev``); Windows ships neither, so this keeps them beside the other
managed toolchains under ``.ci-tools``:

- ``.ci-tools/libclang``: a venv holding the PyPI ``libclang`` wheel (libclang.dll, .so or
  .dylib under ``Lib/site-packages/clang/native``)
- ``.ci-tools/nasm``: NASM 2.16.03 (Windows only), pinned by SHA-256

On Windows, ``tools/build_scripts/cargo_build.py`` (which every cargo build goes through)
puts ``.ci-tools/nasm`` on ``PATH`` and sets ``LIBCLANG_PATH`` to that libclang directory
for the manifests that build desktop targets, so nothing else needs configuring. Run from the
repository root with the project interpreter::

    .venv/Scripts/python.exe tools/build_scripts/prepare_tls_toolchain.py     (Windows)
    .venv/bin/python tools/build_scripts/prepare_tls_toolchain.py             (Linux, macOS)
"""

from __future__ import annotations

import argparse
import hashlib
import io
from pathlib import Path
import subprocess
import sys
import urllib.request
import zipfile

REPO_ROOT = Path(__file__).resolve().parents[2]
TOOLS_HOME = REPO_ROOT / ".ci-tools"
LIBCLANG_HOME = TOOLS_HOME / "libclang"
LIBCLANG_PACKAGE = "libclang"
NASM_HOME = TOOLS_HOME / "nasm"
NASM_VERSION = "2.16.03"
NASM_ARCHIVE = f"nasm-{NASM_VERSION}-win64.zip"
NASM_URL = f"https://www.nasm.us/pub/nasm/releasebuilds/{NASM_VERSION}/win64/{NASM_ARCHIVE}"
NASM_SHA256 = "3ee4782247bcb874378d02f7eab4e294a84d3d15f3f6ee2de2f47a46aa7226e6"
NASM_FILES = ("nasm.exe", "ndisasm.exe", "LICENSE")


def parse_args() -> argparse.Namespace:
    parser = argparse.ArgumentParser(description=__doc__.split("\n", 1)[0])
    parser.add_argument("--check", action="store_true", help="only report what is installed; never install")
    return parser.parse_args()


def libclang_directory() -> Path | None:
    site_packages = next(iter(LIBCLANG_HOME.glob("Lib/site-packages" if sys.platform == "win32" else "lib/python*/site-packages")), None)
    if site_packages is None:
        return None
    native = site_packages / "clang" / "native"
    suffix = {"win32": "libclang.dll", "darwin": "libclang.dylib"}.get(sys.platform, "libclang.so")
    return native if (native / suffix).is_file() else None


def install_libclang() -> Path:
    if not (LIBCLANG_HOME / "pyvenv.cfg").is_file():
        subprocess.run([sys.executable, "-m", "venv", str(LIBCLANG_HOME)], check=True)
    interpreter = LIBCLANG_HOME / ("Scripts/python.exe" if sys.platform == "win32" else "bin/python")
    subprocess.run([str(interpreter), "-m", "pip", "install", "--disable-pip-version-check", LIBCLANG_PACKAGE], check=True)
    directory = libclang_directory()
    assert directory is not None, "libclang wheel installed but its native library is missing"
    return directory


def install_nasm() -> None:
    with urllib.request.urlopen(NASM_URL, timeout=120) as response:
        archive = response.read()
    digest = hashlib.sha256(archive).hexdigest()
    if digest != NASM_SHA256:
        raise SystemExit(f"{NASM_ARCHIVE} sha256 {digest} does not match the pinned {NASM_SHA256}")
    NASM_HOME.mkdir(parents=True, exist_ok=True)
    prefix = f"nasm-{NASM_VERSION}/"
    with zipfile.ZipFile(io.BytesIO(archive)) as bundle:
        for name in NASM_FILES:
            (NASM_HOME / name).write_bytes(bundle.read(prefix + name))


def main() -> int:
    args = parse_args()
    windows = sys.platform == "win32"
    nasm = NASM_HOME / "nasm.exe"
    if windows and not nasm.is_file():
        if args.check:
            print(f"NASM missing: {nasm}", file=sys.stderr)
            return 1
        install_nasm()
    libclang = libclang_directory()
    if libclang is None:
        if args.check:
            print(f"libclang missing under {LIBCLANG_HOME}", file=sys.stderr)
            return 1
        libclang = install_libclang()
    print(f"NASM: {NASM_HOME}" if windows else "NASM: from the distribution")
    print(f"libclang: {libclang}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
