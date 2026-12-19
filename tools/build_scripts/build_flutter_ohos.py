#!/usr/bin/env python3
from app_build_options import add_app_build_options, apply_app_build_options, flutter_build_options

import argparse
import copy
import hashlib
import io
import json
import os
import re
import shutil
import stat
import struct
import subprocess
import sys
import tarfile
import tempfile
import time
import urllib.request
import zipfile
from dataclasses import dataclass
from enum import Enum
from pathlib import Path

from common import (
    DIST_DIR,
    release_asset_name,
    FLUTTER_APP_DIR,
    REPO_ROOT,
    copy_required_file,
    host_platform,
    node_package_command,
    flutter_command,
    flutter_pub_get,
    prepare_plugin_assets,
    read_properties,
    require_command,
    run,
)


OHOS_PROJECT_DIR = FLUTTER_APP_DIR / "ohos"
OHOS_LOCAL_PROPERTIES = OHOS_PROJECT_DIR / "local.properties"
OHOS_BUILD_PROFILE = OHOS_PROJECT_DIR / "build-profile.json5"
OHOS_ROOT_PACKAGE = OHOS_PROJECT_DIR / "oh-package.json5"
OHOS_ENTRY_PACKAGE = OHOS_PROJECT_DIR / "entry" / "oh-package.json5"
OHOS_HAR_DIR = OHOS_PROJECT_DIR / "har"
OHOS_STAGED_PLUGINS_DIR = OHOS_PROJECT_DIR / ".flutter_ohos_plugins_staging"
FLUTTER_PLUGINS_DEPENDENCIES = FLUTTER_APP_DIR / ".flutter-plugins-dependencies"
OHOS_HAP_PATH = OHOS_PROJECT_DIR / "entry" / "build" / "default" / "outputs" / "default" / "entry-default-signed.hap"
OHOS_UNSIGNED_HAP_PATH = OHOS_PROJECT_DIR / "entry" / "build" / "default" / "outputs" / "default" / "entry-default-unsigned.hap"
OHOS_DEBUG_PRODUCT = "operitDebug"
OHOS_BRIDGE_CRATE_DIR = FLUTTER_APP_DIR.parent / "native" / "operit-flutter-bridge"
OHOS_OHPM_ADAPTER = REPO_ROOT / "tools" / "build_scripts" / "ohpm_hvigor_adapter.cmd"
OHOS_SIGNING_DIR = OHOS_PROJECT_DIR / "signing" / "openharmony"
OHOS_RELEASE_SIGNING_PROPERTIES = REPO_ROOT / "tools" / "release" / "secrets" / "ohos-signing" / "ohos-signing.properties"
# AppGallery requires ACL approval for these permissions even when local installs do not.
# https://developer.huawei.com/consumer/cn/doc/harmonyos-guides/restricted-permissions
HUAWEI_RELEASE_ACL_PERMISSIONS = frozenset({
    "ohos.permission.READ_PASTEBOARD",
    "ohos.permission.FILE_ACCESS_PERSIST",
})
OHOS_BRIDGE_LIBRARY_NAME = "liboperit_flutter_bridge.so"
OHOS_ENGINE_LIBRARY_NAME = "liboperit_local_llm.so"
OHOS_SHERPA_VERSION = "1.13.2"
OHOS_SHERPA_ARTIFACTS = {
    "arm64-v8a": (5600834, "21ab8ad0b8918f2e05ed691b35cb573e87771adcb0db9c194f26d40be37df247", {
        "libonnxruntime.so": "f9fd9080a10f2b93323d597225fbaa63d06f93b384bdfdd7285db9a9115fcc2b",
        "libsherpa-onnx-c-api.so": "668b1b5bde7f6d34cf65ce683ebae76e63d36eda19965d4bd8ef41fdb5e18c12",
    }),
    "x86_64": (6293399, "08912ff3de6b6d37b6c82793c5bf69c09eaa1b8c78674ecfbb968debbfdb0353", {
        "libonnxruntime.so": "80abf5a65b6f07977b7d994d79bf5dd380e3db51a947fc571c872c631331c18b",
        "libsherpa-onnx-c-api.so": "268c9011c2f8cf2ce9d313f691b9df480c15797a4ad2006a459d79f3d4375995",
    }),
}
LIBCLANG_PACKAGE_VERSION = "21.1.8"
OHOS_REQUIRED_SDK_COMPONENTS = ("ets", "js", "native", "previewer", "toolchains")
OHOS_SIGNING_SECRET_OPTIONS = {"-keyPwd", "-keystorePwd"}
OHOS_SDK_PATCH_DIR = REPO_ROOT / "tools" / "build_scripts" / "ohos_sdk_patches"
OHOS_HMS_SHARE_DECLARATION_NAME = "@hms.collaboration.systemShare.d.ts"
OHOS_ETS_LOADER_MODULE_PREFIX_PATCHES = (
    (
        "let sdkConfigPrefix = 'ohos|system|kit|arkts';",
        "let sdkConfigPrefix = 'ohos|system|kit|arkts|hms';",
    ),
    (
        "  sdkConfigPrefix = 'ohos|system|kit';",
        "  sdkConfigPrefix = 'ohos|system|kit|hms';",
    ),
)


@dataclass(frozen=True)
class OhosAppSigningConfig:
    app_store_file: Path
    app_store_password: str
    app_key_alias: str
    app_key_password: str
    app_cert_file: Path


@dataclass(frozen=True)
class OhosSigningConfig(OhosAppSigningConfig):
    profile_store_file: Path
    profile_store_password: str
    profile_key_alias: str
    profile_key_password: str
    profile_cert_file: Path


class ValueEnum(str, Enum):
    # Returns the raw enum value for command-line interpolation.
    def __str__(self):
        return self.value


class OhosTargetPlatform(ValueEnum):
    ARM64 = "ohos-arm64"
    X64 = "ohos-x64"

    # Returns the native ABI used by Hvigor and HNP archives.
    @property
    def abi(self) -> str:
        return {self.ARM64: "arm64-v8a", self.X64: "x86_64"}[self]

    # Returns the architecture name used by Clang and Rust.
    @property
    def cpu(self) -> str:
        return {self.ARM64: "aarch64", self.X64: "x86_64"}[self]

    # Returns the Rust target triple for this native ABI.
    @property
    def rust_target(self) -> str:
        return f"{self.cpu}-unknown-linux-ohos"

    # Returns the Clang target triple for this native ABI.
    @property
    def clang_target(self) -> str:
        return f"{self.cpu}-linux-ohos"

    # Returns the ELF machine identifier required by this ABI.
    @property
    def elf_machine(self) -> int:
        return {self.ARM64: 183, self.X64: 62}[self]

    # Returns the Flutter native engine package name.
    @property
    def native_package(self) -> str:
        return f"flutter_native_{self.abi.replace('-', '_')}"

    # Returns the native Flutter engine archive filename.
    def native_har(self, mode: str) -> str:
        return f"{self.abi.replace('-', '_')}_{mode}.har"

    # Returns the architecture label used in release filenames.
    @property
    def artifact_arch(self) -> str:
        return {self.ARM64: "arm64", self.X64: "x64"}[self]


# Parses command-line options for the OpenHarmony Flutter build.
def parse_args() -> argparse.Namespace:
    parser = argparse.ArgumentParser(description="Build the Operit2 OpenHarmony Flutter app.")
    parser.add_argument("--output", type=Path)
    parser.add_argument("--target-platform", type=OhosTargetPlatform, choices=list(OhosTargetPlatform), default=OhosTargetPlatform.ARM64)
    parser.add_argument("--build-name")
    parser.add_argument("--build-number")
    parser.add_argument("--enforce-lockfile", action="store_true")
    parser.add_argument("--debug-variant", action="store_true", help="Build the side-by-side Operit2 Debug HAP")
    parser.add_argument("--debug-signing-properties", type=Path, help="Developer signing properties and provision profile for Operit2 Debug")
    parser.add_argument("--release-signing-properties", type=Path, help="Huawei release signing properties including OHOS_PROFILE_FILE")
    parser.add_argument("--app-output", type=Path, help="Package the signed release HAP as an AppGallery APP bundle")
    add_app_build_options(parser)
    args = parser.parse_args()
    if args.debug_signing_properties is not None and not args.debug_variant:
        parser.error("--debug-signing-properties requires --debug-variant")
    if args.debug_variant and (args.release_signing_properties or args.app_output):
        parser.error("Release signing and APP packaging require a release build")
    if args.app_output and not args.release_signing_properties:
        parser.error("--app-output requires --release-signing-properties")
    return args


