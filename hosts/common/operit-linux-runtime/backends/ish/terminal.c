#include <errno.h>
#include <fcntl.h>
#include <poll.h>
#include <stdatomic.h>
#include <stdbool.h>
#include <stdio.h>
#include <string.h>
#include <sys/socket.h>
#include <unistd.h>
#include <operit/linux_terminal.h>
#include "fs/devices.h"
#include "fs/fd.h"
#include "fs/path.h"
#include "fs/real.h"
#include "kernel/calls.h"
#include "kernel/init.h"
#include "kernel/task.h"

struct ort_linux_terminal {
    atomic_uint references;
    atomic_int status, code, signal;
    atomic_uint cols, rows;
    int io, wake[2];
    struct tty *tty;
    pid_t_ pid;
    char *root, *host, *guest, *cwd, *argv, *env;
    size_t argc, mounts;
    struct ort_linux_terminal *next;
};
static lock_t engine_lock = LOCK_INITIALIZER;
static lock_t sessions_lock = LOCK_INITIALIZER;
static char *engine_root;
static struct task *engine_init;
static struct ort_linux_terminal *sessions;
extern void ort_linux_terminal_log(const char *, int);

/// Reaps adopted guest children so repeated terminal use cannot exhaust the PID table.
static void *reap(void *context) {
    current = context;
    current->thread = pthread_self();
    for (;;) {
        lock(&engine_lock);
        while ((int_t)sys_wait4(-1, 0, 1, 0) > 0) {}
        unlock(&engine_lock);
        lock(&pids_lock);
        bool zombie = false;
        struct task *child;
        list_for_each_entry(&current->children, child, siblings)
            if (child->zombie) { zombie = true; break; }
        if (!zombie) wait_for_ignore_signals(&current->group->child_exit, &pids_lock, NULL);
        unlock(&pids_lock);
    }
}

/// Copies a NULL-terminated argument vector into iSH's packed string format.
static char *pack(const char *const *strings, size_t *count) {
    size_t size = 1;
    *count = 0;
    for (; strings[*count]; ++*count) size += strlen(strings[*count]) + 1;
    char *result = calloc(1, size), *cursor = result;
    if (!result) return NULL;
    for (size_t i = 0; i < *count; ++i) {
        size_t length = strlen(strings[i]) + 1;
        memcpy(cursor, strings[i], length); cursor += length;
    }
    return result;
}

/// Wakes the engine-owned I/O worker without waiting for it.
static void wake(struct ort_linux_terminal *terminal) {
    char byte = 1;
    ssize_t result;
    do { result = write(terminal->wake[1], &byte, 1); } while (result < 0 && errno == EINTR);
}

/// Releases storage only after the public owner and engine worker have retired.
static void unref(struct ort_linux_terminal *terminal) {
    if (atomic_fetch_sub(&terminal->references, 1) != 1) return;
    close(terminal->io); close(terminal->wake[0]); close(terminal->wake[1]);
    free(terminal->root); free(terminal->host); free(terminal->guest);
    free(terminal->cwd); free(terminal->argv); free(terminal->env); free(terminal);
}

/// Delivers guest output with socket backpressure confined to the interpreter worker.
static int output(struct tty *tty, const void *bytes, size_t length, bool blocking) {
    (void)blocking;
    struct ort_linux_terminal *terminal = tty->data;
    size_t done = 0;
    while (done < length) {
        ssize_t count = send(terminal->io, (const char *)bytes + done, length - done, MSG_NOSIGNAL);
        if (count < 0 && errno == EINTR) continue;
        if (count <= 0) return done ? (int)done : -_EIO;
        done += count;
    }
    return (int)done;
}
/// Keeps callback storage alive until every guest descriptor has released its TTY.
static void terminal_cleanup(struct tty *tty) { unref(tty->data); }
static const struct tty_driver_ops driver_ops = {.write = output, .cleanup = terminal_cleanup};
static struct tty_driver session_driver = {.ops = &driver_ops};

/// Delivers signals only to guest tasks owned by this emulated login session.
static void signal_session(struct ort_linux_terminal *terminal, int signal) {
    lock(&pids_lock);
    for (int id = 2; id < MAX_PID; ++id) {
        struct task *task = pid_get_task(id);
        if (task && task->group->sid == terminal->pid) deliver_signal(task, signal, SIGINFO_NIL);
    }
    unlock(&pids_lock);
}

/// Retires a fully constructed task whose guest executable could not be loaded.
static void *failed_task(void *context) {
    current = context; current->thread = pthread_self(); do_exit_group(127 << 8);
}

/// Publishes the exact shell group status before iSH releases its task resources.
static void exited(struct task *task, int code) {
    lock(&sessions_lock);
    for (struct ort_linux_terminal *terminal = sessions; terminal; terminal = terminal->next) {
        if (terminal->pid != task->tgid) continue;
        if (code) ort_linux_terminal_log("guest-session-exit", code);
        atomic_store(&terminal->code, (code & 0x7f) ? 128 + (code & 0x7f) : (code >> 8) & 255);
        atomic_store(&terminal->status, 1);
        wake(terminal);
        break;
    }
    unlock(&sessions_lock);
}

