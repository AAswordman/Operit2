#!/usr/bin/env python3
"""Run real MSI transactions with production payload authoring and isolated identities.

Invoke explicitly with repository Python after building installer actions and tests.
Fixtures exclude the production UI, shell registration and user-data cleanup;
all products, components, registry keys and target directories are uniquely owned.
Generated packages and full logs remain in build/lifecycle for inspection.
"""

import hashlib
import os
from pathlib import Path
import shutil
import subprocess
import sys
import time
import uuid
import winreg
import xml.etree.ElementTree as ET

sys.path.insert(0, str(Path(__file__).resolve().parents[3] / "build_scripts"))
import build_windows_msi as installer

ROOT = installer.INSTALLER_DIR
NS = {"w": installer.WIX_NAMESPACE}


# Keep compiler failures actionable while avoiding full successful build output.
def run(command, **kwargs):
    result = subprocess.run([str(part) for part in command], capture_output=True, text=True, **kwargs)
    if result.returncode:
        raise RuntimeError(f"Command failed ({result.returncode}): {command}\n{result.stdout}\n{result.stderr}")


# Produce genuine versioned PE files with independently controlled content.
def binary(destination, version, marker):
    source = destination.with_suffix(".cs")
    source.write_text(f'using System.Reflection; [assembly: AssemblyVersion("{version}")] '
                      f'[assembly: AssemblyFileVersion("{version}")] '
                      f'public class Payload {{ public const string Content = "{marker}"; }}')
    compiler = Path(os.environ["WINDIR"]) / "Microsoft.NET/Framework64/v4.0.30319/csc.exe"
    run([compiler, "/nologo", "/target:library", f"/out:{destination}", source])
    source.unlink()


# Compare file content independently of installer return codes and version resources.
def hashes(directory):
    return {path.relative_to(directory).as_posix(): hashlib.sha256(path.read_bytes()).hexdigest()
            for path in directory.rglob("*") if path.is_file()}


