#include "linux/files/native_lock_worker.h"
#include "linux/timers/ready_pipe.h"
#include <cerrno>
#include <poll.h>
#include <sys/file.h>
#include <unistd.h>

namespace operit::arm64::files {
/// Uses a private cancellation descriptor because OHOS does not expose pthread cancellation.
int NativeLockWorker::start(void *(*execute)(void *), void *context) {
    auto cancelled = timers::ready_pipe();
    cancel_reader_ = std::move(cancelled.first); cancel_writer_ = std::move(cancelled.second);
    return ::pthread_create(&thread_, nullptr, execute, context);
}
/// Retries only a contended native file lock, with cancellation registered throughout the wait.
std::pair<int, int> NativeLockWorker::acquire(int descriptor, bool whole_file, int operation, struct flock &range) {
    for (;;) {
        pollfd cancelled{cancel_reader_.get(), POLLIN, 0};
        if (::poll(&cancelled, 1, 0) > 0) return {-1, EINTR};
        const int status = whole_file ? ::flock(descriptor, operation | LOCK_NB) : ::fcntl(descriptor, F_OFD_SETLK, &range);
        const int error = errno;
        if (!status || (error != EWOULDBLOCK && error != EAGAIN && error != EACCES)) return {status, error};
        const int ready = ::poll(&cancelled, 1, 10);
        if (ready > 0) return {-1, EINTR};
        if (ready < 0 && errno != EINTR) return {-1, errno};
    }
}
/// Wakes cancellation immediately and retires the file-only worker before releasing its owner.
void NativeLockWorker::stop() {
    const char cancelled = 1;
    while (::write(cancel_writer_.get(), &cancelled, 1) < 0 && errno == EINTR) {}
    ::pthread_join(thread_, nullptr);
}
}
