"""Exercise authenticated V8 downloads without accessing the network or a compiler."""
import hashlib
import io
import json
from pathlib import Path
import sys
import tarfile
import tempfile
import unittest
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "build_scripts"))
import prepare_android_v8 as android
import v8_prebuilt as prebuilt


class V8PrebuiltTests(unittest.TestCase):
    """Check successful installation and failures at each bundle trust boundary."""

    def setUp(self):
        """Create a small matching library, binding and configuration bundle."""
        self.temporary = tempfile.TemporaryDirectory()
        self.addCleanup(self.temporary.cleanup)
        self.root = Path(self.temporary.name)
        self.config = android.configuration("152.2.0", "aarch64-linux-android")
        self.output = self.root / "cached/v8"
        self.archive = self.root / "bundle.tar.gz"
        self.index = self.root / "index.json"
        gn = "\n".join(f"{key} = {json.dumps(value)}" for key, value in self.config["gn"].items())
        self.files = {"librusty_v8.a": b"matching library", "src_binding.rs": b"matching binding", "args.gn": gn.encode()}
        manifest = {"configuration": self.config, "sha256": {
            name: hashlib.sha256(value).hexdigest() for name, value in self.files.items()}}
        self.files["manifest.json"] = json.dumps(manifest).encode()
        self.write_bundle()

    def write_bundle(self):
        """Write and pin the current synthetic bundle."""
        with tarfile.open(self.archive, "w:gz") as bundle:
            for name, value in self.files.items():
                member = tarfile.TarInfo(name)
                member.size = len(value)
                bundle.addfile(member, io.BytesIO(value))
        entry = {"configuration": self.config, "url": self.archive.as_uri(),
                 "size": self.archive.stat().st_size,
                 "sha256": hashlib.sha256(self.archive.read_bytes()).hexdigest()}
        self.index.write_text(json.dumps({"schema": 1, "artifacts": {prebuilt.configuration_key(self.config): entry}}))

    def install(self):
        """Install the pinned synthetic archive through the production downloader."""
        prebuilt.install_prebuilt(self.output, self.config, android.cache_valid, self.index)

    def test_downloaded_bundle_is_usable_without_source_build(self):
        """Install all matching artifacts and preserve their hashes."""
        self.install()
        self.assertTrue(android.cache_valid(self.output, self.config))

    def test_corrupt_download_leaves_existing_cache_untouched(self):
        """Reject corrupt compressed bytes before installing anything."""
        self.output.mkdir(parents=True)
        (self.output / "librusty_v8.a").write_bytes(b"existing")
        with self.archive.open("ab") as output:
            output.write(b"corruption")
        with self.assertRaisesRegex(RuntimeError, "SHA-256"):
            self.install()
        self.assertEqual((self.output / "librusty_v8.a").read_bytes(), b"existing")

    def test_mixed_binding_is_rejected_even_with_matching_archive_hash(self):
        """Verify individual artifacts after authenticating the container."""
        self.files["src_binding.rs"] = b"different build"
        self.write_bundle()
        with self.assertRaisesRegex(RuntimeError, "configuration failed verification"):
            self.install()
        self.assertFalse(self.output.exists())

    def test_path_traversal_is_rejected(self):
        """Prevent an archive from writing outside its staging directory."""
        self.files["../outside"] = b"unsafe"
        self.write_bundle()
        with self.assertRaisesRegex(RuntimeError, "Unsafe"):
            self.install()
        self.assertFalse((self.root / "cached/outside").exists())

    def test_unpublished_configuration_never_compiles_implicitly(self):
        """Require a pinned prebuilt or an explicit source-build request."""
        changed = {**self.config, "recipe": 999}
        with self.assertRaisesRegex(RuntimeError, "--from-source"):
            prebuilt.install_prebuilt(self.output, changed, android.cache_valid, self.index)

    def test_android_cache_miss_downloads_instead_of_building(self):
        """Keep ordinary Android preparation on the prebuilt path."""
        with patch.object(android, "version_from_lock", return_value="152.2.0"), \
             patch.object(android, "find_ndk", return_value=None), \
             patch.object(android, "build", side_effect=AssertionError("must not compile")), \
             patch.object(android, "install_prebuilt", side_effect=lambda directory, config, validate:
                          prebuilt.install_prebuilt(directory, config, validate, self.index)) as install:
            android.prepare(self.config["target"], self.root / "out.env", self.root / "cache")
        install.assert_called_once()


if __name__ == "__main__":
    unittest.main()