# Builds the signed OpenHarmony HAP through the FVM-selected Flutter SDK.
def main() -> int:
    args = parse_args()
    apply_app_build_options(args)
    if not OHOS_PROJECT_DIR.is_dir():
        raise RuntimeError(
            "OpenHarmony Flutter project not found at "
            f"{OHOS_PROJECT_DIR}. Generate it with the OpenHarmony Flutter SDK."
        )
    target = args.target_platform
    mode = "debug" if args.debug_variant else "release"
    if args.debug_variant:
        output_dir = OHOS_PROJECT_DIR / "entry" / "build" / OHOS_DEBUG_PRODUCT / "outputs" / OHOS_DEBUG_PRODUCT
        unsigned_hap = output_dir / f"entry-{OHOS_DEBUG_PRODUCT}-unsigned.hap"
        signed_hap = output_dir / f"entry-{OHOS_DEBUG_PRODUCT}-signed.hap"
        if args.output is None:
            signing_suffix = "" if args.debug_signing_properties is not None else "-unsigned"
            args.output = DIST_DIR / f"operit2-debug-ohos-{target.artifact_arch}{signing_suffix}.hap"
    else:
        unsigned_hap, signed_hap = OHOS_UNSIGNED_HAP_PATH, OHOS_HAP_PATH
    if args.output is None:
        args.output = DIST_DIR / release_asset_name("app", "ohos", target.artifact_arch, "hap")
    if args.release_signing_properties is not None:
        validate_huawei_release_profile(args.release_signing_properties.resolve(strict=True))
    verify_ohos_sdk_preflight(target)
    prepare_plugin_assets(flutter_assets=True)
    build_ohos_rust_bridge(target)
    stage_ohos_linux_runtime(target)
    stage_ohos_sherpa_libraries(target)
    env = ohos_hvigor_env()
    flutter_pub_get(enforce_lockfile=args.enforce_lockfile, env=env)
    prepare_ohos_package_dependencies(target, mode)
    build_unsigned_ohos_hap(args, env, unsigned_hap)
    verify_ohos_hap_native_libraries(target, unsigned_hap, mode)
    properties = args.debug_signing_properties or args.release_signing_properties
    if properties is not None:
        properties = properties.resolve(strict=True)
        signing = read_properties(properties)
        sign_ohos_app(
            ohos_sdk_toolchains_lib_dir() / "hap-sign-tool.jar",
            OhosAppSigningConfig(**ohos_app_signing_options(signing, properties)),
            ohos_required_signing_path(signing, "OHOS_PROFILE_FILE", properties),
            unsigned_hap,
            signed_hap,
        )
        artifact = signed_hap
    elif not args.debug_variant:
        sign_ohos_hap()
        artifact = signed_hap
    else:
        artifact = unsigned_hap
    copy_required_file(artifact, args.output)
    if args.app_output:
        args.app_output.resolve().parent.mkdir(parents=True, exist_ok=True)
        with tempfile.TemporaryDirectory(prefix="operit-ohos-sign-app-") as temporary:
            unsigned_app = Path(temporary) / "unsigned.app"
            package_ohos_app(signed_hap, unsigned_app)
            sign_ohos_app(
                ohos_sdk_toolchains_lib_dir() / "hap-sign-tool.jar",
                OhosAppSigningConfig(**ohos_app_signing_options(signing, properties)),
                ohos_required_signing_path(signing, "OHOS_PROFILE_FILE", properties),
                unsigned_app,
                args.app_output.resolve(),
            )
    print(f"OpenHarmony HAP: {args.output}", flush=True)
    return 0


# Validates distribution identity and ACL grants before the expensive native build.
def validate_huawei_release_profile(properties: Path) -> None:
    signing = read_properties(properties)
    profile = ohos_required_signing_path(signing, "OHOS_PROFILE_FILE", properties)
    with tempfile.TemporaryDirectory(prefix="operit-huawei-profile-") as temporary:
        result = Path(temporary) / "verified.json"
        run_ohos_signing_command([
            "java", "-jar", ohos_sdk_toolchains_lib_dir() / "hap-sign-tool.jar",
            "verify-profile", "-inFile", profile, "-outFile", result,
        ])
        verification = json.loads(result.read_text(encoding="utf-8"))
    if verification["verifiedPassed"] is not True:
        raise RuntimeError("Huawei distribution profile signature verification failed")
    content = verification["content"]
    profile_data = json.loads(content) if isinstance(content, str) else content
    if (profile_data["type"] != "release"
            or profile_data["app-distribution-type"] != "app_gallery"
            or profile_data["issuer"] != "app_gallery"):
        raise RuntimeError("AppGallery packaging requires a Huawei app_gallery release profile")
    module = read_json_package(OHOS_PROJECT_DIR / "entry/src/main/module.json5")["module"]
    app = read_json_package(OHOS_PROJECT_DIR / "AppScope/app.json5")["app"]
    if profile_data["bundle-info"]["bundle-name"] != app["bundleName"]:
        raise RuntimeError("Huawei distribution profile does not match the application bundle")
    requested = {item["name"] for item in module["requestPermissions"]}
    missing = (requested & HUAWEI_RELEASE_ACL_PERMISSIONS) - set(profile_data["acls"]["allowed-acls"])
    if missing:
        raise RuntimeError(
            "Huawei distribution profile is missing required release ACL grants: "
            + ", ".join(sorted(missing))
            + ". Apply for these permissions in Developer Center and download an updated release profile."
        )


def package_ohos_app(signed_hap: Path, output: Path) -> None:
    """Packages the signed HAP and its generated metadata into an AppGallery APP."""
    output = output.resolve()
    output.parent.mkdir(parents=True, exist_ok=True)
    with zipfile.ZipFile(signed_hap) as hap:
        pack_info = hap.read("pack.info")
    packages = json.loads(pack_info)["packages"]
    if len(packages) != 1:
        raise RuntimeError("The OHOS app packager requires exactly one entry HAP")
    module_name = packages[0]["name"]
    if Path(module_name).name != module_name:
        raise RuntimeError(f"Invalid OHOS package name: {module_name}")
    with tempfile.TemporaryDirectory(prefix="operit-ohos-app-") as temporary:
        directory = Path(temporary)
        profile = directory / "pack.info"
        profile.write_bytes(pack_info)
        canonical_hap = directory / f"{module_name}.hap"
        shutil.copyfile(signed_hap, canonical_hap)
        packed_app = directory / "packed.app"
        run([
            "java", "-jar", ohos_sdk_toolchains_lib_dir() / "app_packing_tool.jar",
            "--mode", "app", "--pack-info-path", profile,
            "--hap-path", canonical_hap, "--out-path", packed_app, "--force", "true",
        ])
        # The SDK packer can rewrite the HAP and discard its signing block.
        # Preserve its validated APP layout while restoring the signed bytes.
        entry = f"{module_name}.hap"
        with zipfile.ZipFile(packed_app) as packed, zipfile.ZipFile(output, "w", allowZip64=True) as app:
            if packed.namelist().count(entry) != 1:
                raise RuntimeError(f"The APP bundle must contain exactly one entry HAP: {output}")
            for info in packed.infolist():
                entry_info = copy.copy(info)
                if info.filename == entry:
                    entry_info.file_size = signed_hap.stat().st_size
                with (signed_hap.open("rb") if info.filename == entry else packed.open(info)) as source:
                    with app.open(entry_info, "w") as destination:
                        shutil.copyfileobj(source, destination, length=4 * 1024 * 1024)
        with signed_hap.open("rb") as source, zipfile.ZipFile(output) as app, app.open(entry) as embedded:
            if hashlib.file_digest(source, "sha256").digest() != hashlib.file_digest(embedded, "sha256").digest():
                raise RuntimeError(f"The APP bundle did not preserve the signed HAP: {output}")
    print(f"HarmonyOS APP: {output}", flush=True)


