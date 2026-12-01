#!/usr/bin/env python3
"""Measure real gateway Core responses at the production Dart App proxy boundary."""
from __future__ import annotations

import argparse
from contextlib import contextmanager
import json
import os
from pathlib import Path
import shutil
import subprocess
import tempfile
import uuid

ROOT = Path(__file__).resolve().parents[1]

@contextmanager
def flutter_transport_harness():
    """Run the exact App Dart sources without unrelated plugin asset build hooks."""
    app = ROOT / "apps/flutter/app"
    with tempfile.TemporaryDirectory(prefix=".latency-harness-", dir=app.parent) as temporary:
        harness = Path(temporary)
        for name in ("pubspec.yaml", "pubspec.lock", ".fvmrc"):
            shutil.copy2(app / name, harness / name)
        for name in ("lib", "test"):
            (harness / name).symlink_to(app / name, target_is_directory=True)
        native = app / "build/gateway_latency_native"
        native.mkdir(parents=True, exist_ok=True)
        (harness / "build").mkdir()
        (harness / "build/native_tests").symlink_to(native, target_is_directory=True)
        subprocess.run(["fvm", "flutter", "pub", "get", "--offline"], cwd=harness, check=True)
        yield harness


def main() -> None:
    """Start a disposable gateway with explicit App roots and always stop its processes."""
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--binary", required=True, type=Path)
    parser.add_argument("--output", required=True, type=Path)
    args = parser.parse_args()
    args.output = args.output.resolve()
    args.output.parent.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(prefix="ob-") as temporary:
        root = Path(temporary)
        identity = "identity-" + uuid.uuid4().hex
        runtime, workspace = root / "custom-runtime", root / "custom-workspaces"
        for directory in (runtime, workspace, root / "config", root / "run", root / "data"):
            directory.mkdir(mode=0o700)
        environment = dict(os.environ)
        environment.update({
            "OPERIT_GATEWAY_PROFILE": json.dumps({
                "runtimeRoot": str(runtime), "workspaceRoot": str(workspace),
                "activeIdentityId": identity,
                "identities": [{"id": identity, "name": "App latency test", "createdAt": 1}],
            }),
            "OPERIT_ACTIVE_IDENTITY": identity,
            "OPERIT_CLI_CONFIG_DIR": str(root / "config"),
            "XDG_DATA_HOME": str(root / "data"),
            "XDG_RUNTIME_DIR": str(root / "run"),
            "OPERIT_CLI_SECRET_STORE": "file",
        })
        bus = subprocess.Popen(["dbus-daemon", "--session", "--nofork", "--print-address"],
                               stdout=subprocess.PIPE, text=True)
        assert bus.stdout is not None
        address = bus.stdout.readline().strip()
        assert address, "Private D-Bus must report its address"
        environment.update(DBUS_SESSION_BUS_ADDRESS=address, DBUS_SYSTEM_BUS_ADDRESS=address)
        try:
            subprocess.run([str(args.binary.resolve()), "gateway", "start", "--no-listen"],
                           env=environment, check=True, timeout=120)
            status = json.loads((runtime / "identities" / identity / "daemon/status.json").read_text())
            assert status["state"] == "ready"
            assert not (root / "config/storage.json").exists(), "App profile must not rewrite standalone CLI configuration"
            environment.update(OPERIT_BENCH_GATEWAY_SOCKET=status["socket"],
                               OPERIT_BENCH_GATEWAY_IDENTITY=identity,
                               OPERIT_FFI_BENCH_OUTPUT=str(args.output))
            with flutter_transport_harness() as harness:
                subprocess.run(["fvm", "flutter", "test", "--no-pub", "--no-test-assets",
                    "test/core/bridge/ffi_core_receiver_stress_test.dart", "--plain-name",
                    "gateway App latency benchmark", "--reporter", "expanded"],
                    cwd=harness, env=environment, check=True, timeout=900)
        except BaseException:
            log = runtime / "identities" / identity / "logs/daemon.out"
            if log.exists():
                print(log.read_text(errors="replace"), flush=True)
            raise
        finally:
            try:
                subprocess.run([str(args.binary.resolve()), "gateway", "stop"], env=environment, timeout=30)
            finally:
                bus.terminate()
                bus.wait(timeout=10)


if __name__ == "__main__":
    main()
