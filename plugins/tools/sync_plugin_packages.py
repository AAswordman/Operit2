from __future__ import annotations

import argparse
from contextlib import contextmanager, nullcontext
import base64
import hashlib
import json
import os
import re
import shutil
import subprocess
import sys
import tempfile
import threading
import time
import zipfile
import urllib.parse
import urllib.request
from concurrent.futures import ThreadPoolExecutor
from dataclasses import dataclass
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[2] / "tools/build_scripts"))
from build_cache import build_lock, maintain_build_cache
from cargo_build import cargo_build_environment

MANIFEST_FILENAMES = ("manifest.hjson", "manifest.json")
SYNCABLE_SUFFIXES = {".js", ".toolpkg"}
HOT_RELOAD_STATE_FILE = ".sync_hot_reload_state.json"
DEFAULT_JOBS = 4
XCODE_CROSS_ENVIRONMENT_KEYS = {
    "ARCHS",
    "AR",
    "CC",
    "CFLAGS",
    "CPP",
    "CPPFLAGS",
    "CURRENT_ARCH",
    "CXX",
    "CXXFLAGS",
    "EFFECTIVE_PLATFORM_NAME",
    "IPHONEOS_DEPLOYMENT_TARGET",
    "LDFLAGS",
    "NATIVE_ARCH",
    "PLATFORM_NAME",
    "RANLIB",
    "SDKROOT",
    "TARGET_BUILD_DIR",
    "VALID_ARCHS",
}
@dataclass(frozen=True)
class SyncPlanItem:
    mode: str
    source: Path
    destination_name: str


def _repo_root() -> Path:
    return Path(__file__).resolve().parents[2]


def _plugins_root() -> Path:
    return Path(__file__).resolve().parents[1]


def _plugin_packages_root() -> Path:
    return _plugins_root() / "packages"


def _find_manifest_file(folder: Path) -> Path | None:
    for file_name in MANIFEST_FILENAMES:
        manifest = folder / file_name
        if manifest.is_file():
            return manifest
    return None


# Validates the package build contract for a script-managed ToolPkg.
def _is_script_packed_toolpkg(folder: Path) -> bool:
    package_json = folder / "package.json"
    if not package_json.is_file():
        return False
    package_data = json.loads(package_json.read_text(encoding="utf-8"))
    if not isinstance(package_data, dict):
        raise ValueError(f"package.json must contain a JSON object: {package_json}")
    scripts = package_data.get("scripts")
    if not isinstance(scripts, dict):
        raise ValueError(f"package.json must define scripts: {package_json}")
    pack_script = scripts.get("pack:toolpkg")
    if not isinstance(pack_script, str) or not pack_script.strip():
        raise ValueError(f"package.json must define scripts.pack:toolpkg: {package_json}")
    return True


# Collects the output operations required for one plugin source directory.
def _collect_sync_plan(source_dir: Path) -> list[SyncPlanItem]:
    plans: list[SyncPlanItem] = []
    if not source_dir.is_dir():
        return plans

    for child in sorted(source_dir.iterdir(), key=lambda path: path.name.lower()):
        if child.name in {"types", "node_modules"}:
            continue
        if child.is_file() and child.suffix.lower() in SYNCABLE_SUFFIXES:
            plans.append(
                SyncPlanItem(
                    mode="copy",
                    source=child,
                    destination_name=child.name,
                )
            )
            continue
        if child.is_file() and child.suffix.lower() == ".ts" and not child.name.endswith(".d.ts"):
            plans.append(
                SyncPlanItem(
                    mode="compile-ts",
                    source=child,
                    destination_name=f"{child.stem}.js",
                )
            )
            continue
        if child.is_dir() and _find_manifest_file(child):
            plans.append(
                SyncPlanItem(
                    mode="copy-script-toolpkg" if _is_script_packed_toolpkg(child) else "pack",
                    source=child,
                    destination_name=f"{child.name}.toolpkg",
                )
            )
    return plans


# Runs one command and reports the exact command line on failure. The child's
# stderr is captured and printed when the command fails, so failures carry the
# actual tool output (pnpm version checks, compile errors) instead of a bare
# exit code.
def _run_checked_command(
    command: list[str],
    cwd: Path,
    *,
    dry_run: bool,
    env: dict[str, str] | None = None,
) -> None:
    command_text = subprocess.list2cmdline(command)
    if dry_run:
        print(f"DRY-RUN-CMD: (cd {cwd}) {command_text}")
        return
    print(f"RUN-CMD: (cd {cwd}) {command_text}")
    completed = subprocess.run(
        command, cwd=str(cwd), env=env, stderr=subprocess.PIPE,
        text=True, encoding="utf-8", errors="replace"
    )
    if completed.returncode != 0:
        stderr_tail = (completed.stderr or "").strip()[-4000:]
        if stderr_tail:
            print(stderr_tail, flush=True)
        raise RuntimeError(f"Command failed with exit code {completed.returncode}: {command_text}")


def _corepack_command() -> Path:
    """Returns the sole Corepack entry used by plugin builds on this host."""
    executable = "corepack.cmd" if os.name == "nt" else "corepack"
    return _plugins_root() / "tools" / "node_modules" / ".bin" / executable


def _prepare_corepack(*, dry_run: bool) -> None:
    """Pins Corepack and its cache before parallel package builds or nested pnpm scripts start."""
    tools_root = _plugins_root() / "tools"
    manifest = json.loads((tools_root / "package.json").read_text(encoding="utf-8"))
    version = manifest["dependencies"]["corepack"]
    installed_manifest = tools_root / "node_modules" / "corepack" / "package.json"
    installed_version = (
        json.loads(installed_manifest.read_text(encoding="utf-8"))["version"]
        if installed_manifest.is_file() else None
    )
    if installed_version != version:
        _run_checked_command(
            [_platform_command("npm"), "ci", "--prefix", str(tools_root),
             "--registry=https://registry.npmjs.org", "--no-audit", "--no-fund"],
            _repo_root(),
            dry_run=dry_run,
        )
    # Corepack's own pnpm shim also handles plain pnpm calls inside package scripts.
    bin_dir = str(tools_root / "node_modules" / ".bin")
    paths = os.environ.get("PATH", os.defpath).split(os.pathsep)
    os.environ["PATH"] = os.pathsep.join([bin_dir, *(path for path in paths if path != bin_dir)])
    # Older Corepack caches persist the obsolete pnpm.cjs entry in .corepack metadata.
    os.environ["COREPACK_HOME"] = str(_repo_root() / ".ci-tools" / "corepack" / version)
    os.environ["COREPACK_ENABLE_DOWNLOAD_PROMPT"] = "0"
    # Use the same registry for the signed manager archive and its native executable.
    os.environ["COREPACK_NPM_REGISTRY"] = "https://registry.npmjs.org"
    # Install the pinned pnpm binary once before parallel workers can race its first download.
    _run_checked_command(
        [str(_corepack_command()), "pnpm", "--version"],
        _plugin_packages_root() / "buildin" / "workflow",
        dry_run=dry_run,
    )


