package app.operit

import android.app.AlarmManager
import android.app.PendingIntent
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.net.Uri
import android.os.Build
import android.util.Log
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import org.json.JSONArray
import org.json.JSONException
import org.json.JSONObject
import kotlin.coroutines.coroutineContext

internal data class AndroidHostEventSchedule(
    val scheduleId: String,
    val kind: String,
    val delayMs: Long,
    val intervalMs: Long?,
    val nextFireAtMillis: Long,
) {
    /** Returns whether an existing system schedule still represents the same hook configuration. */
    fun hasSameConfiguration(other: AndroidHostEventSchedule): Boolean {
        return scheduleId == other.scheduleId &&
            kind == other.kind &&
            delayMs == other.delayMs &&
            intervalMs == other.intervalMs
    }

    /** Encodes the persistent Android schedule state. */
    fun toJson(): JSONObject = JSONObject()
        .put("scheduleId", scheduleId)
        .put("kind", kind)
        .put("delayMs", delayMs)
        .put("intervalMs", intervalMs ?: JSONObject.NULL)
        .put("nextFireAtMillis", nextFireAtMillis)

    companion object {
        /** Shared configuration rules; [source] names where the schedule came from in error messages. */
        private fun requireValidConfiguration(
            scheduleId: String,
            kind: String,
            delayMs: Long,
            intervalMs: Long?,
            source: String,
        ) {
            require(scheduleId.isNotBlank()) { "$source scheduleId is required" }
            require(kind == "timer" || kind == "interval") {
                "$source schedule kind must be timer or interval"
            }
            require(delayMs > 0L) { "$source schedule delayMs must be positive" }
            if (kind == "timer") {
                require(intervalMs == null) { "timer schedule must not define intervalMs" }
            }
            if (kind == "interval") {
                require(intervalMs != null && intervalMs > 0L) {
                    "interval schedule intervalMs must be positive"
                }
            }
        }

        /** Decodes and validates one schedule command received from Core. */
        fun fromCommand(value: JSONObject, nowMillis: Long): AndroidHostEventSchedule {
            val scheduleId = value.getString("scheduleId")
            val kind = value.getString("kind")
            val delayMs = value.getLong("delayMs")
            val intervalMs = if (value.isNull("intervalMs")) null else value.getLong("intervalMs")
            requireValidConfiguration(scheduleId, kind, delayMs, intervalMs, "host event")
            return AndroidHostEventSchedule(
                scheduleId = scheduleId,
                kind = kind,
                delayMs = delayMs,
                intervalMs = intervalMs,
                nextFireAtMillis = Math.addExact(nowMillis, delayMs),
            )
        }

        /**
         * Decodes one schedule persisted by the Android host.
         * Storage is validated with the same rules as incoming commands: corrupt data is
         * rejected here explicitly instead of surfacing later as a swallowed failure.
         */
        fun fromStored(value: JSONObject): AndroidHostEventSchedule {
            val scheduleId = value.getString("scheduleId")
            val kind = value.getString("kind")
            val delayMs = value.getLong("delayMs")
            val intervalMs = if (value.isNull("intervalMs")) null else value.getLong("intervalMs")
            val nextFireAtMillis = value.getLong("nextFireAtMillis")
            requireValidConfiguration(scheduleId, kind, delayMs, intervalMs, "stored host event")
            // Commands can never produce a negative instant; a stored one is corrupt storage.
            // Reject it here, before the rescheduler or the Core payload sees it.
            require(nextFireAtMillis >= 0L) {
                "stored host event schedule nextFireAtMillis must not be negative"
            }
            return AndroidHostEventSchedule(
                scheduleId = scheduleId,
                kind = kind,
                delayMs = delayMs,
                intervalMs = intervalMs,
                nextFireAtMillis = nextFireAtMillis,
            )
        }
    }
}

