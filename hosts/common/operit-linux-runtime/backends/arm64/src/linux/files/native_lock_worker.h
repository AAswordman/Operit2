#pragma once
#include "base/fd.h"
#include <fcntl.h>
#include <pthread.h>
#include <utility>

namespace operit::arm64::files {
class NativeLockWorker {
    pthread_t thread_{};
    FD cancel_reader_, cancel_writer_;
public:
    /// Starts the platform-specific, cancellable file-lock worker.
    int start(void *(*execute)(void *), void *context);
    /// Acquires the requested native lock or returns an explicit host errno.
    std::pair<int, int> acquire(int descriptor, bool whole_file, int operation, struct flock &range);
    /// Cancels and retires only this worker before its descriptors are released.
    void stop();
};
}
