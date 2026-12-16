"""Download and verify the matching official Linux CLI without installing or starting it."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import platform
import re
import shutil
import tarfile
import tempfile
from urllib.parse import quote
from urllib.request import Request, urlopen


# Requires the server's actual supported architecture instead of guessing a release asset.
def release_asset(version, system, machine):
    if not re.fullmatch(r"[0-9]+\.[0-9]+\.[0-9]+(?:-[0-9A-Za-z.-]+)?", version):
        raise ValueError("Expected an exact Operit release version")
    if system != "Linux":
        raise ValueError("This downloader supports Linux servers")
    architectures = {"x86_64": "x86_64", "aarch64": "aarch64", "arm64": "aarch64"}
    if machine not in architectures:
        raise ValueError(f"Unsupported server architecture: {machine}")
    return f"operit2-cli-linux-{architectures[machine]}-{version}.tar.gz"


# Fetches authenticated HTTPS JSON from the official release origin.
def read_json(url):
    request = Request(url, headers={"User-Agent": "Operit-server-connect", "Accept": "application/json"})
    with urlopen(request, timeout=60) as response:
        return json.load(response)


# Selects an exact published artifact and refuses draft releases or duplicate names.
def select_asset(release, version, name):
    if release.get("draft") is not False or release.get("tag_name") != "v" + version:
        raise ValueError("Release does not match the requested published version")
    assets = [asset for asset in release["assets"] if asset["name"] == name]
    if len(assets) != 1:
        raise ValueError(f"Expected exactly one official release asset: {name}")
    url = assets[0]["browser_download_url"]
    expected = f"https://github.com/AAswordman/Operit2/releases/download/v{version}/{name}"
    if url != expected:
        raise ValueError("Release asset is outside the official versioned download location")
    return assets[0]


# Requires GitHub's recorded artifact digest and size for the official full installer.
def artifact_integrity(asset):
    if type(asset.get("size")) is not int or asset["size"] <= 0:
        raise ValueError("CLI release asset has an invalid size")
    digest = asset.get("digest")
    if not isinstance(digest, str) or not re.fullmatch(r"sha256:[0-9a-f]{64}", digest):
        raise ValueError("CLI release asset has no valid GitHub SHA-256 digest")
    return {"size": asset["size"], "sha256": digest[7:]}


# Streams the archive to disk and rejects truncation, excess bytes and digest mismatches.
def download_verified(url, destination, manifest):
    digest = hashlib.sha256()
    size = 0
    request = Request(url, headers={"User-Agent": "Operit-server-connect"})
    with urlopen(request, timeout=60) as response, destination.open("xb") as output:
        while True:
            chunk = response.read(1024 * 1024)
            if not chunk:
                break
            size += len(chunk)
            if size > manifest["size"]:
                raise ValueError("CLI archive exceeds the published size")
            digest.update(chunk)
            output.write(chunk)
    if size != manifest["size"] or digest.hexdigest() != manifest["sha256"]:
        raise ValueError("CLI archive size or SHA-256 verification failed")


# Extracts only the regular CLI executable and never follows archive paths or links.
def extract_executable(archive, destination):
    with tarfile.open(archive, "r:gz") as package:
        binaries = [member for member in package.getmembers() if member.name in ("operit2", "./operit2")]
        if len(binaries) != 1 or not binaries[0].isfile():
            raise ValueError("CLI archive must contain one regular operit2 executable")
        with package.extractfile(binaries[0]) as source, destination.open("xb") as output:
            shutil.copyfileobj(source, output)
        destination.chmod(0o755)


# Publishes a verified binary at an explicitly new path, leaving existing installations untouched.
def download_cli(version, output):
    name = release_asset(version, platform.system(), platform.machine())
    release = read_json("https://api.github.com/repos/AAswordman/Operit2/releases/tags/" + quote("v" + version, safe=""))
    asset = select_asset(release, version, name)
    manifest = artifact_integrity(asset)
    output = output.expanduser().absolute()
    output.parent.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(prefix=".operit-download-", dir=output.parent) as temporary:
        archive = Path(temporary) / name
        executable = Path(temporary) / "operit2"
        download_verified(asset["browser_download_url"], archive, manifest)
        extract_executable(archive, executable)
        # A hard link atomically creates a new destination and refuses existing files, including symlinks.
        os.link(executable, output)
    return {"version": version, "assetName": name, "sha256": manifest["sha256"], "executable": str(output)}


# Exposes the exact version and a new binary destination to the installation Skill.
def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--version", required=True)
    parser.add_argument("--output", required=True, type=Path)
    args = parser.parse_args()
    print(json.dumps(download_cli(args.version, args.output)))


if __name__ == "__main__":
    main()