# Builds the unsigned OpenHarmony HAP with Flutter and Hvigor.
def build_unsigned_ohos_hap(args: argparse.Namespace, env: dict[str, str], unsigned_hap: Path) -> None:
    unsigned_hap.unlink(missing_ok=True)
    command = (
        [
            "build",
            "hap",
            "--debug" if args.debug_variant else "--release",
            "--no-pub",
            "--no-codesign",
            "--target-platform",
            args.target_platform.value,
        ]
        + (["--flavor", OHOS_DEBUG_PRODUCT] if args.debug_variant else [])
        + (["--build-name", args.build_name] if args.build_name else [])
        + (["--build-number", args.build_number] if args.build_number else [])
    )
    command.extend(flutter_build_options(args))
    run([require_command("fvm"), "flutter", *command], cwd=FLUTTER_APP_DIR, env=env)
    if not unsigned_hap.is_file():
        raise RuntimeError(f"OpenHarmony unsigned HAP was not produced: {unsigned_hap}")
    if args.debug_variant:
        with zipfile.ZipFile(unsigned_hap) as hap:
            bundle_name = json.loads(hap.read("module.json"))["app"]["bundleName"]
        if bundle_name != "app.operit.mobile.debug":
            raise RuntimeError(f"Unexpected OpenHarmony Debug HAP bundle name: {bundle_name}")


# Retrieves the exact official speech-engine archive into a verified build cache.
def ohos_sherpa_archive(target: OhosTargetPlatform) -> Path:
    size, checksum, _ = OHOS_SHERPA_ARTIFACTS[target.abi]
    name = f"sherpa-onnx-v{OHOS_SHERPA_VERSION}-ohos-{target.abi}.tar.bz2"
    cache = Path(tempfile.gettempdir()) / "operit-ohos-sherpa" / OHOS_SHERPA_VERSION
    cache.mkdir(parents=True, exist_ok=True)
    archive = cache / name
    if not archive.exists():
        url = f"https://github.com/k2-fsa/sherpa-onnx/releases/download/v{OHOS_SHERPA_VERSION}/{name}"
        with tempfile.TemporaryDirectory(prefix="download-", dir=cache) as temporary:
            staged = Path(temporary) / name
            request = urllib.request.Request(url, headers={"User-Agent": "Operit-OHOS-build"})
            with urllib.request.urlopen(request, timeout=120) as source, staged.open("wb") as output:
                remaining = size + 1
                while remaining:
                    chunk = source.read(min(1024 * 1024, remaining))
                    if not chunk:
                        break
                    output.write(chunk)
                    remaining -= len(chunk)
            verify_ohos_sherpa_archive(staged, size, checksum)
            staged.replace(archive)
    verify_ohos_sherpa_archive(archive, size, checksum)
    return archive


# Validates both the size and digest before reading a speech-engine archive.
def verify_ohos_sherpa_archive(archive: Path, size: int, checksum: str) -> None:
    if not archive.is_file() or archive.stat().st_size != size:
        raise RuntimeError(f"OHOS speech archive has an unexpected size: {archive}")
    with archive.open("rb") as source:
        if hashlib.file_digest(source, "sha256").hexdigest() != checksum:
            raise RuntimeError(f"OHOS speech archive failed SHA-256 verification: {archive}")


# Stages only the two authenticated target libraries without extracting archive paths.
def stage_ohos_sherpa_libraries(target: OhosTargetPlatform) -> None:
    archive = ohos_sherpa_archive(target)
    root = f"sherpa-onnx-v{OHOS_SHERPA_VERSION}-ohos-{target.abi}"
    payloads: dict[str, bytes] = {}
    with tarfile.open(archive, "r:bz2") as bundle:
        members = bundle.getmembers()
        for name, checksum in OHOS_SHERPA_ARTIFACTS[target.abi][2].items():
            matches = [member for member in members if member.name == f"{root}/lib/{name}"]
            if len(matches) != 1 or not matches[0].isfile() or matches[0].size > 64 * 1024 * 1024:
                raise RuntimeError(f"Invalid OHOS speech library in archive: {name}")
            with bundle.extractfile(matches[0]) as source:
                payload = source.read()
            if hashlib.sha256(payload).hexdigest() != checksum:
                raise RuntimeError(f"OHOS speech library failed SHA-256 verification: {name}")
            ohos_elf_needed_libraries(payload, f"{archive}:{name}", target)
            payloads[name] = payload
    destination = OHOS_PROJECT_DIR / "entry" / "libs" / target.abi
    destination.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(prefix="speech-", dir=destination) as temporary:
        for name, payload in payloads.items():
            staged = Path(temporary) / name
            staged.write_bytes(payload)
            staged.replace(destination / name)


# Rejects mixed or incomplete native payloads before the HAP can be signed.
def verify_ohos_hap_native_libraries(target: OhosTargetPlatform, unsigned_hap: Path, mode: str) -> None:
    required = {
        "libflutter.so", "libc++_shared.so",
        "liboperit_runtime_ohos.so", "liboperit_linux_terminal.so", OHOS_BRIDGE_LIBRARY_NAME, OHOS_ENGINE_LIBRARY_NAME,
    }
    sherpa_libraries = OHOS_SHERPA_ARTIFACTS[target.abi][2]
    required.update(sherpa_libraries)
    if mode == "release":
        required.add("libapp.so")
    with zipfile.ZipFile(unsigned_hap) as hap:
        libraries = [name for name in hap.namelist() if name.startswith("libs/") and name.endswith(".so")]
        for name in libraries:
            parts = name.split("/")
            if len(parts) != 3 or parts[1] != target.abi:
                raise RuntimeError(f"Unexpected native ABI in {target.value} HAP: {name}")
            ohos_elf_needed_libraries(hap.read(name), f"{unsigned_hap}:{name}", target)
        missing = required - {Path(name).name for name in libraries}
        if missing:
            raise RuntimeError(f"Required {target.abi} HAP libraries are missing: {', '.join(sorted(missing))}")
        for name, checksum in sherpa_libraries.items():
            member = f"libs/{target.abi}/{name}"
            if libraries.count(member) != 1 or hashlib.sha256(hap.read(member)).hexdigest() != checksum:
                raise RuntimeError(f"Packaged OHOS speech library failed SHA-256 verification: {member}")
    print(f"Verified {len(libraries)} {target.abi} native HAP libraries", flush=True)


# Reads DT_NEEDED entries after validating the packaged ELF against the target ABI.
def ohos_elf_needed_libraries(payload: bytes, source: str, target: OhosTargetPlatform = OhosTargetPlatform.ARM64) -> list[str]:
    if len(payload) < 64 or payload[:7] != b"\x7fELF\x02\x01\x01":
        raise RuntimeError(f"OHOS native payload is not a 64-bit little-endian ELF: {source}")
    header = struct.unpack_from("<16sHHIQQQIHHHHHH", payload)
    if header[2] != target.elf_machine or header[11] != 64:
        raise RuntimeError(f"OHOS native payload is not a target-compatible {target.abi} ELF: {source}")
    sections = [
        struct.unpack_from("<IIQQQQIIQQ", payload, header[6] + index * header[11])
        for index in range(header[12])
    ]
    dynamic_sections = [section for section in sections if section[1] == 6]
    if len(dynamic_sections) != 1:
        raise RuntimeError(f"OHOS native payload must have one ELF dynamic section: {source}")
    dynamic = dynamic_sections[0]
    strings = sections[dynamic[6]]
    string_table = payload[strings[4] : strings[4] + strings[5]]
    needed: list[str] = []
    for tag, offset in struct.iter_unpack("<qQ", payload[dynamic[4] : dynamic[4] + dynamic[5]]):
        if tag == 1:
            needed.append(string_table[offset : string_table.index(b"\0", offset)].decode("utf-8"))
    return needed


