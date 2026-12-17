"""Verify ToolPkg identity depends on file contents rather than filesystem metadata."""

import hashlib
import importlib.util
import io
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import threading
import unittest
from unittest.mock import patch
import zipfile


REPO_ROOT = Path(__file__).resolve().parents[2]
SPEC = importlib.util.spec_from_file_location(
    "sync_plugin_packages", REPO_ROOT / "plugins/tools/sync_plugin_packages.py"
)
SYNC = importlib.util.module_from_spec(SPEC)
sys.modules[SPEC.name] = SYNC
SPEC.loader.exec_module(SYNC)


class PluginPackageSyncTests(unittest.TestCase):
    # Keep orchestration tests isolated from the developer's real Cargo caches.
    def setUp(self):
        patcher = patch.object(SYNC, "maintain_build_cache")
        patcher.start()
        self.addCleanup(patcher.stop)

    # A package-only deployment must never stage, prune or compile other packages.
    def test_single_toolpkg_build_is_isolated(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            subprocess.run(["git", "init", "-q", str(root)], check=True)
            source = root / "packages" / "buildin"
            for name in ("first", "second"):
                (source / name).mkdir(parents=True)
                (source / name / "manifest.json").write_text("{}", encoding="utf-8")
            output = root / ".out" / "debug" / "buildin" / "first"
            output.mkdir(parents=True)
            sibling = output / "second.toolpkg"
            sibling.write_bytes(b"old")
            with patch.object(SYNC, "_repo_root", return_value=root), \
                    patch.object(SYNC, "_plugins_root", return_value=root), \
                    patch.object(SYNC, "_generate_plugin_sdk_types") as generate, \
                    patch.object(SYNC, "_validate_plugin_packages") as validate, \
                    patch.object(SYNC, "_maybe_hot_reload_output") as publish, \
                    patch.object(sys, "argv", ["sync", "--source", "buildin", "--package", "first"]):
                self.assertEqual(SYNC._sync_main(), 0)
            generate.assert_not_called()
            validate.assert_not_called()
            publish.assert_called_once()
            self.assertEqual(publish.call_args.kwargs["install"], output / "first.toolpkg")
            self.assertTrue(zipfile.is_zipfile(output / "first.toolpkg"))
            self.assertEqual(sibling.read_bytes(), b"old")

    # A bulk-only endpoint or a stale readback must never report a successful install.
    def test_verified_install_requires_matching_core_receipt(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            archive = root / "test.toolpkg"
            archive.write_bytes(b"test")
            digest = hashlib.sha256(archive.read_bytes()).hexdigest()
            options = dict(state_key="", label="test", dry_run=False, disabled=False, timeout_seconds=1,
                           vm_service="http://localhost:1/", install=archive)
            for mode in ("legacy", "stale", "ok"):
                replies = [{"isolates": [{"id": "test"}]}, {"extensionRPCs": ["ext.operit.reloadPlugins"]},
                           {"verifiedToolPkgImport": mode != "legacy"}, {"ok": True},
                           {"ok": True, "sha256": digest if mode == "ok" else "old",
                            "package": "test", "version": "1"}]
                responses = [io.BytesIO(json.dumps({"result": reply}).encode()) for reply in replies]
                with patch.object(SYNC.urllib.request, "urlopen", side_effect=responses) as rpc:
                    if mode == "ok":
                        SYNC._maybe_hot_reload_output(root, root, **options)
                    else:
                        with self.assertRaisesRegex(RuntimeError, "lacks verified|did not confirm"):
                            SYNC._maybe_hot_reload_output(root, root, **options)
                    self.assertEqual(rpc.call_count, 3 if mode == "legacy" else 5)
                    if mode != "legacy":
                        self.assertIn("action=install", rpc.call_args.args[0])
                        self.assertIn("sha256=" + digest, rpc.call_args.args[0])

    # A failed publish must release only the forwarding rule allocated for this run.
    def test_android_service_removes_only_its_forward(self):
        logs = "Dart VM service is listening on http://127.0.0.1:7890/test/"
        with patch.object(subprocess, "check_output", side_effect=["", "123", logs, "4321", ""]) as adb:
            with self.assertRaisesRegex(RuntimeError, "interrupted"):
                with SYNC._android_service("phone") as service:
                    self.assertEqual(service, "http://127.0.0.1:4321/test/")
                    raise RuntimeError("interrupted")
            self.assertEqual(adb.call_args.args[0], ["adb", "-s", "phone", "forward", "--remove", "tcp:4321"])

    # Separate lockfiles must not overwrite unhashed cdylib dependencies in the product cache.
    def test_host_codegen_isolates_core_target_and_normalizes_flags(self):
        home = Path.home()
        with patch.dict(os.environ, {"CARGO_BUILD_TARGET": "aarch64-linux-android",
                                     "RUSTFLAGS": "-C link-arg=android-only",
                                     "CARGO_ENCODED_RUSTFLAGS": "android-only"}, clear=True), \
                patch.object(SYNC, "_apply_rustup_proxy_environment"), \
                patch.object(SYNC.Path, "home", return_value=home):
            environment = SYNC._host_cargo_environment()
        self.assertEqual(Path(environment["CARGO_TARGET_DIR"]),
                         REPO_ROOT / "core/target")
        self.assertNotIn("CARGO_BUILD_TARGET", environment)
        self.assertNotIn("RUSTFLAGS", environment)
        self.assertNotIn("android-only", environment["CARGO_ENCODED_RUSTFLAGS"])
        self.assertEqual(environment["CARGO_PROFILE_DEV_DEBUG"], "1")
        self.assertEqual(environment["CARGO_PROFILE_TEST_DEBUG"], "1")

    # Preserve a caller's explicit output directory for host generators and validation.
    def test_host_codegen_preserves_explicit_target_directory(self):
        home = Path.home()
        with patch.dict(os.environ, {"CARGO_TARGET_DIR": "custom-host-target"}, clear=True), \
                patch.object(SYNC, "_apply_rustup_proxy_environment"), \
                patch.object(SYNC.Path, "home", return_value=home):
            environment = SYNC._host_cargo_environment()
        self.assertEqual(environment["CARGO_TARGET_DIR"], "custom-host-target")

    # Proves independent package builds overlap while each install finishes before its pack command.
    def test_script_prebuilds_overlap_and_keep_install_before_pack(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            source = root / "plugins/packages/buildin"
            for name in ("first", "second"):
                child = source / name
                child.mkdir(parents=True)
                (child / "manifest.json").write_text('{}', encoding="utf-8")
                (child / "package.json").write_text(json.dumps({
                    "scripts": {"pack:toolpkg": "node build.mjs"}, "devDependencies": {},
                }), encoding="utf-8")
            barrier = threading.Barrier(2, timeout=5)
            commands = {name: [] for name in ("first", "second")}

            # Requires both workers to reach installation before either may finish.
            def run(command, cwd, **kwargs):
                commands[cwd.name].append(command[2])
                if command[2] == "install":
                    barrier.wait()
                else:
                    self.assertEqual(commands[cwd.name], ["install", "run"])
                    (cwd / "dist").mkdir()
                    (cwd / "node_modules").mkdir()
                    (cwd / "dist" / f"{cwd.name}.toolpkg").write_bytes(b"package")

            with patch.object(SYNC.shutil, "which", return_value="corepack"), \
                    patch.object(SYNC, "_run_checked_command", side_effect=run):
                SYNC._prebuild_plans(root, source, SYNC._collect_sync_plan(source), dry_run=False, jobs=2)
            self.assertEqual(commands, {"first": ["install", "run"], "second": ["install", "run"]})

    # Verifies concurrent compilers merge cache entries only when the whole group succeeds.
    def test_parallel_prebuild_cache_merges_after_success_and_preserves_state_on_failure(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            source = root / "plugins/packages/buildin"
            for name in ("first", "second"):
                child = source / name
                child.mkdir(parents=True)
                (child / "manifest.json").write_text('{}', encoding="utf-8")
                (child / "tsconfig.json").write_text('{}', encoding="utf-8")
            state_file = source / ".sync_state.json"
            state_file.write_text('{"existing":"preserved"}', encoding="utf-8")
            original = state_file.read_bytes()
            barrier = threading.Barrier(2, timeout=5)

            # Emits independent outputs, with an optional build failure after both compilers start.
            def compile_outputs(command, cwd, **kwargs):
                child = Path(command[-1]).parent
                barrier.wait()
                if fail and child.name == "second":
                    raise RuntimeError("compiler failed")
                (child / "dist").mkdir(exist_ok=True)
                (child / "dist/main.js").write_text("exports.main = 1;", encoding="utf-8")

            with patch.object(SYNC, "_plugins_root", return_value=root / "plugins"), \
                    patch.object(SYNC, "_typescript_command", return_value="tsc"), \
                    patch.object(SYNC, "_run_checked_command", side_effect=compile_outputs):
                plans = SYNC._collect_sync_plan(source)
                fail = True
                with self.assertRaisesRegex(RuntimeError, "compiler failed"):
                    SYNC._prebuild_plans(root, source, plans, dry_run=False, jobs=2)
                self.assertEqual(state_file.read_bytes(), original)
                fail = False
                SYNC._prebuild_plans(root, source, plans, dry_run=False, jobs=2)
            state = json.loads(state_file.read_text(encoding="utf-8"))
            self.assertEqual(set(state), {"existing", "prebuild:first", "prebuild:first:outputs",
                                         "prebuild:second", "prebuild:second:outputs"})
            self.assertEqual(state["existing"], "preserved")

    # Requires archive writes to overlap without exceeding the requested worker count.
    def test_archive_creation_is_parallel_and_bounded(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            subprocess.run(["git", "init", "-q", str(root)], check=True)
            source, output = root / "source", root / "output"
            for name in ("first", "second", "third", "fourth"):
                child = source / name
                child.mkdir(parents=True)
                (child / "manifest.json").write_text('{}', encoding="utf-8")
            barrier = threading.Barrier(2, timeout=5)
            lock = threading.Lock()
            active = 0
            peak = 0

            # Holds each archive worker until a second worker enters the same phase.
            def pack(repo_root, child, destination):
                nonlocal active, peak
                with lock:
                    active += 1
                    peak = max(peak, active)
                barrier.wait()
                destination.write_bytes(child.name.encode())
                with lock:
                    active -= 1

            with patch.object(SYNC, "_repo_root", return_value=root), \
                    patch.object(SYNC, "_pack_toolpkg_folder", side_effect=pack):
                self.assertEqual(SYNC._sync(source, output, dry_run=False, jobs=2), (0, 4, 0))
            self.assertEqual(peak, 2)
            for artifact in output.iterdir():
                self.assertEqual(artifact.read_bytes(), artifact.stem.encode())

    # A worker failure must prevent parsing, Flutter publication, and hot reload.
    def test_failed_worker_stops_all_publication(self):
        with patch.object(SYNC.sys, "argv", ["sync_plugin_packages.py", "--source", "runtime", "--flutter-assets"]), \
                patch.object(SYNC, "_generate_plugin_sdk_types"), \
                patch.object(SYNC, "_sync", side_effect=RuntimeError("worker failed")), \
                patch.object(SYNC, "_validate_plugin_packages") as gate, \
                patch.object(SYNC, "_stage_flutter_assets") as stage, \
                patch.object(SYNC, "_maybe_hot_reload_output") as reload:
            with self.assertRaisesRegex(RuntimeError, "worker failed"):
                SYNC.main()
            gate.assert_not_called()
            stage.assert_not_called()
            reload.assert_not_called()

    # Invalid concurrency is rejected before SDK generation or package mutation starts.
    def test_invalid_job_count_is_rejected_before_build(self):
        with patch.object(SYNC.sys, "argv", ["sync_plugin_packages.py", "--jobs", "0"]), \
                patch.object(SYNC, "_generate_plugin_sdk_types") as generate:
            with self.assertRaises(SystemExit) as error:
                SYNC.main()
            self.assertEqual(error.exception.code, 2)
            generate.assert_not_called()

    # Publishes exact package bytes and removes obsolete generated packages without touching markers.
    def test_flutter_resource_staging_matches_prepared_packages(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            source, output = root / "prepared", root / "flutter-assets"
            source.mkdir()
            output.mkdir()
            (source / "desktop_pet.toolpkg").write_bytes(b"package contents")
            (source / "helper.js").write_bytes(b"script contents")
            (source / "manifest.json").write_text("{}", encoding="utf-8")
            (output / "obsolete.toolpkg").write_bytes(b"old package")
            (output / ".gitkeep").touch()
            SYNC._stage_flutter_assets(source, output, dry_run=False)
            self.assertEqual({path.name for path in output.iterdir()},
                             {"desktop_pet.toolpkg", "helper.js", ".gitkeep"})
            for name in ("desktop_pet.toolpkg", "helper.js"):
                self.assertEqual((source / name).read_bytes(), (output / name).read_bytes())
            original_mtime = (output / "helper.js").stat().st_mtime_ns
            os.utime(source / "helper.js", ns=(1900000000000000000, 1900000000000000000))
            SYNC._stage_flutter_assets(source, output, dry_run=False)
            self.assertEqual((output / "helper.js").stat().st_mtime_ns, original_mtime)
            (source / "desktop_pet.toolpkg").write_bytes(b"updated contents")
            SYNC._stage_flutter_assets(source, output, dry_run=False)
            self.assertEqual((output / "desktop_pet.toolpkg").read_bytes(), b"updated contents")

    # Equal size and timestamps must never conceal changed package bytes.
    def test_copy_compares_contents_even_with_identical_metadata(self):
        with tempfile.TemporaryDirectory() as temporary:
            source, destination = Path(temporary) / "source", Path(temporary) / "output"
            source.write_bytes(b"first")
            SYNC._copy_if_changed(source, destination)
            original = source.stat()
            source.write_bytes(b"other")
            os.utime(source, ns=(original.st_atime_ns, original.st_mtime_ns))
            SYNC._copy_if_changed(source, destination)
            self.assertEqual(destination.read_bytes(), b"other")

    # A clean build must prepare resources explicitly instead of publishing an empty bundle.
    def test_flutter_resource_staging_rejects_missing_input(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            with self.assertRaises(FileNotFoundError):
                SYNC._stage_flutter_assets(root / "missing", root / "output", dry_run=False)
            self.assertFalse((root / "output").exists())

    # Rejects official app builds before invoking Flutter, even when Flutter's asset hook is cached.
    def test_app_build_entry_points_require_package_parsing(self):
        sys.path.insert(0, str(REPO_ROOT / "tools/build_scripts"))
        try:
            for platform in ("android", "windows", "linux", "ios", "macos"):
                with self.subTest(platform=platform):
                    name = f"build_flutter_{platform}"
                    spec = importlib.util.spec_from_file_location(name, REPO_ROOT / f"tools/build_scripts/{name}.py")
                    module = importlib.util.module_from_spec(spec)
                    spec.loader.exec_module(module)
                    with patch.object(module, "parse_args"), \
                            patch.object(module, "prepare_apple_sherpa", create=True), \
                            patch.object(module, "prepare_plugin_assets", side_effect=RuntimeError("package parse failed")), \
                            patch.object(module, "run") as run:
                        with self.assertRaisesRegex(RuntimeError, "package parse failed"):
                            module.main()
                        run.assert_not_called()
        finally:
            sys.path.pop(0)

    # Requires both runtime sources to pass the gate before publishing hot-reload notifications.
    def test_runtime_parse_failure_stops_sync_before_hot_reload(self):
        with patch.object(SYNC.sys, "argv", ["sync_plugin_packages.py", "--source", "runtime"]), \
                patch.object(SYNC, "_generate_plugin_sdk_types"), \
                patch.object(SYNC, "_sync", return_value=(0, 1, 0)) as sync, \
                patch.object(SYNC, "_validate_plugin_packages", side_effect=RuntimeError("registration rejected")) as gate, \
                patch.object(SYNC, "_maybe_hot_reload_output") as reload:
            with self.assertRaisesRegex(RuntimeError, "registration rejected"):
                SYNC.main()
            self.assertEqual(sync.call_count, 2)
            self.assertEqual([source.name for source, output in gate.call_args.args[1]], ["buildin", "external"])
            reload.assert_not_called()

    # Invokes the real loader test on every sync, including runs that reuse compiler caches.
    def test_parse_gate_has_explicit_outputs_and_no_activation_or_cache_skip(self):
        jobs = [(Path("plugins/packages/buildin"), Path("assets/buildin")),
                (Path("plugins/packages/external"), Path("assets/external"))]
        with patch.object(SYNC, "_host_cargo_environment", return_value={"CARGO_BUILD_TARGET": "aarch64-linux-android"}), \
                patch.object(SYNC, "_platform_command", return_value="cargo"), \
                patch.object(SYNC, "_run_checked_command") as run:
            for _ in range(2):
                SYNC._validate_plugin_packages(REPO_ROOT, jobs, dry_run=False)
            self.assertEqual(run.call_count, 2)
            command = run.call_args.args[0]
            self.assertIn("operit-js-bridge", command)
            self.assertIn("plugin_parse_gate", command)
            self.assertIn("--include-ignored", command)
            environment = run.call_args.kwargs["env"]
            self.assertNotIn("CARGO_BUILD_TARGET", environment)
            self.assertEqual(json.loads(environment["OPERIT_PLUGIN_PARSE_INPUTS"]),
                             {source.name: str(output.resolve()) for source, output in jobs})

    # Rebuilds cleaned, partial, or modified outputs while reusing an intact build.
    def test_child_prebuild_cache_requires_the_complete_generated_tree(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            source = root / "plugins/packages/buildin"
            child = source / "daily_life"
            (child / "src").mkdir(parents=True)
            (child / "manifest.json").write_text('{"main":"dist/main.js"}', encoding="utf-8")
            (child / "tsconfig.json").write_text('{"compilerOptions":{"outDir":"dist"}}', encoding="utf-8")
            (child / "src/main.ts").write_text('export const main = 1;', encoding="utf-8")
            main = child / "dist/main.js"
            dependency = child / "dist/reminders.js"

            # Emulates the compiler emitting both the entry and its imported module.
            def compile_outputs(*args, **kwargs):
                if kwargs["dry_run"]:
                    return
                main.parent.mkdir(exist_ok=True)
                main.write_text('exports.main = 1;', encoding="utf-8")
                dependency.write_text('exports.reminder = 1;', encoding="utf-8")

            with patch.object(SYNC, "_plugins_root", return_value=root / "plugins"), \
                    patch.object(SYNC, "_typescript_command", return_value="tsc"), \
                    patch.object(SYNC, "_run_checked_command", side_effect=compile_outputs) as compiler:
                signature = SYNC._compute_paths_signature(root, SYNC._collect_prebuild_inputs(source, child))
                state_file = source / ".sync_state.json"
                state_file.write_text(json.dumps({"prebuild:daily_life": signature}), encoding="utf-8")
                plans = SYNC._collect_sync_plan(source)
                SYNC._prebuild_plans(root, source, plans, dry_run=False)
                self.assertEqual(compiler.call_count, 1, "Legacy input-only cache must rebuild missing outputs")
                SYNC._prebuild_plans(root, source, plans, dry_run=False)
                self.assertEqual(compiler.call_count, 1, "Intact outputs should reuse the build")
                dependency.unlink()
                SYNC._prebuild_plans(root, source, plans, dry_run=False)
                self.assertEqual(compiler.call_count, 2, "Missing imports must rebuild even with main.js present")
                dependency.write_text('damaged output', encoding="utf-8")
                SYNC._prebuild_plans(root, source, plans, dry_run=False)
                self.assertEqual(compiler.call_count, 3, "Modified outputs must rebuild")
                main.unlink()
                dependency.unlink()
                main.parent.rmdir()
                state_before = state_file.read_bytes()
                SYNC._prebuild_plans(root, source, plans, dry_run=True)
                self.assertEqual(state_file.read_bytes(), state_before, "Dry runs must not cache builds")
                compiler.reset_mock()
                SYNC._prebuild_plans(root, source, plans, dry_run=False)
                compiler.assert_called_once()
                self.assertTrue(main.is_file())
                self.assertTrue(dependency.is_file())

    # Rejects a successful compiler process that failed to produce runtime files.
    def test_child_prebuild_does_not_cache_an_empty_compiler_output(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            source = root / "plugins/packages/buildin"
            child = source / "daily_life"
            child.mkdir(parents=True)
            (child / "manifest.json").write_text('{"main":"dist/main.js"}', encoding="utf-8")
            (child / "tsconfig.json").write_text('{}', encoding="utf-8")
            with patch.object(SYNC, "_plugins_root", return_value=root / "plugins"), \
                    patch.object(SYNC, "_typescript_command", return_value="tsc"), \
                    patch.object(SYNC, "_run_checked_command"):
                with self.assertRaisesRegex(RuntimeError, "produced no ToolPkg JavaScript"):
                    SYNC._prebuild_plans(root, source, SYNC._collect_sync_plan(source), dry_run=False)
            self.assertFalse((source / ".sync_state.json").exists())

    # Reuse complete script builds and rebuild changed sources, locks or damaged archives.
    def test_script_cache_invalidates_inputs_outputs_and_removed_dependencies(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            source = root / "plugins/packages/buildin"
            child = source / "workflow"
            child.mkdir(parents=True)
            (child / "manifest.json").write_text('{}')
            (child / "package.json").write_text(json.dumps({
                "scripts": {"pack:toolpkg": "node build.mjs"}, "dependencies": {},
            }))
            (child / "pnpm-lock.yaml").write_text('lockfileVersion: 9')
            (child / "src.ts").write_text('export const value = 1')

            # Emulate both the dependency install and the complete package outputs.
            def build(command, cwd, **kwargs):
                if command[2] == "install":
                    (cwd / "node_modules").mkdir(exist_ok=True)
                else:
                    (cwd / "dist").mkdir(exist_ok=True)
                    (cwd / "dist/main.js").write_bytes(b"code")
                    (cwd / "dist/workflow.toolpkg").write_bytes(b"archive")

            with patch.object(SYNC, "_run_checked_command", side_effect=build) as run:
                plans = SYNC._collect_sync_plan(source)
                SYNC._prebuild_plans(root, source, plans, dry_run=False)
                self.assertEqual(run.call_count, 2)
                SYNC._prebuild_plans(root, source, plans, dry_run=False)
                self.assertEqual(run.call_count, 2)
                for file in (child / "src.ts", child / "pnpm-lock.yaml",
                             child / "dist/main.js", child / "dist/workflow.toolpkg"):
                    file.write_bytes(b"changed")
                    SYNC._prebuild_plans(root, source, plans, dry_run=False)
                    before = run.call_count
                    SYNC._prebuild_plans(root, source, plans, dry_run=False)
                    self.assertEqual(run.call_count, before)
                self.assertEqual(run.call_count, 10)
                (child / "node_modules").rmdir()
                SYNC._prebuild_plans(root, source, plans, dry_run=False)
                self.assertEqual(run.call_count, 12)

    # Package caching must preserve mtimes, detect corruption and rebuild deleted outputs.
    def test_archive_cache_preserves_mtime_and_repairs_corruption(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            subprocess.run(["git", "init", "-q", str(root)], check=True)
            (root / ".gitignore").write_text('output/\n**/.sync_state.json\n')
            source, output = root / "source", root / "output"
            child = source / "demo"
            child.mkdir(parents=True)
            (child / "manifest.json").write_text('{}')
            entry = child / "main.js"
            entry.write_bytes(b"script")
            with patch.object(SYNC, "_repo_root", return_value=root), \
                    patch.object(SYNC, "_pack_toolpkg_folder", wraps=SYNC._pack_toolpkg_folder) as pack:
                SYNC._sync(source, output, dry_run=False)
                archive = output / "demo.toolpkg"
                mtime = archive.stat().st_mtime_ns
                SYNC._sync(source, output, dry_run=False)
                self.assertEqual(pack.call_count, 1)
                self.assertEqual(archive.stat().st_mtime_ns, mtime)
                archive.write_bytes(b"corrupt")
                SYNC._sync(source, output, dry_run=False)
                self.assertEqual(pack.call_count, 2)
                entry.write_bytes(b"new script")
                SYNC._sync(source, output, dry_run=False)
                self.assertEqual(pack.call_count, 3)
                with zipfile.ZipFile(archive) as package:
                    self.assertEqual(package.read("main.js"), b"new script")
                archive.unlink()
                SYNC._sync(source, output, dry_run=False)
                self.assertEqual(pack.call_count, 4)

    # Requires ignored compiler outputs in archives without bundling old packages.
    def test_repacking_includes_ignored_dist_outputs_without_nested_archives(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            subprocess.run(["git", "init", "-q", str(root)], check=True)
            (root / ".gitignore").write_text("**/dist/\n*.wasm\n*.local\n", encoding="utf-8")
            source = root / "plugin"
            (source / "dist/ui").mkdir(parents=True)
            (source / "resources/dsp").mkdir(parents=True)
            (source / "modules").mkdir()
            (source / "manifest.json").write_text(
                '{"main":"dist/main.js","subpackages":[{"entry":"dist/ui/screen.js"}]}',
                encoding="utf-8",
            )
            (source / "dist/main.js").write_bytes(b"compiled entry")
            (source / "dist/ui/screen.js").write_bytes(b"compiled screen")
            (source / "resources/dsp/runtime.wasm").write_bytes(b"wasm resource")
            (source / "modules/runtime.wasm").write_bytes(b"wasm module")
            (source / "dist/previous.toolpkg").write_bytes(b"previous archive")
            (source / "secrets.local").write_bytes(b"private data")
            output = root / "plugin.toolpkg"
            SYNC._pack_toolpkg_folder(root, source, output)
            with zipfile.ZipFile(output) as archive:
                self.assertEqual(set(archive.namelist()), {
                    "manifest.json", "dist/main.js", "dist/ui/screen.js",
                    "resources/dsp/runtime.wasm", "modules/runtime.wasm",
                })
                self.assertEqual(archive.read("dist/main.js"), b"compiled entry")
                self.assertEqual(archive.read("dist/ui/screen.js"), b"compiled screen")
            original = output.read_bytes()
            for path, field in [("dist/main.js", "manifest.main"),
                                ("dist/ui/screen.js", "manifest.subpackages[0].entry")]:
                entry = source / path
                contents = entry.read_bytes()
                entry.unlink()
                with self.assertRaises(ValueError) as error:
                    SYNC._pack_toolpkg_folder(root, source, output)
                self.assertIn(field, str(error.exception))
                self.assertIn(path, str(error.exception))
                self.assertEqual(output.read_bytes(), original)
                entry.write_bytes(contents)

    def test_macos_prebuild_adds_homebrew_without_overriding_caller_tools(self):
        with patch.object(SYNC.sys, "platform", "darwin"), patch.object(SYNC.os, "pathsep", ":"), patch.object(SYNC.Path, "is_dir", return_value=False), patch.dict(os.environ, {"PATH": "/custom/bin:/usr/bin:/bin"}, clear=True):
            environment = SYNC._plugin_build_environment()
            self.assertEqual(environment["PATH"], "/custom/bin:/usr/bin:/bin:/opt/homebrew/bin:/usr/local/bin")
            self.assertEqual(os.environ["PATH"], "/custom/bin:/usr/bin:/bin")
        with patch.object(SYNC.sys, "platform", "darwin"), patch.object(SYNC.os, "pathsep", ":"), patch.object(SYNC.Path, "is_dir", return_value=False), patch.dict(os.environ, {"PATH": "/opt/homebrew/bin:/usr/bin:/usr/local/bin"}, clear=True):
            self.assertEqual(SYNC._plugin_build_environment()["PATH"], os.environ["PATH"])

    def test_macos_prebuild_uses_selected_wasm_tools_after_xcode_resets_path(self):
        with patch.object(SYNC.sys, "platform", "darwin"), patch.object(SYNC.os, "pathsep", ":"), patch.dict(os.environ, {"PATH": "/usr/bin:/bin", "OPERIT_WASM_TOOL_PATH": "/llvm/bin:/lld/bin"}, clear=True):
            self.assertTrue(SYNC._plugin_build_environment()["PATH"].startswith("/llvm/bin:/lld/bin:/usr/bin"))

    def test_macos_prebuild_finds_homebrew_llvm_if_override_is_missing(self):
        with patch.object(SYNC.sys, "platform", "darwin"), patch.object(SYNC.os, "pathsep", ":"), patch.object(SYNC.Path, "is_dir", autospec=True, side_effect=lambda path: path.as_posix() in ("/opt/homebrew/opt/llvm/bin", "/opt/homebrew/opt/lld/bin")), patch.dict(os.environ, {"PATH": "/usr/bin:/opt/homebrew/opt/llvm/bin:/opt/homebrew/opt/lld/bin:/bin"}, clear=True):
            self.assertTrue(SYNC._plugin_build_environment()["PATH"].startswith("/opt/homebrew/opt/llvm/bin:/opt/homebrew/opt/lld/bin:/usr/bin"))

    def test_other_platforms_keep_the_existing_build_environment(self):
        for platform in ("linux", "win32"):
            with self.subTest(platform=platform), patch.object(SYNC.sys, "platform", platform), patch.dict(os.environ, {"PATH": "/custom/tools", "BUILD_FLAG": "1"}, clear=True):
                self.assertEqual(SYNC._plugin_build_environment(), dict(os.environ))

    def test_repacking_ignores_timestamps_and_permissions_but_keeps_content_changes(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            subprocess.run(["git", "init", "-q", str(root)], check=True)
            source = root / "plugin"
            source.mkdir()
            (source / "manifest.json").write_text('{"name":"demo"}', encoding="utf-8")
            script = source / "main.js"
            script.write_bytes(b"original code")
            output = root / "demo.toolpkg"
            SYNC._pack_toolpkg_folder(root, source, output)
            original = output.read_bytes()
            for file in source.iterdir():
                os.utime(file, (1900000000, 1900000000))
                file.chmod(0o755)
            SYNC._pack_toolpkg_folder(root, source, output)
            self.assertEqual(output.read_bytes(), original)
            with zipfile.ZipFile(output) as archive:
                self.assertEqual(archive.read("main.js"), b"original code")
                self.assertTrue(all(entry.date_time == (1980, 1, 1, 0, 0, 0)
                                    for entry in archive.infolist()))
            script.write_bytes(b"updated code")
            SYNC._pack_toolpkg_folder(root, source, output)
            self.assertNotEqual(output.read_bytes(), original)
            with zipfile.ZipFile(output) as archive:
                self.assertEqual(archive.read("main.js"), b"updated code")
            before_version_change = output.read_bytes()
            (source / "manifest.json").write_text('{"name":"demo","version":"2.0"}', encoding="utf-8")
            SYNC._pack_toolpkg_folder(root, source, output)
            self.assertNotEqual(output.read_bytes(), before_version_change)
            with zipfile.ZipFile(output) as archive:
                self.assertIn(b'"version":"2.0"', archive.read("manifest.json"))


if __name__ == "__main__":
    unittest.main()
