"""Check Huawei distribution admission before compiling or uploading artifacts."""

import json
from pathlib import Path
import sys
import struct
import tempfile
import unittest
from unittest.mock import patch
import zipfile

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "build_scripts"))
import build_flutter_ohos as build


class HuaweiDistributionTest(unittest.TestCase):
    # Creates unsigned test metadata; the SDK verifier is mocked only in these tests.
    def setUp(self):
        self.temporary = tempfile.TemporaryDirectory()
        self.addCleanup(self.temporary.cleanup)
        self.root = Path(self.temporary.name)
        (self.root / "entry/src/main").mkdir(parents=True)
        (self.root / "AppScope").mkdir()
        (self.root / "entry/src/main/module.json5").write_text(json.dumps({
            "module": {"requestPermissions": [
                {"name": "ohos.permission.INTERNET"},
                {"name": "ohos.permission.READ_PASTEBOARD"},
                {"name": "ohos.permission.FILE_ACCESS_PERSIST"},
            ]},
        }))
        (self.root / "AppScope/app.json5").write_text(json.dumps({
            "app": {"bundleName": "app.operit.hm"},
        }))
        (self.root / "profile.p7b").write_bytes(b"test profile")
        self.properties = self.root / "signing.properties"
        self.properties.write_text("OHOS_PROFILE_FILE=profile.p7b\n")
        self.profile = {
            "type": "release", "app-distribution-type": "app_gallery",
            "issuer": "app_gallery", "bundle-info": {"bundle-name": "app.operit.hm"},
            "acls": {"allowed-acls": [
                "ohos.permission.READ_PASTEBOARD", "ohos.permission.FILE_ACCESS_PERSIST",
            ]},
        }
        self.verified = True

    # Emits a deterministic SDK verification response for admission tests.
    def verify(self, command):
        output = Path(command[command.index("-outFile") + 1])
        output.write_text(json.dumps({
            "verifiedPassed": self.verified, "content": json.dumps(self.profile),
        }))

    # Runs admission against isolated application metadata and verifier output.
    def validate(self):
        with patch.object(build, "OHOS_PROJECT_DIR", self.root), \
                patch.object(build, "ohos_sdk_toolchains_lib_dir", return_value=self.root), \
                patch.object(build, "run_ohos_signing_command", side_effect=self.verify):
            build.validate_huawei_release_profile(self.properties)

    # Accepts the Huawei identity with all release-only ACL grants present.
    def test_accepts_complete_distribution_profile(self):
        self.validate()

    # Catches the Preview 53 regression despite the permission's normal local APL.
    def test_rejects_missing_persistent_file_acl(self):
        self.profile["acls"]["allowed-acls"].remove("ohos.permission.FILE_ACCESS_PERSIST")
        with self.assertRaisesRegex(RuntimeError, "FILE_ACCESS_PERSIST"):
            self.validate()

    # Prevents custom OpenHarmony release signing from being uploaded as Huawei signing.
    def test_rejects_custom_distribution_identity(self):
        self.profile["issuer"] = "OpenHarmony"
        with self.assertRaisesRegex(RuntimeError, "Huawei app_gallery"):
            self.validate()

    # Prevents a different app's valid profile from passing admission.
    def test_rejects_wrong_bundle(self):
        self.profile["bundle-info"]["bundle-name"] = "app.other"
        with self.assertRaisesRegex(RuntimeError, "bundle"):
            self.validate()

    # Does not trust profile contents when cryptographic verification fails.
    def test_rejects_invalid_signature(self):
        self.verified = False
        with self.assertRaisesRegex(RuntimeError, "signature verification failed"):
            self.validate()


class HuaweiAppPackagingTest(unittest.TestCase):
    # Preserves complete signed HAP bytes without forcing ordinary entries into ZIP64.
    def test_preserves_hap_and_standard_zip_headers(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            hap, app = root / "signed.hap", root / "bundle.app"
            metadata = json.dumps({"packages": [{"name": "entry-default"}]}).encode()
            with zipfile.ZipFile(hap, "w") as archive:
                archive.writestr("pack.info", metadata)
                archive.writestr("module.json", b"{}")
            with hap.open("ab") as payload:
                payload.write(b"test-signature-trailer")

            # Models the SDK packer's layout while changing the embedded HAP bytes.
            def pack(command):
                destination = Path(command[command.index("--out-path") + 1])
                with zipfile.ZipFile(destination, "w") as archive:
                    archive.writestr("pack.info", metadata)
                    archive.writestr("entry-default.hap", b"rewritten by packer")

            with patch.object(build, "run", side_effect=pack), \
                    patch.object(build, "ohos_sdk_toolchains_lib_dir", return_value=root):
                build.package_ohos_app(hap, app)
            with zipfile.ZipFile(app) as archive, app.open("rb") as payload:
                self.assertEqual(archive.read("entry-default.hap"), hap.read_bytes())
                for entry in archive.infolist():
                    payload.seek(entry.header_offset)
                    header = struct.unpack("<4s5H3I2H", payload.read(30))
                    self.assertNotEqual(header[7], 0xFFFFFFFF)
                    self.assertNotEqual(header[8], 0xFFFFFFFF)


if __name__ == "__main__":
    unittest.main()
