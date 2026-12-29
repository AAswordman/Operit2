"""Package and verify the Jiwen source bundle using the Python standard library."""
from argparse import ArgumentParser
from hashlib import sha1
import json
from pathlib import Path
from zipfile import ZIP_DEFLATED, ZipFile, ZipInfo


ROOT = Path(__file__).resolve().parent
UPSTREAM_BLOBS = {
    "vendor/jiwen.js": "56fa6dc8cd5d922d6146027f8349fb7badf9f73f",
    "vendor/LICENSE": "8cd1608bb196a97d3985f34e8d18f5fce3440522",
}


def pack(target=ROOT / "dist" / "moss_jiwen.toolpkg"):
    files = {
        name: (ROOT / name).read_bytes().replace(b"\r\n", b"\n")
        for name in ("manifest.json", "main.js", "tools.js", "README.md", *UPSTREAM_BLOBS)
    }
    for name, expected in UPSTREAM_BLOBS.items():
        source = files[name]
        actual = sha1(f"blob {len(source)}\0".encode() + source).hexdigest()
        if actual != expected:
            raise ValueError(f"Unexpected upstream source revision in {name}")
    manifest = json.loads(files["manifest.json"])
    section = files["tools.js"].split(b"/* METADATA", 1)[1].split(b"*/", 1)[0]
    metadata = json.loads(section)
    if manifest["subpackages"] != [{"id": metadata["name"], "entry": "tools.js"}]:
        raise ValueError("ToolPkg subpackage identity mismatch")
    if [item["name"] for item in metadata["tools"]] != ["reunion"]:
        raise ValueError("Unexpected Jiwen tool declaration")
    if manifest["moss_inputs"] != ["user_times"] or manifest["api_version"] != metadata["api_version"]:
        raise ValueError("Jiwen requires the timestamp-only SDK contract")
    target.parent.mkdir(parents=True, exist_ok=True)
    with ZipFile(target, "w") as archive:
        for name, source in files.items():
            archive.writestr(ZipInfo(name), source, compress_type=ZIP_DEFLATED)
    with ZipFile(target) as archive:
        if archive.testzip() or any(archive.read(k) != v for k, v in files.items()):
            raise ValueError("Archive verification failed")
    print(f"Verified {len(files)} entries in {target}")


if __name__ == "__main__":
    parser = ArgumentParser()
    parser.add_argument("--output", type=Path, default=ROOT / "dist" / "moss_jiwen.toolpkg")
    pack(parser.parse_args().output)
