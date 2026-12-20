// OHOS-owned chromium_v8 bridge. No V8 types cross the Host ABI.
#include <v8.h>
#include <libplatform/libplatform.h>
#include <cmath>
#include <cstdlib>
#include <cstring>
#include <functional>
#include <map>
#include <memory>
#include <mutex>
#include <optional>
#include <string>
#include <vector>

// The OpenHarmony SDK libc++ predates this exported ABI symbol. Chromium's
// libc++ headers use it for std::hash, so provide the same implementation in
// the OHOS bridge archive when linking against the SDK's libc++_shared.so.
namespace std {
inline namespace __n1 {
__attribute__((used, visibility("default")))
size_t __hash_memory(_LIBCPP_NOESCAPE const void* data, size_t size) noexcept {
  return __murmur2_or_cityhash<size_t>()(data, size);
}
}  // namespace __n1
}  // namespace std

namespace {
struct Value {
  int kind = 0;
  double number = 0;
  std::string text;
  std::vector<Value> items;
  std::vector<std::string> keys;
};
using Dispatch = int (*)(void*, size_t, uint64_t, const char*, size_t,
                        const Value*, Value**);
struct Binding { size_t id; int kind; std::string prefix; };
struct Pending { std::string scope; v8::Global<v8::Promise::Resolver> resolver; };
struct Engine;
struct Snapshot {
  Engine* owner;
  std::optional<Value> value;
  size_t nodes;
  size_t depth;
  v8::Global<v8::Object> capsule;
};
struct Engine {
  v8::Isolate* isolate;
  std::unique_ptr<v8::ArrayBuffer::Allocator> allocator;
  std::unique_ptr<v8::MicrotaskQueue> jobs;
  v8::Global<v8::Context> context;
  v8::Global<v8::Value> plain_prototype;
  v8::Global<v8::Private> snapshot_key;
  v8::Global<v8::Function> is_array;
  v8::Global<v8::Value> compile_exception;
  std::map<Snapshot*, std::unique_ptr<Snapshot>> snapshots;
  std::vector<std::unique_ptr<Binding>> bindings;
  std::map<uint64_t, Pending> promises;
  uint64_t next_promise = 0;
  void* owner;
  Dispatch dispatch;
  std::string error;
};

// Copies an explicit UTF-8 range, including embedded null characters.
std::string bytes(const char* data, size_t length) {
  return length ? std::string(data, length) : std::string();
}

// Allocates a V8 string on the current isolate.
v8::Local<v8::String> text(Engine* e, const std::string& value) {
  return v8::String::NewFromUtf8(e->isolate, value.data(), v8::NewStringType::kNormal,
                               static_cast<int>(value.size())).ToLocalChecked();
}

// Copies a JavaScript string without invoking user-defined JSON serialization.
std::string string(Engine* e, v8::Local<v8::Value> value) {
  v8::String::Utf8Value result(e->isolate, value);
  return *result ? std::string(*result, result.length()) : std::string();
}

// Throws the exact boundary type error into the current realm.
bool type_error(Engine* e, const char* message) {
  e->isolate->ThrowException(v8::Exception::TypeError(text(e, message)));
  return false;
}

// Raises the same resource-limit exception as the shared Host contract.
bool range_error(Engine* e, const char* message) {
  e->isolate->ThrowException(v8::Exception::RangeError(text(e, message)));
  return false;
}

// Releases abandoned owned parameters when their private capsule is collected.
void collect_snapshot(const v8::WeakCallbackInfo<Snapshot>& info) {
  auto* snapshot = info.GetParameter();
  snapshot->capsule.Reset();
  snapshot->owner->snapshots.erase(snapshot);
}

// Counts an owned tree once so later transfers cannot bypass aggregate budgets.
void measure(const Value& value, size_t& nodes, size_t& depth, size_t current = 0) {
  ++nodes;
  depth = std::max(depth, current);
  for (const auto& child : value.items) measure(child, nodes, depth, current + 1);
}

// Converts one value under a shared cycle, depth and node budget.
bool read(Engine* e, v8::Local<v8::Value> input, Value& out,
          std::vector<v8::Local<v8::Value>>& parents, size_t& nodes,
          size_t depth = 0, bool plain = false, bool transfer = false,
          v8::Local<v8::Value> field = {}) {
  auto invalid_value = [&](const char* kind) {
    std::string name = field.IsEmpty() ? "$" : string(e, field);
    return type_error(e, ("Tool request contains a non-JSON value at \"" + name + "\" (" + kind + ")").c_str());
  };
  if (++nodes > 1000000 || depth > 128)
    return range_error(e, "Tool request exceeds structured depth/node limit");
  auto context = e->isolate->GetCurrentContext();
  if (input->IsNull()) return true;
  if (input->IsBoolean()) { out.kind = 1; out.number = input->BooleanValue(e->isolate); return true; }
  if (input->IsNumber()) {
    out.number = input.As<v8::Number>()->Value();
    if (!std::isfinite(out.number)) {
      if (plain) return invalid_value("non-finite number");
      return true;
    }
    out.kind = 2;
    if (std::trunc(out.number) == out.number) out.text = string(e, input);
    return true;
  }
  if (input->IsString()) { out.kind = 3; out.text = string(e, input); return true; }
  if (input->IsBigInt() && plain) return invalid_value("bigint");
  if (input->IsBigInt()) return type_error(e, "BigInt is not supported in Host data");
  if (input->IsUndefined() || input->IsSymbol() || input->IsFunction()) {
    if (plain) return invalid_value(input->IsUndefined() ? "undefined" : input->IsSymbol() ? "symbol" : "function");
    out.kind = 7; return true;
  }
  if (!input->IsObject()) return type_error(e, "Host data must be JSON-compatible");
  auto object = input.As<v8::Object>();
  v8::Local<v8::Value> capsule;
  if (!object->GetPrivate(context, e->snapshot_key.Get(e->isolate)).ToLocal(&capsule)) return false;
  if (capsule->IsExternal()) {
    auto* snapshot = static_cast<Snapshot*>(capsule.As<v8::External>()->Value());
    if (!snapshot->value) return type_error(e, "Owned tool parameters have already been consumed");
    if (snapshot->nodes - 1 > 1000000 - nodes || depth + snapshot->depth > 128)
      return range_error(e, "Tool request exceeds structured depth/node limit");
    nodes += snapshot->nodes - 1;
    out = std::move(*snapshot->value);
    snapshot->value.reset();
    return true;
  }
  if (transfer && depth == 0 && input->IsUint8Array()) {
    auto array = input.As<v8::Uint8Array>();
    auto buffer = array->Buffer();
    auto store = buffer->GetBackingStore();
    if (!buffer->IsDetachable() || buffer->WasDetached() || store->IsShared() || store->IsResizableByUserJavaScript())
      return type_error(e, "Host transfer requires an attached fixed ArrayBuffer");
    out.kind = 6;
    if (array->ByteLength()) out.text.assign(
        static_cast<const char*>(store->Data()) + array->ByteOffset(), array->ByteLength());
    return buffer->Detach(v8::Local<v8::Value>()).FromMaybe(false);
  }
  for (auto parent : parents) if (parent->StrictEquals(input))
    return type_error(e, "Converting circular structure to tool parameters");
  if (plain && input->IsProxy()) return type_error(e, "Tool request contains a Proxy");
  v8::Local<v8::Value> array_result;
  v8::Local<v8::Value> array_arguments[] = {input};
  if (!e->is_array.Get(e->isolate)->Call(context, v8::Undefined(e->isolate), 1, array_arguments).ToLocal(&array_result)) return false;
  const bool array = array_result->IsTrue();
  if (plain) {
    auto prototype = object->GetPrototypeV2();
    if (!array && !prototype->IsNull() &&
        !prototype->StrictEquals(e->plain_prototype.Get(e->isolate)))
      return invalid_value("non-plain object");
  }
  parents.push_back(input);
  out.kind = array ? 4 : 5;
  v8::Local<v8::Array> keys;
  if (!object->GetOwnPropertyNames(context, plain ? v8::ALL_PROPERTIES : v8::ONLY_ENUMERABLE,
                                 v8::KeyConversionMode::kConvertToString).ToLocal(&keys)) return false;
  uint32_t length = keys->Length();
  if (array) {
    v8::Local<v8::Value> size;
    double count;
    if (!object->Get(context, text(e, "length")).ToLocal(&size) || !size->NumberValue(context).To(&count)) return false;
    if (count > 1000000 - nodes) return range_error(e, "Tool request exceeds structured node limit");
    length = !std::isfinite(count) || count <= 0 ? 0 : static_cast<uint32_t>(count);
  }
  if (length > 1000000 - nodes) return range_error(e, "Tool request exceeds structured node limit");
  if (plain && array && keys->Length() != length + 1)
    return type_error(e, "Tool request contains non-JSON array properties");
  for (uint32_t i = 0; i < length; ++i) {
    v8::Local<v8::Value> key, item;
    if (array) key = text(e, std::to_string(i));
    else if (!keys->Get(context, i).ToLocal(&key)) return false;
    if (plain) {
      if (!key->IsString()) return type_error(e, "Tool request contains symbol properties");
      v8::Local<v8::Value> descriptor;
      if (!object->GetOwnPropertyDescriptor(context, key.As<v8::Name>()).ToLocal(&descriptor)) return false;
      if (!descriptor->IsObject()) return type_error(e, "Tool request contains sparse array elements");
      auto properties = descriptor.As<v8::Object>();
      if (!properties->HasOwnProperty(context, text(e, "value")).FromMaybe(false))
        return type_error(e, "Tool request contains an accessor");
      if (!properties->Get(context, text(e, "value")).ToLocal(&item)) return false;
    } else if (!object->Get(context, key).ToLocal(&item)) return false;
    Value converted;
    if (!read(e, item, converted, parents, nodes, depth + 1, plain, false, key)) return false;
    if (converted.kind == 7) { if (!array) continue; converted.kind = 0; }
    out.items.push_back(std::move(converted));
    if (!array) out.keys.push_back(string(e, key));
  }
  parents.pop_back(); return true;
}

// Materializes the owned structured tree directly in its destination realm.
v8::MaybeLocal<v8::Value> write_tree(Engine* e, const Value& value, size_t& nodes, size_t depth) {
  if (++nodes > 1000000 || depth > 128) {
    range_error(e, "Tool request exceeds structured depth/node limit");
    return {};
  }
  auto* isolate = e->isolate;
  auto context = isolate->GetCurrentContext();
  switch (value.kind) {
    case 0: return v8::Null(isolate);
    case 1: return v8::Boolean::New(isolate, value.number != 0);
    case 2: return v8::Number::New(isolate, value.number);
    case 3: return text(e, value.text);
    case 6: {
      auto store = v8::ArrayBuffer::NewBackingStore(isolate, value.text.size());
      if (!value.text.empty()) std::memcpy(store->Data(), value.text.data(), value.text.size());
      auto buffer = v8::ArrayBuffer::New(isolate, std::move(store));
      return v8::Uint8Array::New(buffer, 0, value.text.size());
    }
    case 7: return v8::Undefined(isolate);
    default: {
      v8::Local<v8::Object> object = value.kind == 4
          ? v8::Local<v8::Object>(v8::Array::New(isolate, value.items.size())) : v8::Object::New(isolate);
      for (size_t i = 0; i < value.items.size(); ++i) {
        v8::Local<v8::Value> item;
        if (!write_tree(e, value.items[i], nodes, depth + 1).ToLocal(&item)) return {};
        auto key = text(e, value.kind == 4 ? std::to_string(i) : value.keys[i]);
        if (!object->CreateDataProperty(context, key, item).FromMaybe(false)) return {};
      }
      return object;
    }
  }
}

// Applies the complete output budget before exposing structured data to JavaScript.
v8::MaybeLocal<v8::Value> write(Engine* e, const Value& value) {
  size_t nodes = 0;
  return write_tree(e, value, nodes, 0);
}

// Restores scopes for every call so contexts never remain entered between tasks.
struct Scope {
  v8::Isolate::Scope isolate;
  v8::HandleScope handles;
  v8::Local<v8::Context> context;
  v8::Context::Scope entered;
  v8::TryCatch caught;
  // Enters this realm and bounds all temporary handles to one Host operation.
  explicit Scope(Engine* e) : isolate(e->isolate), handles(e->isolate),
      context(e->context.Get(e->isolate)), entered(context), caught(e->isolate) {}
};

// Preserves the actual engine exception, including termination status.
int failure(Engine* e, v8::TryCatch& caught) {
  e->error = caught.HasTerminated() ? "JavaScript execution was interrupted" :
      caught.HasCaught() ? string(e, caught.Exception()) : "chromium_v8 operation failed";
  return 0;
}

// Dispatches a native binding without retaining a Rust borrow across user code.
void callback(const v8::FunctionCallbackInfo<v8::Value>& info) {
  auto* isolate = info.GetIsolate();
  auto* e = static_cast<Engine*>(isolate->GetData(0));
  auto* binding = static_cast<Binding*>(info.Data().As<v8::External>()->Value());
  auto context = isolate->GetCurrentContext();
  if (binding->kind == 3) {
    if (!info[0]->IsObject() || info[0]->IsArray()) { type_error(e, "Tool parameters must be a JSON object"); return; }
    auto snapshot = std::make_unique<Snapshot>();
    snapshot->owner = e;
    snapshot->value.emplace();
    std::vector<v8::Local<v8::Value>> parents; size_t nodes = 0;
    if (!read(e, info[0], *snapshot->value, parents, nodes, 0, true)) return;
    if (snapshot->value->kind != 5) { type_error(e, "Tool parameters must be a JSON object"); return; }
    snapshot->nodes = 0; snapshot->depth = 0;
    measure(*snapshot->value, snapshot->nodes, snapshot->depth);
    auto capsule = v8::Object::New(isolate);
    if (!capsule->SetPrivate(context, e->snapshot_key.Get(isolate),
                            v8::External::New(isolate, snapshot.get())).FromMaybe(false)) return;
    snapshot->capsule.Reset(isolate, capsule);
    snapshot->capsule.SetWeak(snapshot.get(), collect_snapshot, v8::WeakCallbackType::kParameter);
    auto* pointer = snapshot.get();
    e->snapshots.emplace(pointer, std::move(snapshot)); info.GetReturnValue().Set(capsule); return;
  }
  if (binding->kind == 4) {
    if (!info[0]->IsString()) { type_error(e, "JavaScript function body must be a string"); return; }
    auto source = binding->prefix + string(e, info[0]) + "\n})";
    v8::ScriptOrigin origin(text(e, "operit.compiled.js"));
    Value arguments; arguments.kind = 4;
    Value argument; argument.kind = 3; argument.text = source;
    arguments.items.push_back(std::move(argument));
    Value* result = nullptr;
    int status = e->dispatch(e->owner, binding->id, 0, nullptr, 0, &arguments, &result);
    std::unique_ptr<Value> owned(result);
    if (status < 0) { isolate->TerminateExecution(); return; }
    if (!status) {
      if (!e->compile_exception.IsEmpty()) {
        auto exception = e->compile_exception.Get(isolate); e->compile_exception.Reset();
        isolate->ThrowException(exception);
      } else isolate->ThrowException(v8::Exception::Error(text(e, result->text)));
      return;
    }
    auto* cache = new v8::ScriptCompiler::CachedData(reinterpret_cast<const uint8_t*>(result->text.data()), result->text.size());
    v8::ScriptCompiler::Source input(text(e, source), origin, cache);
    v8::Local<v8::UnboundScript> script;
    if (!v8::ScriptCompiler::CompileUnboundScript(e->isolate, &input,
        v8::ScriptCompiler::kConsumeCodeCache).ToLocal(&script)) return;
    if (cache->rejected) { isolate->ThrowException(v8::Exception::Error(text(e, "V8 rejected the Host JavaScript code cache"))); return; }
    v8::Local<v8::Value> value;
    if (!script->BindToCurrentContext()->Run(context).ToLocal(&value)) return;
    if (!value->IsFunction()) { type_error(e, "JavaScript function constructor did not produce a function"); return; }
    value.As<v8::Function>()->SetName(text(e, "anonymous"));
    info.GetReturnValue().Set(value);
    return;
  }
  std::string scope;
  uint64_t id = 0;
  v8::Local<v8::Promise::Resolver> resolver;
  int offset = binding->kind == 1 ? 1 : 0;
  if (offset) {
    if (!info[0]->IsString()) { type_error(e, "Structured request scope must be a string"); return; }
    if (e->promises.size() >= 4096) { range_error(e, "Too many pending structured tool calls"); return; }
    scope = string(e, info[0]);
    if (e->next_promise == UINT64_MAX) { range_error(e, "Structured request id exhausted"); return; }
  }
  Value arguments; arguments.kind = 4;
  std::vector<v8::Local<v8::Value>> parents; size_t nodes = 0;
  for (int i = offset; i < info.Length(); ++i) {
    Value argument;
    if (!read(e, info[i], argument, parents, nodes, 0, false, true)) { if (id) e->promises.erase(id); return; }
    if (argument.kind == 7) { type_error(e, "Host arguments must be JSON-compatible values"); if (id) e->promises.erase(id); return; }
    arguments.items.push_back(std::move(argument));
  }
  if (offset) {
    // Getters above can synchronously submit more calls; enforce capacity after conversion.
    if (e->promises.size() >= 4096) { range_error(e, "Too many pending structured tool calls"); return; }
    if (e->next_promise == UINT64_MAX) { range_error(e, "Structured request id exhausted"); return; }
    id = ++e->next_promise;
    if (!v8::Promise::Resolver::New(context).ToLocal(&resolver)) return;
    e->promises.emplace(id, Pending{scope, v8::Global<v8::Promise::Resolver>(isolate, resolver)});
  }
  Value* result = nullptr;
  int status = e->dispatch(e->owner, binding->id, id, scope.data(), scope.size(), &arguments, &result);
  std::unique_ptr<Value> owned(result);
  if (status < 0) { if (id) e->promises.erase(id); isolate->TerminateExecution(); return; }
  if (offset) {
    if (!status) {
      auto message = text(e, result ? result->text : "Host callback failed");
      auto settled = resolver->Reject(context, message);
      if (!settled.FromMaybe(false)) return;
      e->promises.erase(id);
    }
    info.GetReturnValue().Set(resolver->GetPromise()); return;
  }
  if (!status) { isolate->ThrowException(v8::Exception::Error(text(e, result->text))); return; }
  v8::Local<v8::Value> value;
  if (result && write(e, *result).ToLocal(&value)) info.GetReturnValue().Set(value);
}
}  // namespace

