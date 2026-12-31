package app.operit

object OperitRuntimeNative {
    /** Receives the owned runtime handle or operation payload, or the native failure. */
    fun interface Completion {
        /** Completes one native operation on a Host worker. */
        fun complete(handle: Long, value: String?, error: String?)
    }

    /** Runs PTY primitives inside the directly launched privileged terminal process. */
    @JvmStatic external fun privilegedPtyOperation(request: String): String
    /** Submits synchronous Java work to the native Host blocking scheduler. */
    @JvmStatic external fun scheduleRuntimeTask(task: Runnable)
    /** Reserves all native service workers required by one blocking pipeline. */
    @JvmStatic external fun scheduleRuntimeServices(tasks: Array<Runnable>)
    /** Accepts borrowed pipe handles from the Plugin SDK Binder endpoint. */
    @JvmStatic external fun acceptPluginSdkPipes(reader: Int, writer: Int)
    init {
        System.loadLibrary("operit_flutter_bridge")
    }

    /** Creates the runtime with private archive storage independent of user-selected data roots. */
    @JvmStatic external fun create(
        runtimeRoot: String,
        workspaceRoot: String,
        archiveRuntimeRoot: String,
        deviceModel: String,
        host: AndroidRuntimeHost,
        completion: Completion,
    )
    /** Admits a new embedded identity on the existing process bridge. */
    @JvmStatic external fun switchRuntimeIdentity(
        handle: Long, runtimeRoot: String, workspaceRoot: String, completion: Completion,
    )
    /** Executes offline data rescue using only storage and secret-store Host adapters. */
    @JvmStatic external fun dataRescue(defaultRuntimeRoot: String, request: String, host: AndroidRuntimeHost): String
    /** Reads the client bootstrap record before the native Runtime is created. */
    @JvmStatic external fun runtimeBootstrapRead(defaultRuntimeRoot: String): String
    /** Writes the client bootstrap record before the native Runtime is created. */
    @JvmStatic
    external fun runtimeBootstrapWrite(defaultRuntimeRoot: String, content: String): String
    /** Stops one exact work generation directly in the process-owned Core. */
    @JvmStatic external fun stopBackgroundWork(handle: Long, workId: String, completion: Completion)
    @JvmStatic external fun destroy(handle: Long)
    /** Creates a retained direct FFI connection to the host runtime. */
    @JvmStatic external fun connectCoreFfi(handle: Long): String
    /** Connects to the module without creating a Core in this Android process. */
    @JvmStatic external fun connectModuleCoreFfi(endpoint: String): String
    /** Persists module client metadata over its authenticated loopback session. */
    @JvmStatic external fun writeModuleBootstrap(endpoint: String, content: String)


    @JvmStatic external fun emitRuntimeEvent(handle: Long, eventJson: String, completion: Completion)

    @JvmStatic
    external fun emitHostRuntimeEventSchedule(
        handle: Long,
        scheduleId: String,
        scheduledAtMillis: Long,
        firedAtMillis: Long,
    ): String
}
