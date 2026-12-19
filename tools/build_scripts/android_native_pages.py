#!/usr/bin/env python3
"""Verify Android native build options, 64-bit ELF segments and APK ZIP alignment."""
from __future__ import annotations

import argparse
from pathlib import Path
import struct
import sys
from typing import BinaryIO
import zipfile

PAGE_SIZE = 16384
ABI_MACHINES = {"arm64-v8a": 183, "x86_64": 62}
BUILD_OPTIONS = {
    "liboperit_proot.so": (b"--operit-document-fs\0", "rebuild PRoot per tools/runtime/android/BUILDING.md"),
    "liboperit_flutter_bridge.so": (b"TEMP_STORE=1\0", "rebuild SQLite with file-backed temporary storage for VACUUM"),
}


def verify_build_options(source: BinaryIO, name: str) -> None:
    """Check NUL-terminated build options without buffering the entire bridge library."""
    marker, action = BUILD_OPTIONS[name]
    tail = b""
    while chunk := source.read(1024 * 1024):
        data = tail + chunk
        if marker in data:
            return
        tail = data[1 - len(marker):]
    raise ValueError(f"missing {marker[:-1].decode()}; {action}")


def verify_elf(source: BinaryIO, size: int, machine: int) -> None:
    """Read ELF headers without loading large native binaries into memory."""
    header = source.read(64)
    if len(header) != 64 or header[:7] != b"\x7fELF\x02\x01\x01":
        raise ValueError("expected a complete little-endian ELF64 header")
    elf_type, actual_machine, version = struct.unpack_from("<HHI", header, 16)
    if elf_type not in (2, 3) or actual_machine != machine or version != 1:
        raise ValueError(f"invalid ELF type, version or ABI (machine={actual_machine})")
    phoff = struct.unpack_from("<Q", header, 32)[0]
    ehsize, phsize, phnum = struct.unpack_from("<HHH", header, 52)
    if ehsize != 64 or phsize != 56 or not 0 < phnum < 0xFFFF:
        raise ValueError("invalid ELF program header table")
    if phoff < 64 or phoff + phsize * phnum > size:
        raise ValueError("ELF program header table is outside the file")
    source.seek(phoff)
    table = source.read(phsize * phnum)
    if len(table) != phsize * phnum:
        raise ValueError("truncated ELF program header table")
    load_count = 0
    for index in range(phnum):
        kind, _, offset, address, _, filesz, memsz, alignment = struct.unpack_from(
            "<IIQQQQQQ", table, index * phsize,
        )
        if kind != 1:
            continue
        load_count += 1
        if alignment < PAGE_SIZE or alignment & (alignment - 1):
            raise ValueError(f"LOAD[{index}] alignment is {alignment:#x}; requires >= 0x4000")
        if offset % alignment != address % alignment:
            raise ValueError(f"LOAD[{index}] file offset and virtual address are incongruent")
        if filesz > memsz or offset + filesz > size:
            raise ValueError(f"LOAD[{index}] has invalid file or memory bounds")
    if not load_count:
        raise ValueError("ELF has no LOAD segments")


def verify_apk(apk: Path) -> int:
    """Reject all incompatible 64-bit libraries and unaligned uncompressed ZIP entries."""
    errors = []
    count = 0
    with zipfile.ZipFile(apk) as archive, apk.open("rb") as raw:
        for entry in archive.infolist():
            parts = entry.filename.split("/")
            if len(parts) != 3 or parts[0] != "lib" or not parts[2].endswith(".so"):
                continue
            try:
                if parts[2] in BUILD_OPTIONS:
                    with archive.open(entry) as source:
                        verify_build_options(source, parts[2])
                if parts[1] not in ABI_MACHINES:
                    continue
                count += 1
                with archive.open(entry) as source:
                    verify_elf(source, entry.file_size, ABI_MACHINES[parts[1]])
                if entry.compress_type == zipfile.ZIP_STORED:
                    raw.seek(entry.header_offset)
                    header = raw.read(30)
                    if len(header) != 30 or header[:4] != b"PK\x03\x04":
                        raise ValueError("invalid ZIP local header")
                    name_size, extra_size = struct.unpack_from("<HH", header, 26)
                    data_offset = entry.header_offset + 30 + name_size + extra_size
                    if data_offset % PAGE_SIZE:
                        raise ValueError(f"uncompressed ZIP data offset {data_offset:#x} is not 16 KB aligned")
            except ValueError as error:
                errors.append(f"{entry.filename}: {error}")
    if errors:
        raise ValueError(f"{apk}: Android native library validation failed:\n" + "\n".join(errors))
    return count


def verify_directory(directory: Path) -> int:
    """Inspect merged JNI libraries, including all bundled native executables."""
    errors = []
    count = 0
    for library in sorted(directory.rglob("*.so")):
        abi = library.parent.name
        try:
            if library.name in BUILD_OPTIONS:
                with library.open("rb") as source:
                    verify_build_options(source, library.name)
            if abi not in ABI_MACHINES:
                continue
            count += 1
            with library.open("rb") as source:
                verify_elf(source, library.stat().st_size, ABI_MACHINES[abi])
        except ValueError as error:
            errors.append(f"{library}: {error}")
    if errors:
        raise ValueError("Android native library validation failed:\n" + "\n".join(errors))
    return count


def main() -> int:
    """Check APKs or Gradle merged JNI directories with no external tool dependencies."""
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("paths", nargs="+", type=Path)
    args = parser.parse_args()
    for path in args.paths:
        if path.is_dir():
            count = verify_directory(path)
        elif path.is_file():
            count = verify_apk(path)
        else:
            raise FileNotFoundError(path)
        print(f"Android 16 KB: verified {count} native libraries in {path}", flush=True)
    return 0


if __name__ == "__main__":
    try:
        raise SystemExit(main())
    except (OSError, ValueError, zipfile.BadZipFile) as error:
        print(f"error: {error}", file=sys.stderr)
        raise SystemExit(1)
