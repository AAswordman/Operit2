#include <hilog/log.h>
/// Reports interpreter startup failures through the owning platform's native log.
void ort_linux_terminal_log(const char *operation, int error) {
    OH_LOG_Print(LOG_APP, LOG_ERROR, 0, "OperitLinux", "%{public}s error=%{public}d", operation, error);
}
