"""Build and package the native Linux desktop and video codec runtimes."""
from __future__ import annotations

import argparse
import json
import os
import platform
import re
import shutil
import subprocess
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
PLUGINS = (
    "coreelements", "app", "videoconvertscale", "videorate", "videoparsersbad",
    "pipewire", "va", "nvcodec",
)
# The graphics stack belongs to the machine; these files must never replace its GPU driver.
SYSTEM_LIBRARIES = re.compile(r"^(?:ld-linux[^/]*|lib(?:c|m|dl|pthread|rt|resolv|util|anl)\.so(?:\..*)?|libnvidia-[^/]*|libcuda\.so(?:\..*)?)$")

# libfvp links with old-style DT_RPATH, which participates in every library
# resolution of the process, so a bundled webp family hijacks the soname match
# for the host libavif: the mdk-sdk copies predate SharpYuvConvertWithOptions,
# which libavif >= 1.0 requires, and the app aborts at startup on libwebp >= 1.4
# hosts. These sonames are stable on every distro able to run the binary, so the
# whole family resolves from the host instead of being bundled.
WEBP_FAMILY = re.compile(r"lib(?:webp|webpmux|webpdemux|sharpyuv)\.so(?:\.\d+)*")


def command(arguments: list[str | Path]) -> str:
    """Run a build-time tool and retain actionable failure diagnostics."""
    return subprocess.check_output([str(part) for part in arguments], text=True).strip()


def dependencies(path: Path) -> list[tuple[str, Path]]:
    """Resolve ELF dependencies from the build sysroot before creating a relocatable runtime."""
    result = []
    for line in command(["ldd", path]).splitlines():
        if "=> not found" in line:
            raise RuntimeError(f"Unresolved native desktop dependency in {path}: {line.strip()}")
        match = re.match(r"\s*([^/\s]+)\s+=>\s+(/\S+)", line)
        if match and not SYSTEM_LIBRARIES.fullmatch(match[1]):
            result.append((match[1], Path(match[2])))
    return result


def copy_library(source: Path, destination: Path) -> None:
    """Copy actual library contents while preserving the ELF dependency's requested filename."""
    destination.parent.mkdir(parents=True, exist_ok=True)
    shutil.copy2(source, destination)


def bundle_video_codec_runtime(plugin: Path, destination: Path) -> None:
    """Package the linked FFmpeg and VA-API libraries with their transitive dependencies."""
    linked = dependencies(plugin)
    codec_libraries: dict[str, tuple[str, Path]] = {}
    for soname, source in linked:
        match = re.fullmatch(r"lib(avcodec|avutil|va)\.so(?:\.\d+)*", soname)
        if match:
            codec_libraries[match[1]] = (soname, source)
    if set(codec_libraries) != {"avcodec", "avutil", "va"}:
        raise RuntimeError(f"Incomplete video codec dependencies in {plugin}: {sorted(codec_libraries)}")

    packaged: dict[str, Path] = {}
    for soname, source in codec_libraries.values():
        for name, dependency in [(soname, source), *dependencies(source)]:
            if WEBP_FAMILY.fullmatch(name):
                # Never bundle: an old-style RPATH would make these shadow the
                # host resolver for libavif (see WEBP_FAMILY note above).
                continue
            if name in packaged and packaged[name].resolve() != dependency.resolve():
                raise RuntimeError(f"Conflicting video codec runtime libraries: {name}")
            packaged[name] = dependency
    for name, source in packaged.items():
        copy_library(source, destination / name)

    collect_notices([source.resolve() for source in packaged.values()], destination / "licenses")
    resolved = dict(dependencies(plugin))
    for soname, _ in codec_libraries.values():
        if resolved[soname].resolve() != (destination / soname).resolve():
            raise RuntimeError(f"Video codec dependency {soname} did not resolve inside {destination}")


def bundle_runtime(binary: Path, destination: Path) -> None:
    """Ship an explicit media plugin set and its transitive libraries with the native provider."""
    libraries = destination / "lib"
    copy_library(binary, destination / "bin/operit-linux-ui-provider")
    json_header, json_version = binary.with_suffix(".json-dependency").read_text(encoding="utf-8").splitlines()
    plugin_dir = Path(command(["pkg-config", "--variable=pluginsdir", "gstreamer-1.0"]))
    spa_root = Path(command(["pkg-config", "--variable=plugindir", "libspa-0.2"]))
    support = spa_root / "support/libspa-support.so"
    if not support.is_file():
        raise RuntimeError(f"Build environment is missing PipeWire SPA support: {support}")
    roots = [binary]
    for directory, sources in [("gstreamer-1.0", [plugin_dir / f"libgst{name}.so" for name in PLUGINS]),
                               ("spa-0.2/support", (spa_root / "support").glob("*.so"))]:
        for source in sources:
            if not source.is_file():
                raise RuntimeError(f"Build environment is missing required media plugin: {source}")
            copy_library(source, libraries / directory / source.name)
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
            if soname in packaged and packaged[soname].read_bytes() != dependency.read_bytes():
                raise RuntimeError(f"Conflicting native runtime libraries: {soname}")
            copy_library(dependency, libraries / soname)
            packaged[soname] = dependency
            roots.append(dependency)
    manifest = {
        "architecture": platform.machine(),
        "gstreamer": command(["pkg-config", "--modversion", "gstreamer-1.0"]),
        "nlohmann_json": json_version,
        "plugins": [{"name": name, "file": f"libgst{name}.so"} for name in PLUGINS],
        "libraries": sorted(packaged),
    }
    (destination / "manifest.json").write_text(json.dumps(manifest, indent=2) + "\n", encoding="utf-8")
    collect_notices([file for file in visited if file != binary.resolve()] + [Path(json_header)], destination / "licenses")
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
            notices = [Path(name) for name in command(["rpm", "-ql", owner]).splitlines()
                       if Path(name).is_relative_to("/usr/share/licenses")]
        elif shutil.which("dpkg-query"):
            try:
                listing = command(["dpkg-query", "-S", file])
            except subprocess.CalledProcessError:
                # Debian's package database may retain pre-usr-merge paths.
                aliased = Path("/") / file.relative_to("/usr") if file.is_relative_to("/usr") else file
                listing = command(["dpkg-query", "-S", aliased])
            owner = listing.split(": ", 1)[0].split(":", 1)[0]
            notices = [Path("/usr/share/doc") / owner / "copyright"]
        else:
            raise RuntimeError("Linux runtime license collection requires rpm or dpkg-query")
        if owner not in owners:
            for notice in notices:
                if notice.is_file():
                    copy_library(notice, destination / owner / notice.name)
            owners.add(owner)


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
    source = parser.add_mutually_exclusive_group()
    source.add_argument("--binary", type=Path)
    source.add_argument("--video-codec-plugin", type=Path)
    parser.add_argument("--architecture")
    args = parser.parse_args()
    if args.video_codec_plugin:
        bundle_video_codec_runtime(args.video_codec_plugin, args.destination)
    elif args.binary:
        bundle_runtime(args.binary, args.destination)
    else:
        build_runtime(args.destination, args.architecture)


if __name__ == "__main__":
    main()
