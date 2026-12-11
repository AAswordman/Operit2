#pragma once
#include <stddef.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

typedef struct ort_linux_terminal ort_linux_terminal;

/* Engine calls execute on private workers. The returned full-duplex descriptor
 * is nonblocking and belongs to the caller; releasing the handle never waits.
 * Roots are architecture-specific; mounted host files remain inside app grants.
 * Both mount vectors are NULL terminated and must have equal lengths. */
ort_linux_terminal *ort_linux_terminal_start(const char *root, const char *const *host_directories,
    const char *const *guest_directories, const char *working_directory, const char *const *argv,
    const char *const *envp, uint32_t cols, uint32_t rows, int *descriptor);
/* Publishes geometry for the engine worker without waiting for guest execution. */
int ort_linux_terminal_resize(ort_linux_terminal *terminal, uint32_t cols, uint32_t rows);
/* Returns 1 with an exit code, 0 while running, or negative errno on failure. */
int ort_linux_terminal_status(ort_linux_terminal *terminal, int *exit_code);
/* Queues an explicit Linux signal for the engine's owning worker. */
int ort_linux_terminal_signal(ort_linux_terminal *terminal, int signal);
/* Requests asynchronous shutdown and releases caller ownership. */
void ort_linux_terminal_release(ort_linux_terminal *terminal);

#ifdef __cplusplus
}
#endif
