// Exercises the actual OHOS engine and C ABI under the target libc.
#include "../src/bridge.cc"
#include <thread>
#include <chrono>
#include <cstdlib>

namespace {
// Stops immediately on a contract violation, including in release builds.
void require(bool condition, const char* message) {
  if (!condition) { std::fprintf(stderr, "OHOS V8 contract failed: %s\n", message); std::abort(); }
}

struct Host { Engine* engine = nullptr; uint64_t promise = 0; size_t bytes = 0; };

// Implements test Host callbacks using the same ownership protocol as Rust.
int dispatch_test(void* owner, size_t binding, uint64_t promise, const char*, size_t,
                  const Value* arguments, Value** output) {
  auto* host = static_cast<Host*>(owner);
  if (binding == 4) {
    const auto& source = arguments->items[0].text;
    return ohjs_evaluate(host->engine, "cache", 5, source.data(), source.size(), 2, nullptr, 0, output);
  }
  auto result = std::make_unique<Value>();
  if (binding == 1) {
    host->promise = promise;
  } else if (binding == 2) {
    host->bytes = arguments->items[0].text.size();
    result->kind = 2; result->number = host->bytes;
  } else if (binding == 5) {
    result->kind = 3; result->text = "Host rejected submission";
    *output = result.release(); return 0;
  } else {
    require(arguments->items.size() == 1, "echo arity");
    *result = arguments->items[0];
  }
  *output = result.release(); return 1;
}

// Requires successful execution and preserves the engine diagnostic on failure.
void execute(Engine* engine, const std::string& source) {
  Value* result = nullptr;
  if (!ohjs_evaluate(engine, "test", 4, source.data(), source.size(), 0, nullptr, 0, &result)) {
    std::fprintf(stderr, "Script: %s\nError: %s\n", source.c_str(), engine->error.c_str());
    std::abort();
  }
  ohjs_value_drop(result);
}

// Asserts results inside JavaScript so proxy, Promise and exception semantics are covered.
void check(Engine* engine, const std::string& expression) {
  execute(engine, "if (!(" + expression + ")) throw Error('Host JS contract assertion failed');");
}
}  // namespace

// Runs the Host contract against the pinned ARM64 engine, then destroys every isolate.
int main() {
  Host host;
  host.engine = ohjs_create(&host, dispatch_test);
  auto* e = host.engine;
  require(ohjs_register(e, "echo", 4, 0, 0, nullptr, 0), "sync binding");
  require(ohjs_register(e, "submit", 6, 1, 1, nullptr, 0), "async binding");
  require(ohjs_register(e, "binary", 6, 2, 0, nullptr, 0), "binary binding");
  require(ohjs_register(e, "snapshot", 8, 3, 3, nullptr, 0), "snapshot binding");
  const std::string prefix = "(function(value){\n";
  require(ohjs_register(e, "factory", 7, 4, 4, prefix.data(), prefix.size()), "constructor binding");
  require(ohjs_register(e, "failSubmit", 10, 5, 1, nullptr, 0), "failed async binding");
  check(e, "echo({data:[1,true,null,'text'],toJSON(){throw Error('called')}}).data[3]==='text'");
  check(e, "Array.isArray(echo(new Proxy([1,2],{})))");
  execute(e, "var owned=snapshot({value:[1,2]});var result=echo(owned);if(result.value[1]!==2)throw Error('snapshot');");
  check(e, "(()=>{try{echo(owned)}catch(error){return error instanceof TypeError}return false})()");
  check(e, "(()=>{try{snapshot({get value(){throw Error('getter ran')}})}catch(error){return error instanceof TypeError}return false})()");
  execute(e, "var buffer=new Uint8Array([1,2,3]);if(binary(buffer)!==3||buffer.byteLength!==0)throw Error('transfer');");
  check(e, "factory('return value+2')(5)===7");
  check(e, "(()=>{try{factory('function {')}catch(error){return error instanceof SyntaxError}return false})()");
  check(e, "factory('return value*2')(8)===16");
  check(e, "new WebAssembly.Instance(new WebAssembly.Module(new Uint8Array([0,97,115,109,1,0,0,0,1,5,1,96,0,1,127,3,2,1,0,7,10,1,6,97,110,115,119,101,114,0,0,10,6,1,4,0,65,42,11]))).exports.answer()===42");
  execute(e, "var answer=null;submit('first',{value:1}).then(value=>answer=value);");
  Value answer; answer.kind=2; answer.number=42;
  require(ohjs_settle(e, host.promise, &answer, false), "settle Promise");
  require(ohjs_jobs(e), "Promise checkpoint");
  check(e, "answer===42");
  execute(e, "var cancelled=false;submit('cancel',{}).catch(error=>cancelled=true);");
  require(ohjs_cancel(e, "cancel", 6), "cancel Promise scope");
  require(ohjs_jobs(e), "cancel checkpoint");
  check(e, "cancelled");
  execute(e, "var failed=false;failSubmit('error',{}).catch(error=>failed=error==='Host rejected submission');");
  require(ohjs_jobs(e), "rejected submission checkpoint");
  check(e, "failed");
  execute(e, "for(let i=0;i<200;i++)snapshot({index:i});");
  { Scope scope(e); e->isolate->LowMemoryNotification(); }
  require(e->snapshots.size() <= 1, "abandoned snapshots are collected");
  std::thread cancellation([e] { std::this_thread::sleep_for(std::chrono::milliseconds(50)); ohjs_terminate(e); });
  Value* interrupted = nullptr;
  const std::string busy = "while(true){}";
  require(!ohjs_evaluate(e, "busy", 4, busy.data(), busy.size(), 0, nullptr, 0, &interrupted), "busy execution interrupted");
  cancellation.join();
  ohjs_resume(e);
  check(e, "factory('return value')(42)===42");
  ohjs_destroy(e);
  std::puts("OHOS V8 Host contracts passed");
}