# Both Xcode and Flutter native-asset hooks can start without Homebrew on PATH.
# Keep explicit caller tools first and add the standard macOS host-tool locations.
def _plugin_build_environment() -> dict[str, str]:
    environment = os.environ.copy()
    if sys.platform == "darwin":
        paths = environment.get("PATH", os.defpath).split(os.pathsep)
        selected = environment.get("OPERIT_WASM_TOOL_PATH", "")
        if selected:
            paths = [path for path in selected.split(os.pathsep) if path] + paths
        else:
            # Flutter's native-asset hook can discard environment overrides.
            # Prefer Homebrew LLVM when present, as Apple clang lacks wasm32.
            for prefix in ("/opt/homebrew/opt", "/usr/local/opt"):
                for tool in ("lld", "llvm"):
                    directory = f"{prefix}/{tool}/bin"
                    if Path(directory).is_dir():
                        paths = [path for path in paths if path != directory]
                        paths.insert(0, directory)
        for directory in ("/opt/homebrew/bin", "/usr/local/bin"):
            if directory not in paths:
                paths.append(directory)
        environment["PATH"] = os.pathsep.join(paths)
    return environment


# Builds the environment used for host-only Cargo code generators.
def _host_cargo_environment() -> dict[str, str]:
    environment = os.environ.copy()
    for key in XCODE_CROSS_ENVIRONMENT_KEYS:
        environment.pop(key, None)
    if sys.platform == "darwin":
        completed = subprocess.run(
            ["xcrun", "--sdk", "macosx", "--show-sdk-path"],
            check=True,
            stdout=subprocess.PIPE,
            text=True,
        )
        environment["SDKROOT"] = completed.stdout.strip()
    _apply_rustup_proxy_environment(environment)
    # Generators run on the host even when invoked from a cross-compiling hook.
    for key in ("CARGO_BUILD_TARGET", "RUSTFLAGS", "CARGO_ENCODED_RUSTFLAGS"):
        environment.pop(key, None)
    # Core and the Flutter bridge have separate lockfiles. Their cdylib crates
    # emit unhashed rlibs, so sharing a target directory overwrites dependencies.
    environment.setdefault("CARGO_TARGET_DIR", str(_repo_root() / "core/target"))
    return cargo_build_environment([], environment, cwd=_repo_root() / "core")


# Fills rustup proxy variables when MSBuild or IDE builds omit the user env.
def _apply_rustup_proxy_environment(environment: dict[str, str]) -> None:
    current_rustup_home = Path(environment.get("RUSTUP_HOME", ""))
    current_cargo_home = Path(environment.get("CARGO_HOME", ""))
    if (
        (current_rustup_home / "toolchains").is_dir()
        and (current_cargo_home / "bin" / "cargo").exists()
    ):
        return
    derived: dict[str, str] = {}
    cargo = shutil.which("cargo")
    if cargo is not None:
        cargo_path = Path(cargo)
        derived.update(_environment_from_cargo_cmd(cargo_path))
        derived.update(_rustup_proxy_environment_from_cargo(cargo_path))
    if "RUSTUP_HOME" not in derived or "CARGO_HOME" not in derived:
        derived.update(_rustup_proxy_environment_from_path(environment.get("PATH", os.environ.get("PATH", ""))))
    for key, value in derived.items():
        if key == "RUSTUP_HOME":
            current_path = Path(environment.get(key, ""))
            is_usable = (current_path / "toolchains").is_dir()
        elif key == "CARGO_HOME":
            current_path = Path(environment.get(key, ""))
            is_usable = (current_path / "bin" / "cargo").exists()
        else:
            is_usable = bool(environment.get(key))
        if not is_usable:
            environment[key] = value


# Reads rustup variables assigned by a cargo.cmd wrapper.
def _environment_from_cargo_cmd(cargo: Path) -> dict[str, str]:
    if cargo.suffix.lower() not in {".cmd", ".bat"}:
        sibling = cargo.with_name("cargo.cmd")
        if not sibling.is_file():
            sibling = cargo.with_name("cargo.bat")
        cargo = sibling
    if not cargo.is_file():
        return {}
    derived: dict[str, str] = {}
    dp0 = str(cargo.parent) + os.sep
    try:
        lines = cargo.read_text(encoding="utf-8", errors="ignore").splitlines()
    except OSError:
        return {}
    for line in lines:
        stripped = line.strip()
        if not stripped.lower().startswith("set "):
            continue
        assignment = stripped[4:].strip().strip('"')
        if "=" not in assignment:
            continue
        key, value = assignment.split("=", 1)
        key = key.strip()
        if key not in {"CARGO_HOME", "RUSTUP_HOME", "RUSTUP_TOOLCHAIN"}:
            continue
        derived[key] = value.replace("%~dp0", dp0).replace("%~DP0", dp0)
    return derived


# Walks PATH for a rustup-proxy cargo.exe when the first cargo is a wrapper.
def _rustup_proxy_environment_from_path(path_value: str) -> dict[str, str]:
    names = ("cargo.exe", "cargo")
    for directory in path_value.split(os.pathsep):
        if not directory:
            continue
        for name in names:
            candidate = Path(directory) / name
            derived = _rustup_proxy_environment_from_cargo(candidate)
            if derived.get("RUSTUP_HOME") and derived.get("CARGO_HOME"):
                return derived
    return {}


