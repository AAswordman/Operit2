"""Checks the production Android document bridge in an isolated app_process fixture."""
from pathlib import Path
import os
import subprocess
import uuid
import argparse

ROOT = Path(__file__).resolve().parents[2]


def main():
    """Builds only the filesystem fixture and runs it without installing an APK or changing app data."""
    cache = Path.home() / ".gradle/caches/modules-2/files-2.1"
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--proot", type=Path)
    parser.add_argument("--bridge", type=Path, help="Android JNI library for descriptor flag checks")
    parser.add_argument("--loader", type=Path)
    arguments = parser.parse_args()
    if bool(arguments.proot) != bool(arguments.loader):
        parser.error("--proot and --loader must be supplied together")

    def jar(group, name, version):
        """Selects the exact cached compiler dependency used by the Android project."""
        return next((cache / group / name / version).rglob("*.jar"))

    compiler = [jar("org.jetbrains.kotlin", name, "2.2.20") for name in
                ["kotlin-compiler-embeddable", "kotlin-stdlib", "kotlin-script-runtime", "kotlin-daemon-embeddable"]]
    compiler += [jar("org.jetbrains.kotlin", "kotlin-reflect", "1.6.10"), jar("org.jetbrains", "annotations", "13.0"),
                 jar("org.jetbrains.kotlinx", "kotlinx-coroutines-core-jvm", "1.8.0")]
    sdk = Path("D:/ProgramData/AndroidSDK")
    platform = sdk / "platforms/android-36/android.jar"
    resources = ROOT / "apps/flutter/app/build/app/intermediates/compile_and_runtime_not_namespaced_r_class_jar/debug/processDebugResources/R.jar"
    output = ROOT / "core/target/document-bridge-kotlin"
    output.mkdir(parents=True, exist_ok=True)
    source = ROOT / "apps/flutter/app/android/app/src/main/kotlin/app/operit"
    sources = [source / name for name in ["ChrootFuse.kt", "AndroidChrootProcess.kt", "AndroidDocumentFileSystem.kt", "DocumentTreeAccess.kt", "DocumentTerminalBridge.kt", "WorkspaceTerminalBinder.kt",
               "DocumentFileStore.kt", "OperitDocumentsProvider.kt", "AndroidFileOpener.kt", "OperitOpenFileProvider.kt", "TermuxTerminalLauncher.kt"]]
    sources.append(ROOT / "tools/tests/fixtures/android_document_bridge/DocumentBridgeSmoke.kt")
    classes = output / "smoke.jar"
    subprocess.run(["java", "-cp", os.pathsep.join(map(str, compiler)), "org.jetbrains.kotlin.cli.jvm.K2JVMCompiler",
                    "-nowarn", "-no-stdlib", "-no-reflect", "-jvm-target", "17", "-classpath",
                    os.pathsep.join(map(str, [platform, resources, compiler[1]])), "-d", str(classes), *map(str, sources)], check=True)
    dex = output / "smoke-dex.jar"
    subprocess.run([str(sdk / "build-tools/36.0.0/d8.bat"), "--lib", str(platform), "--min-api", "24",
                    "--output", str(dex), str(classes), str(compiler[1]), str(compiler[-2]), str(resources)], check=True)
    remote = f"/data/local/tmp/operit-document-smoke-{uuid.uuid4().hex}.jar"
    subprocess.run(["adb", "push", str(dex), remote], check=True)
    helpers = []
    try:
        if arguments.proot:
            for source, name in [(arguments.proot, "proot"), (arguments.loader, "loader")]:
                destination = f"/data/local/tmp/operit-document-{name}-{uuid.uuid4().hex}"
                subprocess.run(["adb", "push", str(source), destination], check=True)
                subprocess.run(["adb", "shell", "chmod", "700", destination], check=True)
                helpers.append(destination)
        terminal_args = helpers.copy()
        environment = [f"CLASSPATH={remote}"]
        if arguments.bridge:
            library = f"{remote}.so"
            subprocess.run(["adb", "push", str(arguments.bridge), library], check=True)
            helpers.append(library)
            environment.append(f"OPERIT_TEST_BRIDGE={library}")
        result = subprocess.run(["adb", "shell", *environment, "app_process", "/system/bin",
                                 "app.operit.DocumentBridgeSmoke", *terminal_args], capture_output=True, text=True, timeout=45)
        print(result.stdout)
        if result.returncode or "ANDROID_DOCUMENT_BRIDGE_PASSED" not in result.stdout:
            raise RuntimeError(result.stderr)
    finally:
        subprocess.run(["adb", "shell", "rm", remote, *helpers], check=True)


if __name__ == "__main__":
    main()
