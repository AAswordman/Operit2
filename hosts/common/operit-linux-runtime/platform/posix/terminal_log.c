#include <stdio.h>
/// Reports interpreter startup failures through the embedding process's diagnostic stream.
void ort_linux_terminal_log(const char *operation, int error) {
    fprintf(stderr, "OperitLinux: %s error=%d\n", operation, error);
}
