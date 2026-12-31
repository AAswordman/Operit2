package app.operit

import android.net.LocalSocket
import android.net.LocalSocketAddress
import android.os.ParcelFileDescriptor
import org.json.JSONObject
import java.io.FileDescriptor
import java.io.FileOutputStream
import kotlin.system.exitProcess

/** Enters the mounted rootfs with the identity chosen by the native terminal policy. */
internal object AndroidChrootProcess {
    /** Report bootstrap failures directly to the PTY even when ART redirects System.err to logcat. */
    @JvmStatic fun main(arguments: Array<String>) {
        var stage = "bootstrap"
        try {
            require(arguments.size == 3) { "Expected native library, rootfs and chroot launch request" }
            check(android.os.Process.myUid() == 0) { "Chroot setup requires Root" }
            System.load(arguments[0])
            val request = JSONObject(arguments[2])
            val uid = request.getInt("uid")
            val plan = request.optJSONObject("fuse") ?: JSONObject()
            val binds = plan.optJSONArray("binds") ?: org.json.JSONArray()
            for (i in 0 until binds.length()) {
                val bind = binds.getJSONObject(i)
                val target = bind.getString("target")
                stage = "bind mount at $target"
                mountDirectory(arguments[1], target, uid, bind.getString("source"), -1)
            }
            val targets = plan.optJSONArray("targets") ?: org.json.JSONArray()
            for (i in 0 until targets.length()) {
                val target = targets.getString(i)
                stage = "FUSE initialization at $target"
                LocalSocket().use { socket ->
                    socket.connect(LocalSocketAddress(plan.getString("endpoint")))
                    check(socket.peerCredentials.uid == uid) { "Unexpected FUSE owner" }
                    socket.soTimeout = 30000
                    ParcelFileDescriptor.dup(socket.fileDescriptor).use { transport ->
                        mountDirectory(arguments[1], target, uid, null, transport.fd)
                    }
                }
            }
            stage = "guest entry"
            enter(arguments[1], arguments[2])
        } catch (error: Throwable) {
            FileOutputStream(FileDescriptor.err).write("Chroot $stage failed: $error\n".toByteArray())
            exitProcess(125)
        }
    }

    /** Mounts a native directory or a document channel at a pinned guest directory. */
    @JvmStatic private external fun mountDirectory(root: String, target: String, uid: Int, source: String?, socket: Int)

    /** Replaces this bootstrap process with the authorized guest shell. */
    @JvmStatic private external fun enter(rootfs: String, request: String)
}