# Derives CARGO_HOME/RUSTUP_HOME from a rustup-proxy cargo executable.
def _rustup_proxy_environment_from_cargo(cargo: Path) -> dict[str, str]:
    if not cargo.exists():
        return {}
    bin_dir = cargo.resolve().parent
    rustup_names = ("rustup.exe", "rustup")
    if not any((bin_dir / name).exists() for name in rustup_names):
        return {}
    cargo_home = bin_dir.parent
    root = cargo_home.parent
    # Distro rustup shims (for example /usr/bin/cargo next to /usr/bin/rustup)
    # resolve to system directories; deriving CARGO_HOME from them poisons the
    # environment with paths like /usr. Only trust a full rustup-managed
    # layout where the sibling rustup home also exists.
    for rustup_home in (
        root / "rustup",
        root / ".rustup",
        root / "operit-rustup",
    ):
        if not rustup_home.is_dir():
            continue
        derived = {
            "CARGO_HOME": str(cargo_home),
            "RUSTUP_HOME": str(rustup_home),
        }
        toolchain = _rustup_default_toolchain(rustup_home)
        if toolchain:
            derived["RUSTUP_TOOLCHAIN"] = toolchain
        return derived
    return {}


# Reads the default toolchain pinned by a rustup home.
def _rustup_default_toolchain(rustup_home: Path) -> str | None:
    settings = rustup_home / "settings.toml"
    if not settings.is_file():
        return None
    for line in settings.read_text(encoding="utf-8").splitlines():
        stripped = line.strip()
        if not stripped.startswith("default_toolchain"):
            continue
        _, _, value = stripped.partition("=")
        toolchain = value.strip().strip('"').strip("'")
        return toolchain or None
    return None


# Resolves host tools through the configured toolchain before handing them to subprocess.
def _platform_command(executable: str) -> str:
    candidates = [executable]
    if os.name == "nt":
        # The repository-managed Windows toolchain ships a cargo.cmd wrapper
        # which pins the rustup toolchain. Prefer it over cargo.exe, because
        # cargo.exe is a rustup proxy and otherwise depends on the caller's
        # default-toolchain state (which is often stale inside VS Code).
        cargo_home = os.environ.get("CARGO_HOME", "").strip()
        if not cargo_home:
            derived: dict[str, str] = {}
            _apply_rustup_proxy_environment(derived)
            cargo_home = derived.get("CARGO_HOME", "").strip()
        if cargo_home:
            configured_wrapper = Path(cargo_home) / "bin" / f"{executable}.cmd"
            if configured_wrapper.is_file():
                return str(configured_wrapper)
        candidates.insert(0, f"{executable}.cmd")

    for candidate in candidates:
        resolved = shutil.which(candidate)
        if resolved is not None:
            return resolved
    raise FileNotFoundError(
        f"Required executable is not available on PATH: {', '.join(candidates)}"
    )


def _typescript_command(repo_root: Path, *, dry_run: bool) -> str:
    """Resolves the repository-managed TypeScript compiler before PATH."""
    executable = "tsc.cmd" if os.name == "nt" else "tsc"
    repository_executable = (
        repo_root / ".ci-tools" / "typescript" / "node_modules" / ".bin" / executable
    )
    if repository_executable.is_file():
        return str(repository_executable)

    resolved_executable = shutil.which(executable)
    if resolved_executable is not None:
        return resolved_executable

    if dry_run:
        return executable

    raise FileNotFoundError(
        "TypeScript compiler not found. Expected the repository-managed compiler at "
        f"{repository_executable} or '{executable}' on PATH."
    )


def _generate_plugin_sdk_types(repo_root: Path, *, dry_run: bool) -> None:
    core_root = repo_root / "core"
    sdk_source_root = core_root / "crates" / "plugin" / "sdk" / "src"
    declaration_root = repo_root / "plugins" / "types" / "v201"
    _run_checked_command(
        [
            _platform_command("cargo"),
            "run",
            "-p",
            "operit-plugin-sdk-codegen",
            "--",
            "generate",
            str(sdk_source_root),
            str(declaration_root),
        ],
        core_root,
        dry_run=dry_run,
        env=_host_cargo_environment(),
    )


# Requires the production loader and registration engine to accept every synchronized artifact.
def _validate_plugin_packages(repo_root: Path, jobs: list[tuple[Path, Path]], *, dry_run: bool) -> None:
    if os.environ.get("OPERIT_LOCAL_PACKAGE_WITHOUT_TESTS") == "1":
        return
    environment = _host_cargo_environment()
    environment.pop("CARGO_BUILD_TARGET", None)
    environment["OPERIT_PLUGIN_PARSE_INPUTS"] = json.dumps(
        {source.name: str(output.resolve()) for source, output in jobs}
    )
    _run_checked_command(
        [_platform_command("cargo"), "test", "--locked", "-p", "operit-js-bridge", "--lib",
         "plugin_parse_gate", "--", "--include-ignored", "--nocapture", "--test-threads=1"],
        repo_root / "core", dry_run=dry_run, env=environment,
    )


def _iter_signature_files(paths: list[Path]) -> list[Path]:
    seen: set[Path] = set()
    files: list[Path] = []
    for path in paths:
        if not path.is_file() or path in seen:
            continue
        seen.add(path)
        files.append(path)
    files.sort(key=lambda path: path.as_posix().lower())
    return files


def _compute_paths_signature(base_dir: Path, paths: list[Path]) -> str:
    digest = hashlib.sha256()
    for file_path in _iter_signature_files(paths):
        digest.update(file_path.relative_to(base_dir).as_posix().encode("utf-8"))
        digest.update(b"\0")
        with file_path.open("rb") as handle:
            for chunk in iter(lambda: handle.read(1024 * 1024), b""):
                digest.update(chunk)
        digest.update(b"\0")
    return digest.hexdigest()


def _collect_prebuild_inputs(source_dir: Path, child_dir: Path) -> list[Path]:
    paths: list[Path] = []
    tsconfig = child_dir / "tsconfig.json"
    if tsconfig.is_file():
        paths.append(tsconfig)
    for file_path in child_dir.rglob("*"):
        if "node_modules" in file_path.parts:
            continue
        if file_path.is_file() and file_path.suffix.lower() in {".ts", ".d.ts"}:
            paths.append(file_path)
    types_dir = _plugins_root() / "types"
    if types_dir.is_dir():
        for file_path in types_dir.rglob("*"):
            if file_path.is_file() and file_path.suffix.lower() in {".ts", ".d.ts"}:
                paths.append(file_path)
    package_json = child_dir / "package.json"
    if package_json.is_file():
        paths.append(package_json)
        build_script = child_dir / "build.js"
        if build_script.is_file():
            paths.append(build_script)
    return paths


