"""Execute the production PowerShell source fetcher with isolated transport fixtures."""
from pathlib import Path
import hashlib
import json
import os
import shutil
import subprocess
import tempfile
import unittest

ROOT = Path(__file__).resolve().parents[2]
SCRIPT = ROOT / "tools/runtime/android/fetch_sources.ps1"
PINS = (
    "34F9EA6FF8636F2C9241153B9114EEFA9E65674A45318AE1EF95BB5F31C53BB2",
    "F3377BA49DCD833370420C34C5081B4C243ECBB85B2A9881A4F4586012599AFA",
    "DC46C40B9F46BB34DD97FE41F548B0E8B247B77A918576733C528E83ABD854DD",
    "9599B22ECD1D5787AD7D3B7BF0C59F312B3396D1E281175DD1F8A4014DA621FF",
)


class AndroidSourceFetchTests(unittest.TestCase):
    def test_fixed_source_pins_are_preserved(self):
        source = SCRIPT.read_text(encoding="utf-8")
        for pin in PINS:
            self.assertEqual(source.count(pin), 1)

    def test_real_powershell_download_fallback_and_integrity(self):
        pwsh = os.environ.get("OPERIT_TEST_PWSH") or shutil.which("pwsh")
        self.assertIsNotNone(pwsh, "PowerShell is required to execute the source-fetch regression")
        source = SCRIPT.read_text(encoding="utf-8")
        digest = hashlib.sha256(b"fixture").hexdigest().upper()
        # Use known fixture bytes with real Get-FileHash; only substitute archive
        # pins in an isolated copy. The production control flow stays unchanged.
        for pin in PINS:
            source = source.replace(pin, digest)
        for mode in ("primary", "fallback", "all-fail", "corrupt", "extract-fail"):
            with self.subTest(mode=mode), tempfile.TemporaryDirectory() as directory:
                root = Path(directory)
                (root / "fetch.ps1").write_text(source, encoding="utf-8")
                harness = root / "harness.ps1"
                harness.write_text(r'''
$ErrorActionPreference = "Stop"
$global:fetchTestCalls = @()
$global:fetchTestExtracts = @()
function Invoke-WebRequest {
    param($Uri, $OutFile, [int]$TimeoutSec)
    if ($TimeoutSec -le 0 -or $TimeoutSec -gt 60) { throw "unbounded request" }
    $global:fetchTestCalls += [string]$Uri
    [IO.File]::WriteAllBytes($OutFile, [Text.Encoding]::UTF8.GetBytes("partial"))
    if ($env:FETCH_TEST_MODE -eq "all-fail" -or
        ($env:FETCH_TEST_MODE -eq "fallback" -and $Uri -like "https://busybox.net/*")) {
        throw "fixture connection timed out"
    }
    $payload = if ($env:FETCH_TEST_MODE -eq "corrupt") { "corrupt" } else { "fixture" }
    [IO.File]::WriteAllBytes($OutFile, [Text.Encoding]::UTF8.GetBytes($payload))
}
function tar {
    $global:fetchTestExtracts += ($args -join " ")
    $global:LASTEXITCODE = if ($env:FETCH_TEST_MODE -eq "extract-fail") { 7 } else { 0 }
}
$failure = ""
try { & (Join-Path $PSScriptRoot "fetch.ps1") } catch { $failure = $_.Exception.Message }
@{ calls = @($global:fetchTestCalls); extracts = @($global:fetchTestExtracts); error = $failure } |
    ConvertTo-Json -Depth 4 -Compress | Write-Output
''', encoding="utf-8")
                proc = subprocess.run(
                    [pwsh, "-NoLogo", "-NoProfile", "-File", str(harness)],
                    capture_output=True, text=True, encoding="utf-8", timeout=30,
                    env={**os.environ, "FETCH_TEST_MODE": mode},
                )
                self.assertEqual(proc.returncode, 0, proc.stderr)
                result = json.loads(proc.stdout.strip().splitlines()[-1])
                calls, extracts = result["calls"], result["extracts"]
                if mode in ("primary", "fallback"):
                    self.assertEqual(result["error"], "")
                    self.assertEqual(len(extracts), 4)
                    self.assertEqual(len(calls), 4 if mode == "primary" else 5)
                    self.assertEqual(len(list((root / "downloads").glob("*.tar.*"))), 4)
                    if mode == "fallback":
                        self.assertEqual(calls[1], "https://sources.buildroot.net/busybox/busybox-1.38.0.tar.bz2")
                else:
                    self.assertTrue(result["error"])
                    self.assertEqual(len(extracts), 1 if mode == "extract-fail" else 0)
                    self.assertEqual(len(calls), 2 if mode == "all-fail" else 1)
                    if mode == "corrupt":
                        self.assertIn("SHA256 mismatch", result["error"])
                    if mode == "extract-fail":
                        self.assertIn("extraction failed", result["error"])
                self.assertEqual(list((root / "downloads").glob("*.download")), [])


if __name__ == "__main__":
    unittest.main()
