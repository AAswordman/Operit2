#!/usr/bin/env python3
from app_build_options import add_app_build_options, apply_app_build_options, flutter_build_options

import argparse
import hashlib
import os
import re
import subprocess
import sys
import zipfile
from pathlib import Path
from tempfile import TemporaryDirectory

from android_native_pages import verify_apk
from nova_release_support import prepare_nova_flutter_sdk, read_signing_configuration
from common import (
    ANDROID_LOCAL_PROPERTIES,
    DIST_DIR,
    FLUTTER_APP_DIR,
    RELEASE_DIR,
    release_asset_name,
    copy_required_file,
    flutter_command,
    flutter_pub_get,
    generate_dart_proxy_artifacts,
    prepare_plugin_assets,
    read_properties,
    require_command,
    run,
    write_properties,
)


# Configures Gradle signing and returns the certificate of the selected release key.
def ensure_android_signing() -> str:
    signing_properties, signing = read_signing_configuration()
    local = read_properties(ANDROID_LOCAL_PROPERTIES)
    local["RELEASE_STORE_FILE"] = str(android_release_store_file(signing, signing_properties))
    for key in (
        "RELEASE_STORE_PASSWORD",
        "RELEASE_KEY_ALIAS",
        "RELEASE_KEY_PASSWORD",
    ):
        if key not in signing:
            raise RuntimeError(f"Android signing property missing from {signing_properties}: {key}")
        local[key] = signing[key]
    write_properties(ANDROID_LOCAL_PROPERTIES, local)
    certificate = subprocess.run(
        [
            require_command("keytool"), "-exportcert", "-keystore", local["RELEASE_STORE_FILE"],
            "-alias", signing["RELEASE_KEY_ALIAS"], "-storepass:env", "OPERIT_KEYTOOL_STORE_PASSWORD",
        ],
        env={**os.environ, "OPERIT_KEYTOOL_STORE_PASSWORD": signing["RELEASE_STORE_PASSWORD"]},
        check=True,
        stdout=subprocess.PIPE,
    ).stdout
    return hashlib.sha256(certificate).hexdigest()


# Configures Android Gradle to use the project Flutter SDK selected by FVM.
def configure_android_flutter_sdk(flutter: str) -> None:
    flutter_sdk = Path(flutter).parent.parent
    local = read_properties(ANDROID_LOCAL_PROPERTIES)
    local["flutter.sdk"] = str(flutter_sdk)
    write_properties(ANDROID_LOCAL_PROPERTIES, local)


# Reads the Android release keystore path from signing properties.
def android_release_store_file(signing: dict[str, str], signing_properties: Path) -> Path:
    key = "RELEASE_STORE_FILE"
    value = signing.get(key)
    if not value:
        raise RuntimeError(f"Android signing property missing from {signing_properties}: {key}")
    store_file = Path(value)
    if not store_file.is_absolute():
        store_file = signing_properties.parent / store_file
    if not store_file.is_file():
        raise RuntimeError(f"Android release keystore not found: {store_file}")
    return store_file


def parse_args() -> argparse.Namespace:
    parser = argparse.ArgumentParser(description="Build the Operit2 Android Flutter app.")
    parser.add_argument("--build-name")
    parser.add_argument("--build-number")
    parser.add_argument("--enforce-lockfile", action="store_true")
    parser.add_argument("--skip-proxy-generation", action="store_true")
    parser.add_argument("--skip-signing", action="store_true")
    parser.add_argument("--nova-release", action="store_true", help="Audited single-ABI AOT release with the Nova rescue channel")
    parser.add_argument(
        "--impeller-backend",
        choices=["vulkan", "opengles"],
        help="Force an Impeller rendering backend in the packaged APK; default keeps engine autoselection",
    )
    parser.add_argument("--dist-dir", type=Path, default=DIST_DIR)
    add_app_build_options(parser)
    return parser.parse_args()


def flutter_android_project_args(args: argparse.Namespace) -> list[str]:
    """Pass case-sensitive Gradle project names through Flutter's CLI, not Windows env."""
    options = []
    if args.nova_release:
        options.extend([
            "--android-project-arg=operitApplicationId=app.operit.test",
            "--android-project-arg=operitDebuggableRelease=true",
        ])
    if args.impeller_backend:
        options.append(f"--android-project-arg=operitImpellerBackend={args.impeller_backend}")
    return options


def flutter_android_build_command(flutter: str, args: argparse.Namespace) -> list[str]:
    """Build the Flutter CLI invocation, including case-sensitive Nova Gradle properties."""
    command = [
        flutter,
        "build",
        "apk",
        "--release",
        "--target-platform",
        "android-arm64",
        "--android-project-arg=operitRuntime=app",
    ]
    if not args.nova_release:
        command.append("--split-per-abi")
    command.extend(flutter_build_options(args))
    command.extend(flutter_android_project_args(args))
    if args.build_name:
        command.extend(["--build-name", args.build_name])
    if args.build_number:
        command.extend(["--build-number", args.build_number])
    return command


