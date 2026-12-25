package app.operit

import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.IntentFilter
import androidx.core.content.ContextCompat
import android.os.Bundle
import android.os.Handler
import android.os.Looper
import android.os.ResultReceiver
import android.util.Log
import org.json.JSONObject

/** Requests a cooperative release from the maintenance process without replacing the storage lock. */
internal object DataRescueHandoff {
    private const val RELEASE_RUNTIME = "app.operit.RELEASE_RUNTIME_FOR_RESCUE"
    private var listening = false
    private const val READY = 1
    private const val BUSY = 2
    private const val REPLY = "reply"
    private const val REPLY_TIMEOUT_MS = 5_000L
    private val mainHandler = Handler(Looper.getMainLooper())

    /** Matches the native lease's canonical contention diagnostic. */
    fun runtimeBlockedByRescue(outcome: JSONObject): Boolean = !outcome.getBoolean("ok") &&
        outcome.getString("error").startsWith("Data maintenance is active. ")

    /** Matches the native exclusive lease's canonical contention diagnostic. */
    fun rescueBlockedByRuntime(outcome: JSONObject): Boolean = !outcome.getBoolean("ok") &&
        outcome.getString("error").startsWith("Data is in use. ")

    /** Asks maintenance to finish an idle session and invokes completion on the main thread. */
    fun requestRelease(context: Context, completion: (Boolean) -> Unit) =
        send(context, Intent(context, DataRescueHandoffReceiver::class.java), completion)

    /** Addresses only a running owner. Opening rescue must never start the ordinary runtime. */
    fun requestRuntimeExit(context: Context, completion: (Boolean) -> Unit) =
        send(context, Intent(RELEASE_RUNTIME).setPackage(context.packageName), completion)

    /** Installs a process-local receiver only after normal startup owns the shared lease. */
    fun listenForRescue(context: Context, host: AndroidRuntimeHost) {
        if (listening) return
        val receiver = object : BroadcastReceiver() {
            /** Lets the ordinary app finish its own teardown, keeping its lease until process exit. */
            @Suppress("DEPRECATION")
            override fun onReceive(context: Context, intent: Intent) {
                val reply = intent.getParcelableExtra<ResultReceiver>(REPLY) ?: return
                val activity = MainActivity.currentActivity()
                if (activity?.hasWindowFocus() == true || !host.canExitForRescue()) {
                    reply.send(BUSY, null)
                    return
                }
                val delivery = goAsync()
                HostTaskScheduler.execute(Runnable {
                    try {
                        if (!host.canExitForRescue()) {
                            reply.send(BUSY, null)
                            return@Runnable
                        }
                        host.destroy()
                        context.stopService(Intent(context, OperitCoreService::class.java))
                        mainHandler.post {
                            activity?.finishAndRemoveTask()
                            reply.send(READY, null)
                            android.os.Process.killProcess(android.os.Process.myPid())
                        }
                    } catch (error: Exception) {
                        Log.e("DataRescueHandoff", "Could not close the runtime", error)
                        reply.send(BUSY, null)
                    } finally {
                        delivery.finish()
                    }
                })
            }
        }
        ContextCompat.registerReceiver(context.applicationContext, receiver,
            IntentFilter(RELEASE_RUNTIME), ContextCompat.RECEIVER_NOT_EXPORTED)
        listening = true
    }

    /** Resolves both directions asynchronously, including when the other process has gone away. */
    private fun send(context: Context, intent: Intent, completion: (Boolean) -> Unit) {
        var pending = true
        val timeout = Runnable {
            pending = false
            completion(false)
        }
        val receiver = object : ResultReceiver(mainHandler) {
            /** Resolves the current request once and ignores replies arriving after its deadline. */
            override fun onReceiveResult(resultCode: Int, resultData: Bundle?) {
                if (!pending) return
                pending = false
                mainHandler.removeCallbacks(timeout)
                completion(resultCode == READY)
            }
        }
        mainHandler.postDelayed(timeout, REPLY_TIMEOUT_MS)
        try {
            context.sendBroadcast(intent.putExtra(REPLY, receiver))
        } catch (error: RuntimeException) {
            Log.w("DataRescueHandoff", "Could not request maintenance release", error)
            mainHandler.removeCallbacks(timeout)
            timeout.run()
        }
    }

    /** Keeps the receiver alive until the Activity has reported the result of closing. */
    @Suppress("DEPRECATION")
    fun receive(intent: Intent, delivery: BroadcastReceiver.PendingResult) {
        val reply = intent.getParcelableExtra<ResultReceiver>(REPLY)
        if (reply == null) {
            delivery.finish()
            return
        }
        DataRescueActivity.releaseIdleSession { released ->
            try {
                reply.send(if (released) READY else BUSY, null)
            } finally {
                delivery.finish()
            }
        }
    }
}

/** Receives handoff requests only from components in the owning application. */
class DataRescueHandoffReceiver : BroadcastReceiver() {
    /** Routes the request to the maintenance process's current session owner. */
    override fun onReceive(context: Context, intent: Intent) {
        DataRescueHandoff.receive(intent, goAsync())
    }
}
