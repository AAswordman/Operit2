package app.operit

import android.net.LocalSocket
import android.net.LocalSocketAddress
import android.system.Os
import android.system.OsConstants
import org.json.JSONObject

/** Enters the mounted rootfs with the identity chosen by the native terminal policy. */
internal object AndroidChrootProcess {
    /** Loads the host-side identity launcher while Android libraries are still accessible. */
    @JvmStatic fun main(arguments: Array<String>) {
        require(arguments.size == 3) { "Expected native library, rootfs and chroot launch request" }
        check(android.os.Process.myUid() == 0) { "Chroot setup requires Root" }
        System.load(arguments[0])
        val request = JSONObject(arguments[2])
        val uid = request.getInt("uid")
        val plan = request.optJSONObject("fuse")
        val targets = plan?.optJSONArray("targets")
        if (plan != null && targets != null) {
            for (i in 0 until targets.length()) {
                LocalSocket().use { socket ->
                    socket.connect(LocalSocketAddress(plan.getString("endpoint")))
                    check(socket.peerCredentials.uid == uid) { "Unexpected FUSE owner" }
                    socket.soTimeout = 30000
                    val fd = Os.open("/dev/fuse", OsConstants.O_RDWR or OsConstants.O_CLOEXEC, 0)
                    try {
                        android.os.ParcelFileDescriptor.dup(fd).use { device ->
                            mountFuse(arguments[1], targets.getString(i), device.fd, uid)
                        }
                        socket.setFileDescriptorsForSend(arrayOf(fd))
                        socket.outputStream.write(1)
                        check(socket.inputStream.read() == 1) { "Chroot FUSE initialization failed" }
                    } finally { Os.close(fd) }
                }
            }
        }
        enter(arguments[1], arguments[2])
    }

    /** Mounts a fresh device in the private namespace before handing it to the owner. */
    @JvmStatic private external fun mountFuse(root: String, target: String, fd: Int, uid: Int)

    /** Replaces this bootstrap process with the authorized guest shell. */
    @JvmStatic private external fun enter(rootfs: String, request: String)
}
