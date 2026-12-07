#!/usr/bin/env python3
"""Measure real gateway Core responses at the production Dart App proxy boundary."""
from __future__ import annotations

import argparse
from contextlib import contextmanager, ExitStack
import json
import os
from pathlib import Path
import shutil
import subprocess
import tempfile
import uuid
import socket
import fcntl
from concurrent.futures import ThreadPoolExecutor

ROOT = Path(__file__).resolve().parents[2]


def control(endpoint: str, identity: str, operation: str = "attach") -> dict:
    """Exchange one bounded admission request; application data stays on standard Link."""
    with socket.socket(socket.AF_UNIX) as stream:
        stream.settimeout(60)
        stream.connect(endpoint)
        stream.sendall((json.dumps({"op": operation, "identityId": identity}) + "\n").encode())
        with stream.makefile("rb") as reader:
            return json.loads(reader.readline(65536))


def validate_identities(binary: Path, environment: dict, endpoint: str, identity: str) -> dict:
    """Check concurrent admission, real chat-store isolation and independent identity ownership."""
    profile = json.loads(environment["OPERIT_GATEWAY_PROFILE"])
    second = "identity-" + uuid.uuid4().hex
    with ThreadPoolExecutor(max_workers=8) as workers:
        admitted = list(workers.map(lambda _: control(endpoint, second), range(8)))
    assert all(result["ok"] for result in admitted), admitted
    endpoints = {result["payload"]["linkEndpoint"] for result in admitted}
    assert len(endpoints) == 1, "Concurrent first admission must create exactly one identity Core"
    primary = control(endpoint, identity)
    assert primary["ok"], primary
    assert primary["payload"]["linkEndpoint"] not in endpoints
    rejected = control(endpoint, "identity-../escape")
    assert not rejected["ok"], "Identity paths must not escape their configured storage"
    locked_identity = "identity-" + uuid.uuid4().hex
    lock_directory = Path(profile["runtimeRoot"]) / "identities" / locked_identity / "daemon"
    lock_directory.mkdir(parents=True)
    with (lock_directory / "owner.lock").open("wb") as ownership:
        fcntl.flock(ownership, fcntl.LOCK_EX | fcntl.LOCK_NB)
        blocked = control(endpoint, locked_identity)
        assert not blocked["ok"], "An existing identity owner must block lazy Core assembly"

    def command(selected: str, *args: str) -> object:
        """Dispatch a real generated Core command through the selected identity's Link."""
        selected_profile = dict(profile, activeIdentityId=selected)
        # Admission also supports fresh identities that are absent from the App bootstrap registry.
        selected_profile["identities"] = [*profile["identities"], {"id": second, "name": "Second", "createdAt": 2}]
        child_environment = dict(environment, OPERIT_GATEWAY_PROFILE=json.dumps(selected_profile))
        return json.loads(subprocess.check_output([str(binary.resolve()), "cli", *args, "--json"], env=child_environment))

    first_id = command(identity, "chat", "new")["chatId"]
    second_id = command(second, "chat", "new")["chatId"]
    first_chats = json.dumps(command(identity, "chat", "list"))
    second_chats = json.dumps(command(second, "chat", "list"))
    assert first_id in first_chats and second_id not in first_chats, first_chats
    assert second_id in second_chats and first_id not in second_chats, second_chats
    command(identity, "chat", "delete", first_id)
    command(second, "chat", "delete", second_id)
    status = control(endpoint, identity, "status")["payload"]
    hosted = [entry["identityId"] for entry in status["identities"]]
    assert hosted.count(identity) == hosted.count(second) == 1, hosted
    return {"hostedIdentities": len(hosted), "concurrentAdmissions": 8,
            "chatStoresIsolated": True, "unsafeIdentityRejected": True,
            "existingOwnerRejected": True}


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