def _collect_root_prebuild_inputs(source_dir: Path) -> list[Path]:
    paths: list[Path] = []
    tsconfig = source_dir / "tsconfig.json"
    if tsconfig.is_file():
        paths.append(tsconfig)
    for file_path in source_dir.iterdir():
        if file_path.is_file() and file_path.suffix.lower() in {".ts", ".d.ts"}:
            paths.append(file_path)
    types_dir = _plugins_root() / "types"
    if types_dir.is_dir():
        for file_path in types_dir.rglob("*"):
            if file_path.is_file() and file_path.suffix.lower() in {".ts", ".d.ts"}:
                paths.append(file_path)
    return paths


def _load_state(path: Path) -> dict[str, str]:
    if not path.is_file():
        return {}
    data = json.loads(path.read_text(encoding="utf-8"))
    if not isinstance(data, dict):
        raise ValueError(f"State file must contain a JSON object: {path}")
    return {str(key): str(value) for key, value in data.items()}


def _save_state(path: Path, state: dict[str, str]) -> None:
    path.write_text(json.dumps(state, indent=2, ensure_ascii=False) + "\n", encoding="utf-8")



def _collect_hot_reload_outputs(output_dir: Path) -> list[Path]:
    if not output_dir.is_dir():
        return []
    return [
        file_path
        for file_path in output_dir.iterdir()
        if file_path.is_file() and file_path.suffix.lower() in SYNCABLE_SUFFIXES
    ]


def _compute_hot_reload_signature(output_dir: Path) -> str:
    digest = hashlib.sha256()
    if output_dir.is_dir():
        for file_path in _iter_signature_files(_collect_hot_reload_outputs(output_dir)):
            digest.update(file_path.name.encode("utf-8"))
            digest.update(b"\0")
            with file_path.open("rb") as handle:
                for chunk in iter(lambda: handle.read(1024 * 1024), b""):
                    digest.update(chunk)
            digest.update(b"\0")
    return digest.hexdigest()


# Lists command lines of currently running processes for VM service discovery.
def _running_process_command_lines() -> list[str]:
    if os.name == "nt":
        command = [
            "powershell.exe",
            "-NoProfile",
            "-NonInteractive",
            "-Command",
            "Get-CimInstance Win32_Process | Select-Object -ExpandProperty CommandLine",
        ]
    else:
        command = ["ps", "-Ao", "args="]
    completed = subprocess.run(
        command,
        capture_output=True,
        check=True,
        text=True,
        encoding="utf-8",
        errors="replace",
    )
    return [line.strip() for line in completed.stdout.splitlines() if line.strip()]


# Finds the authenticated VM service URI created by Flutter's development service.
def _discover_vm_service() -> str:
    uri_pattern = re.compile(
        r"--vm-service-uri=(?:\"([^\"]+)\"|'([^']+)'|([^\s]+))"
    )
    candidates: set[str] = set()
    for command_line in _running_process_command_lines():
        if not re.search(r"\bdevelopment-service\b", command_line):
            continue
        match = uri_pattern.search(command_line)
        if match is None:
            continue
        candidate = next(value for value in match.groups() if value)
        parsed = urllib.parse.urlsplit(candidate)
        if parsed.scheme in {"http", "https", "ws", "wss"} and parsed.netloc:
            candidates.add(candidate)
    if len(candidates) != 1:
        raise RuntimeError(
            "Expected exactly one running Flutter development service with an authenticated VM Service URI; "
            f"found {len(candidates)}"
        )
    discovered = next(iter(candidates))
    print("Found the Flutter development service")
    return discovered


@contextmanager
def _android_service(serial: str):
    """Forward just the selected Operit Debug VM and remove only our own forwarding rule."""
    command = ["adb", "-s", serial] if serial else ["adb", "-d"]

    def adb(*args: str) -> str:
        """Run adb without logging the private VM address."""
        return subprocess.check_output([*command, *args], timeout=30, encoding="utf-8", errors="replace").strip()

    adb("shell", "am", "start", "-W", "-n", "app.operit.debug/app.operit.MainActivity")
    deadline = time.monotonic() + 12
    while True:
        pid = adb("shell", "pidof", "app.operit.debug")
        if not pid.isdigit():
            raise RuntimeError("Expected one running Operit Debug process")
        logs = adb("logcat", "-d", "--pid=" + pid, "flutter:I", "*:S")
        matches = re.findall(r"Dart VM service is listening on http://127\.0\.0\.1:(\d+)(/[^\s]+)", logs)
        if matches:
            break
        if time.monotonic() >= deadline:
            raise RuntimeError("Operit Debug VM address unavailable. Restart Debug or pass --vm-service.")
        time.sleep(0.25)
    remote, path = matches[-1]
    port = adb("forward", "tcp:0", "tcp:" + remote)
    try:
        yield "http://127.0.0.1:" + port + path
    finally:
        adb("forward", "--remove", "tcp:" + port)