object AndroidHostEventScheduler {
    private const val logTag = "AndroidHostEventScheduler"
    private const val preferencesName = "operit_host_event_schedules"
    private const val schedulesKey = "schedules"
    private const val undeliveredFiresKey = "undelivered_fires"
    private const val deliveryFailureCountsKey = "delivery_failure_counts"
    private const val retainedUndeliveredCap = 32

    /** Consecutive undelivered fires tolerated before the next fire is pushed out. */
    internal const val deliveryBackoffThreshold = 3

    /** Upper bound for one backoff extension of the next interval fire. */
    internal const val maxDeliveryBackoffMillis = 15 * 60 * 1000L
    private const val scheduleScheme = "operit-host-event"
    private const val scheduleAuthority = "schedule"
    private val lock = Any()
    private var localTimer: Job? = null
    private var startWait: ((AndroidHostEventSchedule) -> Job)? = null

    /** Only the running foreground service can accept a firing without a service start. */
    internal fun startLocalTimer(
        context: Context,
        scope: CoroutineScope = CoroutineScope(Dispatchers.IO),
        deliver: (AndroidHostEventSchedule, Long) -> Unit,
    ) {
        val applicationContext = context.applicationContext
        synchronized(lock) {
            startWait = { next -> scope.launch { awaitFire(applicationContext, next, deliver) } }
            // Restore persisted deadlines off the service's main thread.
            localTimer?.cancel()
            localTimer = scope.launch { awaitFire(applicationContext, null, deliver) }
        }
    }

    internal fun stopLocalTimer() {
        synchronized(lock) {
            startWait = null
            localTimer?.cancel()
            localTimer = null
        }
    }

    /** Keep a single in-process wait alongside the system alarms. Called under lock. */
    private fun armLocalTimer(schedules: Map<String, AndroidHostEventSchedule>) {
        localTimer?.cancel()
        localTimer = null
        val start = startWait ?: return
        val next = schedules.values.minByOrNull { it.nextFireAtMillis } ?: return
        localTimer = start(next)
    }

    private suspend fun awaitFire(
        context: Context,
        scheduled: AndroidHostEventSchedule?,
        deliver: (AndroidHostEventSchedule, Long) -> Unit,
    ) {
        try {
            val job = coroutineContext[Job]!!
            val next = scheduled ?: synchronized(lock) {
                if (localTimer !== job) return
                readSchedules(context).values.minByOrNull { it.nextFireAtMillis }
            } ?: return
            while (true) {
                val remaining = next.nextFireAtMillis - System.currentTimeMillis()
                if (remaining <= 0L) break
                delay(remaining)
            }
            val fired = consumeFire(context, next.scheduleId, next.nextFireAtMillis, job)
            if (fired != null) deliver(fired, System.currentTimeMillis())
        } catch (cancelled: CancellationException) {
            throw cancelled
        } catch (error: Exception) {
            Log.e(logTag, "Local host event timer failed", error)
        }
    }

    /** Replaces the complete set of ToolPkg system schedules owned by Core. */
    fun replaceSchedules(context: Context, schedulesJson: String) {
        val applicationContext = context.applicationContext
        val nowMillis = System.currentTimeMillis()
        val desired = parseCommands(schedulesJson, nowMillis)
        synchronized(lock) {
            val current = readSchedules(applicationContext)
            for ((scheduleId, existing) in current) {
                if (!desired.containsKey(scheduleId)) {
                    cancelAlarm(applicationContext, existing.scheduleId)
                }
            }
            val reconciled = desired.mapValues { (scheduleId, requested) ->
                val existing = current[scheduleId]
                if (existing != null && existing.hasSameConfiguration(requested)) {
                    existing
                } else {
                    if (existing != null) {
                        cancelAlarm(applicationContext, existing.scheduleId)
                    }
                    requested
                }
            }
            writeSchedules(applicationContext, reconciled)
            armLocalTimer(reconciled)
            pruneDeliveryFailureCountsLocked(applicationContext, reconciled.keys)
            for (schedule in reconciled.values) {
                scheduleAlarm(applicationContext, schedule)
            }
        }
    }