# Builds the architecture-selected interpreter and stages its complete Linux filesystem.
def stage_ohos_linux_runtime(target: OhosTargetPlatform) -> None:
    native = ohos_sdk_dir() / select_ohos_sdk_version(ohos_sdk_dir(), target) / "native"
    source = REPO_ROOT / "hosts/common/operit-linux-runtime"
    tools = REPO_ROOT / "tools/runtime/linux"
    if target is OhosTargetPlatform.X64:
        for name, destination in (("ish", source / "backends/ish/upstream"), ("sqlite", source / "third_party/sqlite")):
            if not destination.is_dir():
                run([sys.executable, tools / "prepare_sources.py", "--only", name], cwd=REPO_ROOT)
    build = REPO_ROOT / ".ci-tools/linux-runtime" / target.abi
    cmake_bin = native / "build-tools/cmake/bin"
    cmake = executable_path(cmake_bin / "cmake")
    ninja = executable_path(cmake_bin / "ninja")
    toolchain = native / "build/cmake/ohos.toolchain.cmake"
    command = [cmake, "-S", source, "-B", build, "-G", "Ninja",
        f"-DCMAKE_MAKE_PROGRAM={ninja.as_posix()}", f"-DOHOS_ARCH={target.abi}",
        "-DCMAKE_BUILD_TYPE=Release", "-DBUILD_TESTING=OFF", "-DOPERIT_ARM64_LTO=OFF",
        f"-DPython3_EXECUTABLE={Path(sys.executable).as_posix()}"]
    if target is OhosTargetPlatform.ARM64:
        toolchain = source / "cmake/ohos.cmake"
        compiler = Path(require_command("clang"))
        command.extend([f"-DOHOS_SDK_NATIVE={native.as_posix()}",
            f"-DOPERIT_RUNTIME_CLANG_ROOT={compiler.parent.parent.as_posix()}"])
    command.append(f"-DCMAKE_TOOLCHAIN_FILE={toolchain.as_posix()}")
    run(command, cwd=REPO_ROOT)
    run([cmake, "--build", build, "--target", "operit_linux_terminal", "--parallel", "6"], cwd=REPO_ROOT)
    library = build / "liboperit_linux_terminal.so"
    ohos_elf_needed_libraries(library.read_bytes(), str(library), target)
    copy_required_file(library, OHOS_PROJECT_DIR / "entry/libs" / target.abi / library.name)
    architecture = "aarch64" if target is OhosTargetPlatform.ARM64 else "x86"
    archive = Path(os.environ.get("OPERIT_OHOS_LINUX_ROOTFS", tools / "build" / f"rootfs-{architecture}.tar.gz"))
    checksum = Path(str(archive) + ".sha256")
    if not archive.is_file() or not checksum.is_file():
        raise RuntimeError(f"Build the Linux guest first: sudo bash tools/runtime/linux/build_rootfs_linux.sh {architecture}")
    expected = checksum.read_text().split()[0]
    with archive.open("rb") as payload:
        if hashlib.file_digest(payload, "sha256").hexdigest() != expected:
            raise RuntimeError("Linux rootfs archive failed SHA-256 verification")
    if target is OhosTargetPlatform.X64:
        converter = tools / "ish/prepare_rootfs.py"
        recipe = hashlib.sha256(converter.read_bytes()).hexdigest()[:12]
        converted = build / f"rootfs-{expected}-{recipe}.tar.gz"
        if not converted.is_file():
            run([sys.executable, tools / "ish/prepare_rootfs.py", "--archive", archive,
                "--sha256", expected, "--output", converted], cwd=REPO_ROOT)
        archive = converted
    directory = OHOS_PROJECT_DIR / "entry/src/main/resources/rawfile/ohos-linux"
    copy_required_file(archive, directory / "rootfs.tar.gz")
    with archive.open("rb") as payload:
        digest = hashlib.file_digest(payload, "sha256").hexdigest()
    (directory / "rootfs.tar.gz.sha256").write_text(digest + "\n")


# Signs the unsigned OpenHarmony HAP with project release signing material.
def sign_ohos_hap() -> None:
    signing = ohos_release_signing_config()
    sdk_toolchains_lib = ohos_sdk_toolchains_lib_dir()
    sign_tool = sdk_toolchains_lib / "hap-sign-tool.jar"
    profile_template = sdk_toolchains_lib / "UnsgnedReleasedProfileTemplate.json"
    unsigned_profile_file = OHOS_SIGNING_DIR / "operit_release_profile.json"
    signed_profile_file = OHOS_SIGNING_DIR / "operit_release_profile.p7b"
    OHOS_SIGNING_DIR.mkdir(parents=True, exist_ok=True)
    write_openharmony_unsigned_profile(profile_template, signing.app_cert_file, unsigned_profile_file)
    run_ohos_signing_command(
        [
            "java",
            "-jar",
            sign_tool,
            "sign-profile",
            "-mode",
            "localSign",
            "-keyAlias",
            signing.profile_key_alias,
            "-keyPwd",
            signing.profile_key_password,
            "-profileCertFile",
            signing.profile_cert_file,
            "-inFile",
            unsigned_profile_file,
            "-signAlg",
            "SHA256withECDSA",
            "-keystoreFile",
            signing.profile_store_file,
            "-keystorePwd",
            signing.profile_store_password,
            "-outFile",
            signed_profile_file,
        ]
    )
    sign_ohos_app(sign_tool, signing, signed_profile_file, OHOS_UNSIGNED_HAP_PATH, OHOS_HAP_PATH)


def sign_ohos_app(sign_tool: Path, signing: OhosAppSigningConfig, profile: Path, unsigned_hap: Path, signed_hap: Path) -> None:
    """Signs one HAP with the provision profile for its bundle identity."""
    signed_hap.unlink(missing_ok=True)
    run_ohos_signing_command(
        [
            "java",
            "-jar",
            sign_tool,
            "sign-app",
            "-mode",
            "localSign",
            "-keyAlias",
            signing.app_key_alias,
            "-keyPwd",
            signing.app_key_password,
            "-appCertFile",
            signing.app_cert_file,
            "-profileFile",
            profile,
            "-inFile",
            unsigned_hap,
            "-signAlg",
            "SHA256withECDSA",
            "-keystoreFile",
            signing.app_store_file,
            "-keystorePwd",
            signing.app_store_password,
            "-outFile",
            signed_hap,
            "-compatibleVersion",
            ohos_project_api_version(),
            "-signCode",
            "1",
        ]
    )


# Runs one OpenHarmony signing command while masking secret argument values in logs.
def run_ohos_signing_command(command: list[str | Path]) -> None:
    print("+ " + " ".join(mask_ohos_signing_command(command)), flush=True)
    subprocess.run([str(part) for part in command], cwd=REPO_ROOT, check=True)


# Returns a command string list with signing passwords hidden.
def mask_ohos_signing_command(command: list[str | Path]) -> list[str]:
    masked: list[str] = []
    hide_next = False
    for part in command:
        value = str(part)
        if hide_next:
            masked.append("<redacted>")
            hide_next = False
        else:
            masked.append(value)
            hide_next = value in OHOS_SIGNING_SECRET_OPTIONS
    return masked


# Reads the project OpenHarmony release signing configuration.
def ohos_release_signing_config() -> OhosSigningConfig:
    properties = OHOS_RELEASE_SIGNING_PROPERTIES
    if not properties.is_file():
        raise RuntimeError(f"OpenHarmony release signing properties not found: {properties}")
    signing = read_properties(properties)
    return OhosSigningConfig(
        **ohos_app_signing_options(signing, properties),
        profile_store_file=ohos_required_signing_path(signing, "OHOS_PROFILE_STORE_FILE", properties),
        profile_store_password=ohos_required_signing_value(signing, "OHOS_PROFILE_STORE_PASSWORD", properties),
        profile_key_alias=ohos_required_signing_value(signing, "OHOS_PROFILE_KEY_ALIAS", properties),
        profile_key_password=ohos_required_signing_value(signing, "OHOS_PROFILE_KEY_PASSWORD", properties),
        profile_cert_file=ohos_required_signing_path(signing, "OHOS_PROFILE_CERT_FILE", properties),
    )