# Uploads packages and waits for the running application's reload acknowledgement.
def _maybe_hot_reload_output(
    source_dir: Path,
    output_dir: Path,
    *,
    state_key: str,
    label: str,
    dry_run: bool,
    disabled: bool,
    timeout_seconds: float,
    vm_service: str | None,
    install: Path | None = None,
) -> None:
    if dry_run or disabled:
        return
    if vm_service is None:
        vm_service = _discover_vm_service()
    parsed = urllib.parse.urlsplit(vm_service)
    if parsed.scheme not in {"http", "https", "ws", "wss"} or not parsed.netloc:
        raise ValueError("--vm-service must be a complete authenticated VM Service URL")
    scheme = {"ws": "http", "wss": "https"}.get(parsed.scheme, parsed.scheme)
    path = parsed.path.removesuffix("/ws").rstrip("/") + "/"
    endpoint = urllib.parse.urlunsplit((scheme, parsed.netloc, path, "", ""))

    # Calls the VM service HTTP interface and rejects protocol errors.
    def call(method: str, **params: str) -> dict:
        url = endpoint + method + "?" + urllib.parse.urlencode(params)
        with urllib.request.urlopen(url, timeout=timeout_seconds) as response:
            payload = json.load(response)
        if "error" in payload:
            raise RuntimeError(f"Plugin hot reload failed: {payload['error']}")
        return payload["result"]

    isolates = []
    for isolate in call("getVM")["isolates"]:
        info = call("getIsolate", isolateId=isolate["id"])
        if "ext.operit.reloadPlugins" in info.get("extensionRPCs", []):
            isolates.append(isolate["id"])
    if len(isolates) != 1:
        raise RuntimeError("Expected exactly one app isolate with ext.operit.reloadPlugins; restart the debug app with the new endpoint")
    isolate_id = isolates[0]
    begin = call("ext.operit.reloadPlugins", isolateId=isolate_id, action="begin")
    if install and not begin.get("verifiedToolPkgImport"):
        raise RuntimeError("The running Debug app lacks verified ToolPkg import. Update the Debug host once.")
    artifacts = [install] if install else _iter_signature_files(_collect_hot_reload_outputs(output_dir))
    for artifact in artifacts:
        raw = artifact.read_bytes()
        content = base64.b64encode(raw).decode("ascii")
        for offset in range(0, len(content), 24000):
            call("ext.operit.reloadPlugins", isolateId=isolate_id, action="chunk",
                 name=artifact.name, content=content[offset:offset + 24000])
    if install:
        digest = hashlib.sha256(raw).hexdigest()
        result = call("ext.operit.reloadPlugins", isolateId=isolate_id, action="install",
                      name=install.name, sha256=digest)
        if result.get("sha256") != digest or not result.get("ok") or not result.get("package"):
            raise RuntimeError("Core did not confirm the active ToolPkg bytes")
        print(f"HOT-RELOAD-DONE: {result['package']} v{result['version']} sha256={digest}")
        return
    call("ext.operit.reloadPlugins", isolateId=isolate_id, action="commit")
    signature = _compute_hot_reload_signature(output_dir)
    state_file = source_dir / HOT_RELOAD_STATE_FILE
    state = _load_state(state_file)
    state[state_key] = signature
    _save_state(state_file, state)
    print(f"HOT-RELOAD-DONE: {label} application acknowledged reload")


def _toolpkg_output_signature(folder: Path) -> str | None:
    """Fingerprints the complete generated tree required by a directory ToolPkg."""
    outputs = [path for path in (folder / "dist").rglob("*")
               if path.is_file() and path.suffix != ".toolpkg"]
    if not any(path.suffix == ".js" for path in outputs):
        return None
    return _compute_paths_signature(folder, outputs)


def _script_prebuild_signature(repo_root: Path, folder: Path) -> str:
    """Hash script sources, resources, lockfiles and shared SDK inputs without walking dependencies."""
    inputs = []
    for directory, children, files in os.walk(folder, followlinks=False):
        children[:] = [name for name in children if name not in {"node_modules", "dist", ".git"}
                       and not (Path(directory) / name).is_symlink()]
        inputs.extend(Path(directory) / name for name in files
                      if not name.startswith(".sync_") and not name.endswith(".toolpkg"))
    types = repo_root / "plugins/types"
    inputs.extend(types.rglob("*.ts"))
    inputs.extend(repo_root / name for name in (
        "plugins/tools/sync_plugin_packages.py", "plugins/tools/package.json",
        "plugins/tools/package-lock.json"))
    signature = _compute_paths_signature(repo_root, inputs)
    return f"{sys.platform}:{os.environ.get('OPERIT_WASM_TOOL_PATH', '')}:{signature}"


def _script_output_signature(folder: Path) -> str | None:
    """Require the archive and every generated dist file to survive before reusing a build."""
    archive = folder / "dist" / f"{folder.name}.toolpkg"
    if not archive.is_file():
        return None
    return _compute_paths_signature(folder, [path for path in (folder / "dist").rglob("*")
                                            if path.is_file()])


def _copy_if_changed(source: Path, destination: Path) -> None:
    """Keep Cargo and Flutter input timestamps intact when package bytes are unchanged."""
    if not destination.is_file() or not _files_equal(source, destination):
        shutil.copy2(source, destination)


def _files_equal(first: Path, second: Path) -> bool:
    """Compare complete file contents without trusting timestamps or a stat-based cache."""
    if first.stat().st_size != second.stat().st_size:
        return False
    with first.open("rb") as left, second.open("rb") as right:
        while True:
            chunk = left.read(1024 * 1024)
            if chunk != right.read(1024 * 1024):
                return False
            if not chunk:
                return True


