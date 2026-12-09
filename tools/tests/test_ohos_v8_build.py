"""Check OHOS cache identity, nested archive installation and dependency isolation."""
import json
from pathlib import Path
import sys
import tempfile
import unittest
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "build_scripts"))
import prepare_ohos_v8 as ohos
import package_v8_prebuilt as packager
import v8_prebuilt as prebuilt


class OhosV8BuildTests(unittest.TestCase):
    """Keep a mismatched or corrupted engine out of the release build."""

    def setUp(self):
        """Create a small cache with the same manifest contract as a source build."""
        self.temporary = tempfile.TemporaryDirectory()
        self.addCleanup(self.temporary.cleanup)
        self.directory = Path(self.temporary.name) / "build/arm64"
        (self.directory / "obj").mkdir(parents=True)
        for name in ohos.ARCHIVES:
            (self.directory / "obj" / name).write_bytes(b"!<arch>\n" + name.encode())
        (self.directory / "args.gn").write_text('target_os = "ohos"\n')
        self.manifest = {
            "configuration": ohos.configuration("arm64"),
            "target": "arm64", "v8_revision": ohos.V8_REVISION,
            "bridge_sha256": ohos.source_digest(ohos.BRIDGE),
            "recipe_sha256": ohos.source_digest(Path(ohos.__file__)),
            "archives": {name: ohos.digest(self.directory / "obj" / name) for name in ohos.ARCHIVES},
        }
        self.write_manifest()

    def write_manifest(self):
        """Write the exact test manifest used by cache validation."""
        (self.directory / "operit-build.json").write_text(json.dumps(self.manifest))

    def test_corruption_and_configuration_changes_reject_cached_engine(self):
        """Require content hashes and engine feature identity to match together."""
        self.assertTrue(ohos.valid_build(self.directory, "arm64"))
        archive = self.directory / "obj" / ohos.ARCHIVES[0]
        archive.write_bytes(b"corrupted")
        self.assertFalse(ohos.valid_build(self.directory, "arm64"))
        self.manifest["archives"][ohos.ARCHIVES[0]] = ohos.digest(archive)
        self.manifest["configuration"]["gn"]["v8_enable_lite_mode"] = True
        self.write_manifest()
        self.assertFalse(ohos.valid_build(self.directory, "arm64"))

    def test_cache_miss_downloads_and_never_starts_source_build(self):
        """Keep normal application packaging on the explicit prebuilt dependency path."""
        with patch.object(ohos, "cache_root", return_value=Path(self.temporary.name) / "empty"), \
             patch.object(ohos, "install_prebuilt") as install, \
             patch.object(ohos, "build", side_effect=AssertionError("Source build was not requested")):
            ohos.prepare("arm64")
        self.assertEqual(install.call_args.kwargs["artifacts"], ohos.ARTIFACTS)

    def test_windows_and_linux_line_endings_share_cache_identity(self):
        """Make one published release usable from both build hosts."""
        first = Path(self.temporary.name) / "lf.txt"
        second = Path(self.temporary.name) / "crlf.txt"
        first.write_bytes(b"same\nsource\n")
        second.write_bytes(b"same\r\nsource\r\n")
        self.assertEqual(ohos.source_digest(first), ohos.source_digest(second))

    def test_packaged_ohos_archives_install_through_the_production_downloader(self):
        """Round-trip the nested OHOS artifact layout before a real cache is published."""
        root = Path(self.temporary.name)
        notices = root / "notices"
        notices.mkdir()
        (notices / "LICENSE").write_text("Upstream fixture license")
        distribution = root / "dist"
        packager.package(self.directory, notices, distribution)
        fragment, = distribution.glob("*.tar.gz.json")
        entries = json.loads(fragment.read_text())
        entry, = entries.values()
        archive, = distribution.glob("*.tar.gz")
        entry["url"] = archive.as_uri()
        index = root / "index.json"
        index.write_text(json.dumps({"schema": 1, "artifacts": entries}))
        output = root / "downloaded"
        prebuilt.install_prebuilt(output, ohos.configuration("arm64"),
            lambda directory, _: ohos.valid_build(directory, "arm64"), index, ohos.ARTIFACTS)
        self.assertTrue(ohos.valid_build(output, "arm64"))
        self.assertTrue((output / "args.gn").is_file())


if __name__ == "__main__":
    unittest.main()