# Reuse production authoring while replacing ownership and excluding app-specific side effects.
def package(folder, identity, revision, policy):
    release = folder / f"release-{revision}"
    release.mkdir()
    for name in installer.REQUIRED_FILES:
        path = release / name
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_bytes(f"payload-{revision}:{name}".encode())
    binary(release / "operit2.exe", "2.0.0.60", f"exe-{revision}")
    binary(release / "fvp.dll", "0.40.0.0", f"fvp-{revision}")
    binary(release / "mdk.dll", "9.0.0.0" if revision == 1 else "8.0.0.0", f"mdk-{revision}")
    shutil.copy2(Path(os.environ["WINDIR"]) / "System32/version.dll", release / "locked-runtime.dll")
    (release / ("retired.txt" if revision == 1 else "added.txt")).write_text(str(revision))
    registry = f"Software\\Operit\\InstallerLifecycleTests\\{identity}"
    payload = folder / f"Payload-{revision}.wxs"
    installer.write_payload(release, payload)
    tree = ET.parse(payload)
    for component in tree.findall(".//w:Component", NS):
        component.set("Guid", str(uuid.uuid5(identity, component.get("Id"))))
    for value in tree.findall(".//w:RegistryValue", NS):
        value.set("Key", registry + "\\Files")
    tree.write(payload, encoding="utf-8", xml_declaration=True)
    tree = ET.parse(ROOT / "Package.wxs")
    node = tree.find("w:Package", NS)
    node.set("Name", f"OperitInstallerLifecycle-{identity}")
    node.set("UpgradeCode", str(identity))
    node.set("ProductCode", str(uuid.uuid4()))
    node.find(".//w:Directory[@Id='INSTALLFOLDER']", NS).set("Name", f"OperitLifecycle-{identity}")
    for child in list(node):
        tag = child.tag.split("}")[-1]
        if tag in ("UI", "Icon") or (tag == "CustomAction" and child.get("Id") != "OperitCloseApplications"):
            node.remove(child)
        if tag == "Property" and (child.get("Id") == "ARPPRODUCTICON"
                                   or (not policy and child.get("Id") == "REINSTALLMODE")):
            node.remove(child)
    sequence = node.find("w:InstallExecuteSequence", NS)
    for child in list(sequence):
        if child.get("Action") != "OperitCloseApplications":
            sequence.remove(child)
    for search in node.findall(".//w:RegistrySearch", NS):
        if search.get("Id") == "PreviousInstallFolder":
            search.set("Key", registry)
    shortcuts = node.find(".//w:Component[@Id='AppShortcuts']", NS)
    entry = shortcuts.find("w:RegistryKey", NS)
    if revision == 1:
        # Older releases exposed only the default Windows Installer entry.
        shortcuts.remove(entry)
        node.remove(node.find("w:Property[@Id='ARPSYSTEMCOMPONENT']", NS))
    else:
        entry.set("Key", registry + "\\Uninstall")
    for value in node.findall(".//w:RegistryValue[@Key]", NS):
        value.set("Key", registry)
    for component in node.findall(".//w:Component", NS):
        component.set("Guid", str(uuid.uuid5(identity, component.get("Id"))))
        for removal in component.findall("w:RemoveFolder", NS):
            component.remove(removal)
    ET.SubElement(node, f"{{{installer.WIX_NAMESPACE}}}CustomAction", Id="TestRollback",
                  Directory="INSTALLFOLDER", ExeCommand='"[SystemFolder]cmd.exe" /d /c exit 1',
                  Execute="deferred", Return="check", Impersonate="yes")
    ET.SubElement(sequence, f"{{{installer.WIX_NAMESPACE}}}Custom", Action="TestRollback",
                  After="InstallFiles", Condition='TEST_ROLLBACK="1"')
    authoring = folder / f"Package-{revision}.wxs"
    tree.write(authoring, encoding="utf-8", xml_declaration=True)
    destination = folder / f"package-{revision}.msi"
    run(["dotnet", "tool", "run", "wix", "--", "build", authoring, payload,
         "-arch", "x64", "-pdbtype", "none", "-d", f"MsiVersion=1.0.{revision}",
         "-d", f"ReleaseVersion=lifecycle.{revision}", "-d",
         f"CleanupActions={ROOT / 'build/actions/bin/x64/Release/net472/OperitCleanupActions.CA.dll'}",
         "-out", destination], cwd=ROOT)
    return destination, release


# Retain verbose logs for every unattended transaction and check the actual exit code.
def transact(package_path, target, label, *, remove=False, properties=(), expected=0, registered=False):
    log = package_path.parent / f"{label}.log"
    operation = "/x" if remove else "/i"
    destination = "" if registered else f' INSTALLFOLDER="{target}"'
    result = subprocess.run(f'msiexec.exe {operation} "{package_path}" /qn /norestart '
                            f'/l*v "{log}"{destination} ' + " ".join(properties))
    if result.returncode != expected:
        raise AssertionError(f"{label}: exit {result.returncode}, expected {expected}; log: {log}")


# Require every packaged payload file to match its source exactly.
def verify(target, release):
    installed = hashes(target)
    for name, digest in hashes(release).items():
        if installed.get(name) != digest:
            raise AssertionError(f"Stale/missing installed payload: {target / name}")


# Exercise occupied DLL replacement using a GUI helper outside the installed directory.
def occupied_repair(package_path, target, release):
    ready = package_path.parent / "module-ready"
    helper = subprocess.Popen([str(ROOT / "build/tests/bin/Release/net472/CleanupTests.exe"),
                               "--installer-module", str(ready), str(target / "locked-runtime.dll")],
                              creationflags=subprocess.CREATE_NO_WINDOW)
    try:
        deadline = time.monotonic() + 10
        while not ready.exists() and helper.poll() is None and time.monotonic() < deadline:
            time.sleep(0.05)
        assert ready.exists() and helper.poll() is None
        transact(package_path, target, "repair-occupied-dll", properties=("REINSTALL=ALL",))
        helper.wait(timeout=10)
        verify(target, release)
        print("PASS actual MSI closes a DLL-only external helper before replacing payload", flush=True)
    finally:
        if helper.poll() is None:
            helper.kill()
            helper.wait(timeout=10)


