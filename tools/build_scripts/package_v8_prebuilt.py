"""Package a verified V8 cache and notices for an immutable dependency release."""
import argparse
import hashlib
import json
from pathlib import Path
import tarfile

from v8_prebuilt import ARTIFACTS, configuration_key


def package(directory, notices, destination):
    """Reject incomplete caches and emit the archive plus its pinned index entry."""
    manifest = json.loads((directory / "manifest.json").read_text(encoding="utf-8"))
    configuration = manifest["configuration"]
    if configuration["gn"]["target_os"] != "android":
        raise RuntimeError("This packager currently verifies Android V8 bundles")
    from prepare_android_v8 import cache_valid
    if not cache_valid(directory, configuration):
        raise RuntimeError("V8 cache failed configuration and content verification")
    with (directory / "librusty_v8.a").open("rb") as source:
        if source.read(8) != b"!<arch>\n":
            raise RuntimeError("V8 must be a self-contained static archive, not a thin archive")
    licenses = sorted(path for path in notices.rglob("*") if path.is_file())
    if not licenses:
        raise RuntimeError("Third-party license notices are required")
    key = configuration_key(configuration)
    name = f"rusty-v8-{configuration['version']}-{configuration['target']}-{key[:16]}.tar.gz"
    destination.mkdir(parents=True, exist_ok=True)
    archive = destination / name
    with tarfile.open(archive, "w:gz", compresslevel=6) as bundle:
        for artifact in ARTIFACTS:
            bundle.add(directory / artifact, arcname=artifact, recursive=False)
        for license_file in licenses:
            bundle.add(license_file, arcname="licenses/" + license_file.relative_to(notices).as_posix(), recursive=False)
    with archive.open("rb") as stream:
        checksum = hashlib.file_digest(stream, "sha256").hexdigest()
    tag = f"rusty-v8-{configuration['version']}-android-r{configuration['recipe']}"
    entry = {
        "configuration": configuration,
        "url": f"https://github.com/AAswordman/OperitNativePrebuilts/releases/download/{tag}/{name}",
        "sha256": checksum,
        "size": archive.stat().st_size,
    }
    (destination / (name + ".json")).write_text(json.dumps({key: entry}, indent=2) + "\n", encoding="utf-8")
    (destination / "SHA256SUMS.txt").write_text(f"{checksum}  {name}\n", encoding="utf-8")
    print(json.dumps({"archive": str(archive), "tag": tag, "sha256": checksum, "size": entry["size"]}), flush=True)


def main():
    """Read the verified cache, notice directory and local distribution destination."""
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--cache", type=Path, required=True)
    parser.add_argument("--notices", type=Path, required=True)
    parser.add_argument("--output", type=Path, required=True)
    args = parser.parse_args()
    package(args.cache, args.notices, args.output)


if __name__ == "__main__":
    main()