/// Initializes one iSH kernel per app process and enforces its immutable root identity.
static int initialize(struct ort_linux_terminal *terminal) {
    if (engine_root) return strcmp(engine_root, terminal->root) ? -_EBUSY : 0;
    const char *source = terminal->host;
    for (size_t i = 0; i < terminal->mounts; ++i, source += strlen(source) + 1) {
        int descriptor = open(source, O_RDONLY | O_DIRECTORY | O_CLOEXEC);
        if (descriptor < 0) { ort_linux_terminal_log(source, -errno); return errno_map(); }
        close(descriptor);
    }
    int error = mount_root(&fakefs, terminal->root);
    if (error < 0) return error;
    error = become_first_process();
    if (error < 0) return error;
    current->thread = pthread_self();
    engine_init = current;
    create_some_device_nodes();
    lock(&mounts_lock);
    error = do_mount(&procfs, "", "/proc", "", 0);
    if (error == 0) error = do_mount(&devptsfs, "", "/dev/pts", "", 0);
    source = terminal->host;
    const char *target = terminal->guest;
    for (size_t i = 0; error == 0 && i < terminal->mounts; ++i) {
        error = do_mount(&realfs, source, target, "", 0);
        source += strlen(source) + 1; target += strlen(target) + 1;
    }
    unlock(&mounts_lock);
    if (error < 0) return error;
    const char *resolver = terminal->env;
    while (*resolver && strncmp(resolver, "OPERIT_LINUX_RESOLVER=", 22)) resolver += strlen(resolver) + 1;
    if (*resolver) {
        error = generic_unlinkat(AT_PWD, "/etc/resolv.conf");
        if (error < 0 && error != -_ENOENT) return error;
        error = generic_symlinkat(resolver + 22, AT_PWD, "/etc/resolv.conf");
        if (error < 0) return error;
    }
    engine_root = strdup(terminal->root);
    exit_hook = exited;
    pthread_t reaper;
    int started = pthread_create(&reaper, NULL, reap, engine_init);
    if (started) return -_EAGAIN;
    pthread_detach(reaper);
    return engine_root ? 0 : -_ENOMEM;
}

/// Creates the guest shell with a software controlling terminal and no host process spawn.
static int launch(struct ort_linux_terminal *terminal) {
    lock(&engine_lock);
    int error = initialize(terminal);
    if (error == 0) error = become_new_init_child();
    unlock(&engine_lock);
    if (error < 0) return error;
    terminal->pid = current->pid;
    lock(&engine_lock);
    terminal->tty = pty_open_fake(&session_driver);
    unlock(&engine_lock);
    if (IS_ERR(terminal->tty)) { error = PTR_ERR(terminal->tty); terminal->tty = NULL; return error; }
    terminal->tty->data = terminal;
    atomic_fetch_add(&terminal->references, 1);
    struct winsize_ size = {.col = atomic_load(&terminal->cols), .row = atomic_load(&terminal->rows)};
    lock(&terminal->tty->lock); tty_set_winsize(terminal->tty, size); unlock(&terminal->tty->lock);
    char path[64]; snprintf(path, sizeof(path), "/dev/pts/%d", terminal->tty->num);
    error = create_stdio(path, TTY_PSEUDO_SLAVE_MAJOR, terminal->tty->num);
    struct fd *directory = generic_open(terminal->cwd, O_RDONLY_ | O_DIRECTORY_, 0);
    if (IS_ERR(directory)) return PTR_ERR(directory);
    fs_chdir(current->fs, directory);
    if (error == 0) error = do_execve(terminal->argv, terminal->argc, terminal->argv, terminal->env);
    if (error < 0) return error;
    lock(&sessions_lock); terminal->next = sessions; sessions = terminal; unlock(&sessions_lock);
    task_start(current);
    current = NULL;
    return 0;
}