def ohos_app_signing_options(signing: dict[str, str], properties: Path) -> dict:
    """Reads the application signer shared by developer and distribution profiles."""
    return dict(
        app_store_file=ohos_required_signing_path(signing, "OHOS_APP_STORE_FILE", properties),
        app_store_password=ohos_required_signing_value(signing, "OHOS_APP_STORE_PASSWORD", properties),
        app_key_alias=ohos_required_signing_value(signing, "OHOS_APP_KEY_ALIAS", properties),
        app_key_password=ohos_required_signing_value(signing, "OHOS_APP_KEY_PASSWORD", properties),
        app_cert_file=ohos_required_signing_path(signing, "OHOS_APP_CERT_FILE", properties),
    )


# Reads one required OpenHarmony signing property.
def ohos_required_signing_value(signing: dict[str, str], key: str, properties: Path) -> str:
    value = signing.get(key)
    if not value:
        raise RuntimeError(f"OpenHarmony signing property missing from {properties}: {key}")
    return value


# Reads one required OpenHarmony signing path and verifies that it exists.
def ohos_required_signing_path(signing: dict[str, str], key: str, properties: Path) -> Path:
    path = Path(ohos_required_signing_value(signing, key, properties))
    if not path.is_absolute():
        path = properties.parent / path
    if not path.is_file():
        raise RuntimeError(f"OpenHarmony signing file missing for {key}: {path}")
    return path


# Writes a bundle-specific unsigned OpenHarmony provision profile.
def write_openharmony_unsigned_profile(template_file: Path, app_cert_file: Path, out_file: Path) -> None:
    profile = json.loads(template_file.read_text(encoding="utf-8"))
    now = int(time.time())
    profile["validity"]["not-before"] = now - 86400
    profile["validity"]["not-after"] = now + (86400 * 3650)
    profile["bundle-info"]["bundle-name"] = ohos_bundle_name()
    if profile["type"] == "release":
        profile["bundle-info"]["distribution-certificate"] = app_cert_file.read_text(encoding="utf-8")
    else:
        profile["bundle-info"]["development-certificate"] = app_cert_file.read_text(encoding="utf-8")
    out_file.write_text(json.dumps(profile, indent=2), encoding="utf-8")


# Returns the SDK toolchains lib directory containing OpenHarmony signing material.
def ohos_sdk_toolchains_lib_dir() -> Path:
    sdk_version = select_ohos_sdk_version(ohos_sdk_dir())
    lib_dir = ohos_sdk_dir() / sdk_version / "toolchains" / "lib"
    if not lib_dir.is_dir():
        raise RuntimeError(f"OpenHarmony signing tools directory is missing: {lib_dir}")
    return lib_dir


# Reads the app bundle name from the OpenHarmony AppScope configuration.
def ohos_bundle_name() -> str:
    app_scope = OHOS_PROJECT_DIR / "AppScope" / "app.json5"
    config = read_json_package(app_scope)
    bundle_name = config.get("app", {}).get("bundleName")
    if not bundle_name:
        raise RuntimeError(f"OpenHarmony bundleName is missing in {app_scope}")
    return bundle_name


# Prepares Flutter HAR files and OHOS package links consumed by Hvigor.
def prepare_ohos_package_dependencies(target: OhosTargetPlatform, mode: str) -> None:
    copy_ohos_flutter_hars(target, mode)
    clear_ohos_flutter_embedding_package_cache(mode)
    plugin_names = stage_ohos_flutter_plugins()
    write_ohos_package_dependencies(plugin_names, mode)


# Stages both engine ABIs while selecting one shared embedding for this build mode.
def copy_ohos_flutter_hars(target: OhosTargetPlatform, mode: str) -> None:
    engine_root = (
        Path(flutter_command()).parent.parent
        / "bin"
        / "cache"
        / "artifacts"
        / "engine"
    )
    directory_suffix = {"debug": "", "release": "-release"}[mode]
    embedding = f"flutter_embedding_{mode}.har"
    OHOS_HAR_DIR.mkdir(parents=True, exist_ok=True)
    copy_required_file(engine_root / f"{target.value}{directory_suffix}" / embedding, OHOS_HAR_DIR / embedding)
    for platform in OhosTargetPlatform:
        copy_required_file(
            engine_root / f"{platform.value}{directory_suffix}" / platform.native_har(mode),
            OHOS_HAR_DIR / platform.native_har(mode),
        )
    patch_ohos_flutter_embedding_har(OHOS_HAR_DIR / embedding)


# Clears the unpacked Flutter embedding package so ohpm expands the patched HAR.
def clear_ohos_flutter_embedding_package_cache(mode: str) -> None:
    package_cache = OHOS_PROJECT_DIR / "oh_modules" / ".ohpm" / f"@ohos+flutter_ohos@file+har+flutter_embedding_{mode}.har"
    package_link = OHOS_PROJECT_DIR / "oh_modules" / "@ohos" / "flutter_ohos"
    if package_link.exists() or package_link.is_symlink():
        attributes = package_link.lstat().st_file_attributes
        if attributes & stat.FILE_ATTRIBUTE_REPARSE_POINT:
            package_link.rmdir()
        elif package_link.is_dir():
            shutil.rmtree(package_link)
        else:
            package_link.unlink()
    if package_cache.exists():
        shutil.rmtree(package_cache)


# Patches the Flutter OHOS embedding HAR to compile against the local OpenHarmony SDK API surface.
def patch_ohos_flutter_embedding_har(har_path: Path) -> None:
    replacements = ohos_flutter_embedding_replacements()
    patched_members: set[str] = set()
    source_members: list[tuple[tarfile.TarInfo, bytes]] = []
    with tarfile.open(har_path, "r:gz") as source_har:
        for member in source_har.getmembers():
            file_object = source_har.extractfile(member) if member.isfile() else None
            data = file_object.read() if file_object is not None else b""
            if member.name in replacements:
                text = data.decode("utf-8")
                for old, new in replacements[member.name]:
                    text = replace_required(text, old, new, member.name)
                data = text.encode("utf-8")
                member.size = len(data)
                patched_members.add(member.name)
            source_members.append((member, data))
    missing_members = set(replacements) - patched_members
    if missing_members:
        raise RuntimeError(f"Flutter OHOS embedding HAR layout changed, missing members: {sorted(missing_members)}")
    rebuilt_har = har_path.with_suffix(har_path.suffix + ".tmp")
    with tarfile.open(rebuilt_har, "w:gz") as target_har:
        for member, data in source_members:
            if member.isfile():
                target_har.addfile(member, io.BytesIO(data))
            else:
                target_har.addfile(member)
    rebuilt_har.replace(har_path)


# Returns SDK compatibility and MethodChannel response fixes for the Flutter OHOS embedding.
def ohos_flutter_embedding_replacements() -> dict[str, list[tuple[str, str]]]:
    return {
        "package/src/main/ets/embedding/engine/systemchannels/PlatformChannel.ets": [
            (
                "            this.platform.platformMessageHandler.showSystemUiMode(mode);\n",
                "            this.platform.platformMessageHandler.showSystemUiMode(mode);\n"
                "            result.success(null);\n",
            ),
        ],
        "package/src/main/ets/embedding/ohos/KeyEventHandler.ets": [
            (
                "      // Use event.isCapsLockOn to check CapsLock state\n"
                "      const isCapsLockOn = event.isCapsLockOn !== undefined ? event.isCapsLockOn : false;",
                "      // Reads lock state through the public ArkUI modifier API.\n"
                "      const isCapsLockOn = this.getModifierKeyStateSafe(event, ['CapsLock']);",
            ),
            (
                "          // Use event.isNumLockOn to check NumLock state\n"
                "          const isNumLockOn = event.isNumLockOn !== undefined ? event.isNumLockOn : true; // Default to true if not available",
                "          // Reads lock state through the public ArkUI modifier API.\n"
                "          const isNumLockOn = this.getModifierKeyStateSafe(event, ['NumLock']);",
            ),
        ],
        "package/src/main/ets/embedding/ohos/PiPVisibilityBridge.ets": [
            (
                "      const mode = await window.getGlobalWindowMode();\n"
                "      return (mode & window.GlobalWindowMode.PIP) !== 0;",
                "      const windowModule = window as ESObject;\n"
                "      const mode = await windowModule.getGlobalWindowMode();\n"
                "      const globalWindowMode = windowModule.GlobalWindowMode as ESObject;\n"
                "      return (mode & (globalWindowMode.PIP as number)) !== 0;",
            ),
        ],
    }