@contextmanager
def release_transport_harness():
    """Build a minimal AOT host importing the production App sources and native transport."""
    app = ROOT / "apps/flutter/app"
    native = app / "build/gateway_latency_native/cargo"
    built = subprocess.run([
        "cargo", "build", "--offline", "--release", "--manifest-path",
        str(ROOT / "apps/flutter/native/operit-flutter-bridge/tests/ffi-receiver/Cargo.toml"),
        "--target-dir", str(native), "--message-format=json",
    ], cwd=app, text=True, stdout=subprocess.PIPE, check=True)
    artifacts = [json.loads(line) for line in built.stdout.splitlines() if line.startswith("{")]
    fixture = next(Path(entry["filenames"][0]) for entry in artifacts
                   if entry.get("reason") == "compiler-artifact"
                   and entry["target"]["name"] == "operit_ffi_receiver_fixture")
    with tempfile.TemporaryDirectory(prefix=".release-latency-", dir=app.parent) as temporary:
        harness = Path(temporary)
        shutil.copy2(app / ".fvmrc", harness / ".fvmrc")
        subprocess.run(["fvm", "flutter", "create", "--platforms=linux", "--project-name",
                        "operit2", "--empty", "--no-pub", "."], cwd=harness, check=True)
        (harness / "pubspec.yaml").write_text("""name: operit2
environment:
  sdk: '>=3.10.0 <4.0.0'
dependencies:
  flutter:
    sdk: flutter
  ffi: ^2.1.3
dev_dependencies:
  flutter_test:
    sdk: flutter
""", encoding="utf-8")
        (harness / "lib/core").symlink_to(app / "lib/core", target_is_directory=True)
        shutil.copy2(ROOT / "tools/benchmarks/gateway_app_release.dart", harness / "lib/main.dart")
        subprocess.run(["fvm", "flutter", "pub", "get", "--offline"], cwd=harness, check=True)
        subprocess.run(["fvm", "flutter", "build", "linux", "--release", "--no-pub"],
                       cwd=harness, check=True)
        yield harness / "build/linux/x64/release/bundle/operit2", fixture


def main() -> None:
    """Start a disposable gateway with explicit App roots and always stop its processes."""
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--binary", required=True, type=Path)
    parser.add_argument("--output", required=True, type=Path)
    parser.add_argument("--release-app", type=Path, help="Built minimal AOT Flutter benchmark host")
    parser.add_argument("--fixture", type=Path, help="Release native fixture used by the AOT host")
    parser.add_argument("--aot", action="store_true", help="Build a minimal release host and measure AOT App transport")
    args = parser.parse_args()
    args.output = args.output.resolve()
    args.output.parent.mkdir(parents=True, exist_ok=True)
    with ExitStack() as resources, tempfile.TemporaryDirectory(prefix="ob-") as temporary:
        if args.aot:
            if args.release_app is not None or args.fixture is not None:
                raise ValueError("--aot cannot be combined with prebuilt artifact arguments")
            args.release_app, args.fixture = resources.enter_context(release_transport_harness())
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
            status = json.loads(subprocess.check_output(
                [str(args.binary.resolve()), "gateway", "status", "--json"], env=environment))["status"]
            assert status["state"] == "ready"
            identity_validation = validate_identities(args.binary, environment, status["socket"], identity)
            args.output.with_suffix(".identities.json").write_text(json.dumps(identity_validation, indent=2))
            assert not (root / "config/storage.json").exists(), "App profile must not rewrite standalone CLI configuration"
            environment.update(OPERIT_BENCH_GATEWAY_SOCKET=status["socket"],
                               OPERIT_BENCH_GATEWAY_IDENTITY=identity,
                               OPERIT_FFI_BENCH_OUTPUT=str(args.output))
            if args.release_app is not None:
                if args.fixture is None:
                    raise ValueError("--release-app requires an explicit --fixture")
                environment["OPERIT_BENCH_FIXTURE"] = str(args.fixture.resolve())
                subprocess.run(["xvfb-run", "-a", str(args.release_app.resolve())],
                               env=environment, check=True, timeout=120)
            else:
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