# Check that the registered command follows the upgraded product, including its new product code.
def verify_uninstall_entry(folder, identity):
    product = ET.parse(folder / "Package-2.wxs").find("w:Package", NS)
    code = "{" + product.get("ProductCode").upper() + "}"
    key = rf"Software\Operit\InstallerLifecycleTests\{identity}\Uninstall"
    with winreg.OpenKey(winreg.HKEY_CURRENT_USER, key) as entry:
        command = winreg.QueryValueEx(entry, "UninstallString")[0]
        exe = Path(os.environ["WINDIR"]) / "System32/msiexec.exe"
        assert command.casefold() == f'"{exe}" /x "{code}" /qf'.casefold(), command
    print("PASS old MSI upgraded to full UI uninstall with the new product code", flush=True)


# Prove the old failure and test custom-directory installation, repair, upgrade and relocation.
def scenario(root, *, policy):
    identity = uuid.uuid4()
    folder = root / ("fixed" if policy else "baseline")
    folder.mkdir()
    target = folder / "自定义 安装目录" / "app"
    old, old_release = package(folder, identity, 1, policy)
    new, new_release = package(folder, identity, 2, policy)
    shutil.copytree(old_release, target)
    asset = target / "data/app.so"
    asset.write_bytes(b"user-modified-old-asset")
    os.utime(asset, (2_000_000_000, 2_000_000_000))
    unrelated = target / "unrelated-user-file.txt"
    unrelated.write_text("preserve")
    active = None
    try:
        if policy:
            before = hashes(target)
            transact(new, target, "rollback", properties=("TEST_ROLLBACK=1",), expected=1603)
            assert hashes(target) == before
            print("PASS failed file installation restores all pre-existing custom-directory bytes", flush=True)
        transact(new, target, "custom-existing")
        active = new
        if not policy:
            assert (target / "fvp.dll").read_bytes() == (old_release / "fvp.dll").read_bytes()
            assert asset.read_bytes() == b"user-modified-old-asset"
            print("PASS reproduced old MSI success with stale equal-version DLL and modified asset", flush=True)
            return
        verify(target, new_release)
        assert unrelated.read_text() == "preserve"
        print("PASS custom destination replaces every payload, including same/newer DLLs and modified assets", flush=True)
        shutil.copy2(old_release / "fvp.dll", target / "fvp.dll")
        asset.write_bytes(b"corrupt")
        transact(new, target, "repair", properties=("REINSTALL=ALL",))
        verify(target, new_release)
        print("PASS unattended repair restores complete payload", flush=True)
        occupied_repair(new, target, new_release)
        transact(new, target, "remove-before-upgrade", remove=True)
        active = None
        transact(old, target, "install-old")
        active = old
        verify(target, old_release)
        asset.write_bytes(b"modified-after-install")
        transact(new, target, "upgrade", registered=True)
        active = new
        verify(target, new_release)
        verify_uninstall_entry(folder, identity)
        assert not (target / "retired.txt").exists()
        assert unrelated.read_text() == "preserve"
        print("PASS major upgrade discovers custom path, replaces all files and removes retired files", flush=True)
        transact(new, target, "remove-before-move", remove=True)
        active = None
        transact(old, target, "install-before-move")
        active = old
        moved = folder / "另一个 自定义目录" / "app"
        transact(new, moved, "move-custom-destination")
        active = new
        verify(moved, new_release)
        assert not (target / "fvp.dll").exists()
        print("PASS explicitly selected new destination is honored during major upgrade", flush=True)
        target = moved
    finally:
        if active:
            transact(active, target, "final-uninstall", remove=True)
            assert unrelated.read_text() == "preserve"


# Run only on explicit invocation and preserve evidence under a unique work directory.
def main():
    if os.name != "nt":
        raise RuntimeError("Real Windows Installer is required")
    root = ROOT / "build/lifecycle" / str(uuid.uuid4())
    root.mkdir(parents=True)
    print(f"MSI lifecycle evidence: {root}", flush=True)
    scenario(root, policy=False)
    scenario(root, policy=True)


if __name__ == "__main__":
    main()
