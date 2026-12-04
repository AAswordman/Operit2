#ifndef OperitFlutterBridge_h
#define OperitFlutterBridge_h

#include <stdbool.h>
#include <stdint.h>
#include <stddef.h>

#ifdef __cplusplus
extern "C" {
#endif

/// Runs desktop console commands before AppKit or Flutter application startup.
int32_t operit_desktop_cli_main(const char *app_root);
void *operit_flutter_bridge_create(void);
typedef void (*operit_macos_arm64_terminal_output_callback)(void *context, const uint8_t *bytes, size_t length);
/// Transfers ownership of the encoded result to the completion callback.
typedef void (*operit_macos_arm64_terminal_completion_callback)(void *context, char *result_json);
char *operit_macos_arm64_terminal_call(const char *command, const char *request_json);
void operit_macos_arm64_terminal_free(char *value);
char *operit_macos_arm64_terminal_execute_async(
    const char *command, const char *request_json, void *context,
    operit_macos_arm64_terminal_output_callback on_output,
    operit_macos_arm64_terminal_completion_callback on_complete);
void *operit_flutter_bridge_create_with_storage_roots(
    const char *runtime_root,
    const char *workspace_root);
char *operit_flutter_bridge_create_error(void);
/// Executes independent data maintenance without constructing Core.
char *operit_flutter_bridge_data_rescue(const char *default_runtime_root, const char *request);
/// Reads the client bootstrap record before the native Runtime is created.
char *operit_flutter_bridge_runtime_bootstrap_read(const char *default_runtime_root);
/// Writes the client bootstrap record before the native Runtime is created.
char *operit_flutter_bridge_runtime_bootstrap_write(
    const char *default_runtime_root,
    const char *content);
/// Creates a retained direct Dart FFI connection.
char *operit_flutter_bridge_ffi_connect(void *handle);
char *operit_flutter_bridge_switch_identity(void *handle, const char *runtime_root, const char *workspace_root);
/// Asks the attached identity gateway to shut down (explicit full stop).
char *operit_flutter_bridge_gateway_stop(void *handle);
void operit_flutter_bridge_destroy(void *handle);
char *operit_flutter_bridge_emit_runtime_event(void *handle, const char *event_json);
void operit_flutter_bridge_free_string(char *value);

#ifdef __cplusplus
}
#endif

#endif