    /** Both clocks claim the same persisted occurrence before dispatch. */
    internal fun consumeFire(
        context: Context,
        scheduleId: String,
        expectedAt: Long? = null,
        localJob: Job? = null,
    ): AndroidHostEventSchedule? {
        val applicationContext = context.applicationContext
        synchronized(lock) {
            if (localJob != null && localTimer !== localJob) return null
            val schedules = readSchedules(applicationContext).toMutableMap()
            val schedule = schedules[scheduleId] ?: return null
            val now = System.currentTimeMillis()
            if (expectedAt != null && expectedAt != schedule.nextFireAtMillis) return null
            if (now < schedule.nextFireAtMillis) return null
            if (schedule.kind == "timer") {
                schedules.remove(scheduleId)
            } else {
                val intervalMs = requireNotNull(schedule.intervalMs) {
                    "stored interval schedule ${schedule.scheduleId} is missing intervalMs"
                }
                // The next occurrence keeps its regular boundary; recorded delivery
                // failures from previous fires extend it so a broken delivery path
                // cannot keep waking the process every interval.
                val nextFireAtMillis = nextIntervalTime(
                    schedule.nextFireAtMillis,
                    intervalMs,
                    now,
                )
                val failures = readDeliveryFailureCounts(applicationContext)[scheduleId] ?: 0
                val backoffMillis = deliveryBackoffMillis(intervalMs, failures)
                val delayedFireAtMillis = if (backoffMillis > 0L) {
                    Math.addExact(nextFireAtMillis, backoffMillis)
                } else {
                    nextFireAtMillis
                }
                val nextSchedule = schedule.copy(nextFireAtMillis = delayedFireAtMillis)
                schedules[scheduleId] = nextSchedule
                scheduleAlarm(applicationContext, nextSchedule)
            }
            writeSchedules(applicationContext, schedules)
            if (localJob != null) localTimer = null
            armLocalTimer(schedules)
            if (localJob != null && schedule.kind == "timer") {
                try {
                    cancelAlarm(applicationContext, scheduleId)
                } catch (error: RuntimeException) {
                    // The stored occurrence is gone, so a stale broadcast is harmless.
                    Log.w(logTag, "Failed to cancel completed alarm $scheduleId", error)
                }
            }
            return schedule
        }
    }

    /** Parses the complete Core schedule command without accepting duplicate identities. */
    private fun parseCommands(
        schedulesJson: String,
        nowMillis: Long,
    ): Map<String, AndroidHostEventSchedule> {
        val values = JSONArray(schedulesJson)
        val schedules = linkedMapOf<String, AndroidHostEventSchedule>()
        for (index in 0 until values.length()) {
            val schedule = AndroidHostEventSchedule.fromCommand(values.getJSONObject(index), nowMillis)
            require(schedules.put(schedule.scheduleId, schedule) == null) {
                "duplicate host event scheduleId: ${schedule.scheduleId}"
            }
        }
        return schedules
    }

    /** Reads all persisted system schedule states. */
    private fun readSchedules(context: Context): Map<String, AndroidHostEventSchedule> {
        val encoded = context.getSharedPreferences(preferencesName, Context.MODE_PRIVATE)
            .getString(schedulesKey, "[]")
            ?: error("host event schedule storage is unavailable")
        val values = JSONArray(encoded)
        val schedules = linkedMapOf<String, AndroidHostEventSchedule>()
        for (index in 0 until values.length()) {
            val schedule = AndroidHostEventSchedule.fromStored(values.getJSONObject(index))
            require(schedules.put(schedule.scheduleId, schedule) == null) {
                "duplicate stored host event scheduleId: ${schedule.scheduleId}"
            }
        }
        return schedules
    }

    /** Atomically persists the complete Android schedule state. */
    private fun writeSchedules(
        context: Context,
        schedules: Map<String, AndroidHostEventSchedule>,
    ) {
        val values = JSONArray()
        for (schedule in schedules.values.sortedBy { it.scheduleId }) {
            values.put(schedule.toJson())
        }
        val committed = context.getSharedPreferences(preferencesName, Context.MODE_PRIVATE)
            .edit()
            .putString(schedulesKey, values.toString())
            .commit()
        check(committed) { "failed to persist Android host event schedules" }
    }

