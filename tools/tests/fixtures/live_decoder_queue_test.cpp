#include "../../../apps/flutter/thirdparty/fvp/lib/src/live_decoder.h"
#include "../../../apps/flutter/thirdparty/fvp/lib/src/live_annex_b.h"
#include <cassert>
#include <chrono>
#include <condition_variable>
#include <mutex>

namespace {
struct QueueState {
    std::mutex mutex;
    std::condition_variable ready;
    int frames = 0, resets = 0, destroyed = 0;
    bool reportOutput = false;
};
/// Exercises ownership and recovery independently of any platform hardware codec.
class TestDecoder final : public fvp::live::Decoder {
public:
    /// Retains observable test state until the native worker exits.
    TestDecoder(int64_t handle, QueueState& state) : handle_(handle), state_(state) {}
    /// Confirms codec destruction completes before close returns.
    ~TestDecoder() override { std::lock_guard lock(state_.mutex); ++state_.destroyed; }
    /// Accepts initialization without allocating a platform codec.
    bool open() override { return true; }
    /// Records decoded input and optionally publishes output progress.
    bool decode(const uint8_t* bytes, size_t size, int64_t pts, bool) override {
        assert(size == 4 && bytes[0] == 0 && bytes[3] == 1);
        std::lock_guard lock(state_.mutex);
        if (state_.reportOutput) fvp::live::presented(handle_, pts);
        ++state_.frames;
        state_.ready.notify_all();
        return true;
    }
    /// Records a prediction flush after a discarded dependency chain.
    bool reset() override { std::lock_guard lock(state_.mutex); ++state_.resets; return true; }
    /// Supplies a stable backend identifier for FFI lifetime checks.
    const char* name() const override { return "test"; }
private:
    int64_t handle_;
    QueueState& state_;
};
/// Waits for native input consumption without relying on scheduling sleeps.
void wait(QueueState& state, int count) {
    std::unique_lock lock(state.mutex);
    assert(state.ready.wait_for(lock, std::chrono::seconds(2), [&] { return state.frames >= count; }));
}
}

/// Checks bounded backlog, key-frame recovery, surface recreation and owned input lifetime.
int main() {
    const uint8_t bytes[] = {0, 0, 0, 1};
    const uint8_t annex[] = {0, 0, 0, 1, 0x67, 0x11, 0, 0, 1, 0x68, 0x22};
    const auto nals = fvp::live::annexB(annex, sizeof(annex));
    assert(nals.size() == 2 && nals[0].size == 2 && nals[1].size == 2);
    assert(fvp::live::annexB(bytes, sizeof(bytes)).empty());
    assert(!FvpLiveAllocate(0) && !FvpLiveAllocate(8 * 1024 * 1024 + 1));
    QueueState state;
    constexpr int64_t handle = 7;
    assert(FvpLiveCreate(handle));
    assert(!FvpLiveCreate(handle));
    assert(fvp::live::attach(handle, std::make_unique<TestDecoder>(handle, state)));
    assert(FvpLivePush(handle, bytes, 4, 1000000, false) == 1);
    assert(FvpLivePush(handle, bytes, 4, 1000000, true) == 0);
    wait(state, 1);
    assert(FvpLivePush(handle, bytes, 4, 1010000, false) == 0);
    wait(state, 2);
    assert(FvpLiveQueued(handle) == 10);
    // Even when the worker drains input, unresolved hardware output stays bounded.
    assert(FvpLivePush(handle, bytes, 4, 1040000, false) == 1);
    assert(FvpLiveNeedsKey(handle));
    assert(FvpLivePush(handle, bytes, 4, 1050000, false) == 1);
    assert(FvpLivePush(handle, bytes, 4, 1060000, true) == 0);
    wait(state, 3);
    { std::lock_guard lock(state.mutex); assert(state.resets >= 1); state.reportOutput = true; }
    assert(FvpLivePush(handle, bytes, 4, 1070000, false) == 0);
    wait(state, 4);
    assert(FvpLiveQueued(handle) == 0);
    // A static desktop can leave long timestamp gaps without creating a false backlog.
    assert(FvpLivePush(handle, bytes, 4, 3000000, false) == 0);
    wait(state, 5);
    fvp::live::suspend(handle);
    assert(fvp::live::exists(handle) && FvpLiveNeedsKey(handle));
    assert(FvpLivePush(handle, bytes, 4, 4000000, true) == 1);
    assert(FvpLiveRetired(handle) == 9);
    assert(fvp::live::attach(handle, std::make_unique<TestDecoder>(handle, state)));
    auto owned = FvpLiveAllocate(4);
    for (int index = 0; index < 4; ++index) owned[index] = bytes[index];
    assert(FvpLivePushOwned(handle, owned, 4, 4000000, true) == 0);
    wait(state, 6);
    FvpLiveClose(handle);
    assert(state.destroyed == 2);
    assert(!fvp::live::exists(handle));
    assert(FvpLivePush(handle, bytes, 4, 5000000, true) == -1);
    FvpLiveClose(handle);
    QueueState failure;
    assert(FvpLiveCreate(8));
    assert(fvp::live::attach(8, std::make_unique<TestDecoder>(8, failure)));
    fvp::live::failed(8);
    assert(FvpLiveQueued(8) == -1);
    FvpLiveClose(8);
    assert(failure.destroyed == 1);
}
