#include <dlfcn.h>
#include <node_api.h>
#include <rawfile/raw_file_manager.h>

#include <atomic>
#include <cstdint>
#include <cstring>
#include <exception>
#include <memory>
#include <string>
#include <vector>

namespace {

using BridgeHandle = void*;
using BridgeCreateCompletion = void (*)(void*, BridgeHandle, char*);
using BridgeSwitchCompletion = void (*)(void*, char*);
using BridgeCreateOhos = void (*)(const char*, const char*, const char*, const char*, const char*,
                                  const char*, void*, void*, BridgeCreateCompletion);
using BridgeDestroy = void (*)(BridgeHandle);

using BridgeFreeString = void (*)(char*);
using BridgeEmitRuntimeEvent = char* (*)(BridgeHandle, const char*);
using BridgeRuntimeBootstrapRead = char* (*)(const char*);
using BridgeRuntimeBootstrapWrite = char* (*)(const char*, const char*);
using BridgeRetain = BridgeHandle (*)(BridgeHandle);
using BridgeSwitchIdentity = void (*)(BridgeHandle, const char*, const char*, void*, BridgeSwitchCompletion);
using BridgeRenderPdf = char* (*)(BridgeHandle, const char*);
using BridgeDataRescue = char* (*)(const char*, const char*);

class OperitBridgeLibrary {
 public:
  /// Keeps the bridge module mapped for retained FFI connections and VM finalizers.
  ~OperitBridgeLibrary() {
    // The module stays mapped for Dart FFI callbacks and native finalizers.
  }

  /// Loads the bridge once during module initialization and records any load error.
  OperitBridgeLibrary() {
    library_ = dlopen("liboperit_flutter_bridge.so", RTLD_NOW | RTLD_LOCAL);
    if (library_ == nullptr) {
      load_error_ = dlerror();
      return;
    }
    create_with_storage_roots_ =
        Load<BridgeCreateOhos>("operit_flutter_bridge_create_ohos_with_bundle_async");
    if (Load<char* (*)(BridgeHandle)>("operit_flutter_bridge_ffi_connect") == nullptr) {
      load_error_ = "operit flutter FFI connect export is missing";
      return;
    }
    destroy_ = Load<BridgeDestroy>("operit_flutter_bridge_destroy");
    emit_runtime_event_ = Load<BridgeEmitRuntimeEvent>("operit_flutter_bridge_emit_runtime_event");
    runtime_bootstrap_read_ =
        Load<BridgeRuntimeBootstrapRead>("operit_flutter_bridge_runtime_bootstrap_read");
    runtime_bootstrap_write_ =
        Load<BridgeRuntimeBootstrapWrite>("operit_flutter_bridge_runtime_bootstrap_write");

    retain_ = Load<BridgeRetain>("operit_flutter_bridge_ohos_retain");
    switch_identity_ = Load<BridgeSwitchIdentity>("operit_flutter_bridge_switch_identity_async");
    render_pdf_ = Load<BridgeRenderPdf>("operit_flutter_bridge_ohos_render_pdf");
    free_string_ = Load<BridgeFreeString>("operit_flutter_bridge_free_string");
    if (create_with_storage_roots_ == nullptr || destroy_ == nullptr || free_string_ == nullptr ||
        switch_identity_ == nullptr || emit_runtime_event_ == nullptr || runtime_bootstrap_read_ == nullptr ||
        runtime_bootstrap_write_ == nullptr || retain_ == nullptr || render_pdf_ == nullptr) {
      load_error_ = "operit flutter bridge exports are incomplete";
    }
  }

  /// Returns the library initialization error, if any.
  const std::string& LoadError() const { return load_error_; }

  /// Starts one Rust runtime bridge and transfers ownership of its resource manager.
  void Create(const std::string& runtime_root, const std::string& workspace_root,
              const std::string& system_language_code, const std::string& device_model,
              const std::string& bundle_name, const std::string& files_dir,
              NativeResourceManager* resources, void* context, BridgeCreateCompletion complete) {
    create_with_storage_roots_(runtime_root.c_str(), workspace_root.c_str(),
                              system_language_code.c_str(), device_model.c_str(),
                              bundle_name.c_str(), files_dir.c_str(), resources, context, complete);
  }

  /// Destroys one Rust runtime bridge handle.
  void Destroy(BridgeHandle handle) { destroy_(handle); }

