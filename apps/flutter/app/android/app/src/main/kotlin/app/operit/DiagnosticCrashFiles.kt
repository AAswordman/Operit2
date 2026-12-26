package app.operit

import android.app.ActivityManager
import android.app.ApplicationExitInfo
import android.content.Context
import android.os.Build
import io.flutter.plugin.common.MethodChannel
import java.io.ByteArrayOutputStream
import java.io.InputStream

/** Queries this package only, independently of normal Core startup. */
internal fun collectCrashFiles(context: Context, result: MethodChannel.Result) {
    if (Build.VERSION.SDK_INT < 30) {
        result.success(emptyMap<String, ByteArray>())
        return
    }
    HostTaskScheduler.execute {
        try {
            val manager = context.getSystemService(ActivityManager::class.java)!!
            val now = System.currentTimeMillis()
            val files = mutableMapOf<String, ByteArray>()
            val reasons = mapOf(
                ApplicationExitInfo.REASON_CRASH to "crash",
                ApplicationExitInfo.REASON_CRASH_NATIVE to "native",
                ApplicationExitInfo.REASON_ANR to "anr",
                ApplicationExitInfo.REASON_LOW_MEMORY to "low-memory",
                ApplicationExitInfo.REASON_SIGNALED to "signal",
                ApplicationExitInfo.REASON_EXCESSIVE_RESOURCE_USAGE to "resource-limit",
            )
            val exits = manager.getHistoricalProcessExitReasons(context.packageName, 0, 32)
                .filter { it.reason in reasons && now - it.timestamp in 0L..604800000L }
                .sortedByDescending { it.timestamp }.take(3)
            // Reserve space for up to three UTF-8 exit summaries.
            var remaining = 26 * 1024 * 1024 - exits.size * 8192 * 3
            for (exit in exits) {
                val stem = "android-${exit.timestamp}-${exit.pid}-${reasons[exit.reason]}"
                val summary = StringBuilder("process=${exit.processName} timestampMs=${exit.timestamp}\n")
                    .append("reason=${exit.reason} status=${exit.status} importance=${exit.importance}\n")
                    .append("pssKiB=${exit.pss} rssKiB=${exit.rss}\n${exit.description}\n")
                try {
                    exit.traceInputStream?.use { stream ->
                        val trace = readCompleteTrace(stream, remaining)
                        val extension = if (exit.reason == ApplicationExitInfo.REASON_CRASH_NATIVE) "pb" else "txt"
                        if (trace != null) {
                            files["$stem-trace.$extension"] = trace
                            remaining -= trace.size
                        } else {
                            summary.append("Trace exceeds size limit.\n")
                        }
                    }
                } catch (error: Exception) {
                    summary.append("Trace unavailable: ${error.javaClass.simpleName}\n")
                }
                files["$stem.txt"] = summary.toString().take(8192).toByteArray()
            }
            result.success(files)
        } catch (error: Exception) {
            result.error("EXIT_HISTORY_UNAVAILABLE", error.message, null)
        }
    }
}

/** Rejects oversized binary tombstones rather than exporting a partial protobuf. */
private fun readCompleteTrace(input: InputStream, limit: Int): ByteArray? {
    val output = ByteArrayOutputStream()
    val buffer = ByteArray(8192)
    while (true) {
        val count = input.read(buffer)
        if (count < 0) return output.toByteArray()
        if (output.size() + count > limit) return null
        output.write(buffer, 0, count)
    }
}