extern "C" {
// Allocates an owned ABI tree node.
Value* ohjs_value_new(int kind, double number, const char* data, size_t length) {
  auto* value = new Value(); value->kind = kind; value->number = number;
  value->text = bytes(data, length); return value;
}
// Transfers a child's ownership into an array or object.
void ohjs_value_add(Value* parent, const char* key, size_t length, Value* child) {
  parent->items.push_back(std::move(*child));
  if (parent->kind == 5) parent->keys.push_back(bytes(key, length));
  delete child;
}
// Releases an ABI tree and its descendants.
void ohjs_value_drop(Value* value) { delete value; }
// Returns the ABI node discriminant.
int ohjs_value_kind(const Value* value) { return value->kind; }
// Returns a numeric or boolean scalar.
double ohjs_value_number(const Value* value) { return value->number; }
// Borrows a string or binary payload for the duration of the ABI call.
const char* ohjs_value_data(const Value* value, size_t* length) { *length = value->text.size(); return value->text.data(); }
// Returns the number of array items or object fields.
size_t ohjs_value_count(const Value* value) { return value->items.size(); }
// Borrows one child under its parent's lifetime.
const Value* ohjs_value_at(const Value* value, size_t index) { return &value->items.at(index); }
// Borrows an object key under its parent's lifetime.
const char* ohjs_value_key(const Value* value, size_t index, size_t* length) {
  const auto& key = value->keys.at(index); *length = key.size(); return key.data();
}
// Creates one realm whose engine build and lifecycle are owned by the OHOS Host.
Engine* ohjs_create(void* owner, Dispatch dispatch) {
  static std::once_flag initialized;
  static std::unique_ptr<v8::Platform> platform;
  std::call_once(initialized, [] {
    // HarmonyOS phone distribution cannot request writable executable memory.
    v8::V8::SetFlagsFromString("--jitless --wasm-jitless");
    if (!v8::V8::InitializeICU()) std::abort();
    platform = v8::platform::NewDefaultPlatform();
    v8::V8::InitializePlatform(platform.get()); v8::V8::Initialize();
  });
  auto e = std::make_unique<Engine>();
  e->allocator.reset(v8::ArrayBuffer::Allocator::NewDefaultAllocator());
  v8::Isolate::CreateParams parameters; parameters.array_buffer_allocator = e->allocator.get();
  e->isolate = v8::Isolate::New(parameters); e->owner = owner; e->dispatch = dispatch;
  e->isolate->SetData(0, e.get()); e->isolate->SetMicrotasksPolicy(v8::MicrotasksPolicy::kExplicit);
  v8::Isolate::Scope isolate(e->isolate); v8::HandleScope handles(e->isolate);
  e->jobs = v8::MicrotaskQueue::New(e->isolate, v8::MicrotasksPolicy::kExplicit);
  auto context = v8::Context::New(e->isolate, nullptr, {}, {}, {}, e->jobs.get());
  e->context.Reset(e->isolate, context);
  v8::Context::Scope entered(context);
  e->plain_prototype.Reset(e->isolate, v8::Object::New(e->isolate)->GetPrototype());
  v8::Local<v8::Value> array_constructor, array_test;
  if (!context->Global()->Get(context, text(e.get(), "Array")).ToLocal(&array_constructor) ||
      !array_constructor.As<v8::Object>()->Get(context, text(e.get(), "isArray")).ToLocal(&array_test)) std::abort();
  e->is_array.Reset(e->isolate, array_test.As<v8::Function>());
  e->snapshot_key.Reset(e->isolate, v8::Private::New(e->isolate));
  return e.release();
}
// Destroys all realm handles before disposing the isolate on its owning executor.
void ohjs_destroy(Engine* e) {
  e->promises.clear(); e->snapshots.clear(); e->context.Reset(); e->plain_prototype.Reset(); e->snapshot_key.Reset();
  e->is_array.Reset(); e->compile_exception.Reset();
  e->jobs.reset(); e->isolate->Dispose(); delete e;
}
// Interrupts synchronous execution from a cancellation event on another thread.
void ohjs_terminate(Engine* e) { e->isolate->TerminateExecution(); }
// Clears termination before this realm's next owned execution.
void ohjs_resume(Engine* e) { e->isolate->CancelTerminateExecution(); }
// Borrows the exact last engine error.
const char* ohjs_error(Engine* e, size_t* length) { *length = e->error.size(); return e->error.data(); }
// Installs a native binding and retains its metadata for the lifetime of the realm.
int ohjs_register(Engine* e, const char* name, size_t length, size_t id, int kind,
                  const char* prefix, size_t prefix_length) {
  Scope scope(e); auto binding = std::make_unique<Binding>(Binding{id, kind, bytes(prefix, prefix_length)});
  auto data = v8::External::New(e->isolate, binding.get()); v8::Local<v8::Function> function;
  if (!v8::Function::New(scope.context, callback, data).ToLocal(&function)) return failure(e, scope.caught);
  auto attributes = kind == 3 ? v8::PropertyAttribute(v8::ReadOnly | v8::DontDelete | v8::DontEnum) : v8::None;
  if (!scope.context->Global()->DefineOwnProperty(scope.context, text(e, bytes(name, length)), function, attributes).FromMaybe(false)) return failure(e, scope.caught);
  e->bindings.push_back(std::move(binding)); return 1;
}
// Evaluates or serializes named source, consuming only an exact Host-generated cache.
int ohjs_evaluate(Engine* e, const char* name, size_t name_length, const char* source,
                  size_t length, int mode, const char* cache, size_t cache_length, Value** output) {
  Scope scope(e); v8::ScriptOrigin origin(text(e,
      mode == 2 || cache_length ? "operit.compiled.js" : bytes(name, name_length)));
  if (mode == 2) e->compile_exception.Reset();
  auto* data = cache_length ? new v8::ScriptCompiler::CachedData(
      reinterpret_cast<const uint8_t*>(cache), cache_length) : nullptr;
  v8::ScriptCompiler::Source input(text(e, bytes(source, length)), origin, data);
  v8::Local<v8::UnboundScript> script;
  if (!v8::ScriptCompiler::CompileUnboundScript(e->isolate, &input,
      data ? v8::ScriptCompiler::kConsumeCodeCache : v8::ScriptCompiler::kEagerCompile).ToLocal(&script)) {
    if (mode == 2 && scope.caught.HasCaught() && !scope.caught.HasTerminated())
      e->compile_exception.Reset(e->isolate, scope.caught.Exception());
    return failure(e, scope.caught);
  }
  if (data && data->rejected) { e->error = "V8 rejected the Host JavaScript code cache"; return 0; }
  auto result = std::make_unique<Value>();
  if (mode == 2) {
    std::unique_ptr<v8::ScriptCompiler::CachedData> compiled(v8::ScriptCompiler::CreateCodeCache(script));
    if (!compiled) return failure(e, scope.caught);
    result->kind = 6; result->text.assign(reinterpret_cast<const char*>(compiled->data), compiled->length);
  } else {
    v8::Local<v8::Value> value;
    if (!script->BindToCurrentContext()->Run(scope.context).ToLocal(&value)) return failure(e, scope.caught);
    if (mode == 1) {
      if (!value->IsString()) { type_error(e, "JavaScript result must be a string"); return failure(e, scope.caught); }
      result->kind = 3; result->text = string(e, value);
    }
  }
  *output = result.release(); return 1;
}
// Invokes a required global lifecycle function with direct structured conversion.
int ohjs_call(Engine* e, const char* name, size_t length, const Value* arguments, Value** output) {
  Scope scope(e); v8::Local<v8::Value> target;
  if (!scope.context->Global()->Get(scope.context, text(e, bytes(name, length))).ToLocal(&target)) return failure(e, scope.caught);
  if (!target->IsFunction()) { type_error(e, "Required JavaScript function is not callable"); return failure(e, scope.caught); }
  std::vector<v8::Local<v8::Value>> values;
  for (const auto& argument : arguments->items) {
    v8::Local<v8::Value> value; if (!write(e, argument).ToLocal(&value)) return failure(e, scope.caught);
    values.push_back(value);
  }
  v8::Local<v8::Value> returned;
  if (!target.As<v8::Function>()->Call(scope.context, v8::Undefined(e->isolate), values.size(), values.data()).ToLocal(&returned)) return failure(e, scope.caught);
  auto result = std::make_unique<Value>(); std::vector<v8::Local<v8::Value>> parents; size_t nodes = 0;
  if (!read(e, returned, *result, parents, nodes)) return failure(e, scope.caught);
  if (result->kind == 7) {
    if (!returned->IsUndefined()) {
      type_error(e, "JavaScript lifecycle result must be a JSON-compatible value");
      return failure(e, scope.caught);
    }
    result->kind = 0;
  }
  *output = result.release(); return 1;
}
// Drains only this realm's explicit Promise queue.
int ohjs_jobs(Engine* e) {
  Scope scope(e); e->jobs->PerformCheckpoint(e->isolate);
  return scope.caught.HasCaught() || scope.caught.HasTerminated() ? failure(e, scope.caught) : 1;
}
// Settles an owned Promise once; retired execution ids remain harmless.
int ohjs_settle(Engine* e, uint64_t id, const Value* value, bool reject) {
  Scope scope(e); auto pending = e->promises.find(id); if (pending == e->promises.end()) return 1;
  auto resolver = pending->second.resolver.Get(e->isolate); e->promises.erase(pending);
  v8::Local<v8::Value> converted;
  {
    v8::TryCatch conversion(e->isolate);
    if (!write(e, *value).ToLocal(&converted)) {
      if (conversion.HasTerminated()) return failure(e, conversion);
      std::string message = conversion.HasCaught() ? string(e, conversion.Exception()) : "Host result conversion failed";
      conversion.Reset();
      converted = text(e, message);
      reject = true;
    }
  }
  auto settled = reject ? resolver->Reject(scope.context, converted) : resolver->Resolve(scope.context, converted);
  return settled.FromMaybe(false) ? 1 : failure(e, scope.caught);
}
// Rejects the Promise handles retained by one cancelled execution scope.
int ohjs_cancel(Engine* e, const char* owner, size_t length) {
  auto scope = bytes(owner, length); std::vector<uint64_t> ids;
  for (const auto& item : e->promises) if (item.second.scope == scope) ids.push_back(item.first);
  Value reason; reason.kind = 3; reason.text = "JavaScript execution was cancelled";
  for (auto id : ids) if (!ohjs_settle(e, id, &reason, true)) return 0;
  return 1;
}
}  // extern "C"
