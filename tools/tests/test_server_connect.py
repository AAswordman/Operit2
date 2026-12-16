"""Exercise verified server downloads without contacting or modifying a real server."""
import hashlib
import importlib.util
import io
import json
from pathlib import Path
import tarfile
import tempfile
import unittest
from unittest.mock import patch

SOURCE = Path(__file__).resolve().parents[2] / "plugins/skills/buildin/server-connect/scripts/download_cli.py"
SPEC = importlib.util.spec_from_file_location("download_cli", SOURCE)
downloader = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(downloader)


class ServerDownloadTests(unittest.TestCase):
    # Provides a real gzip tar fixture, including an unrelated archive path that must never be extracted.
    def archive(self, symlink=False):
        buffer = io.BytesIO()
        with tarfile.open(fileobj=buffer, mode="w:gz") as package:
            binary = tarfile.TarInfo("./operit2")
            if symlink:
                binary.type = tarfile.SYMTYPE
                binary.linkname = "/etc/passwd"
                package.addfile(binary)
            else:
                binary.size = 6
                package.addfile(binary, io.BytesIO(b"binary"))
            unwanted = tarfile.TarInfo("../../unexpected")
            unwanted.size = 4
            package.addfile(unwanted, io.BytesIO(b"data"))
        return buffer.getvalue()

    # Builds official metadata while replacing only the HTTP transport with deterministic bytes.
    def responses(self, archive, digest=None):
        version = "2.0.0-preview.53"
        name = downloader.release_asset(version, "Linux", "x86_64")
        origin = f"https://github.com/AAswordman/Operit2/releases/download/v{version}/"
        digest = hashlib.sha256(archive).hexdigest() if digest is None else digest
        release = {"draft": False, "tag_name": "v" + version, "assets": [
            {"name": name, "size": len(archive), "digest": "sha256:" + digest, "browser_download_url": origin + name}
        ]}
        data = {"https://api.github.com/repos/AAswordman/Operit2/releases/tags/v" + version: json.dumps(release).encode(),
                origin + name: archive}
        return lambda request, timeout: io.BytesIO(data[request.full_url])

    # Verifies a complete download publishes only the checksum-verified executable at the requested path.
    def test_download_selects_exact_preview_and_extracts_only_binary(self):
        archive = self.archive()
        with tempfile.TemporaryDirectory() as temporary, \
                patch.object(downloader.platform, "system", return_value="Linux"), \
                patch.object(downloader.platform, "machine", return_value="x86_64"), \
                patch.object(downloader, "urlopen", side_effect=self.responses(archive)):
            output = Path(temporary) / "stage" / "operit2"
            result = downloader.download_cli("2.0.0-preview.53", output)
            self.assertEqual(output.read_bytes(), b"binary")
            self.assertEqual(result["executable"], str(output.absolute()))
            self.assertEqual(list(output.parent.iterdir()), [output])
            self.assertFalse((Path(temporary) / "unexpected").exists())

    # Ensures failed verification never publishes an executable or replaces an existing one.
    def test_bad_checksum_and_existing_destination_are_rejected(self):
        archive = self.archive()
        with tempfile.TemporaryDirectory() as temporary, \
                patch.object(downloader.platform, "system", return_value="Linux"), \
                patch.object(downloader.platform, "machine", return_value="x86_64"):
            output = Path(temporary) / "operit2"
            with patch.object(downloader, "urlopen", side_effect=self.responses(archive, "0" * 64)):
                with self.assertRaisesRegex(ValueError, "verification failed"):
                    downloader.download_cli("2.0.0-preview.53", output)
            self.assertFalse(output.exists())
            output.write_bytes(b"existing")
            with patch.object(downloader, "urlopen", side_effect=self.responses(archive)):
                with self.assertRaises(FileExistsError):
                    downloader.download_cli("2.0.0-preview.53", output)
            self.assertEqual(output.read_bytes(), b"existing")

    # Refuses archive symlinks even when the surrounding gzip and tar structure are valid.
    def test_archive_link_is_not_executable(self):
        with tempfile.TemporaryDirectory() as temporary:
            archive = Path(temporary) / "archive.tar.gz"
            archive.write_bytes(self.archive(symlink=True))
            output = Path(temporary) / "operit2"
            with self.assertRaisesRegex(ValueError, "regular operit2"):
                downloader.extract_executable(archive, output)
            self.assertFalse(output.exists())

    # Rejects unsupported machines and prevents draft or foreign release metadata from selecting a binary.
    def test_release_identity_is_strict(self):
        self.assertIn("aarch64", downloader.release_asset("2.0.0", "Linux", "arm64"))
        for args in [("latest", "Linux", "x86_64"), ("2.0.0", "Linux", "armv7"), ("2.0.0", "Darwin", "arm64")]:
            with self.assertRaises(ValueError):
                downloader.release_asset(*args)
        with self.assertRaises(ValueError):
            downloader.select_asset({"draft": True, "tag_name": "v2.0.0"}, "2.0.0", "archive")
        with self.assertRaises(ValueError):
            downloader.select_asset({"draft": False, "tag_name": "v2.0.0", "assets": [
                {"name": "archive", "browser_download_url": "https://example.com/archive"}
            ]}, "2.0.0", "archive")
        with self.assertRaisesRegex(ValueError, "SHA-256"):
            downloader.artifact_integrity({"size": 10, "digest": None})


if __name__ == "__main__":
    unittest.main()