# Builds ToolPkg sources before their synchronization operations run.
def _prebuild_plans(
    repo_root: Path, source_dir: Path, plans: list[SyncPlanItem], *,
    dry_run: bool, jobs: int = DEFAULT_JOBS,
) -> None:
    state_file = source_dir / ".sync_state.json"
    state = _load_state(state_file)

    # Compiles one TypeScript project using the repository toolchain.
    def run_typescript(tsconfig: Path) -> None:
        _run_checked_command(
            [_typescript_command(repo_root, dry_run=dry_run), "-p", str(tsconfig)],
            repo_root,
            dry_run=dry_run,
        )

    # Builds root scripts without sharing mutable cache state with other workers.
    def prebuild_root() -> dict[str, str]:
        tsconfig = source_dir / "tsconfig.json"
        if not tsconfig.is_file():
            raise ValueError(f"Missing tsconfig.json for TypeScript plugins: {source_dir}")
        signature = _compute_paths_signature(repo_root, _collect_root_prebuild_inputs(source_dir))
        key = "prebuild:."
        # A saved input signature does not guarantee that generated files survived cleanup.
        compiled_outputs_exist = all(
            (_plugins_root() / ".out" / source_dir.name / f"{plan.source.stem}.js").is_file()
            for plan in plans
            if plan.mode == "compile-ts"
        )
        if state.get(key) == signature and compiled_outputs_exist:
            print(f"SKIP-PREBUILD: {source_dir}")
            return {}
        run_typescript(tsconfig)
        return {key: signature}

    # Keeps dependency installation and packaging ordered within each independent package.
    def prebuild_child(child_dir: Path) -> dict[str, str]:
        if _is_script_packed_toolpkg(child_dir):
            key = f"script:{child_dir.name}"
            signature = _script_prebuild_signature(repo_root, child_dir)
            output_signature = _script_output_signature(child_dir)
            build_environment = _plugin_build_environment()
            corepack_command = str(_corepack_command())
            package_data = json.loads((child_dir / "package.json").read_text(encoding="utf-8"))
            has_dependencies = "dependencies" in package_data or "devDependencies" in package_data
            installed = not has_dependencies or (child_dir / "node_modules").is_dir()
            if (state.get(key) == signature and output_signature is not None
                    and state.get(f"{key}:outputs") == output_signature and installed):
                print(f"SKIP-PREBUILD: {child_dir}")
                return {}
            if has_dependencies:
                _run_checked_command(
                    [corepack_command, "pnpm", "install", "--frozen-lockfile"],
                    child_dir,
                    dry_run=dry_run,
                    env=build_environment,
                )
            _run_checked_command(
                [corepack_command, "pnpm", "run", "pack:toolpkg"],
                child_dir,
                dry_run=dry_run,
                env=build_environment,
            )
            if dry_run:
                return {}
            output_signature = _script_output_signature(child_dir)
            if output_signature is None:
                raise RuntimeError(f"Package build produced no ToolPkg archive: {child_dir / 'dist'}")
            return {key: _script_prebuild_signature(repo_root, child_dir),
                    f"{key}:outputs": output_signature}

        tsconfig = child_dir / "tsconfig.json"
        if not tsconfig.is_file():
            return {}
        signature = _compute_paths_signature(repo_root, _collect_prebuild_inputs(source_dir, child_dir))
        key = f"prebuild:{child_dir.relative_to(source_dir).as_posix()}"
        output_key = f"{key}:outputs"
        output_signature = _toolpkg_output_signature(child_dir)
        if (state.get(key) == signature and output_signature is not None
                and state.get(output_key) == output_signature):
            print(f"SKIP-PREBUILD: {child_dir}")
            return {}
        run_typescript(tsconfig)
        if dry_run:
            return {}
        output_signature = _toolpkg_output_signature(child_dir)
        if output_signature is None:
            raise RuntimeError(f"TypeScript build produced no ToolPkg JavaScript under {child_dir / 'dist'}")
        return {key: signature, output_key: output_signature}

    child_dirs = sorted(
        {plan.source for plan in plans if plan.source.is_dir()},
        key=lambda path: path.name.lower(),
    )
    with ThreadPoolExecutor(max_workers=jobs) as executor:
        futures = []
        if any(plan.mode == "compile-ts" for plan in plans):
            futures.append(executor.submit(prebuild_root))
        futures.extend(executor.submit(prebuild_child, child_dir) for child_dir in child_dirs)
        updates = [future.result() for future in futures]
    # Commit cache changes only after every worker succeeds, on the coordinating thread.
    for update in updates:
        state.update(update)
    if any(updates) and not dry_run:
        _save_state(state_file, state)


_FALLBACK_GIT_LOCK = threading.Lock()


# Collects versioned sources and local compiler outputs for the runtime archive.
def _iter_files_for_pack(repo_root: Path, folder: Path) -> list[Path]:
    folder_rel = folder.relative_to(repo_root).as_posix()
    completed = subprocess.run(
        ["git", "ls-files", "-z", "--cached", "--others", "--exclude-standard", "--", folder_rel],
        cwd=str(repo_root),
        capture_output=True,
        check=False,
    )
    if completed.returncode != 0 and not (repo_root / ".git").exists():
        fallback_git_dir = repo_root / "tools" / "release" / "work" / ".fallback-git"
        with _FALLBACK_GIT_LOCK:
            if not (fallback_git_dir / "HEAD").is_file():
                fallback_git_dir.mkdir(parents=True, exist_ok=True)
                subprocess.run(["git", "init", "--bare", "--quiet", str(fallback_git_dir)], check=True)
        completed = subprocess.run(
            [
                "git",
                f"--git-dir={fallback_git_dir}",
                f"--work-tree={repo_root}",
                "ls-files",
                "-z",
                "--cached",
                "--others",
                "--exclude-standard",
                "--",
                folder_rel,
            ],
            cwd=str(repo_root),
            capture_output=True,
            check=False,
        )
    if completed.returncode != 0:
        raise RuntimeError(f"git ls-files failed for: {folder_rel}")

    files: list[Path] = []
    seen: set[Path] = set()
    for raw_path in completed.stdout.split(b"\x00"):
        if not raw_path:
            continue
        file_path = repo_root / Path(raw_path.decode("utf-8"))
        if file_path.is_file() and file_path not in seen:
            seen.add(file_path)
            files.append(file_path)
    # Git ignores compiler outputs; runtime archives still require those files.
    generated_files = [
        *(folder / "dist").rglob("*"),
        *(folder / "resources").rglob("*.wasm"),
        *(folder / "modules").rglob("*.wasm"),
    ]
    for file_path in generated_files:
        if file_path.is_file() and file_path.suffix != ".toolpkg" and file_path not in seen:
            seen.add(file_path)
            files.append(file_path)
    files.sort(key=lambda path: path.relative_to(folder).as_posix())
    return files


