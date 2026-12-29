"""Build and verify the source-only MOSS reading room ToolPkg."""
from argparse import ArgumentParser
import json
from pathlib import Path
from zipfile import ZIP_DEFLATED, ZipFile, ZipInfo

ROOT = Path(__file__).resolve().parent


def pack(target: Path):
    sources = ("manifest.json", "main.js", "tools.js", "store.js", "reading.js",
               "workshop.js", "README.md")
    files = {name: (ROOT / name).read_bytes().replace(b"\r\n", b"\n") for name in sources}
    manifest = json.loads(files["manifest.json"])
    metadata = json.loads(files["tools.js"].split(b"/* METADATA", 1)[1].split(b"*/", 1)[0])
    if (manifest["toolpkg_id"] != "com.operit.moss_margins" or manifest["moss_inputs"] != []
            or manifest["api_version"] != metadata["api_version"]
            or manifest["subpackages"] != [{"id": metadata["name"], "entry": "tools.js"}]
            or [t["name"] for t in metadata["tools"]] != ["reading", "echo", "workshop"]):
        raise ValueError("Unexpected reading room package contract")
    target.parent.mkdir(parents=True, exist_ok=True)
    with ZipFile(target, "w") as archive:
        for name, source in files.items():
            archive.writestr(ZipInfo(name), source, compress_type=ZIP_DEFLATED)
    with ZipFile(target) as archive:
        if archive.testzip() or {key: archive.read(key) for key in archive.namelist()} != files:
            raise ValueError("Archive verification failed")
    print(f"Verified {len(files)} entries in {target}")


if __name__ == "__main__":
    parser = ArgumentParser()
    parser.add_argument("--output", type=Path, default=ROOT / "dist" / "moss_margins.toolpkg")
    pack(parser.parse_args().output)
