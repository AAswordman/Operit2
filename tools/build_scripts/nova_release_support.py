"""Explicit Nova-only build support; never weakens upstream release signing."""
from __future__ import annotations
import argparse
import base64
import hashlib
import json
import os
from pathlib import Path
from common import FLUTTER_APP_DIR, RELEASE_DIR, REPO_ROOT, read_properties

FLUTTER_VERSION = "3.41.10-ohos-0.0.2-beta.operit.16"
FLUTTER_UTILS_SHA256 = "cddde93e9701ab04abf95b8915b69e0edaa34355220cd34cad0e1ec4b877e72c"
MODE_ORIGINAL = '''    internal fun buildModeFor(buildType: BuildType): String {
        if (buildType.name == "profile") {'''
MODE_PATCHED = '''    internal fun buildModeFor(buildType: BuildType): String {
        // Nova keeps Android's debuggable rescue channel without switching Dart to debug.
        if (buildType.name == "release") {
            return "release"
        }
        if (buildType.name == "profile") {'''


def prepare_nova_flutter_sdk(flutter: str) -> str:
    """Patch only the audited pinned Gradle mode selector; fail on any SDK drift."""
    version = json.loads((FLUTTER_APP_DIR / ".fvmrc").read_text())["flutter"]
    if version != FLUTTER_VERSION:
        raise ValueError("Nova Flutter mode patch needs review for the new SDK version")
    path = Path(flutter).resolve().parent.parent / "packages/flutter_tools/gradle/src/main/kotlin/FlutterPluginUtils.kt"
    source = path.read_text(encoding="utf-8")
    original = source.replace(MODE_PATCHED, MODE_ORIGINAL)
    if hashlib.sha256(original.encode()).hexdigest() != FLUTTER_UTILS_SHA256 or original.count(MODE_ORIGINAL) != 1:
        raise ValueError("Nova Flutter mode patch rejected an unaudited Gradle plugin")
    patched = original.replace(MODE_ORIGINAL, MODE_PATCHED)
    if source != patched:
        path.write_text(patched, encoding="utf-8", newline="\n")
    return hashlib.sha256(patched.encode()).hexdigest()


def read_signing_configuration() -> tuple[Path, dict[str, str]]:
    """JSON preserves exact CI secret values; existing upstream properties remain supported."""
    directory = RELEASE_DIR / "secrets"
    path = directory / "android-signing.json"
    if path.is_file():
        values = json.loads(path.read_text(encoding="utf-8"))
        if not isinstance(values, dict) or not all(isinstance(key, str) and isinstance(value, str) for key, value in values.items()):
            raise ValueError("Invalid Android signing JSON")
        return path, values
    path = directory / "android-signing.properties"
    if not path.is_file():
        raise RuntimeError("Android release signing configuration is missing")
    return path, read_properties(path)


def restore_signing() -> None:
    """Restore secrets without shell interpolation, lossy properties or logging values."""
    names = ["ANDROID_RELEASE_KEYSTORE_BASE64", "ANDROID_RELEASE_STORE_PASSWORD", "ANDROID_RELEASE_KEY_ALIAS", "ANDROID_RELEASE_KEY_PASSWORD"]
    missing = [name for name in names if not os.environ.get(name, "").strip()]
    if missing:
        raise ValueError("Missing required GitHub Actions secrets: " + ", ".join(missing))
    directory = RELEASE_DIR / "secrets"
    directory.mkdir(parents=True, exist_ok=True)
    keystore = base64.b64decode(os.environ[names[0]], validate=True)
    if not keystore:
        raise ValueError("Release keystore must not be empty")
    (directory / "operit2-release.keystore").write_bytes(keystore)
    values = {"RELEASE_STORE_FILE": "operit2-release.keystore", **{
        key.removeprefix("ANDROID_"): os.environ[key] for key in names[1:]}}
    (directory / "android-signing.json").write_text(json.dumps(values), encoding="utf-8")
    print("Restored the configured Android release signing material")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--restore-signing", action="store_true", required=True)
    parser.parse_args()
    restore_signing()
