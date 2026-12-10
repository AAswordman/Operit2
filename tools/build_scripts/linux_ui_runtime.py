"""Build and package the native Linux desktop provider and its private runtime."""
from __future__ import annotations

import argparse
import json
import os
import platform
import re
import shutil
import shlex
import subprocess
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
PLUGINS = (
    "coreelements", "app", "videoconvertscale", "videorate", "videoparsersbad",
    "pipewire", "va", "nvcodec",
)
# The graphics stack belongs to the machine; these files must never replace its GPU driver.
SYSTEM_LIBRARIES = re.compile(r"^(?:ld-linux[^/]*|lib(?:c|m|dl|pthread|rt|resolv|util|anl)\.so(?:\..*)?|libnvidia-[^/]*|libcuda\.so(?:\..*)?)$")


def command(arguments: list[str | Path]) -> str:
    """Run a build-time tool and retain actionable failure diagnostics."""
    return subprocess.check_output([str(part) for part in arguments], text=True).strip()


def dependencies(path: Path) -> list[tuple[str, Path]]:
    """Resolve ELF dependencies from the build sysroot before creating a relocatable runtime."""
    result = []
    for line in command(["ldd", path]).splitlines():
        if "=> not found" in line:
            raise RuntimeError(f"Unresolved native desktop dependency in {path}: {line.strip()}")
        match = re.match(r"\s*(\S+)\s+=>\s+(/\S+)", line)
        if match:
            # Merged-/usr systems print the loader as /lib64/ld-linux... => /usr/lib64/...;
            # the first field is an absolute path there, not a soname, and appending it
            # would redirect the copy onto the system loader itself.
            if match[1].startswith("/"):
                continue
            result.append((match[1], Path(match[2])))
    return result


def copy_library(source: Path, destination: Path) -> None:
    """Copy actual library contents while preserving the ELF dependency's requested filename."""
    destination.parent.mkdir(parents=True, exist_ok=True)
    shutil.copy2(source, destination)


def bundle_runtime(binary: Path, destination: Path) -> None:
    """Ship an explicit media plugin set and its transitive libraries with the native provider."""
    destination.mkdir(parents=True, exist_ok=True)
    binaries = destination / "bin"
    libraries = destination / "lib"
    binaries.mkdir(exist_ok=True)
    copy_library(binary, binaries / "operit-linux-ui-provider")
    plugin_dir = Path(command(["pkg-config", "--variable=pluginsdir", "gstreamer-1.0"]))
    roots = [binary]
    included = []
    for name in PLUGINS:
        source = plugin_dir / f"libgst{name}.so"
        if not source.is_file():
            raise RuntimeError(f"Build environment is missing required GStreamer plugin: {source}")
        copy_library(source, libraries / "gstreamer-1.0" / source.name)
        roots.append(source)
        included.append({"name": name, "file": source.name})
    spa_root = Path(command(["pkg-config", "--variable=plugindir", "libspa-0.2"]))
    support = spa_root / "support" / "libspa-support.so"
    if not support.is_file():
        raise RuntimeError(f"Build environment is missing PipeWire SPA support: {support}")
    for source in (spa_root / "support").glob("*.so"):
        copy_library(source, libraries / "spa-0.2" / "support" / source.name)
        roots.append(source)
    visited: set[Path] = set()
    packaged: dict[str, Path] = {}
    while roots:
        source = roots.pop()
        resolved = source.resolve()
        if resolved in visited:
            continue
        visited.add(resolved)
        for soname, dependency in dependencies(source):
            if SYSTEM_LIBRARIES.fullmatch(soname):
                continue
            if soname in packaged and packaged[soname].read_bytes() != dependency.read_bytes():
                raise RuntimeError(f"Conflicting native runtime libraries: {soname}")
            copy_library(dependency, libraries / soname)
            packaged[soname] = dependency
            roots.append(dependency)
    manifest = {
        "architecture": platform.machine(),
        "gstreamer": command(["pkg-config", "--modversion", "gstreamer-1.0"]),
        "nlohmann_json": command(["pkg-config", "--modversion", "nlohmann_json"]),
        "plugins": included,
        "libraries": sorted(packaged),
    }
    (destination / "manifest.json").write_text(json.dumps(manifest, indent=2) + "\n", encoding="utf-8")
    json_flags = shlex.split(subprocess.check_output(["pkg-config", "--cflags-only-I", "nlohmann_json"],
        env={**os.environ, "PKG_CONFIG_ALLOW_SYSTEM_CFLAGS": "1"}, text=True))
    json_headers = {(Path(flag[2:]) / "nlohmann/json.hpp").resolve() for flag in json_flags
                    if flag.startswith("-I") and (Path(flag[2:]) / "nlohmann/json.hpp").is_file()}
    if not json_headers:
        # Vendors may ship a pkg-config file with a non-relocatable prefix (ROCm's
        # points at its CI build directory); scan standard include roots instead.
        candidates = [Path(root) / "nlohmann/json.hpp" for root in ("/usr/include", "/usr/local/include")]
        candidates += sorted(Path("/opt").glob("*/include/nlohmann/json.hpp"))
        json_headers = {header.resolve() for header in candidates if header.is_file()}
    if len(json_headers) != 1:
        raise RuntimeError("Could not identify the nlohmann/json header for its distributor license notice")
    json_header = json_headers.pop()
    collect_notices([file for file in visited if file != binary.resolve()] + [json_header], destination / "licenses")
    (destination / "THIRD_PARTY_NOTICES.txt").write_text(
        "This runtime uses GStreamer (LGPL-2.1-or-later), GLib/GTK/AT-SPI (LGPL), "
        "PipeWire (MIT), X.Org libraries (MIT) and nlohmann/json (MIT).\n"
        "The provider is dynamically linked. GPU drivers and the desktop portal are supplied by the OS.\n"
        "Upstream source: https://gitlab.freedesktop.org/gstreamer/gstreamer; "
        "https://gitlab.freedesktop.org/pipewire/pipewire; https://gitlab.gnome.org/GNOME; "
        "https://gitlab.freedesktop.org/xorg; https://github.com/nlohmann/json\n"
        "See manifest.json for the media version and bundled library names, and licenses/ for distributor notices.\n",
        encoding="utf-8",
    )