# Replaces an expected source fragment and reports the member when the fragment is absent.
def replace_required(text: str, old: str, new: str, member_name: str) -> str:
    if new in text:
        return text
    if old not in text:
        raise RuntimeError(f"Flutter OHOS embedding source changed, patch fragment missing in {member_name}")
    return text.replace(old, new)


# Stages complete plugin packages so native modules retain sibling source paths.
def stage_ohos_flutter_plugins() -> list[str]:
    if not FLUTTER_PLUGINS_DEPENDENCIES.is_file():
        raise RuntimeError(f"Flutter plugin dependency graph is missing: {FLUTTER_PLUGINS_DEPENDENCIES}")
    graph = json.loads(FLUTTER_PLUGINS_DEPENDENCIES.read_text(encoding="utf-8"))
    ohos_plugins = graph.get("plugins", {}).get("ohos", [])
    plugin_names: list[str] = []
    for plugin in ohos_plugins:
        if plugin.get("native_build") is False:
            continue
        name = plugin["name"]
        source = Path(plugin["path"])
        destination = OHOS_STAGED_PLUGINS_DIR / name
        shutil.copytree(source, destination, dirs_exist_ok=True)
        patch_staged_ohos_plugin_hvigorfile(destination / "ohos")
        patch_staged_ohos_plugin_package(destination / "ohos")
        plugin_names.append(name)
    return plugin_names


# Rewrites one staged plugin Hvigor file to load tasks from the active Hvigor installation.
def patch_staged_ohos_plugin_hvigorfile(plugin_dir: Path) -> None:
    hvigorfile = plugin_dir / "hvigorfile.ts"
    content = hvigorfile.read_text(encoding="utf-8")
    import_template = "import { harTasks } from '@ohos/hvigor-ohos-plugin';"
    export_template = "export { harTasks } from '@ohos/hvigor-ohos-plugin';"
    new = """import path from 'path'

declare const require: {
    (id: string): unknown
    main: { filename: string }
    resolve(id: string, options: { paths: string[] }): string
}

interface OhosHvigorPluginModule {
    harTasks: unknown
}

/** Loads a package from the current hvigorw installation. */
function requireActiveHvigorPackage<T>(packageName: string): T {
    const modulePath = require.resolve(packageName, {
        paths: [path.dirname(require.main.filename)]
    })
    return require(modulePath) as T
}

const { harTasks } = requireActiveHvigorPackage<OhosHvigorPluginModule>('@ohos/hvigor-ohos-plugin')"""
    if import_template in content:
        hvigorfile.write_text(content.replace(import_template, new), encoding="utf-8")
        return
    if export_template in content:
        hvigorfile.write_text(
            content.replace(export_template, f"{new}\n\nexport {{ harTasks }};"),
            encoding="utf-8",
        )
        return
    else:
        raise RuntimeError(f"Unsupported OHOS plugin Hvigor file: {hvigorfile}")


# Rewrites one staged plugin package to consume the app-level Flutter HAR override.
def patch_staged_ohos_plugin_package(plugin_dir: Path) -> None:
    package_file = plugin_dir / "oh-package.json5"
    content = package_file.read_text(encoding="utf-8")
    package_file.write_text(
        re.sub(r'("@ohos/flutter_ohos"\s*:\s*)"[^"]*"', r'\1""', content),
        encoding="utf-8",
    )


# Writes OHOS package dependencies and overrides for Flutter and staged plugins.
def write_ohos_package_dependencies(plugin_names: list[str], mode: str) -> None:
    root_config = read_json_package(OHOS_ROOT_PACKAGE)
    root_dependencies = clean_generated_ohos_dependencies(root_config.get("dependencies", {}), "./")
    staged_plugins = OHOS_STAGED_PLUGINS_DIR.name
    root_dependencies.update(
        {
            "@ohos/flutter_ohos": f"file:./har/flutter_embedding_{mode}.har",
            **{platform.native_package: f"file:./har/{platform.native_har(mode)}" for platform in OhosTargetPlatform},
        }
    )
    for name in plugin_names:
        root_dependencies[name] = f"file:./{staged_plugins}/{name}/ohos"
    root_config["dependencies"] = root_dependencies

    root_overrides = clean_generated_ohos_dependencies(root_config.get("overrides", {}), "./")
    root_overrides.update(
        {
            "@ohos/flutter_ohos": f"file:./har/flutter_embedding_{mode}.har",
            **{platform.native_package: f"file:./har/{platform.native_har(mode)}" for platform in OhosTargetPlatform},
        }
    )
    for name in plugin_names:
        root_overrides[name] = f"file:./{staged_plugins}/{name}/ohos"
    root_config["overrides"] = root_overrides
    write_json_package(OHOS_ROOT_PACKAGE, root_config)

    entry_config = read_json_package(OHOS_ENTRY_PACKAGE)
    entry_dependencies = clean_generated_ohos_dependencies(entry_config.get("dependencies", {}), "../")
    staged_plugins = OHOS_STAGED_PLUGINS_DIR.name
    entry_dependencies.update(
        {
            "@ohos/flutter_ohos": f"file:../har/flutter_embedding_{mode}.har",
            **{platform.native_package: f"file:../har/{platform.native_har(mode)}" for platform in OhosTargetPlatform},
        }
    )
    for name in plugin_names:
        entry_dependencies[name] = f"file:../{staged_plugins}/{name}/ohos"
    entry_config["dependencies"] = entry_dependencies
    write_json_package(OHOS_ENTRY_PACKAGE, entry_config)


# Removes generated Flutter OHOS package links before writing the current plugin graph.
def clean_generated_ohos_dependencies(dependencies: dict, relative_prefix: str) -> dict:
    generated_values = {
        f"file:{relative_prefix}har/{name}"
        for mode in ("debug", "release")
        for name in (f"flutter_embedding_{mode}.har", *(target.native_har(mode) for target in OhosTargetPlatform))
    }
    generated_plugin_prefix = f"file:{relative_prefix}{OHOS_STAGED_PLUGINS_DIR.name}/"
    return {
        key: value
        for key, value in dependencies.items()
        if value not in generated_values and not str(value).startswith(generated_plugin_prefix)
    }


# Reads one JSON-compatible OHOS package file.
def read_json_package(path: Path) -> dict:
    return json.loads(path.read_text(encoding="utf-8"))


# Writes one JSON-compatible OHOS package file.
def write_json_package(path: Path, value: dict) -> None:
    path.write_text(json.dumps(value, indent=2, ensure_ascii=False) + "\n", encoding="utf-8")


# Returns the environment needed by Hvigor and included OHOS plugin modules.
def ohos_hvigor_env() -> dict[str, str]:
    env = os.environ.copy()
    local_app_data = env.get("LOCALAPPDATA")
    if not local_app_data:
        raise RuntimeError("LOCALAPPDATA is required for the Windows OpenHarmony build")
    env["PUB_CACHE"] = str(Path(local_app_data) / "Pub" / "Cache")
    npm = node_package_command("npm")
    completed = subprocess.run(
        [npm, "root", "-g"],
        check=True,
        stdout=subprocess.PIPE,
        stderr=subprocess.PIPE,
        text=True,
    )
    global_node_modules = completed.stdout.strip()
    if not global_node_modules:
        raise RuntimeError("npm root -g returned an empty path")
    existing_node_path = env.get("NODE_PATH")
    node_paths = [global_node_modules]
    if existing_node_path:
        node_paths.append(existing_node_path)
    env["NODE_PATH"] = os.pathsep.join(node_paths)
    sdk_dir = str(ohos_sdk_dir())
    env["DEVECO_SDK_HOME"] = sdk_dir
    env["OHOS_BASE_SDK_HOME"] = sdk_dir
    env["ohpmBin"] = str(OHOS_OHPM_ADAPTER)
    env["OHPM_REAL_BIN"] = str(ohpm_real_bin())
    return env


