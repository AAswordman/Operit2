#include "live_decoder.h"
#include <algorithm>
#include <chrono>
#include <condition_variable>
#include <cstdlib>
#include <cstring>
#include <deque>
#include <mutex>
#include <thread>
#include <unordered_map>
#include <utility>
#include <vector>

namespace {
struct Packet {
    std::unique_ptr<uint8_t, decltype(&std::free)> bytes{nullptr, &std::free};
    size_t size = 0;
    int64_t pts;
    bool key;
    int64_t ticket = 0;
};

/// Owns a bounded input queue and serializes every platform codec operation.
class Session {
public:
    /// Joins native work before releasing codec or presentation resources.
    ~Session() { stop(); }
    /// Starts the decoder only after its platform texture is attached.
    bool attach(std::unique_ptr<fvp::live::Decoder> value) {
        std::lock_guard lock(mutex);
        if (worker.joinable() || closing) return false;
        decoder = std::move(value);
        suspended = false;
        backend = decoder->name();
        worker = std::thread([this] { run(); });
        return true;
    }
    /// Closes admission and joins outside the state mutex.
    void stop() {
        std::lock_guard stopLock(stopMutex);
        {
            std::lock_guard lock(mutex);
            closing = true;
            ready.notify_all();
        }
        if (worker.joinable()) worker.join();
    }
    /// Retains receiver identity across a platform Surface recreation.
    void suspend() {
        stop();
        std::lock_guard lock(mutex);
        clear();
        closing = failed = false;
        suspended = true;
        resetRequested = false;
    }
    /// Rejects invalid input and recovers overload only at a complete key frame.
    int push(uint8_t* data, int size, int64_t pts, bool key) {
        std::unique_ptr<uint8_t, decltype(&std::free)> owned(data, &std::free);
        std::lock_guard lock(mutex);
        if (closing || failed || !data || size <= 0 || size > 8 * 1024 * 1024)
            return -1;
        if (suspended) { retireDiscarded(++accepted); return 1; }
        if (!worker.joinable()) return -1;
        // Never discard a predictive frame and continue decoding its dependents.
        if (outstanding.size() >= 8 || bytes + size > 8 * 1024 * 1024 ||
            (!outstanding.empty() && pts - outstanding.front() > 32000)) {
            clear();
            resetRequested = true;
        }
        const auto ticket = ++accepted;
        if (needsKey && !key) { retireDiscarded(ticket); return 1; }
        needsKey = false;
        packets.push_back({std::move(owned), size_t(size), pts, key, ticket});
        outstanding.push_back(pts);
        bytes += size;
        newest = pts;
        ready.notify_one();
        return 0;
    }
    /// Clears compressed references without blocking the Dart thread on a codec flush.
    void reset() {
        std::lock_guard lock(mutex);
        clear();
        resetRequested = true;
        ready.notify_one();
    }
    /// Measures accepted input against hardware decoder output in the source timeline.
    int queued() {
        std::lock_guard lock(mutex);
        if (failed) return -1;
        const auto first = outstanding.empty() ? newest : outstanding.front();
        return int(std::clamp<int64_t>((newest - first) / 1000, 0, 60000));
    }
    /// Reports released compressed input, independently of hardware output or physical presentation.
    int64_t retiredPackets() { std::lock_guard lock(mutex); return retired; }
    /// Records output progress under the same mutex as input accounting.
    void presented(int64_t pts) {
        std::lock_guard lock(mutex);
        output = std::max(output, pts);
        while (!outstanding.empty() && outstanding.front() <= pts) outstanding.pop_front();
    }
    /// Reads resynchronization state without crossing into the platform codec.
    bool waiting() { std::lock_guard lock(mutex); return needsKey; }
    /// Makes a render-thread failure visible without calling the codec from that thread.
    void fail() { std::lock_guard lock(mutex); failed = true; ready.notify_all(); }
    /// Returns a process-lifetime backend identifier.
    const char* name() { std::lock_guard lock(mutex); return backend; }
private:
    /// Discards a whole prediction chain and resets backlog accounting.
    void clear() {
        packets.clear();
        retireDiscarded(accepted);
        outstanding.clear();
        bytes = 0;
        newest = 0;
        output = -1;
        needsKey = true;
    }
    /// Defers discarded queued tickets until any older input currently in decode is released.
    void retireDiscarded(int64_t ticket) {
        discarded = std::max(discarded, ticket);
        if (!active) retired = std::max(retired, discarded);
    }
    /// Runs codec input and output independently from Flutter's UI isolate.
    void run() {
        bool ok = decoder->open();
        while (ok) {
            Packet packet{};
            bool resetCodec = false;
            {
                std::unique_lock lock(mutex);
                ready.wait_for(lock, std::chrono::milliseconds(1), [this] {
                    return closing || failed || resetRequested || !packets.empty();
                });
                if (closing) break;
                if (failed) { ok = false; break; }
                resetCodec = std::exchange(resetRequested, false);
                if (!packets.empty()) {
                    packet = std::move(packets.front());
                    packets.pop_front();
                    active = packet.ticket;
                    bytes -= packet.size;
                }
            }
            if (resetCodec) ok = decoder->reset();
            if (ok && packet.size)
                ok = decoder->decode(packet.bytes.get(), packet.size, packet.pts, packet.key);
            packet.bytes.reset();
            if (packet.ticket) {
                std::lock_guard lock(mutex);
                retired = std::max({retired, packet.ticket, discarded});
                active = 0;
            }
            if (ok) ok = decoder->poll();
        }
        decoder.reset(); // Platform resources, including COM, die on their owning worker.
        std::lock_guard lock(mutex);
        failed = !ok;
    }
    std::mutex mutex;
    std::mutex stopMutex;
    std::condition_variable ready;
    std::deque<Packet> packets;
    std::deque<int64_t> outstanding;
    std::unique_ptr<fvp::live::Decoder> decoder;
    std::thread worker;
    int64_t accepted = 0, retired = 0, discarded = 0, active = 0;
    size_t bytes = 0;
    int64_t newest = 0, output = -1;
    bool needsKey = true, resetRequested = false, closing = false, failed = false, suspended = false;
    const char* backend = "pending";
};
std::mutex sessionsMutex;
std::unordered_map<int64_t, std::shared_ptr<Session>> sessions;

/// Retains a session while a concurrent close removes its registry entry.
std::shared_ptr<Session> find(int64_t handle) {
    std::lock_guard lock(sessionsMutex);
    const auto it = sessions.find(handle);
    return it == sessions.end() ? nullptr : it->second;
}
}

