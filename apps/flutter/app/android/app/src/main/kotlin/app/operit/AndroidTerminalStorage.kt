package app.operit

import android.content.Context
import app.operit.core.tools.system.AndroidPrivilegedCommandTarget
import app.operit.core.tools.system.AndroidRootShell
import org.json.JSONObject

/** Boots the shared Rust rootfs manager under the explicitly authorized Root identity. */
internal object AndroidTerminalStorage {
    /** Runs a fixed process entry point with literal arguments and propagates every command failure. */
    fun execute(context: Context, request: JSONObject): JSONObject {
        check(AndroidPrivilegeAuthorization.hasRootConsent(context)) { "Root authorization is not granted" }
        val info = context.applicationInfo
        val arguments = listOf(
            if (android.os.Process.is64Bit()) "/system/bin/app_process64" else "/system/bin/app_process32",
            "/", "app.operit.AndroidTerminalStorage", "${info.nativeLibraryDir}/liboperit_flutter_bridge.so",
            context.filesDir.absolutePath, request.toString(),
        )
        val command = "export CLASSPATH=${quote(info.sourceDir)} LD_LIBRARY_PATH=${quote(info.nativeLibraryDir)}\n" +
            "exec " + arguments.joinToString(" ", transform = ::quote)
        val result = AndroidRootShell.execute(
            AndroidPrivilegedCommandTarget.RootAuto, command, 120_000L,
            AndroidPrivilegeAuthorization.rootExecutionSettings(context),
        )
        check(result.exitCode == 0) { "Root terminal storage failed (${result.exitCode}): ${result.stderrText()}" }
        return JSONObject(result.stdoutText())
    }

    /** Quotes one literal shell argument, including embedded single quotes and line breaks. */
    private fun quote(value: String): String = "'${value.replace("'", "'\\''")}'"

    /** Loads only the native rootfs manager; no Flutter engine or Core runtime is started. */
    @JvmStatic fun main(arguments: Array<String>) {
        require(arguments.size == 3) { "Expected native library, internal storage root and rootfs request" }
        check(android.os.Process.myUid() == 0) { "Terminal storage helper requires Root" }
        System.load(arguments[0])
        print(operation(arguments[1], arguments[2]))
    }

    /** Uses the same native scanner, instance validation and deletion logic as the application process. */
    @JvmStatic private external fun operation(internalRoot: String, request: String): String
}
