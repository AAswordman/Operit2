#include <operit/linux_terminal.h>
#include <operit/arm64_runtime.h>
#include <algorithm>
#include <atomic>
#include <cerrno>
#include <fcntl.h>
#include <memory>
#include <poll.h>
#include <string>
#include <sys/socket.h>
#include <sys/stat.h>
#include <thread>
#include <unistd.h>
#include <vector>

static std::atomic<ort_peer_reader> peer_reader{nullptr};
/// Registers the process's Core filesystem adapter without sharing a mount between VMs.
extern "C" __attribute__((visibility("default"))) void ort_linux_terminal_peer_reader(ort_peer_reader reader) {
    peer_reader.store(reader);
}

struct ort_linux_terminal {
    std::atomic<unsigned> references{2}, cols, rows;
    std::atomic<int> status{0}, code{0}, signal{0};
    int io = -1, wake[2]{-1, -1};
    std::string root, cwd;
    std::vector<std::string> hosts, guests;
    std::vector<std::string> arguments, environment;
    /// Releases descriptors after both public ownership and engine execution end.
    ~ort_linux_terminal() { close(io); close(wake[0]); close(wake[1]); }
};

/// Queues control work without entering the VM from a caller's thread.
static void wake(ort_linux_terminal *terminal) {
    char byte = 1;
    while (write(terminal->wake[1], &byte, 1) < 0 && errno == EINTR) {}
}
/// Retains VM resources through asynchronous shutdown.
static void unref(ort_linux_terminal *terminal) {
    if (terminal->references.fetch_sub(1) == 1) delete terminal;
}
/// Copies string storage into a stable NULL-terminated vector for the existing C API.
static std::vector<const char *> pointers(const std::vector<std::string> &strings) {
    std::vector<const char *> result;
    for (const auto &string : strings) result.push_back(string.c_str());
    result.push_back(nullptr); return result;
}
/// Creates guest mount parents through directory descriptors without following host symlinks.
static void mount_parents(const std::string &root, const std::string &target) {
    int descriptor = open(root.c_str(), O_RDONLY | O_DIRECTORY | O_CLOEXEC);
    if (descriptor < 0) throw errno;
    size_t position = 1;
    for (;;) {
        size_t slash = target.find('/', position);
        if (slash == std::string::npos) break;
        auto component = target.substr(position, slash - position);
        if (component.empty() || component == "." || component == "..") { close(descriptor); throw EINVAL; }
        if (mkdirat(descriptor, component.c_str(), 0755) && errno != EEXIST) { int error = errno; close(descriptor); throw error; }
        int child = openat(descriptor, component.c_str(), O_RDONLY | O_DIRECTORY | O_NOFOLLOW | O_CLOEXEC);
        close(descriptor);
        if (child < 0) throw errno;
        descriptor = child; position = slash + 1;
    }
    close(descriptor);
}
/// Owns all VM calls, guest waits and backpressure on an interpreter worker.
static void run(ort_linux_terminal *terminal) {
    int failure = -EIO;
    try {
        ort_arm64_config config{};
        config.root_directory = terminal->root.c_str();
        config.resident_memory_limit = 512ull * 1024 * 1024;
        std::unique_ptr<ort_arm64_vm, decltype(&ort_arm64_destroy)> vm(ort_arm64_create(&config), ort_arm64_destroy);
        if (!vm) throw EIO;
        for (size_t index = 0; index < terminal->hosts.size(); ++index) {
            mount_parents(terminal->root, terminal->guests[index]);
            if (ort_arm64_bind(vm.get(), terminal->hosts[index].c_str(), terminal->guests[index].c_str(), 0)) throw EIO;
        }
        if (terminal->cwd.rfind("/mnt/operit/", 0) == 0 && ort_arm64_mount_peer(vm.get(), terminal->cwd.c_str(), peer_reader.load())) throw EIO;
        auto argv = pointers(terminal->arguments), env = pointers(terminal->environment);
        if (ort_arm64_load(vm.get(), argv[0], argv.data(), env.data()) ||
            ort_arm64_terminal_open(vm.get(), terminal->cols.load(), terminal->rows.load())) throw ENOEXEC;
        std::vector<char> pending;
        for (;;) {
            char bytes[65536];
            while (read(terminal->wake[0], bytes, sizeof(bytes)) > 0) {}
            int signal = terminal->signal.exchange(0);
            if (signal == 9) {
                ort_arm64_terminal_close(vm.get());
                terminal->code.store(137); terminal->status.store(1); failure = 0; break;
            }
            if (signal && ort_arm64_terminal_signal(vm.get(), signal)) throw EIO;
            if (ort_arm64_terminal_resize(vm.get(), terminal->cols.load(), terminal->rows.load())) throw EIO;
            ssize_t count;
            while ((count = recv(terminal->io, bytes, sizeof(bytes), MSG_DONTWAIT)) > 0)
                pending.insert(pending.end(), bytes, bytes + count);
            if (count == 0) { ort_arm64_terminal_signal(vm.get(), 9); }
            if (!pending.empty()) {
                int64_t accepted = ort_arm64_terminal_write(vm.get(), pending.data(), pending.size());
                if (accepted > 0) pending.erase(pending.begin(), pending.begin() + accepted);
                else if (accepted != -11) throw EIO;
            }
            auto result = ort_arm64_run(vm.get(), 1048576);
            while ((count = ort_arm64_terminal_read(vm.get(), bytes, sizeof(bytes))) > 0) {
                size_t offset = 0;
                while (offset < static_cast<size_t>(count)) {
                    ssize_t sent = send(terminal->io, bytes + offset, count - offset, MSG_NOSIGNAL);
                    if (sent < 0 && errno == EINTR) continue;
                    if (sent <= 0) throw EPIPE;
                    offset += sent;
                }
            }
            if (result.status == ORT_ARM64_EXITED) {
                terminal->code.store(result.exit_code); terminal->status.store(1); failure = 0; break;
            }
            if (result.status == ORT_ARM64_FAULT || result.status == ORT_ARM64_UNSUPPORTED) throw ENOEXEC;
            if (result.status != ORT_ARM64_WAITING) continue;
            int64_t timeout = -1;
            std::vector<ort_arm64_wait_source> sources(ort_arm64_wait_sources(vm.get(), nullptr, 0, &timeout, !pending.empty()));
            ort_arm64_wait_sources(vm.get(), sources.data(), sources.size(), &timeout, !pending.empty());
            std::vector<pollfd> descriptors{{terminal->wake[0], POLLIN, 0}, {terminal->io, POLLIN, 0}};
            for (const auto &source : sources)
                descriptors.push_back({source.fd, static_cast<short>((source.events & ORT_ARM64_WAIT_READ ? POLLIN : 0) |
                    (source.events & ORT_ARM64_WAIT_WRITE ? POLLOUT : 0)), 0});
            int millis = timeout < 0 ? -1 : static_cast<int>(std::min<int64_t>((timeout + 999999) / 1000000, INT32_MAX));
            if (poll(descriptors.data(), descriptors.size(), millis) < 0 && errno != EINTR) throw errno;
        }
        ort_arm64_terminal_close(vm.get());
    } catch (int error) { failure = -error; }
      catch (...) { failure = -EIO; }
    if (failure) terminal->status.store(failure);
    shutdown(terminal->io, SHUT_RDWR); unref(terminal);
}

