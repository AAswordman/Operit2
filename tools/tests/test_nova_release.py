"""Nova release guards and audited SDK/signing glue without building an APK."""
import base64
import hashlib
import json
import os
from pathlib import Path
import sys
import subprocess
import tempfile
import unittest
from unittest.mock import patch
import zipfile

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "tools/build_scripts"))
import common
import nova_release_support as nova
import verify_nova_release as verify
import build_flutter_android as android


class NovaReleaseTests(unittest.TestCase):
    def test_sdk_patch_is_pinned_idempotent_and_rejects_drift(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            app = root / "app"
            app.mkdir()
            (app / ".fvmrc").write_text(json.dumps({"flutter": nova.FLUTTER_VERSION}))
            sdk = root / "sdk"
            tool = sdk / "packages/flutter_tools/gradle/src/main/kotlin/FlutterPluginUtils.kt"
            tool.parent.mkdir(parents=True)
            source = nova.MODE_ORIGINAL + '\n            return "profile"\n        }\n    }\n'
            tool.write_text(source)
            with patch.object(nova, "FLUTTER_APP_DIR", app), patch.object(nova, "FLUTTER_UTILS_SHA256", hashlib.sha256(source.encode()).hexdigest()):
                executable = str(sdk / "bin/flutter.bat")
                digest = nova.prepare_nova_flutter_sdk(executable)
                self.assertIn('if (buildType.name == "release")', tool.read_text())
                self.assertEqual(nova.prepare_nova_flutter_sdk(executable), digest)
                tool.write_text(tool.read_text() + "\nchanged")
                with self.assertRaisesRegex(ValueError, "unaudited"):
                    nova.prepare_nova_flutter_sdk(executable)

    def test_signing_json_and_gradle_properties_preserve_exact_values(self):
        with tempfile.TemporaryDirectory() as directory:
            release = Path(directory)
            values = {"ANDROID_RELEASE_KEYSTORE_BASE64": base64.b64encode(b"fixture-only-not-a-key").decode(),
                      "ANDROID_RELEASE_STORE_PASSWORD": " fake\\name \n", "ANDROID_RELEASE_KEY_ALIAS": " alias:=#! ",
                      "ANDROID_RELEASE_KEY_PASSWORD": "\\n:word\\\\path\t"}
            with patch.dict(os.environ, values), patch.object(nova, "RELEASE_DIR", release):
                nova.restore_signing()
                _, config = nova.read_signing_configuration()
                for name in values.keys() - {"ANDROID_RELEASE_KEYSTORE_BASE64"}:
                    self.assertEqual(config[name.removeprefix("ANDROID_")], values[name])
                path = release / "local.properties"
                common.write_properties(path, config)
                self.assertEqual(common.read_properties(path), config)
                with patch.dict(os.environ, {"ANDROID_RELEASE_KEY_ALIAS": ""}):
                    with self.assertRaisesRegex(ValueError, "Missing required"):
                        nova.restore_signing()

    def test_manifest_guard_rejects_split_code_wrong_identity_and_debug_dart(self):
        xml = '<manifest xmlns:android="http://schemas.android.com/apk/res/android" package="app.operit.test" android:versionCode="2080"><application android:debuggable="true"/></manifest>'
        self.assertEqual(verify.inspect_manifest(xml, 2080)["versionCode"], 2080)
        for invalid in [xml.replace("2080", "4080"), xml.replace("app.operit.test", "app.operit"), xml.replace('debuggable="true"', 'debuggable="false"')]:
            with self.assertRaises(ValueError):
                verify.inspect_manifest(invalid, 2080)
        with tempfile.TemporaryDirectory() as directory:
            apk = Path(directory) / "fixture.apk"
            with zipfile.ZipFile(apk, "w") as archive:
                for name in ["lib/arm64-v8a/libapp.so", "lib/arm64-v8a/liboperit_flutter_bridge.so"]:
                    archive.writestr(name, b"fixture")
            verify.inspect_archive(apk)
            with zipfile.ZipFile(apk, "a") as archive:
                archive.writestr("assets/flutter_assets/kernel_blob.bin", b"fixture")
            with self.assertRaisesRegex(ValueError, "debug Dart"):
                verify.inspect_archive(apk)

    def test_main_handles_unicode_manifest_and_writes_utf8_on_legacy_locale(self):
        xml = ('<?xml version="1.0" encoding="UTF-8"?>'
               '<manifest xmlns:android="http://schemas.android.com/apk/res/android" '
               'package="app.operit.test" android:versionCode="2080" android:versionName="2.0.0">'
               '<application android:debuggable="true" android:label="不丢数据"/></manifest>').encode("utf-8")
        self.assertIn(b"\x8d", xml)
        payload = xml
        real_run = subprocess.run
        real_write_text = Path.write_text
        fingerprint = "a" * 64
        commit = "b" * 40
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            dist = root / "dist"
            dist.mkdir()
            apk = dist / "operit2-app-android-arm64-v8a-fixture.apk"
            with zipfile.ZipFile(apk, "w") as archive:
                for name in ("lib/arm64-v8a/libapp.so", "lib/arm64-v8a/liboperit_flutter_bridge.so"):
                    archive.writestr(name, b"fixture")
            analyzer = root / "cmdline-tools/latest/bin/apkanalyzer.bat"
            analyzer.parent.mkdir(parents=True)
            analyzer.touch()
            database = root / "core/crates/persistence/store/src/db/AppDatabase.rs"
            database.parent.mkdir(parents=True)
            database.write_text("const DATABASE_VERSION: i32 = 34;\n", encoding="utf-8")

            def run_analyzer(command, **kwargs):
                self.assertEqual(command, [str(analyzer), "manifest", "print", str(apk)])
                # Execute a real byte-producing process. Emulate Windows' legacy
                # locale only when the caller requests implicit text decoding.
                if kwargs.get("text") or kwargs.get("universal_newlines"):
                    kwargs.setdefault("encoding", "cp1252")
                return real_run([sys.executable, "-c", "import sys; sys.stdout.buffer.write(" + repr(payload) + ")"], **kwargs)

            def write_with_legacy_default(path, text, encoding=None, **kwargs):
                return real_write_text(path, text, encoding=encoding or "cp1252", **kwargs)

            with (patch.object(sys, "argv", ["verify_nova_release.py", "--build-number", "2080"]),
                  patch.dict(os.environ, {"ANDROID_HOME": str(root)}),
                  patch.object(verify, "DIST_DIR", dist), patch.object(verify, "REPO_ROOT", root),
                  patch.object(verify.subprocess, "run", side_effect=run_analyzer),
                  patch.object(verify.subprocess, "check_output", side_effect=[
                      commit + "\n",
                      "fix: fixture subject\n\n## Changelog\n\nFixture change summary.\n"]),
                  patch.object(verify, "ensure_android_signing", return_value=fingerprint),
                  patch.object(verify, "verify_android_release_signatures") as signatures,
                  patch.object(verify, "prepare_nova_flutter_sdk", return_value="c" * 64),
                  patch.object(Path, "write_text", new=write_with_legacy_default)):
                self.assertEqual(verify.main(), 0)
                signatures.assert_called_once_with(apk, fingerprint)
                record = json.loads((dist / "nova-provenance.json").read_text(encoding="utf-8"))
                self.assertEqual(record["commit"], commit)
                self.assertEqual(record["applicationId"], "app.operit.test")
                self.assertEqual(record["versionCode"], 2080)
                self.assertEqual(record["sha256"], hashlib.sha256(apk.read_bytes()).hexdigest())
                self.assertIn("自用维护分支", (dist / "nova-release-notes.md").read_text(encoding="utf-8"))
                self.assertIn("Fixture change summary.", (dist / "nova-release-notes.md").read_text(encoding="utf-8"))
                self.assertEqual((dist / "SHA256SUMS").read_text(encoding="utf-8"), record["sha256"] + "  " + apk.name + "\n")
                for invalid in (xml.replace(b"2080", b"4080"), b"<manifest"):
                    payload = invalid
                    with self.subTest(manifest=invalid):
                        with self.assertRaises((ValueError, verify.ET.ParseError)):
                            verify.main()
                with patch.object(verify.subprocess, "run", side_effect=subprocess.CalledProcessError(1, [str(analyzer)])):
                    with self.assertRaises(subprocess.CalledProcessError):
                        verify.main()
                self.assertEqual(signatures.call_count, 1)

    def test_certificate_parser_supports_legacy_and_scheme_formats(self):
        fingerprint = "a" * 64
        other = "b" * 64
        outputs = [
            f"Signer #1 certificate SHA-256 digest: {fingerprint}",
            f"Signer #1 in lineage certificate SHA-256 digest: {fingerprint}",
            f"Signer (minSdkVersion=24, maxSdkVersion=27) certificate SHA-256 digest: {fingerprint}",
            f"V3.0 Signer (minSdkVersion=28, maxSdkVersion=32): certificate SHA-256 digest: {fingerprint}",
            f"V3.2 Signer: certificate SHA-256 digest: {fingerprint.upper()}\r\n",
        ]
        for output in outputs:
            with self.subTest(output=output):
                self.assertEqual(android.parse_apksigner_cert_digests(output), [fingerprint])
        noise = f"V2 Signer: public key SHA-256 digest: {other}\nSourceStamp Signer: certificate SHA-256 digest: {other}"
        self.assertEqual(android.parse_apksigner_cert_digests(noise), [])
        self.assertEqual(android.parse_apksigner_cert_digests(""), [])

    def test_signature_verification_checks_main_and_companion_and_fails_closed(self):
        fingerprint = "a" * 64
        valid = "\n".join(f"V{scheme} Signer: certificate SHA-256 digest: {fingerprint}" for scheme in ["2", "3", "3.1", "3.2"])
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            tools = root / "build-tools/36.0.0"
            tools.mkdir(parents=True)
            for name in ["apksigner", "apksigner.bat"]:
                (tools / name).touch()
            apk = root / "main.apk"
            with zipfile.ZipFile(apk, "w") as archive:
                archive.writestr("assets/companions/operit-accessibility.apk", b"fixture-not-an-apk")
            def result(output, code=0):
                return subprocess.CompletedProcess([], code, stdout=output, stderr="fixture failure" if code else "")
            with patch.object(android, "read_properties", return_value={"sdk.dir": str(root)}):
                with patch.object(android.subprocess, "run", return_value=result(valid)) as run:
                    android.verify_android_release_signatures(apk, fingerprint.upper())
                    self.assertEqual(run.call_count, 2)
                    self.assertEqual(Path(run.call_args_list[0].args[0][-1]).name, "main.apk")
                    self.assertEqual(Path(run.call_args_list[1].args[0][-1]).name, "operit-accessibility.apk")
                for invalid in ["", valid + "\nV3 Signer: certificate SHA-256 digest: " + "b" * 64]:
                    with self.subTest(invalid=invalid), patch.object(android.subprocess, "run", side_effect=[result(valid), result(invalid)]):
                        with self.assertRaisesRegex(RuntimeError, "certificate does not match"):
                            android.verify_android_release_signatures(apk, fingerprint)
                with patch.object(android.subprocess, "run", return_value=result(valid, 1)):
                    with self.assertRaisesRegex(RuntimeError, "Invalid Android APK signature"):
                        android.verify_android_release_signatures(apk, fingerprint)

    def test_nova_build_passes_case_sensitive_gradle_properties_as_flutter_args(self):
        with patch.object(sys, "argv", [
            "build_flutter_android.py", "--nova-release", "--impeller-backend", "vulkan",
        ]):
            args = android.parse_args()
        command = android.flutter_android_build_command("flutter", args)
        self.assertEqual(command, [
            "flutter", "build", "apk", "--release", "--target-platform", "android-arm64",
            "--android-project-arg=operitRuntime=app", "--dart-define=OPERIT_CHAT_MESSAGE_PROJECTION=false",
            "--android-project-arg=operitApplicationId=app.operit.test",
            "--android-project-arg=operitDebuggableRelease=true",
            "--android-project-arg=operitImpellerBackend=vulkan",
        ])
        self.assertNotIn("--split-per-abi", command)
        args.nova_release = False
        ordinary = android.flutter_android_build_command("flutter", args)
        self.assertNotIn("--android-project-arg=operitDebuggableRelease=true", ordinary)
        self.assertIn("--android-project-arg=operitImpellerBackend=vulkan", ordinary)
        self.assertIn("--split-per-abi", ordinary)

    def test_nova_cannot_skip_signing(self):
        with patch.object(sys, "argv", ["build_flutter_android.py", "--nova-release", "--skip-signing"]):
            with self.assertRaisesRegex(ValueError, "cannot bypass"):
                android.main()


if __name__ == "__main__":
    unittest.main()