    /** Reads retained failures without clearing them or scheduling retries. */
    internal fun readUndelivered(context: Context): List<UndeliveredHostEventFire> {
        synchronized(lock) {
            val encoded = context.applicationContext
                .getSharedPreferences(preferencesName, Context.MODE_PRIVATE)
                .getString(undeliveredFiresKey, "[]")
                ?: error("undelivered host event storage is unavailable")
            val values = JSONArray(encoded)
            return (0 until values.length()).map { index ->
                UndeliveredHostEventFire.fromJson(values.getJSONObject(index))
            }
        }
    }

    /** Appends a diagnostic record under the schedule lock; storage failures propagate. */
    internal fun retainUndelivered(context: Context, fire: UndeliveredHostEventFire) {
        synchronized(lock) {
            val retained = readUndelivered(context).toMutableList()
            retained.add(fire)
            while (retained.size > retainedUndeliveredCap) {
                retained.removeAt(0)
                Log.w(logTag, "Undelivered host event records at cap ($retainedUndeliveredCap); dropping the oldest record")
            }
            val values = JSONArray()
            retained.forEach { values.put(it.toJson()) }
            val committed = context.applicationContext
                .getSharedPreferences(preferencesName, Context.MODE_PRIVATE)
                .edit()
                .putString(undeliveredFiresKey, values.toString())
                .commit()
            check(committed) { "failed to persist undelivered host event ${fire.scheduleId}" }
        }
    }

    /** Returns the consecutive undelivered fire count for one schedule. */
    internal fun consecutiveDeliveryFailures(context: Context, scheduleId: String): Int {
        val applicationContext = context.applicationContext
        synchronized(lock) {
            return readDeliveryFailureCounts(applicationContext)[scheduleId] ?: 0
        }
    }

    /** Records one fire that never reached the runtime and returns the updated count. */
    internal fun recordDeliveryFailure(context: Context, scheduleId: String): Int {
        val applicationContext = context.applicationContext
        synchronized(lock) {
            val counts = readDeliveryFailureCounts(applicationContext).toMutableMap()
            val updated = (counts[scheduleId] ?: 0) + 1
            counts[scheduleId] = updated
            writeDeliveryFailureCounts(applicationContext, counts)
            return updated
        }
    }

    /** Records actual delivery results without treating service or executor acceptance as success. */
    internal fun recordHandoffOutcome(context: Context, scheduleId: String, outcome: HostEventHandoffOutcome) {
        when (outcome) {
            is HostEventHandoffOutcome.Delivered -> recordDeliverySuccess(context, scheduleId)
            is HostEventHandoffOutcome.Undelivered -> {
                recordDeliveryFailure(context, scheduleId)
                val retention = if (outcome.retentionError == null) "failure retained" else "failure NOT retained"
                Log.e(
                    logTag,
                    "Host event delivery failed (scheduleId=${outcome.fire.scheduleId}, " +
                        "stage=${outcome.fire.stage}); $retention; no retry",
                    outcome.cause,
                )
                outcome.retentionError?.let { error ->
                    Log.e(logTag, "Could not persist the undelivered host event ${outcome.fire.scheduleId}", error)
                }
            }
            is HostEventHandoffOutcome.Submitted,
            is HostEventHandoffOutcome.WaitingForStorage,
            -> {}
        }
    }

    /** Clears the consecutive failure count after one fire reached the runtime. */
    internal fun recordDeliverySuccess(context: Context, scheduleId: String) {
        val applicationContext = context.applicationContext
        synchronized(lock) {
            val counts = readDeliveryFailureCounts(applicationContext).toMutableMap()
            if (counts.remove(scheduleId) != null) {
                writeDeliveryFailureCounts(applicationContext, counts)
            }
        }
    }

