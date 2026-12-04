package app.operit

/** Enters the mounted rootfs and drops to the app identity before executing guest code. */
internal object AndroidChrootProcess {
    /** Loads the host-side identity launcher while Android libraries are still accessible. */
    @JvmStatic fun main(arguments: Array<String>) {
        require(arguments.size == 3) { "Expected native library, rootfs and chroot launch request" }
        check(android.os.Process.myUid() == 0) { "Chroot setup requires Root" }
        System.load(arguments[0])
        enter(arguments[1], arguments[2])
    }

    /** Replaces this bootstrap process with an app-owned guest shell. */
    @JvmStatic private external fun enter(rootfs: String, request: String)
}
