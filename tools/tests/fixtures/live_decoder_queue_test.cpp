#include "../../../apps/flutter/thirdparty/fvp/lib/src/live_decoder.h"
#include "../../../apps/flutter/thirdparty/fvp/lib/src/live_annex_b.h"
#include <cassert>
#include <atomic>
#include <chrono>
#include <condition_variable>
#include <mutex>
#include <thread>

namespace {
std::atomic<int> notifications{0};
/// Models the nonblocking native listener without reentering the session mutex.
void progress() { ++notifications; }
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
    // Normal 30/15/8 FPS intervals and source-clock gaps do not imply local congestion.
    int decoded = 1;
    for (auto pts : {1033333LL, 1100000LL, 1225000LL, 9000000LL}) {
        assert(FvpLivePush(handle, bytes, 4, pts, false) == 0);
        wait(state, ++decoded);
        assert(!FvpLiveNeedsKey(handle));
    }
    // An unresolved prediction chain remains bounded even when input is consumed.
    for (int index = 0; index < 3; ++index) {
        assert(FvpLivePush(handle, bytes, 4, 10000000 + index, false) == 0);
        wait(state, ++decoded);
    }
    assert(FvpLivePush(handle, bytes, 4, 11000000, false) == 1);
    assert(FvpLiveNeedsKey(handle));
    assert(FvpLiveMetric(handle, 1) == 1);
    assert(FvpLiveMetric(handle, 2) == 8);
    { std::lock_guard lock(state.mutex); state.reportOutput = true; }
    assert(FvpLivePush(handle, bytes, 4, 12000000, true) == 0);
    wait(state, ++decoded);
    assert(FvpLiveQueued(handle) == 0);
    assert(FvpLivePush(handle, bytes, 4, 30000000, false) == 0);
    wait(state, ++decoded);
    fvp::live::suspend(handle);
    assert(fvp::live::exists(handle) && FvpLiveNeedsKey(handle));
    assert(FvpLivePush(handle, bytes, 4, 4000000, true) == 1);
    assert(FvpLiveRetired(handle) == 13);
    assert(fvp::live::attach(handle, std::make_unique<TestDecoder>(handle, state)));
    auto owned = FvpLiveAllocate(4);
    for (int index = 0; index < 4; ++index) owned[index] = bytes[index];
    assert(FvpLivePushOwned(handle, owned, 4, 4000000, true) == 0);
    wait(state, ++decoded);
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
    QueueState aged;
    assert(FvpLiveCreate(9));
    assert(fvp::live::attach(9, std::make_unique<TestDecoder>(9, aged)));
    FvpLiveObserve(9, progress);
    assert(notifications == 1);
    FvpLiveAcknowledge(9);
    assert(FvpLivePush(9, bytes, 4, 0, true) == 0);
    wait(aged, 1);
    // Wait until the worker publishes retirement, which follows decode completion.
    while (FvpLiveRetired(9) != 1) std::this_thread::yield();
    assert(notifications == 2);
    std::this_thread::sleep_for(std::chrono::milliseconds(280));
    assert(FvpLiveQueued(9) >= 250);
    assert(FvpLivePush(9, bytes, 4, 1, false) == 1);
    assert(FvpLiveNeedsKey(9) && FvpLiveMetric(9, 1) == 1);
    assert(notifications == 2); // Further progress is coalesced until acknowledgement.
    FvpLiveAcknowledge(9);
    fvp::live::presented(9, 0, false);
    assert(notifications == 3 && FvpLiveMetric(9, 5) == 1);
    FvpLiveObserve(9, nullptr);
    FvpLiveClose(9);
    assert(notifications == 3 && aged.destroyed == 1);
}