# Builds and stages the Rust OpenHarmony runtime bridge.
def build_ohos_rust_bridge(target: OhosTargetPlatform = OhosTargetPlatform.ARM64) -> None:
    from prepare_ohos_v8 import prepare as prepare_ohos_v8

    sdk_dir = ohos_sdk_dir()
    sdk_version = select_ohos_sdk_version(sdk_dir, target)
    native_dir = sdk_dir / sdk_version / "native"
    llvm_bin = native_dir / "llvm" / "bin"
    sysroot = native_dir / "sysroot"
    clang = executable_path(llvm_bin / "clang")
    llvm_ar = executable_path(llvm_bin / "llvm-ar")
    linker = Path(require_command("ld.lld"))
    libclang_dir = ensure_bindgen_libclang()
    clang_resource_dir = ohos_clang_resource_dir(native_dir)
    compiler_runtime = clang_resource_dir / "lib" / target.clang_target / "libclang_rt.builtins.a"
    cxx_runtime_dir = native_dir / "llvm" / "lib" / target.clang_target
    # The SDK's libc++.a/libc++.so are linker scripts, not archives.  Pass the
    # runtime through the normal -L/-l interface so lld expands those scripts
    # and selects the SDK's C++ ABI and unwind libraries in the right order.
    cxx_runtime = [
        cxx_runtime_dir / "libc++_static.a",
        cxx_runtime_dir / "libc++abi.a",
        cxx_runtime_dir / "libunwind.a",
    ]
    required_paths = [native_dir, sysroot, clang, llvm_ar, libclang_dir, clang_resource_dir, compiler_runtime, *cxx_runtime]
    missing = [path for path in required_paths if not path.exists()]
    if missing:
        raise RuntimeError("OpenHarmony native SDK is incomplete: " + ", ".join(str(path) for path in missing))
    verify_ohos_rust_link_libraries(sysroot, target)

    env = os.environ.copy()
    env["OPERIT_OHOS_V8_BUILD"] = str(
        prepare_ohos_v8(
            target.artifact_arch,
            from_source=os.environ.get("OPERIT_OHOS_V8_FROM_SOURCE") == "1",
        )
    )
    sysroot_arg = sysroot.as_posix()
    clang_resource_arg = clang_resource_dir.as_posix()
    bindgen_args = (
        f"--target={target.clang_target} "
        f"--sysroot={sysroot_arg} "
        f"-resource-dir={clang_resource_arg}"
    )
    cflags = f"--target={target.clang_target} --sysroot={sysroot_arg}"
    cargo_target = target.rust_target.replace("-", "_")
    env.update(
        {
            "RUSTFLAGS": (
                "-Awarnings "
                f"-C link-arg=--target={target.clang_target} "
                f"-C link-arg=--sysroot={sysroot_arg}"
            ),
            "OHOS_NATIVE_HOME": str(native_dir),
            f"CC_{cargo_target}": str(clang),
            f"CXX_{cargo_target}": str(executable_path(llvm_bin / "clang++")),
            f"AR_{cargo_target}": str(llvm_ar),
            f"CFLAGS_{cargo_target}": cflags,
            f"CXXFLAGS_{cargo_target}": cflags,
            f"CARGO_TARGET_{cargo_target.upper()}_LINKER": str(clang),
            f"CARGO_TARGET_{cargo_target.upper()}_AR": str(llvm_ar),
            "BINDGEN_EXTRA_CLANG_ARGS": bindgen_args,
            f"BINDGEN_EXTRA_CLANG_ARGS_{cargo_target}": bindgen_args,
            "LIBCLANG_PATH": str(libclang_dir),
        }
    )
    run(
        [
            "cargo",
            "rustc",
            "--lib",
            "--release",
            "--manifest-path",
            OHOS_BRIDGE_CRATE_DIR / "Cargo.toml",
            "--target",
            target.rust_target,
            "--",
            "-C",
            f"link-arg={compiler_runtime}",
            "-C",
            f"link-arg=-L{cxx_runtime_dir}",
            "-C",
            "link-arg=-lc++",
            "-C",
            "link-arg=-lc++abi",
            "-C",
            "link-arg=-lunwind",
            "-C",
            f"link-arg=--ld-path={linker}",
            "-C",
            "link-arg=-Wl,--no-undefined",
        ],
        cwd=OHOS_BRIDGE_CRATE_DIR,
        env=env,
    )
    runtime_dir = OHOS_BRIDGE_CRATE_DIR / "target" / target.rust_target / "release"
    for library_name in (OHOS_BRIDGE_LIBRARY_NAME, OHOS_ENGINE_LIBRARY_NAME):
        copy_required_file(runtime_dir / library_name, OHOS_PROJECT_DIR / "entry" / "libs" / target.abi / library_name)


# Returns the Clang resource directory shipped by the configured native SDK.
def ohos_clang_resource_dir(native_dir: Path) -> Path:
    clang_root = native_dir / "llvm" / "lib" / "clang"
    if not clang_root.exists():
        raise RuntimeError(f"OpenHarmony native SDK is incomplete: {clang_root}")
    versions = sorted(path for path in clang_root.iterdir() if path.is_dir())
    if len(versions) != 1:
        listed = ", ".join(str(path) for path in versions) or "none"
        raise RuntimeError(f"OpenHarmony native SDK must expose exactly one Clang resource directory: {listed}")
    return versions[0]


# Returns the OpenHarmony SDK directory from local.properties.
def ohos_sdk_dir() -> Path:
    properties = read_properties(OHOS_LOCAL_PROPERTIES)
    raw_path = properties.get("hwsdk.dir")
    if not raw_path:
        raise RuntimeError(f"OpenHarmony SDK path is missing in {OHOS_LOCAL_PROPERTIES}")
    return Path(raw_path.replace("\\\\", "\\"))


# Selects the OpenHarmony SDK version that can link the Rust native bridge.
def select_ohos_sdk_version(sdk_dir: Path, target: OhosTargetPlatform = OhosTargetPlatform.ARM64) -> str:
    installed_versions = sorted(
        path.name for path in sdk_dir.iterdir() if path.is_dir() and path.name.isdigit()
    )
    requested_versions = ohos_requested_sdk_versions()
    candidates = unique_values([*requested_versions, *installed_versions])
    checked: list[str] = []
    missing_link_libraries: list[str] = []
    for version in candidates:
        native_dir = sdk_dir / version / "native"
        if not native_dir.is_dir():
            checked.append(f"{version}: missing native SDK directory")
            continue
        sysroot = native_dir / "sysroot"
        missing = missing_ohos_rust_link_libraries(sysroot, target)
        if missing:
            missing_link_libraries.extend(str(path) for path in missing)
            checked.append(f"{version}: missing {', '.join(path.name for path in missing)}")
            continue
        return version
    details = "; ".join(checked) if checked else "no numeric SDK versions are installed"
    raise RuntimeError(
        ohos_sdk_link_error_message(sdk_dir, requested_versions, installed_versions, details, target)
    )


# Verifies that the configured OpenHarmony SDK matches the project API and native linker requirements.
def verify_ohos_sdk_preflight(target: OhosTargetPlatform = OhosTargetPlatform.ARM64) -> None:
    sdk_dir = ohos_sdk_dir()
    verify_ohos_hvigor_sdk_components(sdk_dir)
    patch_ohos_sdk_hms_share_api(sdk_dir)
    select_ohos_sdk_version(sdk_dir, target)


# Adds the HMS Share Kit module to every requested OpenHarmony SDK version that lacks it.
def patch_ohos_sdk_hms_share_api(sdk_dir: Path) -> None:
    for version in ohos_requested_sdk_versions():
        version_dir = sdk_dir / version
        if version_dir.is_dir():
            apply_ohos_sdk_hms_share_api_patch(version_dir)


