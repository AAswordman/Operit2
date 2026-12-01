"""Exercise the actual native launcher against a tiny ABI fixture, without Rust or Flutter."""

import os
from pathlib import Path
import shutil
import subprocess
import tempfile
import unittest

REPO_ROOT = Path(__file__).resolve().parents[2]
CMAKE = shutil.which("cmake")


@unittest.skipUnless(CMAKE, "CMake is required for the native launcher ABI check")
class DesktopCliLauncherTests(unittest.TestCase):
    """Check loading, console I/O, arguments, exit codes, aliases, and explicit failures."""

    # Compile only the small native entry point and a fake Core export once per suite.
    @classmethod
    def setUpClass(cls):
        cls.temporary = tempfile.TemporaryDirectory(prefix="operit-launcher-abi-")
        cls.addClassCleanup(cls.temporary.cleanup)
        cls.root = Path(cls.temporary.name)
        artifacts = cls.root / "artifacts"
        cls.launcher = artifacts / ("operit2-cli.exe" if os.name == "nt" else "operit2-cli")
        cls.core = artifacts / ("operit-core.exe" if os.name == "nt" else "operit-core")
        cls.library = artifacts / ("abi_fixture.dll" if os.name == "nt" else "libabi_fixture.so")
        (cls.root / "CMakeLists.txt").write_text(f'''
cmake_minimum_required(VERSION 3.14)
project(desktop_cli_abi_test LANGUAGES CXX)
add_subdirectory("{REPO_ROOT.as_posix()}/hosts/desktop-cli-launcher" launcher)
add_library(abi_fixture SHARED "{REPO_ROOT.as_posix()}/tools/tests/fixtures/desktop_cli_runtime.cpp")
target_compile_features(abi_fixture PRIVATE cxx_std_17)
if(WIN32)
  target_link_libraries(abi_fixture PRIVATE shell32)
endif()
set_target_properties(operit2-cli operit-core abi_fixture PROPERTIES
  RUNTIME_OUTPUT_DIRECTORY "{artifacts.as_posix()}/$<0:>"
  LIBRARY_OUTPUT_DIRECTORY "{artifacts.as_posix()}/$<0:>")
''', encoding="utf-8")
        for command in ([CMAKE, "-S", str(cls.root), "-B", str(cls.root / "build")],
                        [CMAKE, "--build", str(cls.root / "build"), "--config", "Release"]):
            result = subprocess.run(command, capture_output=True, encoding="utf-8", errors="replace", timeout=120)
            if result.returncode:
                raise RuntimeError(result.stdout + result.stderr)

    # Create a relocatable App fixture in a path containing spaces and Unicode.
    def setUp(self):
        self.case = tempfile.TemporaryDirectory(dir=self.root)
        self.addCleanup(self.case.cleanup)
        self.directory = Path(self.case.name)
        self.app = self.directory / "App with spaces 中文"
        self.app.mkdir()
        self.executable = self.app / ("operit2-cli.exe" if os.name == "nt" else "operit2-cli")
        shutil.copy2(self.launcher, self.executable)
        self.executable.with_suffix(".runtime").write_text(".\n", encoding="utf-8")
        self.runtime = self.app / ("operit_flutter_bridge.dll" if os.name == "nt" else "lib/liboperit_flutter_bridge.so")
        self.runtime.parent.mkdir(parents=True, exist_ok=True)
        shutil.copy2(self.library, self.runtime)
        self.core_executable = self.app / self.core.name
        shutil.copy2(self.core, self.core_executable)
        self.core_executable.with_suffix(".runtime").write_text(".\n", encoding="utf-8")

    # Launch outside the App directory with inherited pipes and exact argument bytes.
    def invoke(self, executable=None):
        return subprocess.run([str(executable or self.executable), "cli", "chat", "space value", 'quote"slash\\', "中文"],
                              cwd=self.directory, input="redirected input\n", text=True, encoding="utf-8",
                              capture_output=True, timeout=15)

    # Console dispatch must preserve every argument, standard stream, and the runtime exit code.
    def test_shared_runtime_preserves_process_contract(self):
        self.assertLess(self.launcher.stat().st_size, 1024 * 1024,
                        "The launcher must not contain a statically linked Core")
        result = self.invoke()
        self.assertEqual(result.returncode, 23, result.stderr)
        self.assertEqual(result.stdout.splitlines(), [str(self.app.resolve()), "cli", "chat", "space value",
                                                     'quote"slash\\', "中文", "redirected input"])
        self.assertEqual(result.stderr, "runtime stderr\n")

    # Installed operit2 and operit commands bind the original App without copying its Core.
    def test_installed_aliases_use_original_app(self):
        for name in ("operit2", "operit"):
            executable = self.directory / (name + (".exe" if os.name == "nt" else ""))
            shutil.copy2(self.launcher, executable)
            executable.with_suffix(".runtime").write_text(str(self.app), encoding="utf-8")
            result = self.invoke(executable)
            self.assertEqual(result.returncode, 23, result.stderr)
            self.assertEqual(result.stdout.splitlines()[0], str(self.app.resolve()))

    # The Core must load the shared library even when the CLI executable is absent.
    def test_core_runs_independently_of_cli_launcher(self):
        self.executable.unlink()
        result = self.invoke(self.core_executable)
        self.assertEqual(result.returncode, 23, result.stderr)
        self.assertEqual(result.stdout.splitlines()[0], str(self.app.resolve()))

    # Missing configuration must report failure instead of loading another distribution.
    def test_missing_binding_fails(self):
        self.executable.with_suffix(".runtime").unlink()
        result = self.invoke()
        self.assertEqual(result.returncode, 1)
        self.assertIn("runtime binding", result.stderr)

    # A missing Core library must fail without creating a GUI or choosing another path.
    def test_missing_runtime_fails(self):
        self.runtime.unlink()
        result = self.invoke()
        self.assertEqual(result.returncode, 1)
        self.assertIn("operit2:", result.stderr)


if __name__ == "__main__":
    unittest.main()