    /**
     * Returns the extra delay for the next fire after [failures] consecutive undelivered
     * fires. Zero until [deliveryBackoffThreshold] is reached, then doubling per further
     * failure up to [maxDeliveryBackoffMillis].
     */
    internal fun deliveryBackoffMillis(intervalMs: Long, failures: Int): Long {
        if (failures < deliveryBackoffThreshold) {
            return 0L
        }
        var delay = intervalMs
        var remainingDoublings = failures - deliveryBackoffThreshold
        while (remainingDoublings > 0 && delay < maxDeliveryBackoffMillis) {
            delay *= 2L
            remainingDoublings--
        }
        return minOf(delay, maxDeliveryBackoffMillis)
    }

    /** Drops delivery failure counts for schedules Core no longer owns; lock is held. */
    private fun pruneDeliveryFailureCountsLocked(
        context: Context,
        desiredScheduleIds: Set<String>,
    ) {
        val counts = readDeliveryFailureCounts(context)
        val retained = counts.filterKeys { scheduleId -> desiredScheduleIds.contains(scheduleId) }
        if (retained.size != counts.size) {
            writeDeliveryFailureCounts(context, retained)
        }
    }

    /**
     * Reads persisted consecutive delivery failure counts. Advisory backoff state only:
     * unreadable storage fails open to "no backoff" instead of blocking scheduling.
     */
    private fun readDeliveryFailureCounts(context: Context): Map<String, Int> {
        val encoded = context.getSharedPreferences(preferencesName, Context.MODE_PRIVATE)
            .getString(deliveryFailureCountsKey, "{}")
            ?: return emptyMap()
        return try {
            val values = JSONObject(encoded)
            val counts = linkedMapOf<String, Int>()
            for (scheduleId in values.keys()) {
                counts[scheduleId] = values.getInt(scheduleId)
            }
            counts
        } catch (error: JSONException) {
            Log.w(logTag, "Ignoring corrupt delivery failure counts; treating as no backoff", error)
            emptyMap()
        }
    }

    /** Persists consecutive delivery failure counts; storage failures propagate. */
    private fun writeDeliveryFailureCounts(context: Context, counts: Map<String, Int>) {
        val values = JSONObject()
        for ((scheduleId, count) in counts) {
            values.put(scheduleId, count)
        }
        val committed = context.getSharedPreferences(preferencesName, Context.MODE_PRIVATE)
            .edit()
            .putString(deliveryFailureCountsKey, values.toString())
            .commit()
        check(committed) { "failed to persist host event delivery failure counts" }
    }

    /** Registers one wakeup alarm with Android's system AlarmManager. */
    private fun scheduleAlarm(context: Context, schedule: AndroidHostEventSchedule) {
        val alarmManager = context.getSystemService(Context.ALARM_SERVICE) as AlarmManager
        val operation = pendingIntent(context, schedule.scheduleId, schedule.nextFireAtMillis)
        scheduleWakeup(alarmManager, schedule.nextFireAtMillis, operation)
    }

    internal fun scheduleWakeup(
        manager: AlarmManager,
        at: Long,
        operation: PendingIntent,
        exactAllowed: () -> Boolean = {
            Build.VERSION.SDK_INT < Build.VERSION_CODES.S || manager.canScheduleExactAlarms()
        },
    ) {
        try {
            if (exactAllowed()) {
                manager.setExactAndAllowWhileIdle(AlarmManager.RTC_WAKEUP, at, operation)
                return
            }
        } catch (_: SecurityException) {
            // Exact alarm access can be revoked between the check and registration.
        }
        manager.setAndAllowWhileIdle(AlarmManager.RTC_WAKEUP, at, operation)
    }

    /** Cancels one previously registered Android system alarm. */
    private fun cancelAlarm(context: Context, scheduleId: String) {
        val alarmManager = context.getSystemService(Context.ALARM_SERVICE) as AlarmManager
        alarmManager.cancel(pendingIntent(context, scheduleId))
    }