# Rejects release APKs whose terminal assets do not match the requested ABI.
def verify_android_runtime_assets(apk_path: Path, abi: str) -> None:
    prefix = "assets/android-runtime/"
    with zipfile.ZipFile(apk_path) as archive:
        if "assets/operit-android-module.json" in archive.namelist():
            raise RuntimeError("Ordinary Android App release must not contain the module runtime")
        asset_names = {
            entry.filename for entry in archive.infolist()
            if not entry.is_dir() and entry.filename.startswith(prefix)
        }
    packaged_abis = {name[len(prefix):].split("/", 1)[0] for name in asset_names}
    if packaged_abis != {abi}:
        raise RuntimeError(
            f"Android APK runtime asset ABIs must be exactly {abi}: "
            f"{sorted(packaged_abis)} ({apk_path})"
        )
    required_assets = {
        f"{prefix}{abi}/rootfs.tar.gz.bin",
        f"{prefix}{abi}/rootfs.tar.gz.bin.sha256",
    }
    missing_assets = required_assets - asset_names
    if missing_assets:
        raise RuntimeError(
            f"Android APK is missing required runtime assets: {sorted(missing_assets)} ({apk_path})"
        )


# Verifies the sole signing certificate of the final APK and its embedded companion.
def verify_android_release_signatures(apk_path: Path, expected_signer: str) -> None:
    sdk = read_properties(ANDROID_LOCAL_PROPERTIES).get("sdk.dir")
    if not sdk:
        raise RuntimeError("Android SDK path is required to verify release APK signatures")
    tool = "apksigner.bat" if os.name == "nt" else "apksigner"
    signers = sorted(
        Path(sdk).glob(f"build-tools/*/{tool}"),
        key=lambda path: tuple(map(int, re.findall(r"\d+", path.parent.name))),
    )
    if not signers:
        raise RuntimeError(f"Android SDK Build Tools with {tool} not found in {sdk}")
    with TemporaryDirectory(prefix="operit-apk-signatures-") as directory:
        companion = Path(directory) / "operit-accessibility.apk"
        with zipfile.ZipFile(apk_path) as archive:
            companion.write_bytes(archive.read("assets/companions/operit-accessibility.apk"))
        for apk in (apk_path, companion):
            result = subprocess.run(
                [str(signers[-1]), "verify", "--print-certs", str(apk)],
                capture_output=True,
                text=True,
            )
            if result.returncode:
                raise RuntimeError(f"Invalid Android APK signature in {apk.name}: {result.stderr.strip()}")
            certificates = parse_apksigner_cert_digests(result.stdout)
            if set(certificates) != {expected_signer.lower()}:
                raise RuntimeError(f"Android APK signing certificate does not match the configured release key: {apk.name}")


# Accept legacy and per-scheme certificate output, never public-key/SourceStamp lines.
_APKSIGNER_CERT_LINE = re.compile(
    r"^(?:Signer(?:\s+#\d+(?:\s+in\s+lineage)?)?|V[\d.]+\s+Signer(?::|\b))"
    r"(?:\s*\([^)]*\))?:?\s+certificate\s+SHA-256\s+digest:\s*([0-9a-fA-F]{64})\s*$"
)


def parse_apksigner_cert_digests(output: str) -> list[str]:
    digests = []
    for line in output.splitlines():
        match = _APKSIGNER_CERT_LINE.match(line.strip())
        if match:
            digests.append(match.group(1).lower())
    return digests


# Publishes the APK with the shared full release version in its filename.
def publish_android_apk(apk_path: Path, dist_dir: Path) -> Path:
    destination = dist_dir / release_asset_name("app", "android", "arm64-v8a", "apk")
    copy_required_file(apk_path, destination)
    print(f"Android APK: {destination}", flush=True)
    return destination


# Builds and verifies the ABI-specific Android release before publishing it.
def main() -> int:
    args = parse_args()
    if args.nova_release and args.skip_signing:
        raise ValueError("Nova release cannot bypass release signing")
    apply_app_build_options(args)
    prepare_plugin_assets(flutter_assets=True)
    expected_signer = None if args.skip_signing else ensure_android_signing()
    flutter = flutter_command()
    if args.nova_release:
        patchHash = prepare_nova_flutter_sdk(flutter)
        print(f"Nova audited Flutter AOT mode patch SHA-256: {patchHash}", flush=True)
    configure_android_flutter_sdk(flutter)
    require_command("cargo")
    if not args.skip_proxy_generation:
        generate_dart_proxy_artifacts()
    flutter_pub_get(enforce_lockfile=args.enforce_lockfile)
    # Omit `--no-pub` on purpose: this build rewrites GeneratedPluginRegistrant.java
    # for release mode, dropping dev-only plugins (integration_test) that
    # `flutter pub get` leaves in. Gradle excludes dev-dependency modules from release
    # builds, so a registrant written by pub get alone cannot resolve those classes.
    command = flutter_android_build_command(flutter, args)
    run(command, cwd=FLUTTER_APP_DIR)

    apk_dir = FLUTTER_APP_DIR / "build" / "app" / "outputs" / "flutter-apk"
    apk_path = apk_dir / ("app-release.apk" if args.nova_release else "app-arm64-v8a-release.apk")
    verify_android_runtime_assets(apk_path, "arm64-v8a")
    verify_apk(apk_path)
    if expected_signer is not None:
        verify_android_release_signatures(apk_path, expected_signer)
    publish_android_apk(apk_path, args.dist_dir)
    return 0


if __name__ == "__main__":
    try:
        raise SystemExit(main())
    except Exception as error:
        print(f"error: {error}", file=sys.stderr)
        raise SystemExit(1)
