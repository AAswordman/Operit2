"""Check the extracted macOS release bundle for signature and immediate launch failures."""
from __future__ import annotations

import os
from pathlib import Path
import plistlib
import signal
import subprocess
import tempfile
import time

from common import run
from macos_distribution import verify_app_type


def _gateway_pids(executable: Path) -> set[int]:
    """Find detached gateways started from this exact copy of the bundle."""
    commands = {f"{path} gateway run" for path in (executable, executable.resolve())}
    processes = subprocess.check_output(["ps", "-ww", "-axo", "pid=,command="], text=True)
    pids = set()
    for line in processes.splitlines():
        fields = line.split(maxsplit=1)
        if len(fields) == 2 and fields[1] in commands:
            pids.add(int(fields[0]))
    return pids


def _stop_launch_gateways(executable: Path, existing: set[int]) -> None:
    """Allow the check's detached Core to flush its state before deleting the bundle."""
    started = _gateway_pids(executable) - existing
    for pid in started:
        try:
            os.kill(pid, signal.SIGTERM)
        except ProcessLookupError:
            pass
    if not started:
        return
    deadline = time.monotonic() + 10
    while remaining := started & _gateway_pids(executable):
        if time.monotonic() >= deadline:
            raise RuntimeError(f"macOS launch check left its gateway running: {sorted(remaining)}")
        time.sleep(0.1)


def verify_app_launch(app: Path, startup_seconds: float = 15.0) -> None:
    """Require the packaged executable to stay alive throughout the startup interval."""
    if startup_seconds <= 0:
        raise ValueError("The macOS startup interval must be positive")
    info = plistlib.loads((app / "Contents" / "Info.plist").read_bytes())
    name = info.get("CFBundleExecutable")
    if not isinstance(name, str) or not name or Path(name).name != name:
        raise RuntimeError(f"Invalid CFBundleExecutable in {app}")
    executable = app / "Contents" / "MacOS" / name
    if not executable.is_file():
        raise RuntimeError(f"macOS executable is missing: {executable}")
    existing_gateways = _gateway_pids(executable)
    with tempfile.TemporaryFile() as log:
        process = subprocess.Popen(
            [str(executable)], cwd=app.parent, stdin=subprocess.DEVNULL,
            stdout=log, stderr=subprocess.STDOUT,
        )
        try:
            try:
                status = process.wait(timeout=startup_seconds)
            except subprocess.TimeoutExpired:
                print(f"macOS launch check: {app.name} survived {startup_seconds:g}s", flush=True)
                return
            log.seek(0, 2)
            log.seek(max(0, log.tell() - 16384))
            output = log.read().decode("utf-8", errors="replace")
            raise RuntimeError(
                f"macOS launch check failed: {app.name} exited with status {status} "
                f"within {startup_seconds:g}s.\n{output}\n"
                "Inspect ~/Library/Logs/DiagnosticReports for the macOS crash report."
            )
        finally:
            try:
                if process.poll() is None:
                    process.terminate()
                    try:
                        process.wait(timeout=5)
                    except subprocess.TimeoutExpired:
                        process.kill()
                process.wait(timeout=10)
            finally:
                _stop_launch_gateways(executable, existing_gateways)


def verify_macos_archive(archive: Path, build_type: str) -> None:
    """Extract the final ZIP and check its actual signature and startup survival."""
    with tempfile.TemporaryDirectory(prefix="operit-macos-launch-") as directory:
        extracted = Path(directory)
        run(["ditto", "-x", "-k", str(archive.resolve()), str(extracted)])
        app = extracted / "Operit2.app"
        run(["codesign", "--verify", "--deep", "--strict", str(app)])
        verify_app_type(app, build_type)
        verify_app_launch(app)


def verify_macos_dmg(image: Path, build_type: str) -> None:
    """Verify and mount the final disk image, then check the app distributed inside it."""
    run(["hdiutil", "verify", str(image.resolve())])
    with tempfile.TemporaryDirectory(prefix="operit-macos-dmg-check-", ignore_cleanup_errors=True) as directory:
        mount = Path(directory) / "mounted"
        mount.mkdir()
        run(["hdiutil", "attach", "-readonly", "-nobrowse", "-mountpoint", str(mount), str(image.resolve())])
        try:
            app = mount / "Operit2.app"
            run(["codesign", "--verify", "--deep", "--strict", str(app)])
            verify_app_type(app, build_type)
            verify_app_launch(app)
        finally:
            # Disk Arbitration can briefly keep a launched app's volume busy.
            for attempt in range(3):
                try:
                    run(["hdiutil", "detach", str(mount)])
                    break
                except RuntimeError:
                    if attempt == 2:
                        run(["hdiutil", "detach", "-force", str(mount)])
                    else:
                        time.sleep(1)