# Packs a directory ToolPkg after checking the JavaScript entries declared in its JSON manifest.
def _pack_toolpkg_folder(repo_root: Path, source_folder: Path, destination_file: Path) -> None:
    manifest_file = _find_manifest_file(source_folder)
    if manifest_file is None:
        raise ValueError(f"Missing manifest.hjson or manifest.json: {source_folder}")
    entries = {file.relative_to(source_folder).as_posix(): file
               for file in _iter_files_for_pack(repo_root, source_folder)}
    if manifest_file.name not in entries:
        raise ValueError(f"{manifest_file} is missing from the package file list")
    if manifest_file.suffix == ".json":
        manifest = json.loads(manifest_file.read_text(encoding="utf-8"))
        main = manifest.get("main", "")
        required = [("manifest.main", main)] if main else []
        required.extend(
            (f"manifest.subpackages[{index}].entry", subpackage["entry"])
            for index, subpackage in enumerate(manifest.get("subpackages", []))
        )
        for field, path in required:
            if path not in entries:
                raise ValueError(f"{manifest_file}: missing {field} {path!r}; package files: {', '.join(entries)}")
    destination_file.parent.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(dir=destination_file.parent, prefix=".toolpkg-") as temporary:
        candidate = Path(temporary) / destination_file.name
        with zipfile.ZipFile(candidate, mode="w", compression=zipfile.ZIP_DEFLATED) as archive:
            for name, file_path in entries.items():
                # Source timestamps and permissions must not change the bundled package identity.
                entry = zipfile.ZipInfo(name)
                entry.compress_type = zipfile.ZIP_DEFLATED
                entry.create_system = 3
                entry.external_attr = 0o100644 << 16
                entry.file_size = file_path.stat().st_size
                with file_path.open("rb") as source, archive.open(entry, "w") as output:
                    shutil.copyfileobj(source, output)
        if not destination_file.is_file() or not _files_equal(candidate, destination_file):
            candidate.replace(destination_file)


def _delete_unplanned_outputs(output_dir: Path, planned_names: set[str], *, dry_run: bool) -> int:
    if not output_dir.is_dir():
        return 0
    deleted = 0
    for file_path in sorted(output_dir.iterdir(), key=lambda path: path.name.lower()):
        if not file_path.is_file() or file_path.suffix.lower() not in SYNCABLE_SUFFIXES:
            continue
        if file_path.name in planned_names:
            continue
        print(f"{'DRY-DELETE' if dry_run else 'DELETE'}: {file_path}")
        if not dry_run:
            file_path.unlink()
        deleted += 1
    return deleted


# Synchronizes one plugin source directory into its runtime output directory.
def _sync(
    source_dir: Path, output_dir: Path, *, dry_run: bool, jobs: int = DEFAULT_JOBS,
    selected: SyncPlanItem | None = None,
) -> tuple[int, int, int]:
    repo_root = _repo_root()
    plans = [selected] if selected else _collect_sync_plan(source_dir)
    _prebuild_plans(repo_root, source_dir, plans, dry_run=dry_run, jobs=jobs)
    state_file = source_dir / ".sync_state.json"
    state = _load_state(state_file)

    if not dry_run:
        output_dir.mkdir(parents=True, exist_ok=True)

    planned_names = {plan.destination_name for plan in plans}
    deleted = 0 if selected else _delete_unplanned_outputs(output_dir, planned_names, dry_run=dry_run)
    # Writes each independent artifact to its own destination after successful prebuilds.
    def sync_plan(plan: SyncPlanItem) -> tuple[int, int, dict[str, str]]:
        destination = output_dir / plan.destination_name
        if plan.mode == "copy":
            print(f"{'DRY-COPY' if dry_run else 'COPY'}: {plan.source} -> {destination}")
            if not dry_run:
                _copy_if_changed(plan.source, destination)
            return 1, 0, {}
        elif plan.mode == "compile-ts":
            compiled = _plugins_root() / ".out" / source_dir.name / f"{plan.source.stem}.js"
            print(f"{'DRY-COPY' if dry_run else 'COPY'}: {compiled} -> {destination}")
            if not dry_run:
                if not compiled.is_file():
                    raise FileNotFoundError(f"Compiled JavaScript not found: {compiled}")
                _copy_if_changed(compiled, destination)
            return 1, 0, {}
        elif plan.mode == "copy-script-toolpkg":
            archive = plan.source / "dist" / plan.destination_name
            print(f"{'DRY-COPY' if dry_run else 'COPY'}: {archive} -> {destination}")
            if not dry_run:
                if not archive.is_file():
                    raise FileNotFoundError(f"Script-packed ToolPkg not found: {archive}")
                _copy_if_changed(archive, destination)
            return 0, 1, {}
        else:
            key = f"pack:{plan.source.name}"
            signature = _compute_paths_signature(repo_root, _iter_files_for_pack(repo_root, plan.source))
            output_signature = hashlib.sha256(destination.read_bytes()).hexdigest() if destination.is_file() else None
            if (state.get(key) == signature and output_signature is not None
                    and state.get(f"{key}:outputs") == output_signature):
                print(f"SKIP-PACK: {plan.source}")
                return 0, 1, {}
            print(f"{'DRY-PACK' if dry_run else 'PACK'}: {plan.source} -> {destination}")
            if not dry_run:
                _pack_toolpkg_folder(repo_root, plan.source, destination)
                return 0, 1, {key: signature, f"{key}:outputs": hashlib.sha256(destination.read_bytes()).hexdigest()}
            return 0, 1, {}
    with ThreadPoolExecutor(max_workers=jobs) as executor:
        results = list(executor.map(sync_plan, plans))
    copied = sum(result[0] for result in results)
    packed = sum(result[1] for result in results)
    updates = {key: value for _, _, update in results for key, value in update.items()}
    if updates and not dry_run:
        state.update(updates)
        _save_state(state_file, state)
    return copied, packed, deleted


def _stage_flutter_assets(source_dir: Path, output_dir: Path, *, dry_run: bool) -> None:
    """Stages the exact prepared package set for Flutter's application resource bundle."""
    if not source_dir.is_dir():
        raise FileNotFoundError(f"Prepared plugin assets not found: {source_dir}")
    sources = sorted(path for path in source_dir.iterdir()
                     if path.is_file() and path.suffix.lower() in SYNCABLE_SUFFIXES)
    if not dry_run:
        output_dir.mkdir(parents=True, exist_ok=True)
    _delete_unplanned_outputs(output_dir, {path.name for path in sources}, dry_run=dry_run)
    for source in sources:
        destination = output_dir / source.name
        if not dry_run:
            _copy_if_changed(source, destination)


