"""Exercise the Debian 12 CLI build driver's helpers without containers."""

from __future__ import annotations

import argparse
import os
import shutil
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path
from unittest import mock

REPO_ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(REPO_ROOT / "tools" / "build_scripts"))

import build_cli_linux_debian12 as driver


def git(directory: Path, *arguments: str) -> str:
    completed = subprocess.run(
        ["git", "-C", str(directory), *arguments], check=True, text=True,
        stdout=subprocess.PIPE, stderr=subprocess.PIPE,
    )
    return completed.stdout


class HighestGlibcVersionTests(unittest.TestCase):
    def test_returns_the_highest_referenced_symbol_version(self):
        output = "\n".join(
            (
                "0000000000000000 g DF .init 0000000000000000 GLIBC_2.34 __libc_start_main",
                "0000000000000000 g DF .text 0000000000000000 GLIBC_2.2.5 malloc",
                "0000000000000000 w DF .text 0000000000000000 GLIBC_2.35 pthread_create",
            )
        )
        self.assertEqual(driver.highest_glibc_version(output), (2, 35))

    def test_compares_multi_part_versions_numerically(self):
        self.assertEqual(driver.highest_glibc_version("R GLIBC_2.10\nR GLIBC_2.9\n"), (2, 10))

    def test_returns_none_without_glibc_symbols(self):
        self.assertIsNone(driver.highest_glibc_version("no symbols here"))


class VerifyGlibcVersionTests(unittest.TestCase):
    def test_accepts_symbols_within_the_debian_baseline(self):
        table = "GLIBC_2.36 malloc\nGLIBC_2.2.5 free\n"
        self.assertEqual(driver.verify_glibc_version(table, Path("operit2")), "2.36")

    def test_rejects_symbols_newer_than_the_debian_baseline(self):
        with self.assertRaisesRegex(RuntimeError, "GLIBC_2.38"):
            driver.verify_glibc_version("GLIBC_2.38 symhash", Path("operit2"))

    def test_rejects_output_without_glibc_symbols(self):
        with self.assertRaisesRegex(RuntimeError, "No glibc symbol versions"):
            driver.verify_glibc_version("no symbols here", Path("operit2"))


class SelectedArchesTests(unittest.TestCase):
    def test_host_resolves_to_the_detected_host_architecture(self):
        self.assertIn(driver.selected_arches("host"), (["x86_64"], ["aarch64"]))

    def test_all_lists_both_targets_in_release_order(self):
        self.assertEqual(driver.selected_arches("all"), ["x86_64", "aarch64"])

    def test_explicit_arch_passes_through(self):
        self.assertEqual(driver.selected_arches("aarch64"), ["aarch64"])


class PlanSourceUpdateTests(unittest.TestCase):
    def test_copies_new_and_changed_files_and_removes_obsolete_ones(self):
        previous = {"same": [1, 2, 420], "changed": [1, 2, 420], "gone": [1, 2, 420]}
        current = {"same": [1, 2, 420], "changed": [3, 4, 420], "added": [1, 2, 420]}
        self.assertEqual(driver.plan_source_update(previous, current), (["added", "changed"], ["gone"]))

    def test_reports_nothing_for_identical_stamps(self):
        stamps = {"same": [1, 2, 420]}
        self.assertEqual(driver.plan_source_update(stamps, dict(stamps)), ([], []))


