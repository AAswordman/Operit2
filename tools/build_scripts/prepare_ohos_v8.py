#!/usr/bin/env python3
"""Build the OHOS Host's pinned V8 engine and C ABI in an external cache."""
from __future__ import annotations

import argparse
import hashlib
import io
import json
import os
from pathlib import Path
import re
import shutil
import subprocess
import sys
import urllib.request
import zipfile

from prepare_ohos_v8_source import V8_REVISION, cache_root, prepare_source
from v8_prebuilt import install_prebuilt


BUILD_REVISION = "9845c7429e3ec4d7af568c01ea2a93c92e2b8984"
ARKWEB_REVISION = "36dd376d4266ef503652f06b2f22da8c9e70e1cd"
REPO_ROOT = Path(__file__).resolve().parents[2]
BRIDGE = REPO_ROOT / "hosts/ohos/javascript/src/bridge.cc"
TARGETS = {"arm64": "aarch64-linux-ohos", "x64": "x86_64-linux-ohos"}
ARCHIVES = ("liboperit_ohos_javascript.a", "libv8_monolith.a")
ARTIFACTS = tuple("obj/" + name for name in ARCHIVES) + ("operit-build.json", "args.gn")
GN_OPTIONS = {
    "target_os": "ohos", "is_debug": False, "is_component_build": False,
    "build_host": True, "build_arkweb": True, "enable_arkweb": False,
    "use_musl": True, "use_sysroot": False, "use_ohos_sdk_sysroot": True,
    "v8_monolithic": True, "v8_monolithic_for_shared_library": True,
    "v8_use_external_startup_data": False, "v8_generate_external_defines_header": True,
    "icu_use_data_file": False,
    "v8_enable_lite_mode": False, "v8_jitless": False, "v8_enable_webassembly": True,
    "v8_enable_temporal_support": False, "v8_enable_sandbox": False,
    "v8_enable_pointer_compression": True, "cppgc_enable_caged_heap": False,
    "v8_enable_drumbrake": True,
    "v8_enable_ohos_js_engine": False, "v8_enable_ohos_perf_jit": False,
    "v8_enable_restrace": False, "v8_enable_oom_repoter": False,
    "v8_ohos_enable_heapdump": False, "v8_enable_jitfort": True,
    "v8_enable_hitrace_runtime_call_stats": False, "arkweb_enable_jitfort": False,
    "enable_heap_dump": False, "v8_enable_fuzztest": False,
    # Use Chromium's hermetic libc++ headers, with the OpenHarmony ABI
    # namespace so archives resolve against libc++_shared.so.
    "use_custom_libcxx": True, "clang_use_chrome_plugins": False,
    "use_clang_modules": False, "use_siso": False, "use_remoteexec": False,
    "use_thin_lto": False, "symbol_level": 0, "treat_warnings_as_errors": False,
    "enable_rust": False, "chrome_pgo_phase": 0,
    "arkweb_enable_minidebug": False,
    "is_clang": True, "use_lld": True,
}


def run(command: list[str | Path], **kwargs) -> str:
    """Runs a build tool with visible diagnostics and no shell interpretation."""
    print("+ " + " ".join(map(str, command)), file=sys.stderr, flush=True)
    return subprocess.run(list(map(str, command)), check=True, text=True, **kwargs).stdout or ""


def digest(path: Path) -> str:
    """Hashes an immutable build input or output without loading the archive into memory."""
    with path.open("rb") as file:
        return hashlib.file_digest(file, "sha256").hexdigest()


def source_digest(path: Path) -> str:
    """Identifies text inputs consistently across Windows and Linux line endings."""
    return hashlib.sha256(path.read_text(encoding="utf-8").encode("utf-8")).hexdigest()


def configuration(target: str) -> dict:
    """Identifies the exact OHOS engine, bridge, ABI and build recipe for the release index."""
    return {"recipe": 1, "version": "14.4.258.16", "target": TARGETS[target],
            "v8_revision": V8_REVISION, "build_revision": BUILD_REVISION,
            "arkweb_revision": ARKWEB_REVISION,
            "gn": dict(GN_OPTIONS, target_cpu=target, v8_target_cpu=target),
            "sdk_version": "5.1.0.107", "clang_version": "llvmorg-22-init-14273-gea10026b-2",
            "bridge_sha256": source_digest(BRIDGE), "recipe_sha256": source_digest(Path(__file__))}