  /// Creates one retained FFI connection using the host-loaded Rust library.
  std::string ConnectCoreFfi(BridgeHandle handle) {
    const auto connect = Load<char* (*)(BridgeHandle)>("operit_flutter_bridge_ffi_connect");
    return TakeString(connect(handle));
  }



  /// Delivers one normalized OpenHarmony event through the Rust bridge.
  std::string EmitRuntimeEvent(BridgeHandle handle, const std::string& event_json) {
    return TakeString(emit_runtime_event_(handle, event_json.c_str()));
  }

  /// Calls maintenance without creating a Core handle.
  std::string DataRescue(const std::string& root, const std::string& request) {
    const auto call = Load<BridgeDataRescue>("operit_flutter_bridge_data_rescue");
    if (call == nullptr) return "{\"ok\":false,\"error\":\"Data rescue ABI is unavailable\"}";
    return TakeString(call(root.c_str(), request.c_str()));
  }

  /// Retains one bridge reference before dispatching an asynchronous owner operation.
  BridgeHandle Retain(BridgeHandle handle) { return retain_(handle); }

  /// Admits identity-specific storage on the retained Core bridge.
  void SwitchIdentity(BridgeHandle handle, const std::string& runtime, const std::string& workspace,
                      void* context, BridgeSwitchCompletion complete) {
    switch_identity_(handle, runtime.c_str(), workspace.c_str(), context, complete);
  }

  /// Releases an owned Rust response or error string.
  void FreeString(char* raw) { free_string_(raw); }

  /// Renders a PDF through the OHOS runtime terminal host.
  std::string RenderPdf(BridgeHandle handle, const std::string& request) {
    return TakeString(render_pdf_(handle, request.c_str()));
  }

  /// Reads the client bootstrap record without creating a Core handle.
  std::string RuntimeBootstrapRead(const std::string& default_runtime_root) {
    return TakeString(runtime_bootstrap_read_(default_runtime_root.c_str()));
  }

  /// Writes the client bootstrap record without creating a Core handle.
  std::string RuntimeBootstrapWrite(const std::string& default_runtime_root,
                                    const std::string& content) {
    return TakeString(
        runtime_bootstrap_write_(default_runtime_root.c_str(), content.c_str()));
  }


 private:
  /// Resolves one bridge symbol from the loaded library.
  template <typename T>
  T Load(const char* name) {
    return reinterpret_cast<T>(dlsym(library_, name));
  }

  /// Copies and frees one Rust-owned C string.
  std::string TakeString(char* raw) {
    if (raw == nullptr) {
      return std::string();
    }
    std::string value(raw);
    free_string_(raw);
    return value;
  }