/// Starts the existing ARM64 runtime without host exec, fork or privileged PTYs.
extern "C" ort_linux_terminal *ort_linux_terminal_start(const char *root, const char *const *host, const char *const *guest,
    const char *cwd, const char *const *argv, const char *const *envp, uint32_t cols, uint32_t rows, int *descriptor) {
    if (!root || !host || !guest || !cwd || !argv || !argv[0] || !envp || !cols || !rows || !descriptor) { errno = EINVAL; return nullptr; }
    auto terminal = std::make_unique<ort_linux_terminal>();
    int sockets[2];
    if (socketpair(AF_UNIX, SOCK_STREAM | SOCK_CLOEXEC, 0, sockets)) return nullptr;
    terminal->io = sockets[1];
    if (pipe2(terminal->wake, O_NONBLOCK | O_CLOEXEC)) { close(sockets[0]); return nullptr; }
    try {
        terminal->root = root; terminal->cwd = cwd;
        for (size_t i = 0; host[i]; ++i) {
            if (!guest[i]) throw EINVAL;
            terminal->hosts.emplace_back(host[i]); terminal->guests.emplace_back(guest[i]);
        }
        if (guest[terminal->hosts.size()]) throw EINVAL;
        terminal->arguments = {"/bin/sh", "-c", "cd \"$1\" || exit; shift; exec \"$@\"", "operit-cwd", cwd};
        for (size_t i = 0; argv[i]; ++i) terminal->arguments.emplace_back(argv[i]);
        for (size_t i = 0; envp[i]; ++i) terminal->environment.emplace_back(envp[i]);
        terminal->cols.store(cols); terminal->rows.store(rows);
        if (fcntl(sockets[0], F_SETFL, O_NONBLOCK)) throw errno;
        std::thread(run, terminal.get()).detach(); *descriptor = sockets[0]; return terminal.release();
    } catch (...) { close(sockets[0]); errno = EIO; return nullptr; }
}
/// Enqueues a geometry update on the VM's owning worker.
extern "C" int ort_linux_terminal_resize(ort_linux_terminal *terminal, uint32_t cols, uint32_t rows) {
    if (!cols || !rows || cols > UINT16_MAX || rows > UINT16_MAX) return -EINVAL;
    terminal->cols.store(cols); terminal->rows.store(rows); wake(terminal); return 0;
}
/// Observes the VM exit receipt without waiting for execution.
extern "C" int ort_linux_terminal_status(ort_linux_terminal *terminal, int *code) {
    int status = terminal->status.load(); *code = terminal->code.load(); return status;
}
/// Publishes a signal for processing at the next VM boundary.
extern "C" int ort_linux_terminal_signal(ort_linux_terminal *terminal, int signal) {
    if (signal < 1 || signal > 64) return -EINVAL;
    terminal->signal.store(signal); wake(terminal); return 0;
}
/// Requests asynchronous termination while the VM retains its independent reference.
extern "C" void ort_linux_terminal_release(ort_linux_terminal *terminal) {
    ort_linux_terminal_signal(terminal, 9); shutdown(terminal->io, SHUT_RDWR); unref(terminal);
}