/// Reserves a receiver before platform surface creation.
bool FvpLiveCreate(int64_t handle) {
    std::lock_guard lock(sessionsMutex);
    return handle && sessions.emplace(handle, std::make_shared<Session>()).second;
}
/// Submits one complete compressed access unit.
int FvpLivePush(int64_t handle, const uint8_t* data, int size, int64_t pts, bool key) {
    if (!data || size <= 0 || size > 8 * 1024 * 1024) return -1;
    const auto owned = FvpLiveAllocate(size);
    if (!owned) return -1;
    std::memcpy(owned, data, size);
    return FvpLivePushOwned(handle, owned, size, pts, key);
}
/// Allocates packet memory in the same runtime that releases it on the worker.
uint8_t* FvpLiveAllocate(int size) {
    if (size <= 0 || size > 8 * 1024 * 1024) return nullptr;
    return static_cast<uint8_t*>(std::malloc(size));
}
/// Accepts Dart's transferred allocation without another native packet copy.
int FvpLivePushOwned(int64_t handle, uint8_t* data, int size, int64_t pts, bool key) {
    const auto session = find(handle);
    if (!session) { std::free(data); return -1; }
    return session->push(data, size, pts, key);
}
/// Invalidates the receiver prediction chain.
void FvpLiveReset(int64_t handle) { if (auto session = find(handle)) session->reset(); }
/// Returns compressed input backlog or a hardware codec failure.
int FvpLiveQueued(int64_t handle) { const auto session = find(handle); return session ? session->queued() : -1; }
/// Returns cumulative released input tickets, including complete chains discarded during reset.
int64_t FvpLiveRetired(int64_t handle) { const auto session = find(handle); return session ? session->retiredPackets() : 0; }
/// Reports whether the receiver needs an IDR.
bool FvpLiveNeedsKey(int64_t handle) { const auto session = find(handle); return session && session->waiting(); }
/// Identifies the attached platform decoder.
const char* FvpLiveBackend(int64_t handle) { const auto session = find(handle); return session ? session->name() : "closed"; }
/// Stops decoding before the texture owner releases its surface.
void FvpLiveClose(int64_t handle) {
    std::shared_ptr<Session> session;
    {
        std::lock_guard lock(sessionsMutex);
        if (auto it = sessions.find(handle); it != sessions.end()) {
            session = std::move(it->second);
            sessions.erase(it);
        }
    }
    if (session) session->stop();
}
namespace fvp::live {
/// Distinguishes live receivers from ordinary MDK file playback.
bool exists(int64_t handle) { return bool(find(handle)); }
/// Starts the platform codec behind an already registered Flutter texture.
bool attach(int64_t handle, std::unique_ptr<Decoder> decoder) {
    const auto session = find(handle);
    return session && session->attach(std::move(decoder));
}
/// Publishes hardware output progress to the congestion controller.
void presented(int64_t handle, int64_t pts) { if (auto session = find(handle)) session->presented(pts); }
/// Routes asynchronous texture failures through the same native error state as codec failures.
void failed(int64_t handle) { if (auto session = find(handle)) session->fail(); }
/// Stops a receiver before surface destruction.
void detach(int64_t handle) { FvpLiveClose(handle); }
/// Pauses native decoding while retaining identity for a recreated platform Surface.
void suspend(int64_t handle) { if (auto session = find(handle)) session->suspend(); }
}
