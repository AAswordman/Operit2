#!/usr/bin/env python3
"""Fail closed on Nova APK identity and publish non-secret build provenance."""
from __future__ import annotations

import argparse
import hashlib
import json
import os
from pathlib import Path
import re
import subprocess
import xml.etree.ElementTree as ET
import zipfile

from common import ANDROID_LOCAL_PROPERTIES, DIST_DIR, REPO_ROOT, read_properties
from build_flutter_android import ensure_android_signing, verify_android_release_signatures
from nova_release_support import FLUTTER_VERSION, prepare_nova_flutter_sdk

ANDROID = "{http://schemas.android.com/apk/res/android}"
BASELINE = "b5b9ee9d61439addc249d92524a6c6a071cc9629"


def inspect_manifest(text: str | bytes, build_number: int) -> dict:
    """Check compiled manifest fields rather than trusting workflow environment values."""
    root = ET.fromstring(text)
    app = root.find("application")
    if root.get("package") != "app.operit.test":
        raise ValueError("Nova APK must retain applicationId app.operit.test")
    if root.get(ANDROID + "versionCode") != str(build_number):
        raise ValueError("Nova APK versionCode does not match the requested build number")
    if app is None or app.get(ANDROID + "debuggable") != "true":
        raise ValueError("Nova release must retain the debuggable rescue channel")
    return {"applicationId": root.get("package"), "versionCode": build_number,
            "versionName": root.get(ANDROID + "versionName"), "debuggable": True}


def inspect_archive(apk: Path) -> None:
    """Require both release/AOT and the Rust bridge in the packaged arm64 payload."""
    with zipfile.ZipFile(apk) as archive:
        names = set(archive.namelist())
    for name in ("lib/arm64-v8a/libapp.so", "lib/arm64-v8a/liboperit_flutter_bridge.so"):
        if name not in names:
            raise ValueError(f"Nova release is missing its AOT/native payload: {name}")
    if "assets/flutter_assets/kernel_blob.bin" in names:
        raise ValueError("Nova APK contains a debug Dart kernel instead of an AOT-only release")


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--build-number", required=True, type=int)
    args = parser.parse_args()
    apks = list(DIST_DIR.glob("operit2-app-android-arm64-v8a-*.apk"))
    if len(apks) != 1:
        raise ValueError("Nova verification requires exactly one versioned APK")
    apk = apks[0]
    sdk = os.environ.get("ANDROID_HOME") or os.environ.get("ANDROID_SDK_ROOT")
    if not sdk:
        sdk = read_properties(ANDROID_LOCAL_PROPERTIES).get("sdk.dir")
    if not sdk:
        raise ValueError("Android SDK is required to inspect the compiled manifest")
    analyzer = next(iter(Path(sdk).glob("cmdline-tools/latest/bin/apkanalyzer*")), None)
    if analyzer is None:
        raise ValueError("Android SDK apkanalyzer is unavailable")
    # Keep XML bytes intact: Windows locale decoding can fail on manifest labels.
    result = subprocess.run([str(analyzer), "manifest", "print", str(apk)],
                            capture_output=True, check=True)
    identity = inspect_manifest(result.stdout, args.build_number)
    inspect_archive(apk)
    signer = ensure_android_signing()
    verify_android_release_signatures(apk, signer)
    flutterPatchHash = prepare_nova_flutter_sdk(str(REPO_ROOT / "apps/flutter/app/.fvm/flutter_sdk/bin/flutter"))
    database = (REPO_ROOT / "core/crates/persistence/store/src/db/AppDatabase.rs").read_text(encoding="utf-8")
    if not re.search(r"const DATABASE_VERSION: i32 = 34;", database):
        raise ValueError("Nova source must retain DB34 compatibility")
    sha = subprocess.check_output(["git", "rev-parse", "HEAD"], cwd=REPO_ROOT, text=True).strip()
    # Surface the commit's Changelog section in the release body so users see
    # what changed without opening the commit page.
    changelog = ""
    try:
        message = subprocess.check_output(
            ["git", "log", "-1", "--format=%B", "HEAD"], cwd=REPO_ROOT, text=True,
            encoding="utf-8", errors="replace")
        match = re.search(r"^##?\s*Changelog\s*\n(.*)", message,
                          re.MULTILINE | re.DOTALL | re.IGNORECASE)
        if match:
            changelog = match.group(1).strip()
    except (subprocess.CalledProcessError, OSError):
        pass  # Release notes must still publish when the message is unavailable.
    with apk.open("rb") as stream:
        digest = hashlib.file_digest(stream, "sha256").hexdigest()
    record = {**identity, "databaseVersion": 34, "commit": sha, "upstreamBaseline": BASELINE,
              "sha256": digest, "apk": apk.name, "bytes": apk.stat().st_size,
              "signerCertificateSha256": signer, "accessibilitySignerCertificateSha256": signer,
              "flutterVersion": FLUTTER_VERSION, "flutterGradleModePatchSha256": flutterPatchHash,
              "signatureVerification": "apksigner verified final APK and embedded accessibility against the configured release certificate",
              "runUrl": f"{os.environ.get('GITHUB_SERVER_URL', 'https://github.com')}/{os.environ.get('GITHUB_REPOSITORY', '')}/actions/runs/{os.environ.get('GITHUB_RUN_ID', '')}"}
    (DIST_DIR / "nova-provenance.json").write_text(json.dumps(record, indent=2) + "\n", encoding="utf-8")
    (DIST_DIR / "SHA256SUMS").write_text(f"{digest}  {apk.name}\n", encoding="utf-8")
    (DIST_DIR / "nova-release-notes.md").write_text(
        f"自用维护分支 `fork/nova` · build {args.build_number}\n\n"
        f"- Commit: `{sha}`\n- 上游固定基线: `{BASELINE}`\n"
        "- 身份: `app.operit.test` / Operit Nova；用户 release 签名，不使用 debug keystore。\n"
        "- 保留 DB34、Dart AOT、Rust release 及 debuggable 自救通道。仅供自用预发布。\n"
        "- 已合入与待适配功能详见源码 `docs/fork/nova-integration.md`，不宣称所有历史优化均已完成。\n"
        f"- APK SHA256: `{digest}`\n- Release certificate SHA256: `{signer}`\n- CI: {record['runUrl']}\n\n"
        + (f"## 本次更新\n\n{changelog}\n\n" if changelog else "")
        + "本次仅发布 APK，不自动覆盖当前安装；新包尚无装机压力测试结论。\n", encoding="utf-8")
    print(json.dumps(record, indent=2))
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
