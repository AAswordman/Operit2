#!/usr/bin/env python3
"""Extract MSI cabinets and compare every payload member with its authored source.

Run explicitly with repository Python on Windows (uses its bundled msilib).
This reads the MSI database and cabinet streams without installing the product.
"""

import argparse
import ctypes
from ctypes import wintypes
import hashlib
import json
import msilib
from pathlib import Path
import subprocess
import xml.etree.ElementTree as ET


# Read MSI table records without executing any installation actions.
def rows(database, sql, fields):
    view = database.OpenView(sql)
    try:
        view.Execute(None)
        result = []
        while record := view.Fetch():
            result.append(tuple(record.GetString(i) for i in range(1, fields + 1)))
        return result
    finally:
        view.Close()


# Stop on native database errors instead of accepting a partial cabinet extraction.
def check(code):
    if code:
        raise RuntimeError(f"MSI API error {code}")


# Extract embedded cabinet streams through the read-only Windows Installer API.
def cabinets(package, names, destination):
    msi = ctypes.WinDLL("msi")
    msi.MsiOpenDatabaseW.argtypes = [wintypes.LPCWSTR, wintypes.LPCWSTR, ctypes.POINTER(wintypes.UINT)]
    msi.MsiDatabaseOpenViewW.argtypes = [wintypes.UINT, wintypes.LPCWSTR, ctypes.POINTER(wintypes.UINT)]
    msi.MsiViewFetch.argtypes = [wintypes.UINT, ctypes.POINTER(wintypes.UINT)]
    msi.MsiRecordReadStream.argtypes = [wintypes.UINT, wintypes.UINT, ctypes.c_void_p, ctypes.POINTER(wintypes.DWORD)]
    database = wintypes.UINT()
    check(msi.MsiOpenDatabaseW(str(package), None, ctypes.byref(database)))
    try:
        for (cabinet,) in names:
            if not cabinet.startswith("#"):
                raise RuntimeError(f"Expected embedded cabinet: {cabinet}")
            name = cabinet[1:]
            if Path(name).name != name or name in (".", ".."):
                raise RuntimeError(f"Invalid cabinet stream name: {name}")
            view, record = wintypes.UINT(), wintypes.UINT()
            check(msi.MsiDatabaseOpenViewW(database,
                "SELECT `Data` FROM `_Streams` WHERE `Name`='" + name.replace("'", "''") + "'",
                ctypes.byref(view)))
            try:
                check(msi.MsiViewExecute(view, 0))
                check(msi.MsiViewFetch(view, ctypes.byref(record)))
                try:
                    path = destination / name
                    with path.open("wb") as output:
                        buffer = ctypes.create_string_buffer(1024 * 1024)
                        while True:
                            size = wintypes.DWORD(len(buffer))
                            check(msi.MsiRecordReadStream(record, 1, buffer, ctypes.byref(size)))
                            if not size.value:
                                break
                            output.write(buffer.raw[:size.value])
                    result = subprocess.run(["expand.exe", str(path), "-F:*", str(destination)], capture_output=True)
                    if result.returncode:
                        raise RuntimeError(f"Cabinet extraction failed: {path}; {result.stderr!r}")
                finally:
                    msi.MsiCloseHandle(record)
            finally:
                msi.MsiCloseHandle(view)
    finally:
        msi.MsiCloseHandle(database)


# Hash full file contents using bounded memory.
def digest(path):
    with path.open("rb") as stream:
        return hashlib.file_digest(stream, "sha256").hexdigest()


# Verify the final distributed bytes, keeping both extracted files and a machine-readable report.
def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("package", type=Path)
    parser.add_argument("payload", type=Path)
    parser.add_argument("output", type=Path)
    args = parser.parse_args()
    package = args.package.resolve()
    args.output.mkdir(parents=True, exist_ok=False)
    source = {file.attrib["Id"]: Path(file.attrib["Source"]) for file in ET.parse(args.payload).iter()
              if file.tag == "{http://wixtoolset.org/schemas/v4/wxs}File"}
    database = msilib.OpenDatabase(str(package), msilib.MSIDBOPEN_READONLY)
    files = rows(database, "SELECT `File`, `FileSize`, `Version` FROM `File`", 3)
    if {row[0] for row in files} != set(source):
        raise AssertionError("MSI File table differs from the harvested payload")
    for identity, size, version in files:
        if source[identity].stat().st_size != int(size) or version == "AppExecutable":
            raise AssertionError(f"Unexpected payload size or companion override: {identity}")
    if rows(database, "SELECT `Value` FROM `Property` WHERE `Property`='REINSTALLMODE'", 1) != [("amus",)]:
        raise AssertionError("The MSI does not use the full-payload overwrite policy")
    cabinets(package, rows(database, "SELECT `Cabinet` FROM `Media`", 1), args.output)
    for identity, path in source.items():
        if digest(args.output / identity) != digest(path):
            raise AssertionError(f"Payload hash mismatch: {path}")
    report = {"file_count": len(files), "all_payload_sha256_match": True,
              "msi_sha256": digest(package), "msi_bytes": package.stat().st_size, "package": str(package)}
    text = json.dumps(report, indent=2)
    (args.output / "verification.json").write_text(text, encoding="utf-8")
    print(text)


if __name__ == "__main__":
    main()
