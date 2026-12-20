"""Run the built x64 MSI finish button on an interactive Windows desktop without installing anything."""

import os
from pathlib import Path
import subprocess
import tempfile
import time


UI = Path(__file__).resolve().parents[1] / "build/ui/bin/x64/Release/net472/OperitInstaller.dll"

# Only the disposable Windows PowerShell host receives the installer's mitigation.
HOST = r"""
$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName PresentationFramework
Add-Type -Path $env:OPERIT_TEST_UI
Add-Type -TypeDefinition @'
using System;
using System.IO;
using System.Runtime.InteropServices;
public static class LaunchProbe {
    // Apply the same policy as Windows Installer in the test host.
    [DllImport("kernel32.dll", SetLastError = true)]
    public static extern bool SetProcessMitigationPolicy(int policy, ref uint flags, UIntPtr size);

    // Return the Win32 failure code when traversal is blocked.
    public static int ReadLink() {
        try { return File.ReadAllText("link\\marker") == "test" ? 0 : -1; }
        catch (IOException e) { return e.HResult & 65535; }
    }

    // Report from the launched GUI process after checking its working directory and junction.
    public static void Main() {
        string result = Path.Combine(AppDomain.CurrentDomain.BaseDirectory, "result");
        File.WriteAllText(result + ".tmp", ReadLink().ToString());
        File.Move(result + ".tmp", result);
    }
}
'@ -OutputAssembly "$PWD\operit2.exe" -OutputType WindowsApplication
[void][Reflection.Assembly]::LoadFrom("$PWD\operit2.exe")
$folder = $PWD.Path
$diagnostics = [Operit.Installer.SetupDiagnostics]::new($folder, 'test', 'fixture.msi', '')
$window = [Operit.Installer.SetupWindow]::new('test', $folder, 'Install', $false, $null, $diagnostics)
$window.Complete($true)
[uint32]$flags = 1
if (![LaunchProbe]::SetProcessMitigationPolicy(16, [ref]$flags, [UIntPtr]::new([uint32]4))) { throw 'Cannot enable RedirectionGuard' }
if ([LaunchProbe]::ReadLink() -ne 448) { throw 'Expected a blocked junction in the installer host' }
$window.FindName('MainButton').RaiseEvent([Windows.RoutedEventArgs]::new([Windows.Controls.Button]::ClickEvent))
if ([LaunchProbe]::ReadLink() -ne 448) { throw 'Installer protection changed' }
"""


# Exercise the real WPF click handler with a disposable application and a user-created junction.
def main():
    with tempfile.TemporaryDirectory(prefix="Operit MSI launch ") as folder:
        root = Path(folder)
        (root / "target").mkdir()
        (root / "target/marker").write_text("test")
        subprocess.run(["cmd.exe", "/d", "/c", "mklink", "/J", "link", "target"], cwd=root, check=True)
        subprocess.run(["powershell.exe", "-NoProfile", "-NonInteractive", "-STA", "-Command", HOST],
                       cwd=root, env={**os.environ, "OPERIT_TEST_UI": str(UI)}, check=True, timeout=30)
        deadline = time.monotonic() + 10
        result = root / "result"
        while not result.exists() and time.monotonic() < deadline:
            time.sleep(0.05)
        if not result.exists():
            raise TimeoutError("The finish button did not launch the test application")
        code = result.read_text()
        if code != "0":
            raise RuntimeError(f"Desktop application failed to read the junction (code {code})")
        print("Installer blocked (448), desktop application read the junction successfully.")


if __name__ == "__main__":
    main()
