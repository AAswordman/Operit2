"""Verify shipped Rust diagnostics do not retain build machine paths."""

import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import unittest
from unittest.mock import patch


REPO_ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(REPO_ROOT / "tools/build_scripts"))
from cargo_build import cargo_build_environment


class CargoBuildTests(unittest.TestCase):
    def test_msvc_cpp_exception_flags_preserve_sdk_and_cross_target_flags(self):
        """CMake's MSVC C++ probes need unwinding without changing Android flags."""
        with patch("cargo_build.sys.platform", "win32"):
            original = {
                "CXXFLAGS": "-DGLOBAL_OPTION",
                "CXXFLAGS_x86_64-pc-windows-msvc": "/DSELECTED_SDK",
                "CXXFLAGS_aarch64_linux_android": "-fno-exceptions",
            }
            env = cargo_build_environment(["cargo", "check"], original)
            repeated = cargo_build_environment(["cargo", "check"], env)
        self.assertEqual(env["CXXFLAGS_x86_64-pc-windows-msvc"], "/DSELECTED_SDK /EHsc")
        self.assertEqual(env["CXXFLAGS_aarch64-pc-windows-msvc"], "/EHsc")
        self.assertEqual(env["CXXFLAGS"], original["CXXFLAGS"])
        self.assertEqual(env["CXXFLAGS_aarch64_linux_android"], "-fno-exceptions")
        for target in ("x86_64-pc-windows-msvc", "aarch64-pc-windows-msvc"):
            self.assertEqual(repeated[f"CXXFLAGS_{target}"], env[f"CXXFLAGS_{target}"])

    def test_windows_bindgen_target_preserves_clang_arguments_and_library(self):
        """An embedded libclang default must not decide the Windows binding ABI."""
        with patch("cargo_build.sys.platform", "win32"):
            original = {
                "LIBCLANG_PATH": "esp-sdk/libclang.dll",
                "BINDGEN_EXTRA_CLANG_ARGS": "-DGLOBAL_OPTION",
                "BINDGEN_EXTRA_CLANG_ARGS_x86_64_pc_windows_msvc": "-DSELECTED_SDK",
                "BINDGEN_EXTRA_CLANG_ARGS_aarch64_linux_android": "--sysroot=/android",
            }
            env = cargo_build_environment(["cargo", "check"], original)
            repeated = cargo_build_environment(["cargo", "check"], env)
        self.assertEqual(env["LIBCLANG_PATH"], original["LIBCLANG_PATH"])
        self.assertEqual(env["BINDGEN_EXTRA_CLANG_ARGS_x86_64-pc-windows-msvc"],
                         "-DSELECTED_SDK --target=x86_64-pc-windows-msvc")
        self.assertEqual(env["BINDGEN_EXTRA_CLANG_ARGS_aarch64-pc-windows-msvc"],
                         "-DGLOBAL_OPTION --target=aarch64-pc-windows-msvc")
        self.assertEqual(env["BINDGEN_EXTRA_CLANG_ARGS_aarch64_linux_android"], "--sysroot=/android")
        for target in ("x86_64-pc-windows-msvc", "aarch64-pc-windows-msvc"):
            self.assertEqual(repeated[f"BINDGEN_EXTRA_CLANG_ARGS_{target}"],
                             env[f"BINDGEN_EXTRA_CLANG_ARGS_{target}"])

    def test_declared_tls_feature_does_not_require_tools_when_disabled(self):
        """A manifest declaration alone must not force BoringSSL build prerequisites."""
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            manifest = root / "Cargo.toml"
            manifest.write_text('[features]\ntls-profiles = []\n', encoding="utf-8")
            with patch("cargo_build.sys.platform", "win32"):
                env = cargo_build_environment(
                    ["cargo", "check", "--manifest-path", str(manifest), "--no-default-features"],
                    {"PATH": "original"}, repo_root=root, cwd=root,
                )
            self.assertEqual(env["PATH"], "original")
            self.assertNotIn("LIBCLANG_PATH", env)

    def test_managed_tools_do_not_override_explicit_libclang(self):
        """Managed tools augment PATH while the caller keeps ownership of its SDK."""
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            nasm = root / ".ci-tools/nasm"
            libclang = root / ".ci-tools/libclang/Lib/site-packages/clang/native"
            nasm.mkdir(parents=True)
            libclang.mkdir(parents=True)
            (nasm / "nasm.exe").touch()
            (libclang / "libclang.dll").touch()
            with patch("cargo_build.sys.platform", "win32"):
                env = cargo_build_environment(["cargo", "check"], {
                    "PATH": "original", "LIBCLANG_PATH": "selected-sdk",
                }, repo_root=root, cwd=root)
                managed = cargo_build_environment(["cargo", "check"], {
                    "PATH": "original",
                }, repo_root=root, cwd=root)
            self.assertEqual(env["PATH"], str(nasm) + os.pathsep + "original")
            self.assertEqual(env["LIBCLANG_PATH"], "selected-sdk")
            self.assertEqual(managed["LIBCLANG_PATH"], str(libclang))

    def test_preserves_encoded_flags_with_spaces_and_takes_precedence(self):
        encoded = "-C\x1flink-arg=/a directory/library.a"
        env = cargo_build_environment(["cargo", "build"], {
            "CARGO_ENCODED_RUSTFLAGS": encoded,
            "RUSTFLAGS": "-C opt-level=1",
        })
        self.assertTrue(env["CARGO_ENCODED_RUSTFLAGS"].startswith(encoded + "\x1f"))
        self.assertNotIn("RUSTFLAGS", env)
        self.assertNotIn("opt-level=1", env["CARGO_ENCODED_RUSTFLAGS"])

    def test_keeps_cross_target_linker_flags(self):
        for target_args in (["--target", "aarch64-unknown-linux-gnu"],
                            ["--target=aarch64-unknown-linux-gnu"]):
            with self.subTest(arguments=target_args):
                env = cargo_build_environment(["cargo", "build", *target_args], {
                    "CARGO_TARGET_AARCH64_UNKNOWN_LINUX_GNU_RUSTFLAGS": "-Awarnings -C link-arg=--sysroot=/sdk",
                })
                flags = env["CARGO_ENCODED_RUSTFLAGS"].split("\x1f")
                self.assertEqual(flags[:3], ["-Awarnings", "-C", "link-arg=--sysroot=/sdk"])

    @unittest.skipUnless(shutil.which("cargo"), "Cargo is required for source path verification")
    def test_compiled_generated_source_dependency_and_backtrace_hide_private_paths(self):
        with tempfile.TemporaryDirectory(prefix="operit privacy ") as temporary:
            private = Path(temporary) / "private-username"
            repo = private / "My Projects" / "Operit"
            crate = repo / "app"
            cache = private / "cargo cache"
            dependency = cache / "fixture-dependency"
            target = private / "build output"
            for directory in (crate / "src", dependency / "src"):
                directory.mkdir(parents=True)
            (dependency / "Cargo.toml").write_text(
                '[package]\nname = "fixture-dependency"\nversion = "0.1.0"\nedition = "2021"\n')
            (dependency / "src/lib.rs").write_text('pub fn source() -> &\'static str { file!() }\n')
            # A dependency and an OUT_DIR outside the checkout must also be remapped.
            relative_dependency = os.path.relpath(dependency, crate).replace(os.sep, "/")
            (crate / "Cargo.toml").write_text(
                '[package]\nname = "path-privacy-fixture"\nversion = "0.1.0"\nedition = "2021"\n'
                '[dependencies]\nfixture-dependency = { path = "' + relative_dependency + '" }\n'
                '[profile.dev]\ndebug = 2\n')
            (crate / "build.rs").write_text('''
fn main() {
    let out = std::path::PathBuf::from(std::env::var_os("OUT_DIR").unwrap());
    std::fs::write(out.join("generated_core_dispatch.rs"),
        r#"#[inline(never)] pub fn generated() { println!("{}", capture()); println!("{}", std::backtrace::Backtrace::force_capture()); }"#).unwrap();
}
''')
            (crate / "src/main.rs").write_text('''
include!(concat!(env!("OUT_DIR"), "/generated_core_dispatch.rs"));
#[track_caller]
fn capture() -> &'static std::panic::Location<'static> { std::panic::Location::caller() }
fn main() {
    println!("{}", file!());
    println!("{}", fixture_dependency::source());
    generated();
}
''')
            base_env = dict(os.environ)
            base_env.pop("CARGO_ENCODED_RUSTFLAGS", None)
            base_env.update({"CARGO_HOME": str(cache), "CARGO_TARGET_DIR": str(target), "RUSTFLAGS": "-C debuginfo=2"})
            command = ["cargo", "build", "--offline", "--manifest-path", str(crate / "Cargo.toml")]
            env = cargo_build_environment(command, base_env, repo_root=repo)
            build = subprocess.run(command, env=env, cwd=crate, capture_output=True, text=True, timeout=90)
            self.assertEqual(build.returncode, 0, build.stderr)
            executable = target / "debug" / ("path-privacy-fixture.exe" if os.name == "nt" else "path-privacy-fixture")
            result = subprocess.run([str(executable)], capture_output=True, text=True, timeout=15)
            self.assertEqual(result.returncode, 0, result.stderr)
            self.assertIn("/cargo/fixture-dependency/src/lib.rs", result.stdout.replace("\\", "/"))
            self.assertIn("/operit-target/debug/build/", result.stdout.replace("\\", "/"))
            self.assertIn("generated_core_dispatch.rs:", result.stdout)
            self.assertNotIn("private-username", result.stdout + result.stderr)
            self.assertNotIn(str(private), result.stdout + result.stderr)
            # Debug Mach-O files carry linker OSO references to physical object
            # files for dsymutil. Check the shipped release binary separately.
            release_command = [*command, "--release", "--target-dir", "../../../release output"]
            base_env["RUSTFLAGS"] = "-C opt-level=1"
            release = subprocess.run(release_command,
                                     env=cargo_build_environment(release_command, base_env, repo_root=repo, cwd=crate),
                                     cwd=crate, capture_output=True, text=True, timeout=90)
            self.assertEqual(release.returncode, 0, release.stderr)
            release_executable = private / "release output/release" / executable.name
            self.assertFalse(b"private-username" in release_executable.read_bytes(),
                             "private build path remains in the release executable")


if __name__ == "__main__":
    unittest.main()