  void* library_ = nullptr;
  std::string load_error_;
  BridgeCreateOhos create_with_storage_roots_ = nullptr;
  BridgeDestroy destroy_ = nullptr;
  BridgeEmitRuntimeEvent emit_runtime_event_ = nullptr;
  BridgeRuntimeBootstrapRead runtime_bootstrap_read_ = nullptr;
  BridgeRuntimeBootstrapWrite runtime_bootstrap_write_ = nullptr;
  BridgeRetain retain_ = nullptr;
  BridgeSwitchIdentity switch_identity_ = nullptr;
  BridgeRenderPdf render_pdf_ = nullptr;
  BridgeFreeString free_string_ = nullptr;
};

OperitBridgeLibrary g_bridge_library;

/// Throws one JavaScript error.
napi_value ThrowError(napi_env env, const std::string& message) {
  napi_throw_error(env, "OPERIT_RUNTIME_NATIVE", message.c_str());
  return nullptr;
}

/// Propagates any bridge library initialization error to the native caller.
bool EnsureBridgeReady(napi_env env) {
  const auto& error = g_bridge_library.LoadError();
  if (error.empty()) return true;
  ThrowError(env, error);
  return false;
}

/// Reads N-API callback arguments.
std::vector<napi_value> CallbackArgs(napi_env env, napi_callback_info info, size_t count) {
  std::vector<napi_value> args(count);
  size_t argc = count;
  napi_get_cb_info(env, info, &argc, args.data(), nullptr, nullptr);
  if (argc != count) {
    napi_throw_error(env, "OPERIT_RUNTIME_NATIVE", "invalid native argument count");
    return {};
  }
  return args;
}

/// Reads one UTF-8 JavaScript string.
std::string ReadString(napi_env env, napi_value value) {
  size_t length = 0;
  napi_get_value_string_utf8(env, value, nullptr, 0, &length);
  std::vector<char> buffer(length + 1);
  napi_get_value_string_utf8(env, value, buffer.data(), buffer.size(), &length);
  return std::string(buffer.data(), length);
}

/// Reads one Rust bridge handle from a JavaScript BigInt.
BridgeHandle ReadHandle(napi_env env, napi_value value) {
  uint64_t raw = 0;
  bool lossless = false;
  napi_get_value_bigint_uint64(env, value, &raw, &lossless);
  if (!lossless || raw == 0) {
    napi_throw_error(env, "OPERIT_RUNTIME_NATIVE", "runtime handle is invalid");
    return nullptr;
  }
  return reinterpret_cast<BridgeHandle>(raw);
}

/// Converts a C++ string into a JavaScript string.
napi_value StringValue(napi_env env, const std::string& value) {
  napi_value result = nullptr;
  napi_create_string_utf8(env, value.c_str(), value.size(), &result);
  return result;
}

/// Destroys one Rust runtime bridge handle.
napi_value Destroy(napi_env env, napi_callback_info info) {
  auto args = CallbackArgs(env, info, 1);
  if (args.empty()) {
    return nullptr;
  }
  BridgeHandle handle = ReadHandle(env, args[0]);
  if (handle != nullptr) {
    g_bridge_library.Destroy(handle);
  }
  napi_value result = nullptr;
  napi_get_undefined(env, &result);
  return result;
}

/// Starts the Rust Web Access server.

/// Stops the Rust Web Access server.

/// Delivers one normalized OpenHarmony event through Rust.
napi_value EmitRuntimeEvent(napi_env env, napi_callback_info info) {
  if (!EnsureBridgeReady(env)) {
    return nullptr;
  }
  auto args = CallbackArgs(env, info, 2);
  if (args.empty()) {
    return nullptr;
  }
  BridgeHandle handle = ReadHandle(env, args[0]);
  if (handle == nullptr) {
    return nullptr;
  }
  return StringValue(env, g_bridge_library.EmitRuntimeEvent(handle, ReadString(env, args[1])));
}

/// Reads the client bootstrap record through the Rust startup Host.
napi_value RuntimeBootstrapRead(napi_env env, napi_callback_info info) {
  if (!EnsureBridgeReady(env)) {
    return nullptr;
  }
  auto args = CallbackArgs(env, info, 1);
  if (args.empty()) {
    return nullptr;
  }
  return StringValue(env, g_bridge_library.RuntimeBootstrapRead(ReadString(env, args[0])));
}

/// Writes the client bootstrap record through the Rust startup Host.
napi_value RuntimeBootstrapWrite(napi_env env, napi_callback_info info) {
  if (!EnsureBridgeReady(env)) {
    return nullptr;
  }
  auto args = CallbackArgs(env, info, 2);
  if (args.empty()) {
    return nullptr;
  }
  return StringValue(
      env,
      g_bridge_library.RuntimeBootstrapWrite(
          ReadString(env, args[0]), ReadString(env, args[1])));
}

/// Returns the versioned Rust FFI function table for this host runtime.
napi_value ConnectCoreFfi(napi_env env, napi_callback_info info) {
  if (!EnsureBridgeReady(env)) return nullptr;
  auto args = CallbackArgs(env, info, 1);
  if (args.empty()) return nullptr;
  BridgeHandle handle = ReadHandle(env, args[0]);
  if (handle == nullptr) return nullptr;
  return StringValue(env, g_bridge_library.ConnectCoreFfi(handle));
}

enum class OwnerOperation { DataRescue, RenderPdf };

/// Admits only one immutable pair of roots for the storage profile across identity switches.
class RuntimeRootsDomain {
 public:
  /// Atomically publishes the first roots and accepts subsequent identical roots.
  bool Admit(const std::string& runtime_root, const std::string& workspace_root) {
    const auto runtime = ProfileRoot(runtime_root);
    const auto workspace = ProfileRoot(workspace_root);
    const Roots* existing = roots_.load(std::memory_order_acquire);
    if (existing == nullptr) {
      auto candidate = std::make_unique<Roots>(Roots{runtime, workspace});
      const Roots* value = candidate.get();
      if (roots_.compare_exchange_strong(existing, value, std::memory_order_acq_rel,
                                         std::memory_order_acquire)) {
        // Readers retain this immutable value until process exit.
        candidate.release();
        return true;
      }
    }
    return existing->runtime == runtime && existing->workspace == workspace;
  }

