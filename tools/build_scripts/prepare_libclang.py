"""Installs a libclang for bindgen into .ci-tools/libclang and prints its directory.

The desktop hosts build BoringSSL through ``boring-sys`` (the ``tls-profiles`` feature of
``operit-host-native-http``), whose build script runs bindgen; bindgen loads libclang at
build time. Windows has no system libclang, so this keeps one beside the other managed
toolchains under ``.ci-tools``: the ``libclang`` wheel on PyPI ships ``libclang.dll``
(Windows), ``libclang.so`` (Linux) and ``libclang.dylib`` (macOS). Point
``OPERIT_LIBCLANG_DIR`` (the Flutter bridge builds pass it to cargo as ``LIBCLANG_PATH``)
or ``LIBCLANG_PATH`` itself at the directory this prints. BoringSSL also needs CMake and,
on x86_64, NASM on ``PATH``.

Run from the repository root with the project interpreter::

    .venv/Scripts/python.exe tools/build_scripts/prepare_libclang.py      (Windows)
    .venv/bin/python tools/build_scripts/prepare_libclang.py              (Linux, macOS)
"""

from __future__ import annotations

import argparse
import subprocess
import sys
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parents[2]
DEFAULT_HOME = REPO_ROOT / ".ci-tools" / "libclang"
PACKAGE = "libclang"


def parse_args() -> argparse.Namespace:
    parser = argparse.ArgumentParser(description=__doc__.split("\n", 1)[0])
    parser.add_argument("--home", type=Path, default=DEFAULT_HOME, help="venv that holds the libclang wheel")
    parser.add_argument("--check", action="store_true", help="only print the directory; never install")
    return parser.parse_args()


def native_directory(home: Path) -> Path | None:
    site_packages = next(iter(home.glob("Lib/site-packages" if sys.platform == "win32" else "lib/python*/site-packages")), None)
    if site_packages is None:
        return None
    native = site_packages / "clang" / "native"
    suffix = {"win32": "libclang.dll", "darwin": "libclang.dylib"}.get(sys.platform, "libclang.so")
    return native if (native / suffix).is_file() else None


def main() -> int:
    args = parse_args()
    home: Path = args.home
    native = native_directory(home)
    if native is None and not args.check:
        if not (home / "pyvenv.cfg").is_file():
            subprocess.run([sys.executable, "-m", "venv", str(home)], check=True)
        interpreter = home / ("Scripts/python.exe" if sys.platform == "win32" else "bin/python")
        subprocess.run([str(interpreter), "-m", "pip", "install", "--disable-pip-version-check", PACKAGE], check=True)
        native = native_directory(home)
    if native is None:
        print("libclang was not installed", file=sys.stderr)
        return 1
    print(native)
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
