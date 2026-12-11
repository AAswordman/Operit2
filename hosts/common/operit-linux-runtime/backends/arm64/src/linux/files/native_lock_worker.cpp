#include "linux/files/native_lock_worker.h"
#include <cerrno>
#include <sys/file.h>

namespace operit::arm64::files {
/// Starts the existing POSIX file-lock worker without changing guest scheduling.
int NativeLockWorker::start(void *(*execute)(void *), void *context) {
    return ::pthread_create(&thread_, nullptr, execute, context);
}
/// Enables cancellation only around the native kernel lock operation.
std::pair<int, int> NativeLockWorker::acquire(int descriptor, bool whole_file, int operation, struct flock &range) {
    int previous;
    ::pthread_setcancelstate(PTHREAD_CANCEL_DISABLE, &previous);
    ::pthread_setcanceltype(PTHREAD_CANCEL_ASYNCHRONOUS, &previous);
    ::pthread_setcancelstate(PTHREAD_CANCEL_ENABLE, &previous);
    const int status = whole_file ? ::flock(descriptor, operation) : ::fcntl(descriptor, F_OFD_SETLKW, &range);
    const int error = errno;
    ::pthread_setcancelstate(PTHREAD_CANCEL_DISABLE, &previous);
    return {status, error};
}
/// Retires the POSIX worker before its lock owner changes file descriptors.
void NativeLockWorker::stop() { ::pthread_cancel(thread_); ::pthread_join(thread_, nullptr); }
}
