#ifndef OperitFlutterBridge_h
#define OperitFlutterBridge_h

#include <stdbool.h>
#include <stdint.h>
#include <stddef.h>

#ifdef __cplusplus
extern "C" {
#endif

/// Output callbacks retain their owned context until the completion callback releases it.
typedef void (*operit_ios_arm64_terminal_output_callback)(void *context, const uint8_t *bytes, size_t length);
/// Transfers ownership of the encoded result to the completion callback.
typedef void (*operit_ios_arm64_terminal_completion_callback)(void *context, char *result_json);
char *operit_ios_arm64_terminal_call(const char *command, const char *request_json);
void operit_ios_arm64_terminal_free(char *value);
char *operit_ios_arm64_terminal_execute_async(
    const char *command, const char *request_json, void *context,
    operit_ios_arm64_terminal_output_callback on_output,
    operit_ios_arm64_terminal_completion_callback on_complete);
/// Copies both roots before returning. Completion may run on the caller or scheduler thread.
/// Transfers the handle or an error string freed with operit_flutter_bridge_free_string.
void operit_flutter_bridge_create_with_storage_roots_async(
    const char *runtime_root,
    const char *workspace_root,
    void *context,
    void (*complete)(void *context, void *handle, char *error));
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
/// Copies both roots before returning. Completion may run on the caller or scheduler thread.
/// Transfers a JSON string freed with operit_flutter_bridge_free_string.
void operit_flutter_bridge_switch_identity_async(
    void *handle,
    const char *runtime_root,
    const char *workspace_root,
    void *context,
    void (*complete)(void *context, char *response));
void operit_flutter_bridge_destroy(void *handle);
char *operit_flutter_bridge_emit_runtime_event(void *handle, const char *event_json);
void operit_flutter_bridge_free_string(char *value);

#ifdef __cplusplus
}
#endif

#endif