 private:
  /// The channel pins the active identity. Native creation additionally pins both parent directories.
  static std::string ProfileRoot(const std::string& root) {
    const auto leaf = root.rfind('/');
    if (leaf == std::string::npos || root.compare(leaf, 10, "/identity-") != 0) return root;
    const auto parent = root.substr(0, leaf);
    return parent.size() >= 11 && parent.compare(parent.size() - 11, 11, "/identities") == 0 ? parent : root;
  }

  struct Roots { std::string runtime; std::string workspace; };
  static_assert(std::atomic<const Roots*>::is_always_lock_free, "Root publication must be lock-free");
  std::atomic<const Roots*> roots_{nullptr};
};

RuntimeRootsDomain g_runtime_roots;

/// Rejects a promise with an owner operation error on the ArkUI thread.
void RejectOwnerPromise(napi_env env, napi_deferred deferred, const char* message) {
  napi_value text = nullptr;
  napi_value error = nullptr;
  napi_create_string_utf8(env, message, NAPI_AUTO_LENGTH, &text);
  napi_create_error(env, nullptr, text, &error);
  napi_reject_deferred(env, deferred, error);
}

/// Owns the deferred result and bridge references through async completion.
struct BridgePromise {
  napi_deferred deferred = nullptr;
  napi_threadsafe_function completion = nullptr;
  BridgeHandle retained_handle = nullptr;
  BridgeHandle created_handle = nullptr;
  char* result = nullptr;
  bool creating = false;
  bool settled = false;

  /// Releases any Rust-owned values left after settlement or environment teardown.
  ~BridgePromise() {
    if (result != nullptr) g_bridge_library.FreeString(result);
    if (created_handle != nullptr) g_bridge_library.Destroy(created_handle);
    if (retained_handle != nullptr) g_bridge_library.Destroy(retained_handle);
  }
};

/// Releases the N-API reference and reports a completion dispatch failure in a live VM.
void FinalizeBridgePromise(napi_env env, void* data, void*) {
  std::unique_ptr<std::shared_ptr<BridgePromise>> owner(static_cast<std::shared_ptr<BridgePromise>*>(data));
  const auto& call = **owner;
  if (env != nullptr && !call.settled) {
    napi_handle_scope scope = nullptr;
    if (napi_open_handle_scope(env, &scope) == napi_ok) {
      RejectOwnerPromise(env, call.deferred, "Cannot deliver native bridge completion");
      napi_close_handle_scope(env, scope);
    }
  }
}

/// Settles the promise on the ArkUI thread and transfers a successfully created handle.
void DeliverBridgeCompletion(napi_env env, napi_value, void* context, void*) {
  if (env == nullptr) return;
  auto& call = *static_cast<BridgePromise*>(context);
  if (call.creating && call.result != nullptr) {
    RejectOwnerPromise(env, call.deferred, call.result);
    call.settled = true;
    return;
  }
  napi_value value = nullptr;
  napi_status status = napi_invalid_arg;
  if (call.creating && call.created_handle != nullptr) {
    status = napi_create_bigint_uint64(env, reinterpret_cast<uint64_t>(call.created_handle), &value);
  } else if (!call.creating && call.result != nullptr) {
    status = napi_create_string_utf8(env, call.result, NAPI_AUTO_LENGTH, &value);
  }
  if (status == napi_ok && napi_resolve_deferred(env, call.deferred, value) == napi_ok) {
    call.created_handle = nullptr;
  } else {
    RejectOwnerPromise(env, call.deferred, "Invalid native bridge completion");
  }
  call.settled = true;
}

/// Creates the one-shot callback before Rust can complete inline or on a scheduler thread.
bool InitBridgePromise(napi_env env, const std::shared_ptr<BridgePromise>& call, napi_value* promise) {
  if (napi_create_promise(env, &call->deferred, promise) != napi_ok) {
    ThrowError(env, "Cannot create native bridge promise");
    return false;
  }
  auto owner = std::make_unique<std::shared_ptr<BridgePromise>>(call);
  if (napi_create_threadsafe_function(env, nullptr, nullptr, StringValue(env, "operit-bridge-completion"),
                                      0, 1, owner.get(), FinalizeBridgePromise, call.get(),
                                      DeliverBridgeCompletion, &call->completion) != napi_ok) {
    RejectOwnerPromise(env, call->deferred, "Cannot create native bridge completion callback");
    return false;
  }
  owner.release();
  return true;
}

/// Transfers Rust completion to ArkUI without waiting for the VM to process it.
void QueueBridgeCompletion(void* context, BridgeHandle handle, char* result) {
  std::unique_ptr<std::shared_ptr<BridgePromise>> owner(static_cast<std::shared_ptr<BridgePromise>*>(context));
  auto& call = **owner;
  call.created_handle = handle;
  call.result = result;
  const auto completion = call.completion;
  const auto status = napi_call_threadsafe_function(completion, nullptr, napi_tsfn_nonblocking);
  if (status != napi_closing) napi_release_threadsafe_function(completion, napi_tsfn_release);
}

/// Receives startup success or a Rust-owned error.
void CompleteBridgeCreate(void* context, BridgeHandle handle, char* error) {
  QueueBridgeCompletion(context, handle, error);
}

/// Receives the existing identity switch JSON response.
void CompleteBridgeSwitch(void* context, char* response) {
  QueueBridgeCompletion(context, nullptr, response);
}

/// Owns blocking file and document work and a retained runtime reference until completion.
struct OwnerWork {
  napi_async_work work = nullptr;
  napi_deferred deferred = nullptr;
  OwnerOperation operation;
  BridgeHandle handle = nullptr;
  std::string root;
  std::string request;
  std::string response;
  std::string error;

