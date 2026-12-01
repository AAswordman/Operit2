"""Builds an isolated Android fixture against the production GPU capture and hardware codecs."""
import argparse
import json
import os
from pathlib import Path
import subprocess
import zipfile


def run(arguments, **options):
    """Runs one explicit SDK command and preserves diagnostics on failure."""
    return subprocess.run([str(value) for value in arguments], check=True, **options)


def compiler_jars():
    """Locates the cached Kotlin compiler and its explicit runtime dependencies."""
    cache = Path.home() / ".gradle/caches/modules-2/files-2.1"

    def jar(group, name, version):
        """Locates the exact cached Kotlin compiler dependency."""
        return next((cache / group / name / version).rglob("*.jar"))

    compiler = [jar("org.jetbrains.kotlin", name, "2.2.20") for name in
                ["kotlin-compiler-embeddable", "kotlin-stdlib", "kotlin-script-runtime", "kotlin-daemon-embeddable"]]
    compiler += [jar("org.jetbrains.kotlin", "kotlin-reflect", "1.6.10"), jar("org.jetbrains", "annotations", "13.0"),
                 jar("org.jetbrains.kotlinx", "kotlinx-coroutines-core-jvm", "1.8.0")]
    return compiler


def lifecycle(root, sdk):
    """Runs real production codec shutdown races on Android without installing an application."""
    compiler = compiler_jars()
    output = root / "core/target/device-surface-codegen/android-video-lifecycle"
    output.mkdir(parents=True, exist_ok=True)
    production = root / "apps/flutter/app/android/app/src/main/kotlin/app/operit/core/tools/system"
    platform = sdk / "platforms/android-36/android.jar"
    classes = output / "lifecycle.jar"
    run(["java", "-cp", os.pathsep.join(map(str, compiler)), "org.jetbrains.kotlin.cli.jvm.K2JVMCompiler",
         "-no-stdlib", "-no-reflect", "-jvm-target", "17", "-classpath",
         os.pathsep.join(map(str, [platform, compiler[1], compiler[-2]])), "-d", classes,
         root / "tools/tests/fixtures/android_video_smoke/VideoEncoderLifecycleSmoke.kt",
         production / "ProjectionGpuSurface.kt", production / "ProjectionVideoEncoder.kt"])
    dex = output / "lifecycle-dex.jar"
    run([sdk / "build-tools/36.0.0/d8.bat", "--lib", platform, "--min-api", "29",
         "--output", dex, classes, compiler[1], compiler[-2]])
    remote = "/data/local/tmp/operit-video-lifecycle.jar"
    run(["adb", "push", dex, remote])
    try:
        result = subprocess.run(["adb", "shell", f"CLASSPATH={remote}", "app_process", "/system/bin",
                                 "app.operit.core.tools.system.VideoEncoderLifecycleSmoke"],
                                capture_output=True, text=True, timeout=90)
        print(result.stdout)
        if result.returncode != 0 or "VIDEO_LIFECYCLE_PASSED:" not in result.stdout:
            raise RuntimeError(result.stderr)
    finally:
        run(["adb", "shell", "rm", remote])


def build(root, sdk):
    """Compiles only the device fixture and actual production capture classes without replacing Operit."""
    compiler = compiler_jars()
    output = root / "core/target/device-surface-codegen/android-video"
    output.mkdir(parents=True, exist_ok=True)
    fixture = root / "tools/tests/fixtures/android_video_smoke"
    production = root / "apps/flutter/app/android/app/src/main/kotlin/app/operit/core/tools/system"
    platform = sdk / "platforms/android-36/android.jar"
    tools = sdk / "build-tools/36.0.0"
    classes = output / "video.jar"
    binder_classes = output / "binder-classes"
    binder_classes.mkdir(exist_ok=True)
    binder_source = root / "apps/flutter/app/build/windowServer/generated/aidl_source_output_dir/debug/out/app/operit/windowserver/IUiServer.java"
    run(["javac", "-source", "17", "-target", "17", "-classpath", platform, "-d", binder_classes, binder_source])
    binder_jar = output / "binder.jar"
    with zipfile.ZipFile(binder_jar, "w") as archive:
        for path in binder_classes.rglob("*.class"):
            archive.write(path, path.relative_to(binder_classes).as_posix())
    run(["java", "-cp", os.pathsep.join(map(str, compiler)), "org.jetbrains.kotlin.cli.jvm.K2JVMCompiler",
         "-no-stdlib", "-no-reflect", "-jvm-target", "17", "-classpath",
         os.pathsep.join(map(str, [platform, compiler[1], compiler[-2], binder_jar])), "-d", classes,
         fixture / "VideoSmoke.kt", production / "MediaProjectionCaptureManager.kt",
         production / "ProjectionGpuSurface.kt", production / "ProjectionVideoEncoder.kt"])
    run([tools / "d8.bat", "--lib", platform, "--min-api", "29", "--output", output, classes, binder_jar, compiler[1], compiler[-2]])
    apk = output / "video-smoke.apk"
    run([tools / "aapt.exe", "package", "-f", "-M", fixture / "AndroidManifest.xml", "-I", platform, "-F", apk])
    with zipfile.ZipFile(apk, "a", compression=zipfile.ZIP_DEFLATED) as archive:
        for dex in output.glob("classes*.dex"):
            archive.write(dex, dex.name)
    run([tools / "apksigner.bat", "sign", "--ks", Path.home() / ".android/debug.keystore",
         "--ks-pass", "pass:android", "--key-pass", "pass:android", apk])
    run(["adb", "install", "--no-incremental", "-r", apk])
    print(f"Installed isolated production video fixture: {apk}")


def main():
    """Builds, launches or reads one explicit hardware video device test."""
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--sdk", type=Path, default=Path("D:/ProgramData/AndroidSDK"))
    parser.add_argument("--mode", choices=["build", "capture", "decode", "mirror", "result", "lifecycle"], default="build")
    parser.add_argument("--windows-packets", type=Path)
    arguments = parser.parse_args()
    root = Path(__file__).resolve().parents[2]
    package = "app.operit.videosmoke"
    if arguments.mode == "lifecycle":
        lifecycle(root, arguments.sdk)
    elif arguments.mode == "build":
        build(root, arguments.sdk)
    elif arguments.mode == "result":
        result = subprocess.check_output(["adb", "exec-out", "run-as", package, "cat", "files/result.json"])
        data = json.loads(result)
        print(json.dumps(data, ensure_ascii=False, indent=2))
        if not data.get("passed"):
            raise SystemExit(1)
    else:
        run(["adb", "shell", "am", "force-stop", package])
        run(["adb", "shell", "run-as", package, "mkdir", "-p", "files"])
        run(["adb", "shell", "run-as", package, "rm", "-f", "files/result.json"])
        if arguments.mode == "decode":
            if arguments.windows_packets is None:
                parser.error("--windows-packets is required for the Windows-to-Android decoder test")
            run(["adb", "shell", "run-as", package, "sh", "-c", "'cat > files/windows-video.json'"],
                input=arguments.windows_packets.read_bytes())
        run(["adb", "shell", "am", "start", "-n", package + "/app.operit.core.tools.system.VideoSmokeActivity",
             "--es", "mode", arguments.mode])


if __name__ == "__main__":
    main()