class SourceWorkspaceTests(unittest.TestCase):
    # Mirror a small checkout through a real git index. The workspace and
    # manifest are redirected, so the repository's own work directory is untouched.
    def setUp(self):
        temporary = tempfile.TemporaryDirectory()
        self.addCleanup(temporary.cleanup)
        self.root = Path(temporary.name)
        self.checkout = self.root / "checkout"
        self.checkout.mkdir()
        git(self.checkout, "init", "--quiet")
        self.write(".gitignore", "node_modules/\n*.log\n")
        git(self.checkout, "add", ".gitignore")
        self.workspace = self.root / "workspace"
        self.manifest = self.root / "source-manifest.json"

    def write(self, name: str, content: str) -> None:
        path = self.checkout / name
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text(content, encoding="utf-8")

    def sync(self) -> int:
        return driver.sync_workspace(self.checkout, self.workspace, self.manifest)

    def workspace_files(self) -> list[str]:
        return sorted(
            path.relative_to(self.workspace).as_posix()
            for path in self.workspace.rglob("*")
            if path.is_file() and ".git" not in path.relative_to(self.workspace).parts
        )

    def test_sync_copies_tracked_files_and_indexes_only_those(self):
        self.write("src/main.rs", "fn main() {}\n")
        git(self.checkout, "add", "src/main.rs")
        self.write("node_modules/dependency/index.js", "ignored on the host\n")
        self.write("notes.txt", "untracked on the host\n")
        self.assertEqual(self.sync(), 2)
        self.assertEqual(self.workspace_files(), [".gitignore", "src/main.rs"])
        self.assertEqual(git(self.workspace, "ls-files").split(), [".gitignore", "src/main.rs"])

    def test_resync_copies_only_edited_files(self):
        self.write("src/main.rs", "fn main() {}\n")
        git(self.checkout, "add", "src/main.rs")
        self.sync()
        self.assertEqual(self.sync(), 0)
        self.write("src/main.rs", "fn main() { println!(\"edited\"); }\n")
        self.assertEqual(self.sync(), 1)
        self.assertEqual((self.workspace / "src/main.rs").read_text(encoding="utf-8"),
                         'fn main() { println!("edited"); }\n')

    def test_resync_keeps_generated_rewrites_of_tracked_outputs(self):
        self.write("dist/entry.js", "committed output\n")
        git(self.checkout, "add", "dist/entry.js")
        self.sync()
        (self.workspace / "dist/entry.js").write_text("compiled in the container\n", encoding="utf-8")
        self.assertEqual(self.sync(), 0)
        self.assertEqual((self.workspace / "dist/entry.js").read_text(encoding="utf-8"),
                         "compiled in the container\n")

    def test_uncommitted_deletions_leave_the_workspace_and_its_index(self):
        self.write("src/removed.rs", "pub fn removed() {}\n")
        git(self.checkout, "add", "src/removed.rs")
        self.sync()
        (self.checkout / "src/removed.rs").unlink()
        self.assertEqual(self.sync(), 0)
        self.assertFalse((self.workspace / "src/removed.rs").exists())
        self.assertEqual(git(self.workspace, "ls-files").split(), [".gitignore"])

    def test_workspace_reset_copies_every_file_again(self):
        self.write("src/main.rs", "fn main() {}\n")
        git(self.checkout, "add", "src/main.rs")
        self.sync()
        shutil.rmtree(self.workspace)
        self.assertEqual(self.sync(), 2)
        self.assertEqual(git(self.workspace, "ls-files").split(), [".gitignore", "src/main.rs"])

    def test_tracked_file_cannot_replace_a_generated_directory(self):
        self.sync()
        (self.workspace / "src/new.rs").mkdir(parents=True)
        self.write("src/new.rs", "pub fn new() {}\n")
        git(self.checkout, "add", "src/new.rs")
        with self.assertRaisesRegex(RuntimeError, "tracks a file"):
            self.sync()

    def test_untracked_entries_are_reported_without_descending(self):
        self.write("notes.txt", "untracked\n")
        self.write("junk/cache.bin", "untracked\n")
        self.write("node_modules/dependency/index.js", "ignored\n")
        self.write("generated/debug.log", "ignored, so the directory holds nothing untracked\n")
        (self.checkout / "empty").mkdir()
        self.assertEqual(driver.untracked_source_entries(self.checkout), ["junk/", "notes.txt"])

    def test_container_command_mounts_the_workspace_instead_of_the_checkout(self):
        work = self.root / "work"
        args = argparse.Namespace(env=["npm_config_registry=https://registry.example"])
        with mock.patch.object(driver, "DEB12_WORK_DIR", work), \
                mock.patch.object(driver, "WORKSPACE_DIR", work / "workspace"), \
                mock.patch.dict(os.environ, {"https_proxy": "http://proxy.example:3128"}):
            command = driver.container_command("podman", args, ["objdump", "-T", "/work/operit2"], "x86_64")
        target = driver.TARGET_SUBDIR.as_posix()
        self.assertIn(f"{work}/workspace:/work", command)
        self.assertIn(f"{work}/target:/work/{target}", command)
        self.assertIn(f"-e CARGO_TARGET_DIR=/work/{target}", " ".join(command))
        self.assertIn("https_proxy=http://proxy.example:3128", command)
        self.assertIn("npm_config_registry=https://registry.example", command)
        self.assertEqual(command[-4:], [driver.native_ui_image_tag("x86_64"), "objdump", "-T", "/work/operit2"])
        self.assertNotIn(str(driver.REPO_ROOT), " ".join(command))

    # A fresh clone has none of the bind-mount sources, and podman refuses to
    # mount a missing directory.
    def test_container_command_creates_bind_mount_sources_on_a_fresh_clone(self):
        work = self.root / "fresh" / "work"
        with mock.patch.object(driver, "DEB12_WORK_DIR", work), \
                mock.patch.object(driver, "WORKSPACE_DIR", work / "workspace"):
            driver.container_command("podman", argparse.Namespace(env=[]), ["true"], "x86_64")
        for relative in ("target", "x86_64/rustup", "x86_64/cargo-home", f"workspace/{driver.TARGET_SUBDIR}"):
            with self.subTest(relative=relative):
                self.assertTrue((work / relative).is_dir())

    # Cross-architecture runtimes are produced inside the workspace and handed
    # back to the caller that packages them.
    def test_export_paths_are_copied_back_into_the_checkout(self):
        repository = self.root / "repository"
        work = repository / "tools/release/work/debian12"
        exported = "tools/release/work/cli-linux-aarch64"
        with mock.patch.object(driver, "REPO_ROOT", repository), \
                mock.patch.object(driver, "DEB12_WORK_DIR", work), \
                mock.patch.object(driver, "WORKSPACE_DIR", work / "workspace"), \
                mock.patch.object(driver, "sync_workspace", return_value=0), \
                mock.patch.object(driver, "container_command", return_value=["podman", "run"]), \
                mock.patch.object(driver.subprocess, "run") as run:
            (work / "workspace" / exported).mkdir(parents=True)
            (work / "workspace" / exported / "manifest.json").write_text("{}", encoding="utf-8")
            driver.run_in_container("podman", argparse.Namespace(env=[]), ["true"], {}, "aarch64",
                                    export_paths=(exported,))
        run.assert_called_once()
        self.assertEqual((repository / exported / "manifest.json").read_text(encoding="utf-8"), "{}")

    def test_container_command_rejects_environment_without_a_value(self):
        with self.assertRaisesRegex(RuntimeError, "KEY=VALUE"):
            driver.passthrough_environment(argparse.Namespace(env=["BROKEN"]))


if __name__ == "__main__":
    unittest.main()