def _deploy_toolpkg(args: argparse.Namespace) -> None:
    """Build one ToolPkg into isolated output and verify it through the running Core importer."""
    start = time.monotonic()
    scopes = {"all": ("buildin", "external", "examples"), "runtime": ("buildin", "external")}
    matches = [plan for scope in scopes.get(args.source, (args.source,))
               for plan in _collect_sync_plan(_plugin_packages_root() / scope)
               if plan.destination_name == args.package.removesuffix(".toolpkg") + ".toolpkg"]
    if len(matches) != 1:
        raise ValueError(f"Expected one matching ToolPkg for {args.package!r} in {args.source}, found {len(matches)}")
    plan = matches[0]
    source = plan.source.parent
    output = _plugins_root() / ".out" / "debug" / source.name / plan.destination_name.removesuffix(".toolpkg")
    if plan.mode == "copy-script-toolpkg":
        _prepare_corepack(dry_run=args.dry_run)
    _sync(source, output, dry_run=args.dry_run, jobs=1, selected=plan)
    if args.dry_run:
        return
    built = time.monotonic()
    service = _android_service(args.android) if args.android is not None else nullcontext(args.vm_service)
    with service as vm:
        _maybe_hot_reload_output(source, output, state_key="", label=plan.destination_name,
                                 dry_run=False, disabled=False, timeout_seconds=args.hot_reload_timeout,
                                 vm_service=vm, install=output / plan.destination_name)
    print(f"Build {built-start:.2f}s, install and verify {time.monotonic()-built:.2f}s")


# Parses a positive concurrency limit before starting any build commands.
def _positive_jobs(value: str) -> int:
    jobs = int(value)
    if jobs < 1:
        raise argparse.ArgumentTypeError("jobs must be at least 1")
    return jobs


# Builds and validates all requested packages before publishing application resources.
def main() -> int:
    """Serialize package writers shared by native builds and Flutter's asset hook."""
    repo_root = _repo_root()
    # Writers must not interleave archives, cache state, or the parser's inputs.
    with build_lock(repo_root / ".ci-tools/build-cache/plugin-sync.lock", blocking=True):
        return _sync_main()


def _sync_main() -> int:
    """Prepare, validate and publish one complete package synchronization."""
    sys.stdout.reconfigure(encoding="utf-8")
    sys.stderr.reconfigure(encoding="utf-8")
    plugins_root = _plugins_root()
    repo_root = _repo_root()
    parser = argparse.ArgumentParser(description="Sync Operit2 plugin package sources.")
    parser.add_argument(
        "--source",
        choices=("buildin", "external", "runtime", "examples", "all"),
        default="all",
    )
    parser.add_argument("--dry-run", action="store_true")
    parser.add_argument("--jobs", type=_positive_jobs, default=DEFAULT_JOBS,
                        help=f"Maximum parallel package jobs (default: {DEFAULT_JOBS}); use 1 for serial builds.")
    parser.add_argument(
        "--buildin-output",
        default=str(repo_root / "core" / "crates" / "runtime" / "application" / "assets" / "plugins" / "buildin"),
    )
    parser.add_argument(
        "--external-output",
        default=str(repo_root / "core" / "crates" / "runtime" / "application" / "assets" / "plugins" / "external"),
    )
    parser.add_argument(
        "--examples-output",
        default=str(plugins_root / ".out" / "examples"),
    )
    parser.add_argument("--no-hot-reload", action="store_true")
    parser.add_argument("--flutter-assets", action="store_true",
                        help="Stage prepared runtime packages in Flutter's application assets.")
    parser.add_argument("--package", help="Build and install one ToolPkg by folder name, with Core readback")
    target = parser.add_mutually_exclusive_group()
    target.add_argument("--vm-service", help="Authenticated VM Service URL printed by fvm flutter run")
    target.add_argument("--android", nargs="?", const="", metavar="SERIAL", help="Target Operit Debug via adb")
    parser.add_argument("--hot-reload-timeout", type=float)
    args = parser.parse_args()
    if args.hot_reload_timeout is None:
        args.hot_reload_timeout = 30.0 if args.package else 5.0
    if args.android is not None and not args.package:
        parser.error("--android requires --package")
    if args.package:
        if args.no_hot_reload or args.flutter_assets:
            parser.error("--package installs directly and cannot be combined with asset staging or --no-hot-reload")
        _deploy_toolpkg(args)
        return 0
    if not args.dry_run:
        maintain_build_cache(repo_root)

    _prepare_corepack(dry_run=bool(args.dry_run))
    _generate_plugin_sdk_types(repo_root, dry_run=bool(args.dry_run))

    total_copied = 0
    total_packed = 0
    total_deleted = 0
    jobs: list[tuple[Path, Path]] = []
    if args.source in {"buildin", "runtime", "all"}:
        jobs.append((_plugin_packages_root() / "buildin", Path(args.buildin_output)))
    if args.source in {"external", "runtime", "all"}:
        jobs.append((_plugin_packages_root() / "external", Path(args.external_output)))
    if args.source in {"examples", "all"}:
        jobs.append((_plugin_packages_root() / "examples", Path(args.examples_output)))

    for source_dir, output_dir in jobs:
        copied, packed, deleted = _sync(source_dir, output_dir, dry_run=args.dry_run, jobs=args.jobs)
        total_copied += copied
        total_packed += packed
        total_deleted += deleted

    _validate_plugin_packages(repo_root, jobs, dry_run=args.dry_run)

    if args.flutter_assets:
        asset_root = repo_root / "apps/flutter/app/assets/operit/plugins"
        for source_dir, output_dir in jobs:
            if source_dir.name in {"buildin", "external"}:
                _stage_flutter_assets(output_dir, asset_root / source_dir.name, dry_run=args.dry_run)

    if args.source in {"buildin", "runtime", "all"}:
        _maybe_hot_reload_output(
            _plugin_packages_root() / "buildin",
            Path(args.buildin_output),
            state_key="buildin-output",
            label="buildin",
            dry_run=args.dry_run,
            disabled=bool(args.no_hot_reload),
            timeout_seconds=float(args.hot_reload_timeout),
            vm_service=args.vm_service,
        )
    if args.source in {"external", "runtime", "all"}:
        _maybe_hot_reload_output(
            _plugin_packages_root() / "external",
            Path(args.external_output),
            state_key="external-output",
            label="external",
            dry_run=args.dry_run,
            disabled=bool(args.no_hot_reload),
            timeout_seconds=float(args.hot_reload_timeout),
            vm_service=args.vm_service,
        )

    print(
        "Done. "
        f"source={args.source}, copied={total_copied}, packed={total_packed}, "
        f"deleted={total_deleted}, dry_run={bool(args.dry_run)}"
    )
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