    /** Builds the stable PendingIntent identity for one ToolPkg schedule. */
    private fun pendingIntent(context: Context, scheduleId: String, at: Long? = null): PendingIntent {
        val intent = Intent(context, HostEventScheduleReceiver::class.java)
            .setData(
                Uri.Builder()
                    .scheme(scheduleScheme)
                    .authority(scheduleAuthority)
                    .appendPath(scheduleId)
                    .build(),
            )
            .putExtra("scheduleId", scheduleId)
        if (at != null) intent.putExtra("scheduledAtMillis", at)
        return PendingIntent.getBroadcast(
            context,
            0,
            intent,
            PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE,
        )
    }

    /** Computes the first future interval boundary after one alarm firing. */
    internal fun nextIntervalTime(
        scheduledAtMillis: Long,
        intervalMs: Long,
        nowMillis: Long,
    ): Long {
        if (scheduledAtMillis > nowMillis) {
            return Math.addExact(scheduledAtMillis, intervalMs)
        }
        val elapsed = nowMillis - scheduledAtMillis
        val steps = Math.addExact(elapsed / intervalMs, 1L)
        return Math.addExact(scheduledAtMillis, Math.multiplyExact(steps, intervalMs))
    }
}

class HostEventScheduleReceiver : BroadcastReceiver() {
    companion object {
        private const val LOG_TAG = "HostEventScheduleReceiver"
    }

    /** Consumes one alarm and finishes the broadcast after Android accepts the service intent. */
    override fun onReceive(context: Context, intent: Intent) {
        val pendingResult = goAsync()
        try {
            val scheduleId = intent.getStringExtra("scheduleId")
            if (scheduleId.isNullOrBlank()) {
                Log.w(LOG_TAG, "Host event broadcast without scheduleId; dropping")
                return
            }
            val schedule = try {
                val expectedAt = intent.getLongExtra("scheduledAtMillis", -1L).takeIf { it >= 0L }
                AndroidHostEventScheduler.consumeFire(context, scheduleId, expectedAt)
            } catch (error: Exception) {
                val failure = when (error) {
                    is IllegalArgumentException -> "Invalid host event schedule"
                    is ArithmeticException -> "Host event interval overflow"
                    is JSONException -> "Corrupt host event schedule storage"
                    is IllegalStateException -> "Host event schedule storage failed"
                    else -> "Host event consumption failed"
                }
                Log.e(LOG_TAG, "$failure (scheduleId=$scheduleId)", error)
                return
            }
            if (schedule == null) {
                // The running service may already have delivered this occurrence.
                return
            }
            val retain: (UndeliveredHostEventFire) -> Unit = { fire ->
                AndroidHostEventScheduler.retainUndelivered(context, fire)
            }
            val outcome = HostEventHandoff.begin(
                schedule = schedule,
                firedAtMillis = System.currentTimeMillis(),
                storageReady = { storageConfigured(context) },
                startCore = { fired, atMillis -> OperitCoreService.deliverSchedule(context, fired, atMillis) },
                retain = retain,
            )
            when (outcome) {
                is HostEventHandoffOutcome.Undelivered -> {
                    AndroidHostEventScheduler.recordHandoffOutcome(context, schedule.scheduleId, outcome)
                }
                is HostEventHandoffOutcome.WaitingForStorage -> {
                    AndroidHostEventScheduler.recordDeliveryFailure(context, schedule.scheduleId)
                    Log.i(
                        LOG_TAG,
                        "Host event schedule waiting for Flutter storage roots " +
                            "(scheduleId=$scheduleId); next fire will be delayed",
                    )
                }
                is HostEventHandoffOutcome.Delivered,
                is HostEventHandoffOutcome.Submitted,
                -> {}
            }
        } catch (error: Exception) {
            Log.e(LOG_TAG, "Host event schedule dispatch failed", error)
        } finally {
            pendingResult.finish()
        }
    }

    /** Returns whether the runtime storage roots are installed; a seam for receiver tests. */
    internal fun storageConfigured(context: Context): Boolean {
        return AndroidCoreRuntime.get(context).isStorageConfigured()
    }
}
