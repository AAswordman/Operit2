package app.operit.core.tools.system

import android.system.ErrnoException
import android.system.Os
import android.system.OsConstants
import android.system.StructPollfd
import java.io.ByteArrayOutputStream
import java.io.FileDescriptor
import java.io.FileInputStream
import java.io.InputStream
import java.lang.reflect.Field
import java.util.concurrent.ExecutionException
import java.util.concurrent.FutureTask
import java.util.concurrent.TimeUnit
import java.util.concurrent.TimeoutException
import java.util.concurrent.atomic.AtomicBoolean

/** One monotonic budget shared by transport selection, identity checks and execution. */
internal class AndroidCommandDeadline(timeoutMillis: Long) {
    private val startNanos = System.nanoTime()
    private val budgetNanos = TimeUnit.MILLISECONDS.toNanos(timeoutMillis)

    init { require(timeoutMillis > 0) { "command timeout must be positive" } }

    /** Returns the remaining shared process deadline. */
    fun remainingMillis(): Long {
        val remaining = budgetNanos - (System.nanoTime() - startNanos)
        if (remaining <= 0) throw TimeoutException("privileged command timed out")
        return TimeUnit.NANOSECONDS.toMillis(remaining).coerceAtLeast(1)
    }
}

/** Drains both pipes concurrently, bounds all waits, and reaps failed processes. */
internal object AndroidCommandProcessRunner {
    /** Starts a process and collects its output within one deadline. */
    fun execute(arguments: List<String>, timeoutMillis: Long): AndroidPrivilegedCommandResult {
        val deadline = AndroidCommandDeadline(timeoutMillis)
        val process = ProcessBuilder(arguments).start()
        try {
            // These are noninteractive commands. Leaving stdin open can deadlock su/wrappers.
            process.outputStream.close()
            return collect(
                process.inputStream, process.errorStream, { process.waitFor() },
                { process.destroyForcibly() }, deadline.remainingMillis(),
            )
        } catch (error: Exception) {
            process.destroyForcibly()
            throw error
        }
    }

    /**
     * Collects pipes and process exit on plain daemon threads, never on Host Service workers.
     * A descendant can inherit pipe write ends and outlive destroy(), keeping native read()
     * blocked past interrupt() and close(); those threads must never hold Service pool slots.
     */
    fun collect(
        stdout: InputStream,
        stderr: InputStream,
        awaitExit: () -> Int,
        destroy: () -> Unit,
        timeoutMillis: Long,
    ): AndroidPrivilegedCommandResult {
        val deadline = AndroidCommandDeadline(timeoutMillis)
        val cancelled = AtomicBoolean(false)
        val output = FutureTask<ByteArray> { drainPipe(stdout, cancelled) }
        val errors = FutureTask<ByteArray> { drainPipe(stderr, cancelled) }
        val exit = FutureTask<Int> { awaitExit() }
        try {
            listOf(output, errors, exit).forEachIndexed { index, task ->
                Thread(task, listOf("priv-cmd-stdout", "priv-cmd-stderr", "priv-cmd-exit")[index])
                    .apply { isDaemon = true; start() }
            }
            val code = exit.get(deadline.remainingMillis(), TimeUnit.MILLISECONDS)
            return AndroidPrivilegedCommandResult(
                output.get(deadline.remainingMillis(), TimeUnit.MILLISECONDS),
                errors.get(deadline.remainingMillis(), TimeUnit.MILLISECONDS), code,
            )
        } catch (error: Exception) {
            runCatching { destroy() }
            if (error is InterruptedException) Thread.currentThread().interrupt()
            if (error is TimeoutException) {
                throw TimeoutException("privileged command timed out after $timeoutMillis ms")
            }
            if (error is ExecutionException) throw (error.cause ?: error)
            throw error
        } finally {
            cancelled.set(true)
            // AutoCloseInputStream.close() can itself block behind a reader inside FileInputStream;
            // close asynchronously and stop poll()-based readers via the cancellation flag above.
            Thread({
                runCatching { stdout.close() }
                runCatching { stderr.close() }
            }, "priv-cmd-pipe-close").apply { isDaemon = true; start() }
            output.cancel(true)
            errors.cancel(true)
            exit.cancel(true)
        }
    }

    /**
     * Reads a pipe via poll() + immediate pipe read() on its raw fd when the stream exposes a
     * FileInputStream descriptor (true for both FileInputStream and ParcelFileDescriptor streams).
     * Falls back to regular stream reads when the descriptor cannot be resolved.
     */
    private fun drainPipe(stream: InputStream, cancelled: AtomicBoolean): ByteArray {
        val descriptor = rawDescriptor(stream)
        if (descriptor != null) {
            return drainDescriptor(descriptor, cancelled)
        }
        return stream.use { source ->
            source.readBytes()
        }
    }

    private fun drainDescriptor(descriptor: FileDescriptor, cancelled: AtomicBoolean): ByteArray {
        val output = ByteArrayOutputStream()
        val buffer = ByteArray(16 * 1024)
        val pollfd = StructPollfd().apply {
            fd = descriptor
            events = OsConstants.POLLIN.toShort()
        }
        while (!cancelled.get() && !Thread.currentThread().isInterrupted) {
            val ready = try {
                Os.poll(arrayOf(pollfd), 200)
            } catch (error: ErrnoException) {
                if (error.errno == OsConstants.EINTR) continue
                throw error
            }
            if (ready == 0) continue
            val revents = pollfd.revents.toInt()
            if (revents and OsConstants.POLLNVAL != 0) break
            if (revents and (OsConstants.POLLIN or OsConstants.POLLHUP or OsConstants.POLLERR) == 0) continue
            // After POLLIN or POLLHUP on a pipe, read() returns immediately with buffered data
            // or 0 at EOF, so we do not mutate O_NONBLOCK on the shared open file description.
            val count = try {
                Os.read(descriptor, buffer, 0, buffer.size)
            } catch (error: ErrnoException) {
                when (error.errno) {
                    OsConstants.EINTR -> continue
                    OsConstants.EAGAIN -> continue
                    else -> throw error
                }
            }
            if (count <= 0) break
            output.write(buffer, 0, count)
        }
        return output.toByteArray()
    }

    private fun rawDescriptor(stream: InputStream): FileDescriptor? {
        if (stream is FileInputStream) return runCatching { stream.fd }.getOrNull()
        return try {
            // ProcessBuilder wraps java.lang.Process$PipeInputStream (a FileInputStream) in a
            // BufferedInputStream; locate the underlying stream without depending on its class name.
            var current: InputStream = stream
            val visited = mutableSetOf<InputStream>()
            while (visited.add(current)) {
                if (current is FileInputStream) return runCatching { current.fd }.getOrNull()
                val field: Field = current.javaClass.declaredFields.firstOrNull {
                    InputStream::class.java.isAssignableFrom(it.type)
                } ?: return null
                field.isAccessible = true
                current = field.get(current) as? InputStream ?: return null
            }
            null
        } catch (_: Throwable) {
            null
        }
    }
}