def checkout(url: str, revision: str, destination: Path, paths: list[str] | None = None) -> Path:
    """Fetches one immutable dependency into its dedicated external cache."""
    if not (destination / ".git").exists():
        destination.parent.mkdir(parents=True, exist_ok=True)
        run(["git", "init", destination], stdout=subprocess.PIPE)
        run(["git", "-C", destination, "remote", "add", "origin", url])
    present = subprocess.run(["git", "-C", destination, "cat-file", "-e", revision + "^{commit}"],
                             stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    if present.returncode:
        run(["git", "-C", destination, "fetch", "--depth=1", "--filter=blob:none", "origin", revision])
    if paths:
        run(["git", "-C", destination, "sparse-checkout", "set", "--no-cone", "--stdin"],
            input="\n".join(paths) + "\n")
    run(["git", "-C", destination, "checkout", "--force", "--detach", revision], stdout=subprocess.PIPE)
    actual = run(["git", "-C", destination, "rev-parse", "HEAD"], stdout=subprocess.PIPE).strip()
    if actual != revision:
        raise RuntimeError(f"Dependency revision mismatch in {destination}: {actual}")
    return destination


def link(link_path: Path, destination: Path) -> None:
    """Links a build dependency without copying third-party trees into the repository."""
    if link_path.is_symlink():
        if link_path.resolve() != destination.resolve():
            raise RuntimeError(f"Build dependency points at a different source: {link_path}")
        return
    if link_path.exists():
        raise RuntimeError(f"Build dependency path is already occupied: {link_path}")
    link_path.parent.mkdir(parents=True, exist_ok=True)
    link_path.symlink_to(destination, target_is_directory=True)


def replace_required(path: Path, original: str, replacement: str) -> None:
    """Applies a reviewed standalone-build change to the exact pinned upstream source."""
    source = path.read_text()
    if source.count(original) != 1:
        raise RuntimeError(f"Upstream build fragment changed: {path}")
    path.write_text(source.replace(original, replacement))


def dependencies(source: Path) -> None:
    """Materializes the GN context and engine dependencies required by standalone V8."""
    root = cache_root()
    paths = ["/build/", "/buildtools/", "/tools/clang/", "/tools/generate_shim_headers/",
             "/third_party/abseil-cpp/", "/third_party/zlib/",
             "!/build/linux/*-sysroot/", "!/build/linux/*-sysroot/**"]
    context = checkout("https://gitcode.com/openharmony-tpc/chromium_src.git", BUILD_REVISION,
                       root / "context" / BUILD_REVISION, paths)
    arkweb = checkout("https://gitcode.com/openharmony-tpc/chromium_arkweb.git", ARKWEB_REVISION,
                      root / "arkweb" / ARKWEB_REVISION, ["/build/", "/chromium_ext/v8/"])
    for name in ("build", "buildtools"):
        link(source / name, context / name)
    link(source / "tools/clang", context / "tools/clang")
    link(source / "arkweb", arkweb)
    deps = (source / "DEPS").read_text()
    for name in ("libc++/src", "libc++abi/src", "llvm-libc/src", "fp16/src", "fast_float/src", "highway/src", "dragonbox/src", "simdutf", "abseil-cpp", "zlib", "googletest/src", "jinja2", "markupsafe"):
        match = re.search(r"'third_party/" + re.escape(name) + r"':\s*(?:\{\s*'url':\s*)?Var\('chromium_url'\)\s*\+\s*'([^']+)'\s*\+\s*'@'\s*\+\s*'([a-f0-9]{40})'", deps)
        if not match:
            raise RuntimeError(f"Missing pinned V8 dependency: {name}")
        checkout("https://chromium.googlesource.com" + match[1], match[2], source / "third_party" / name)
    partition_revision = re.search(r"'partition_alloc_version':\s*'([a-f0-9]{40})'", deps)
    if not partition_revision:
        raise RuntimeError("Missing pinned partition allocator revision")
    checkout("https://chromium.googlesource.com/chromium/src/base/allocator/partition_allocator.git",
             partition_revision[1], source / "third_party/partition_alloc")
    # OpenHarmony's musl SDK does not expose glibc's AArch64 IFUNC ABI.
    replace_required(source / "third_party/partition_alloc/src/partition_alloc/aarch64_support.h",
        "#if PA_BUILDFLAG(IS_ANDROID) || PA_BUILDFLAG(IS_LINUX)",
        "#if (PA_BUILDFLAG(IS_ANDROID) || PA_BUILDFLAG(IS_LINUX)) && !defined(__OHOS__)")
    # This features file otherwise imports the complete browser product configuration.
    replace_required(arkweb / "build/features/features.gni",
        'if (is_arkweb_ext) {\n  import("//ohos_nweb_ex/config.gni")\n} else {\n  import("//ohos_nweb/config.gni")\n}',
        'arkweb_package_name = "operit_v8"')
    unused_flags = [
        "arkweb_codecache_enhance", "arkweb_crashpad_fork", "arkweb_ext_blank_target_popup_intercept",
        "arkweb_ext_cookie_js_settings", "arkweb_ext_error_page", "arkweb_ext_exception_list",
        "arkweb_ext_force_zoom", "arkweb_ext_free_copy", "arkweb_ext_get_zoom_level",
        "arkweb_ext_permission", "arkweb_ext_topcontrols", "arkweb_ext_ua", "arkweb_ext_url_formatter",
        "arkweb_ext_log_message", "arkweb_nweb_ex", "arkweb_ext_navigation",
        "arkweb_ext_security_state", "arkweb_ext_pull_to_refresh", "arkweb_reader_mode",
        "arkweb_ext_receive_response", "arkweb_ext_video_load_optimization",
        "arkweb_ext_extensions_header_client", "arkweb_ext_standard_compliant_non_special_scheme_url_parsing",
    ]
    replace_required(arkweb / "build/features/BUILD.gn", 'buildflag_header("features") {',
        "not_needed(" + json.dumps(unused_flags) + ')\n\nbuildflag_header("features") {')
    replace_required(source / "BUILD.gn",
        '    ":v8_shared_internal_headers",\n    "//third_party/fp16",',
        '    ":v8_shared_internal_headers",\n    "//third_party/fp16",\n    "//arkweb/build/features",')
    (context / "build/config/gclient_args.gni").write_text(
        'checkout_src_internal = false\ncheckout_android = false\ncheckout_ios = false\n')
    replace_required(source / "third_party/zlib/BUILD.gn",
                     '} else if (is_linux || is_chromeos) {',
                     '} else if (is_linux || is_chromeos || is_ohos) {')
    # Standalone embedders need JITFort page mappings without the browser's OHOS_JS_ENGINE adapters.
    replace_required(source / "src/base/platform/platform-posix.cc",
        '#if V8_OS_DARWIN || (OHOS_JS_ENGINE && V8_HOST_ARCH_ARM64)',
        '#if V8_OS_DARWIN || V8_HAS_JIT_FORT_PROTECT || (OHOS_JS_ENGINE && V8_HOST_ARCH_ARM64)')
    # Generator executables run only on the build host; the shipped OHOS engine retains -O3.
    replace_required(source / "gni/v8.gni", '# All templates should be kept in sync.',
        'if (current_os != target_os) {\n'
        '  v8_add_configs += [ v8_path_prefix + ":operit_generator_optimize" ]\n}\n\n'
        '# All templates should be kept in sync.')


def gn_tool(source: Path) -> Path:
    """Downloads the GN binary pinned by this exact V8 DEPS file."""
    revision = re.search(r"'gn_version':\s*'([^']+)'", (source / "DEPS").read_text())
    if not revision:
        raise RuntimeError("The pinned V8 source does not declare its GN version")
    directory = cache_root() / "tools" / "gn" / revision[1].replace(":", "-")
    binary = directory / "gn"
    if binary.is_file():
        return binary
    api = "https://chrome-infra-packages.appspot.com/_ah/api/repo/v1/"
    package = "gn/gn/linux-amd64"
    with urllib.request.urlopen(api + f"instance/resolve?package_name={package}&version={revision[1]}", timeout=120) as response:
        instance = json.load(response)["instance_id"]
    with urllib.request.urlopen(api + f"instance?package_name={package}&instance_id={instance}", timeout=120) as response:
        url = json.load(response)["fetch_url"]
    with urllib.request.urlopen(url, timeout=120) as response:
        archive = response.read()
    directory.mkdir(parents=True, exist_ok=True)
    with zipfile.ZipFile(io.BytesIO(archive)) as zipped:
        zipped.extractall(directory)
    binary.chmod(0o755)
    return binary


def build(target: str, sdk: Path, output: Path) -> None:
    """Compiles V8 and its Host bridge together with one C++ ABI and embedded snapshot."""
    if sys.platform != "linux":
        raise RuntimeError("The standalone OHOS V8 recipe requires a Linux build host")
    sdk_version = json.loads((sdk / "oh-uni-package.json").read_text())["version"]
    if sdk_version != configuration(target)["sdk_version"]:
        raise RuntimeError(f"The OHOS V8 recipe requires SDK 5.1.0.107, got {sdk_version}")
    source = prepare_source()
    dependencies(source)
    replace_required(source / "buildtools/third_party/libc++/__config_site",
                     "#define _LIBCPP_ABI_NAMESPACE __Cr",
                     "#define _LIBCPP_ABI_NAMESPACE __n1")
    replace_required(source / "buildtools/third_party/libc++/__config_site",
                     "#define _LIBCPP_ABI_VERSION 2",
                     "#define _LIBCPP_ABI_VERSION 1")
    link(source / "ohos_sdk/openharmony/native", sdk.resolve())
    context = cache_root() / "context" / BUILD_REVISION
    clang = cache_root() / "clang22"
    run([sys.executable, context / "tools/clang/scripts/update.py", f"--output-dir={clang}"])
    resource = Path(run([sdk / "llvm/bin/clang", "-print-resource-dir"], stdout=subprocess.PIPE).strip())
    replace_required(context / "build/config/clang/BUILD.gn",
        '      _clang_lib_dir = "$clang_base_path/lib/clang/$clang_version/lib"',
        '      _clang_lib_dir = "$clang_base_path/lib/clang/$clang_version/lib"\n'
        f'      if (is_ohos) {{ _clang_lib_dir = "{resource.as_posix()}/lib" }}')
    replace_required(context / "build/config/ohos/BUILD.gn",
                     '      llvm_version = "22"', f'      llvm_version = "{resource.name}"')
    with (source / ".gn").open("a") as file:
        file.write('\nexec_script_allowlist += [ "//BUILD.gn" ]\n')
    config = dict(
        GN_OPTIONS,
        target_cpu=target,
        v8_target_cpu=target,
        clang_base_path=clang.as_posix(),
    )
    # Intl is retained; its pinned ICU source is the V8 standalone dependency.
    deps = (source / "DEPS").read_text()
    icu = re.search(r"'third_party/icu':\s*Var\('chromium_url'\)\s*\+\s*'([^']+)'\s*\+\s*'@'\s*\+\s*'([a-f0-9]{40})'", deps)
    if not icu:
        raise RuntimeError("The pinned V8 source does not declare ICU")
    checkout("https://chromium.googlesource.com" + icu[1], icu[2], source / "third_party/icu")
    bridge_source = BRIDGE.read_text(encoding="utf-8").encode("utf-8")
    source.joinpath("operit-host-bridge.cc").write_bytes(bridge_source)
    smoke = REPO_ROOT / "hosts/ohos/javascript/tests/bridge_smoke.cc"
    source.joinpath("operit-host-smoke.cc").write_text(
        smoke.read_text().replace('#include "../src/bridge.cc"', '#include "operit-host-bridge.cc"'))
    build_file = source / "BUILD.gn"
    build_contents = build_file.read_text()
    marker = '\nconfig("operit_generator_optimize")'
    if marker in build_contents:
        build_contents = build_contents[:build_contents.index(marker)]
    build_file.write_text(build_contents + '\nconfig("operit_generator_optimize") { cflags = [ "-O1" ] }\n'
                   'config("operit_generated_headers") { include_dirs = [ "$root_gen_dir/include" ] }\n'
                   'v8_static_library("operit_ohos_javascript") {\n'
                   '  sources = [ "operit-host-bridge.cc" ]\n'
                   '  deps = [ ":v8_monolith" ]\n'
                   '  configs = [ ":external_config", ":operit_generated_headers" ]\n}\n'
                   'source_set("operit_ohos_smoke") {\n'
                   '  sources = [ "operit-host-smoke.cc" ]\n'
                   '  deps = [ ":v8_monolith" ]\n'
                   '  configs += [ ":external_config", ":operit_generated_headers" ]\n}\n'
                   'v8_executable("operit_host_smoke") {\n'
                   '  sources = [ "operit-host-smoke.cc" ]\n'
                   '  deps = [ ":v8_monolith" ]\n'
                   '  configs = [ ":external_config", ":operit_generated_headers" ]\n}\n'
                   'group("operit_host_smoke_check") {\n'
                   '  deps = [ ":operit_host_smoke($v8_snapshot_toolchain)" ]\n}\n')
    output.mkdir(parents=True, exist_ok=True)
    (output / "args.gn").write_text("".join(f"{key} = {json.dumps(value)}\n" for key, value in config.items()))
    run([gn_tool(source), "gen", output], cwd=source)
    run(["ninja", "-j", "6", "-C", output, "operit_ohos_javascript", "operit_ohos_smoke", "operit_host_smoke_check"], cwd=source)
    host_smoke = output / (f"clang_x64_v8_{target}" if target != "x64" else "clang_x64") / "operit_host_smoke"
    run([host_smoke], cwd=output)
    manifest = {"v8_revision": V8_REVISION, "build_revision": BUILD_REVISION,
                "arkweb_revision": ARKWEB_REVISION, "target": target, "gn": config,
                "bridge_sha256": hashlib.sha256(bridge_source).hexdigest(),
                "recipe_sha256": source_digest(Path(__file__)),
                "archives": {name: digest(output / "obj" / name) for name in ARCHIVES}}
    manifest["configuration"] = configuration(target)
    (output / "operit-build.json").write_text(json.dumps(manifest, indent=2) + "\n")


def valid_build(output: Path, target: str) -> bool:
    """Validates the complete cached archive against the current bridge and recipe."""
    manifest = output / "operit-build.json"
    if not manifest.is_file() or any(not (output / "obj" / name).is_file() for name in ARCHIVES):
        return False
    info = json.loads(manifest.read_text())
    return (info["v8_revision"] == V8_REVISION and info["target"] == target
            and info["bridge_sha256"] == source_digest(BRIDGE)
            and info["recipe_sha256"] == source_digest(Path(__file__))
            and info.get("configuration") == configuration(target)
            and info["archives"] == {name: digest(output / "obj" / name) for name in ARCHIVES})


def prepare(target: str, from_source: bool = False) -> Path:
    """Prepares a native archive for Cargo, using the selected Linux WSL host on Windows."""
    output = cache_root() / "build" / target
    if valid_build(output, target):
        return output
    if not from_source:
        install_prebuilt(output, configuration(target),
                         lambda directory, _: valid_build(directory, target), artifacts=ARTIFACTS)
        return output
    if sys.platform == "win32":
        distro = os.environ.get("OPERIT_OHOS_V8_WSL")
        if not distro:
            listing = subprocess.check_output(["wsl", "--list", "--quiet"]).decode("utf-16-le")
            distributions = [line.strip() for line in listing.splitlines()
                             if line.strip() and line.strip() not in ("docker-desktop", "docker-desktop-data")]
            if len(distributions) != 1:
                raise RuntimeError("Set OPERIT_OHOS_V8_WSL to the Linux distribution used to build V8")
            distro = distributions[0]
        wsl = ["wsl", "--distribution", distro, "--exec"]
        script = subprocess.check_output([*wsl, "wslpath", "-a", str(Path(__file__).resolve())], text=True).strip()
        root = subprocess.check_output([*wsl, "python3", "-c",
            "from pathlib import Path; import os; print(Path(os.environ.get('XDG_CACHE_HOME',Path.home()/'.cache'))/'Operit/ohos-v8')"], text=True).strip()
        linux_output = root + "/build/" + target
        sdk = os.environ.get("OPERIT_OHOS_V8_LINUX_SDK", root + "/sdk/native")
        run([*wsl, "python3", script, "--target", target, "--native-sdk", sdk, "--output", linux_output])
        (output / "obj").mkdir(parents=True, exist_ok=True)
        unc = Path("//wsl.localhost") / distro / linux_output.lstrip("/")
        for name in ARTIFACTS:
            (output / name).parent.mkdir(parents=True, exist_ok=True)
            shutil.copyfile(unc / name, output / name)
    else:
        sdk = Path(os.environ["OHOS_NATIVE_HOME"])
        build(target, sdk, output)
    if not valid_build(output, target):
        raise RuntimeError("The OHOS V8 archive does not match the current bridge and build recipe")
    return output


def main() -> None:
    """Builds one explicitly selected OHOS ABI using an installed native SDK."""
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--target", choices=TARGETS, required=True)
    parser.add_argument("--from-source", action="store_true", help="Explicitly compile the pinned engine instead of downloading its published cache")
    parser.add_argument("--native-sdk", type=Path)
    parser.add_argument("--output", type=Path)
    args = parser.parse_args()
    if args.native_sdk is None and args.output is None:
        print(prepare(args.target, from_source=args.from_source))
        return
    if args.native_sdk is None or args.output is None:
        parser.error("--native-sdk and --output must be supplied together for a Linux source build")
    output = args.output.resolve()
    if not valid_build(output, args.target):
        build(args.target, args.native_sdk, output)


if __name__ == "__main__":
    main()