def collect_notices(files: list[Path], destination: Path) -> None:
    """Retain distributor license files for each copied library on Debian and RPM builders."""
    destination.mkdir(exist_ok=True)
    owners: set[str] = set()
    for file in files:
        if shutil.which("rpm"):
            owner = command(["rpm", "-qf", "--qf", "%{NAME}", file])
            if owner in owners:
                continue
            owners.add(owner)
            for name in command(["rpm", "-ql", owner]).splitlines():
                source = Path(name)
                if source.is_file() and source.is_relative_to("/usr/share/licenses"):
                    copy_library(source, destination / owner / source.name)
        elif shutil.which("dpkg-query"):
            try:
                listing = command(["dpkg-query", "-S", file])
            except subprocess.CalledProcessError:
                # Debian keeps pre-usr-merge paths in the dpkg database while ldd
                # reports the resolved /usr locations; retry with the alias stripped.
                aliased = Path("/") / file.relative_to("/usr") if file.is_relative_to("/usr") else file
                listing = command(["dpkg-query", "-S", aliased])
            owner = listing.split(": ", 1)[0].split(":", 1)[0]
            if owner in owners:
                continue
            owners.add(owner)
            copyright_file = Path("/usr/share/doc") / owner / "copyright"
            if copyright_file.is_file():
                copy_library(copyright_file, destination / owner / "copyright")


def build_runtime(destination: Path, architecture: str | None = None) -> Path:
    """Build natively for the package architecture, using a target container for cross packages."""
    actual = {"AMD64": "x86_64", "arm64": "aarch64"}.get(platform.machine(), platform.machine())
    if architecture is not None and architecture != actual:
        from build_cli_linux_debian12 import (
            build_image, image_exists, native_ui_image_tag, run_in_container,
            select_runtime,
        )
        runtime = select_runtime("auto")
        args = argparse.Namespace(base_image=None, apt_mirror=None, env=[])
        if not image_exists(runtime, native_ui_image_tag(architecture)):
            build_image(runtime, args, architecture)
        relative = destination.resolve().relative_to(ROOT)
        # The container builds in its own workspace, so the runtime is copied
        # back for the caller.
        run_in_container(runtime, args, ["python3", "/work/tools/build_scripts/linux_ui_runtime.py",
            "--architecture", architecture, "--destination", "/work/" + relative.as_posix()], architecture,
            export_paths=(relative.as_posix(),))
        return destination
    build = ROOT / "tools/release/work/linux-ui" / actual
    subprocess.run(["cmake", "-S", str(ROOT / "hosts/linux/native"), "-B", str(build), "-DCMAKE_BUILD_TYPE=Release"], check=True)
    subprocess.run(["cmake", "--build", str(build), "--parallel", str(min(os.cpu_count() or 1, 8))], check=True)
    bundle_runtime(build / "operit-linux-ui-provider", destination)
    return destination


def main() -> None:
    """Expose the same runtime packaging step to Flutter, CLI and native-container builds."""
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--destination", required=True, type=Path)
    parser.add_argument("--binary", type=Path)
    parser.add_argument("--architecture")
    args = parser.parse_args()
    if args.binary:
        bundle_runtime(args.binary, args.destination)
    else:
        build_runtime(args.destination, args.architecture)


if __name__ == "__main__":
    main()