  /// Releases the retained runtime reference when document work finishes.
  ~OwnerWork() { if (handle != nullptr) g_bridge_library.Destroy(handle); }
};

/// Executes maintenance and document work outside the ArkUI event loop.
void ExecuteOwnerWork(napi_env, void* data) {
  auto* work = static_cast<OwnerWork*>(data);
  try {
    switch (work->operation) {
      case OwnerOperation::DataRescue:
        work->response = g_bridge_library.DataRescue(work->root, work->request);
        break;
      case OwnerOperation::RenderPdf:
        work->response = g_bridge_library.RenderPdf(work->handle, work->request);
        break;
    }
  } catch (const std::exception& error) { work->error = error.what(); }
  catch (...) { work->error = "Unexpected native owner operation failure"; }
}

/// Settles the owner promise and releases every worker resource.
void CompleteOwnerWork(napi_env env, napi_status status, void* data) {
  std::unique_ptr<OwnerWork> work(static_cast<OwnerWork*>(data));
  if (status == napi_ok && work->error.empty()) {
    napi_resolve_deferred(env, work->deferred, StringValue(env, work->response));
  } else {
    RejectOwnerPromise(env, work->deferred,
                       status == napi_ok ? work->error.c_str() : "Native owner work was cancelled");
  }
  napi_delete_async_work(env, work->work);
}

/// Queues one owned operation after its inputs and lifetime have been fixed.
napi_value QueueOwnerWork(napi_env env, std::unique_ptr<OwnerWork> work) {
  napi_value promise = nullptr;
  if (napi_create_promise(env, &work->deferred, &promise) != napi_ok) return ThrowError(env, "Cannot create owner promise");
  if (napi_create_async_work(env, nullptr, StringValue(env, "operit-owner-work"), ExecuteOwnerWork, CompleteOwnerWork, work.get(), &work->work) != napi_ok) return ThrowError(env, "Cannot create owner worker");
  if (napi_queue_async_work(env, work->work) != napi_ok) {
    napi_delete_async_work(env, work->work);
    return ThrowError(env, "Cannot queue owner worker");
  }
  work.release();
  return promise;
}

/// Starts asynchronous runtime creation with immutable owner metadata.
napi_value Create(napi_env env, napi_callback_info info) {
  if (!EnsureBridgeReady(env)) return nullptr;
  auto args = CallbackArgs(env, info, 7);
  if (args.size() != 7) return ThrowError(env, "create expects storage roots, owner metadata, files directory, and resource manager");
  std::unique_ptr<NativeResourceManager, decltype(&OH_ResourceManager_ReleaseNativeResourceManager)> resources(
      OH_ResourceManager_InitNativeResourceManager(env, args[6]), OH_ResourceManager_ReleaseNativeResourceManager);
  if (resources == nullptr) return ThrowError(env, "Cannot retain application resource manager");
  const auto runtime_root = ReadString(env, args[0]);
  const auto workspace_root = ReadString(env, args[1]);
  const auto system_language_code = ReadString(env, args[2]);
  const auto device_model = ReadString(env, args[3]);
  const auto bundle_name = ReadString(env, args[4]);
  const auto files_dir = ReadString(env, args[5]);
  const auto call = std::make_shared<BridgePromise>();
  call->creating = true;
  napi_value promise = nullptr;
  if (!InitBridgePromise(env, call, &promise)) return promise;
  if (!g_runtime_roots.Admit(runtime_root, workspace_root)) {
    RejectOwnerPromise(env, call->deferred,
                       "Runtime and workspace roots cannot change after native creation starts; restart the application to select different roots");
    call->settled = true;
    napi_release_threadsafe_function(call->completion, napi_tsfn_release);
    return promise;
  }
  auto context = std::make_unique<std::shared_ptr<BridgePromise>>(call);
  g_bridge_library.Create(runtime_root, workspace_root, system_language_code, device_model,
                          bundle_name, files_dir, resources.release(), context.release(), CompleteBridgeCreate);
  return promise;
}

/// Keeps the native owner alive until asynchronous identity selection completes.
napi_value SwitchIdentity(napi_env env, napi_callback_info info) {
  if (!EnsureBridgeReady(env)) return nullptr;
  auto args = CallbackArgs(env, info, 3);
  if (args.size() != 3) return ThrowError(env, "switchRuntimeIdentity expects a handle and two roots");
  BridgeHandle handle = ReadHandle(env, args[0]);
  if (handle == nullptr) return nullptr;
  const auto runtime_root = ReadString(env, args[1]);
  const auto workspace_root = ReadString(env, args[2]);
  const auto call = std::make_shared<BridgePromise>();
  napi_value promise = nullptr;
  if (!InitBridgePromise(env, call, &promise)) return promise;
  call->retained_handle = g_bridge_library.Retain(handle);
  auto context = std::make_unique<std::shared_ptr<BridgePromise>>(call);
  g_bridge_library.SwitchIdentity(call->retained_handle, runtime_root, workspace_root,
                                  context.release(), CompleteBridgeSwitch);
  return promise;
}

/// Dispatches blocking maintenance without starting Core.
napi_value DataRescue(napi_env env, napi_callback_info info) {
  if (!EnsureBridgeReady(env)) return nullptr;
  auto args = CallbackArgs(env, info, 2);
  if (args.size() != 2) return nullptr;
  auto work = std::make_unique<OwnerWork>();
  work->operation = OwnerOperation::DataRescue;
  work->root = ReadString(env, args[0]);
  work->request = ReadString(env, args[1]);
  return QueueOwnerWork(env, std::move(work));
}

/// Dispatches PDF rasterization while retaining its existing runtime host.
napi_value RenderPdf(napi_env env, napi_callback_info info) {
  if (!EnsureBridgeReady(env)) return nullptr;
  auto args = CallbackArgs(env, info, 2);
  if (args.size() != 2) return nullptr;
  BridgeHandle handle = ReadHandle(env, args[0]);
  if (handle == nullptr) return nullptr;
  auto work = std::make_unique<OwnerWork>();
  work->operation = OwnerOperation::RenderPdf;
  work->handle = g_bridge_library.Retain(handle);
  work->request = ReadString(env, args[1]);
  return QueueOwnerWork(env, std::move(work));
}

/// Registers one named N-API function.
void DefineFunction(napi_env env,
                    napi_value exports,
                    const char* name,
                    napi_callback callback,
                    napi_property_descriptor* descriptor) {
  *descriptor = {name, nullptr, callback, nullptr, nullptr, nullptr, napi_default, nullptr};
}

/// Initializes the OpenHarmony native runtime module.
napi_value Init(napi_env env, napi_value exports) {
  napi_property_descriptor descriptors[9];
  DefineFunction(env, exports, "create", Create, &descriptors[0]);
  DefineFunction(env, exports, "destroy", Destroy, &descriptors[1]);
  DefineFunction(env, exports, "emitRuntimeEvent", EmitRuntimeEvent, &descriptors[2]);
  DefineFunction(env, exports, "runtimeBootstrapRead", RuntimeBootstrapRead, &descriptors[3]);
  DefineFunction(env, exports, "runtimeBootstrapWrite", RuntimeBootstrapWrite, &descriptors[4]);
  DefineFunction(env, exports, "connectCoreFfi", ConnectCoreFfi, &descriptors[5]);
  DefineFunction(env, exports, "dataRescue", DataRescue, &descriptors[6]);
  DefineFunction(env, exports, "renderPdf", RenderPdf, &descriptors[7]);
  DefineFunction(env, exports, "switchRuntimeIdentity", SwitchIdentity, &descriptors[8]);
  napi_define_properties(env, exports, 9, descriptors);
  return exports;
}

}  // namespace

NAPI_MODULE(operit_runtime_ohos, Init)