/// Runs input, resize, signals and exit cleanup inside the interpreter's worker boundary.
static void *run(void *context) {
    struct ort_linux_terminal *terminal = context;
    int error = launch(terminal);
    if (error < 0) {
        ort_linux_terminal_log("guest-start", error);
        atomic_store(&terminal->status, error);
        if (current && current != engine_init) {
            lock(&engine_lock);
            pthread_t worker;
            int started = pthread_create(&worker, NULL, failed_task, current);
            if (!started) pthread_detach(worker);
            unlock(&engine_lock);
        }
        current = NULL;
    }
    char input[4096];
    size_t offset = 0, length = 0;
    while (atomic_load(&terminal->status) == 0) {
        struct pollfd descriptors[2] = {{terminal->io, POLLIN, 0}, {terminal->wake[0], POLLIN, 0}};
        if (length) descriptors[0].events = 0;
        if (poll(descriptors, 2, length ? 10 : -1) < 0) { if (errno == EINTR) continue; error = -errno; break; }
        if (descriptors[1].revents) {
            char bytes[128]; while (read(terminal->wake[0], bytes, sizeof(bytes)) > 0) {}
            int signal = atomic_exchange(&terminal->signal, 0);
            if (signal) signal_session(terminal, signal);
            struct winsize_ size = {.col = atomic_load(&terminal->cols), .row = atomic_load(&terminal->rows)};
            lock(&terminal->tty->lock); tty_set_winsize(terminal->tty, size); unlock(&terminal->tty->lock);
        }
        if (!length && descriptors[0].revents) {
            ssize_t count = recv(terminal->io, input, sizeof(input), MSG_DONTWAIT);
            if (count > 0) { offset = 0; length = count; }
            else if (count == 0 || (errno != EAGAIN && errno != EINTR)) {
                atomic_store(&terminal->signal, SIGKILL_); wake(terminal);
            }
        }
        if (length) {
            ssize_t accepted = tty_input(terminal->tty, input + offset, length, false);
            if (accepted > 0) { offset += accepted; length -= accepted; }
            else if (accepted != -_EAGAIN && accepted != -_EINTR) { error = accepted; break; }
        }
    }
    if (terminal->pid) signal_session(terminal, SIGKILL_);
    lock(&sessions_lock);
    struct ort_linux_terminal **link = &sessions;
    while (*link && *link != terminal) link = &(*link)->next;
    if (*link) *link = terminal->next;
    unlock(&sessions_lock);
    if (terminal->tty) { lock(&ttys_lock); tty_release(terminal->tty); unlock(&ttys_lock); }
    shutdown(terminal->io, SHUT_RDWR);
    if (error < 0) atomic_store(&terminal->status, error);
    unref(terminal);
    return NULL;
}

/// Starts an asynchronous embedded Linux session with an owned nonblocking socket.
ort_linux_terminal *ort_linux_terminal_start(const char *root, const char *const *host, const char *const *guest,
    const char *cwd, const char *const *argv, const char *const *envp, uint32_t cols, uint32_t rows, int *descriptor) {
    if (!root || !host || !guest || !cwd || !argv || !argv[0] || !envp || !cols || !rows || !descriptor) { errno = EINVAL; return NULL; }
    struct ort_linux_terminal *terminal = calloc(1, sizeof(*terminal));
    if (!terminal) return NULL;
    int sockets[2];
    if (socketpair(AF_UNIX, SOCK_STREAM | SOCK_CLOEXEC, 0, sockets)) { free(terminal); return NULL; }
    if (pipe2(terminal->wake, O_NONBLOCK | O_CLOEXEC)) { close(sockets[0]); close(sockets[1]); free(terminal); return NULL; }
    terminal->io = sockets[1]; atomic_init(&terminal->references, 2);
    terminal->root = strdup(root); terminal->cwd = strdup(cwd);
    size_t targets;
    terminal->host = pack(host, &terminal->mounts); terminal->guest = pack(guest, &targets);
    if (targets != terminal->mounts) { atomic_store(&terminal->references, 1); unref(terminal); close(sockets[0]); errno = EINVAL; return NULL; }
    size_t count;
    terminal->argv = pack(argv, &terminal->argc); terminal->env = pack(envp, &count);
    atomic_store(&terminal->cols, cols); atomic_store(&terminal->rows, rows);
    if (!terminal->root || !terminal->host || !terminal->guest || !terminal->cwd || !terminal->argv || !terminal->env) {
        atomic_store(&terminal->references, 1); unref(terminal); close(sockets[0]); errno = ENOMEM; return NULL;
    }
    fcntl(sockets[0], F_SETFL, O_NONBLOCK);
    pthread_t worker;
    int error = pthread_create(&worker, NULL, run, terminal);
    if (error) { atomic_store(&terminal->references, 1); unref(terminal); close(sockets[0]); errno = error; return NULL; }
    pthread_detach(worker); *descriptor = sockets[0]; return terminal;
}

/// Queues a geometry change without synchronously entering the guest kernel.
int ort_linux_terminal_resize(ort_linux_terminal *terminal, uint32_t cols, uint32_t rows) {
    if (!cols || !rows || cols > UINT16_MAX || rows > UINT16_MAX) return -EINVAL;
    atomic_store(&terminal->cols, cols); atomic_store(&terminal->rows, rows); wake(terminal); return 0;
}
/// Reads a release-published exit receipt without waiting for guest execution.
int ort_linux_terminal_status(ort_linux_terminal *terminal, int *code) {
    int status = atomic_load(&terminal->status); *code = atomic_load(&terminal->code); return status;
}
/// Queues an explicit Linux signal for the guest session's processes.
int ort_linux_terminal_signal(ort_linux_terminal *terminal, int signal) {
    if (signal < 1 || signal > 64) return -EINVAL;
    atomic_store(&terminal->signal, signal); wake(terminal); return 0;
}
/// Requests guest teardown while the worker retains all native resources it still needs.
void ort_linux_terminal_release(ort_linux_terminal *terminal) {
    ort_linux_terminal_signal(terminal, SIGKILL_); shutdown(terminal->io, SHUT_RDWR); unref(terminal);
}