# Copies the HMS Share Kit declaration and enables the hms prefix in one OpenHarmony SDK version.
def apply_ohos_sdk_hms_share_api_patch(version_dir: Path) -> None:
    declaration = version_dir / "ets" / "api" / OHOS_HMS_SHARE_DECLARATION_NAME
    if not declaration.is_file():
        source = OHOS_SDK_PATCH_DIR / OHOS_HMS_SHARE_DECLARATION_NAME
        if not source.is_file():
            raise RuntimeError(f"HMS Share Kit declaration patch source is missing: {source}")
        declaration.parent.mkdir(parents=True, exist_ok=True)
        shutil.copyfile(source, declaration)
        print(f"+ patched OpenHarmony SDK declaration: {declaration}", flush=True)
    loader = version_dir / "ets" / "build-tools" / "ets-loader" / "main.js"
    if not loader.is_file():
        raise RuntimeError(f"OpenHarmony ETS loader is missing: {loader}")
    content = loader.read_text(encoding="utf-8")
    patched = content
    for old, new in OHOS_ETS_LOADER_MODULE_PREFIX_PATCHES:
        if new in patched:
            continue
        if old not in patched:
            raise RuntimeError(
                f"OpenHarmony ETS loader changed, module prefix fragment missing in {loader}: {old.strip()}"
            )
        patched = patched.replace(old, new, 1)
    if patched == content:
        return
    backup = loader.with_name(loader.name + ".orig")
    if not backup.exists():
        shutil.copyfile(loader, backup)
    loader.write_text(patched, encoding="utf-8")
    print(f"+ patched OpenHarmony SDK ETS loader: {loader}", flush=True)


# Verifies SDK components required by the HarmonyOS Hvigor project configuration.
def verify_ohos_hvigor_sdk_components(sdk_dir: Path) -> None:
    requested_versions = ohos_requested_sdk_versions()
    missing: list[str] = []
    for version in requested_versions:
        version_dir = sdk_dir / version
        for component in OHOS_REQUIRED_SDK_COMPONENTS:
            component_dir = version_dir / component
            if not component_dir.is_dir():
                missing.append(f"{version}/{component}")
    if missing:
        installed_versions = sorted(
            path.name for path in sdk_dir.iterdir() if path.is_dir() and path.name.isdigit()
        )
        requested = ", ".join(requested_versions) if requested_versions else "none"
        installed = ", ".join(installed_versions) if installed_versions else "none"
        components = ", ".join(OHOS_REQUIRED_SDK_COMPONENTS)
        raise RuntimeError(
            f"HarmonyOS SDK components are incomplete for Hvigor: missing {', '.join(missing)}. "
            f"Project requested API versions: {requested}. Installed numeric SDK versions under "
            f"{sdk_dir}: {installed}. Install HarmonyOS SDK API {requested} with components: {components}."
        )


# Builds the OpenHarmony SDK native linker error with project and installed SDK context.
def ohos_sdk_link_error_message(
    sdk_dir: Path,
    requested_versions: list[str],
    installed_versions: list[str],
    details: str,
    target: OhosTargetPlatform = OhosTargetPlatform.ARM64,
) -> str:
    requested = ", ".join(requested_versions) if requested_versions else "none"
    installed = ", ".join(installed_versions) if installed_versions else "none"
    required_libraries = ", ".join(OHOS_REQUIRED_LINK_LIBRARY_NAMES)
    return (
        f"OpenHarmony SDK cannot link Rust target {target.rust_target}: {details}. "
        f"Project requested API versions: {requested}. Installed numeric SDK versions under "
        f"{sdk_dir}: {installed}. Install an OpenHarmony native SDK containing {required_libraries}."
    )


# Returns SDK versions named by environment and project build metadata.
def ohos_requested_sdk_versions() -> list[str]:
    versions: list[str] = []
    env_version = os.environ.get("OHOS_SDK_VERSION")
    if env_version:
        versions.append(env_version)
    api_version = ohos_project_api_version()
    if api_version:
        versions.append(api_version)
    return versions


# Reads the numeric OpenHarmony API version from build-profile.json5.
def ohos_project_api_version() -> str | None:
    if not OHOS_BUILD_PROFILE.is_file():
        return None
    content = OHOS_BUILD_PROFILE.read_text(encoding="utf-8")
    string_match = re.search(r'"compatibleSdkVersion"\s*:\s*"[^"]*\((\d+)\)"', content)
    if string_match is not None:
        return string_match.group(1)
    integer_match = re.search(r'"compatibleSdkVersion"\s*:\s*(\d+)', content)
    if integer_match is not None:
        return integer_match.group(1)
    return None


# Returns values without duplicates while preserving source order.
def unique_values(values: list[str]) -> list[str]:
    seen: set[str] = set()
    unique: list[str] = []
    for value in values:
        if value in seen:
            continue
        seen.add(value)
        unique.append(value)
    return unique


# Returns the platform executable path.
def executable_path(path: Path) -> Path:
    if os.name == "nt":
        return path.with_suffix(".exe")
    return path


# Returns the real ohpm executable used behind the Hvigor adapter.
def ohpm_real_bin() -> Path:
    ohpm = shutil.which("ohpm")
    if not ohpm:
        raise RuntimeError("ohpm executable is not available on PATH")
    return Path(ohpm)


# Verifies libraries required by Rust's OpenHarmony target are present in the SDK.
def verify_ohos_rust_link_libraries(sysroot: Path, target: OhosTargetPlatform = OhosTargetPlatform.ARM64) -> None:
    missing = missing_ohos_rust_link_libraries(sysroot, target)
    if missing:
        raise RuntimeError(
            "OpenHarmony SDK cannot link Rust target "
            f"{target.rust_target}; missing: {', '.join(str(path) for path in missing)}"
        )


OHOS_REQUIRED_LINK_LIBRARY_NAMES = ("libtime_service_ndk.so",)


# Returns missing Rust link libraries for one OpenHarmony sysroot.
def missing_ohos_rust_link_libraries(sysroot: Path, target: OhosTargetPlatform = OhosTargetPlatform.ARM64) -> list[Path]:
    lib_dir = sysroot / "usr" / "lib" / target.clang_target
    required_libraries = [lib_dir / name for name in OHOS_REQUIRED_LINK_LIBRARY_NAMES]
    return [path for path in required_libraries if not path.exists()]


# Ensures bindgen can load libclang on the current build host.
def ensure_bindgen_libclang() -> Path:
    platform_name = host_platform()
    if platform_name != "windows":
        raise RuntimeError(f"OpenHarmony bindgen libclang is not configured for {platform_name}")
    package_name = f"libclang.runtime.win-x64.{LIBCLANG_PACKAGE_VERSION}"
    tools_dir = REPO_ROOT / "target" / "operit-build-tools"
    package_dir = tools_dir / package_name
    libclang_dir = package_dir / "runtimes" / "win-x64" / "native"
    libclang = libclang_dir / "libclang.dll"
    if not libclang.exists():
        archive = tools_dir / f"{package_name}.nupkg"
        tools_dir.mkdir(parents=True, exist_ok=True)
        run(
            [
                "curl",
                "--fail",
                "--location",
                "--retry",
                "5",
                "--retry-all-errors",
                f"https://www.nuget.org/api/v2/package/libclang.runtime.win-x64/{LIBCLANG_PACKAGE_VERSION}",
                "--output",
                str(archive),
            ]
        )
        if package_dir.exists():
            import shutil

            shutil.rmtree(package_dir)
        package_dir.mkdir(parents=True, exist_ok=True)
        run(["tar", "-xf", str(archive), "-C", str(package_dir)])
    if not libclang.exists():
        raise RuntimeError(f"libclang.dll was not prepared at {libclang}")
    return libclang_dir


if __name__ == "__main__":
    try:
        raise SystemExit(main())
    except Exception as error:
        print(f"error: {error}", file=sys.stderr)
        raise SystemExit(1)
