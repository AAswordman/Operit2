#pragma once
#include <cstddef>
#include <cstdint>
#include <memory>

#ifdef _WIN32
#define FVP_LIVE_EXPORT extern "C" __declspec(dllexport)
#else
#define FVP_LIVE_EXPORT extern "C" __attribute__((visibility("default")))
#endif

namespace fvp::live {
/// Accepts complete Annex-B access units on a dedicated native worker.
class Decoder {
public:
    /// Releases codec resources after the worker has stopped.
    virtual ~Decoder() = default;
    /// Configures hardware decoding on the native worker thread.
    virtual bool open() = 0;
    /// Submits one access unit without container parsing or playback pacing.
    virtual bool decode(const uint8_t* data, size_t size, int64_t pts, bool key) = 0;
    /// Invalidates reference pictures and pending decoder output.
    virtual bool reset() = 0;
    /// Drains available output without waiting for another input packet.
    virtual bool poll() { return true; }
    /// Identifies the actual hardware backend.
    virtual const char* name() const = 0;
};
/// Reports whether a player belongs to an access-unit receiver.
bool exists(int64_t handle);
/// Installs a platform decoder before its first compressed frame arrives.
bool attach(int64_t handle, std::unique_ptr<Decoder> decoder);
/// Records output progress without moving decoded pixels across FFI.
void presented(int64_t handle, int64_t pts, bool submitted = true);
/// Propagates an asynchronous GPU presentation failure to the receiver owner.
void failed(int64_t handle);
/// Stops the decoder before its platform surface is destroyed.
void detach(int64_t handle);
/// Stops decoding while retaining identity for Surface recreation.
void suspend(int64_t handle);
}

/// Reserves receiver state before Flutter creates its platform texture.
FVP_LIVE_EXPORT bool FvpLiveCreate(int64_t handle);
/// Copies a compressed access unit into the bounded native input queue.
FVP_LIVE_EXPORT int FvpLivePush(int64_t handle, const uint8_t* data, int size, int64_t pts, bool key);
/// Allocates compressed packet memory using the receiver's own allocator.
FVP_LIVE_EXPORT uint8_t* FvpLiveAllocate(int size);
/// Takes ownership of a receiver-allocated compressed packet, including on rejection.
FVP_LIVE_EXPORT int FvpLivePushOwned(int64_t handle, uint8_t* data, int size, int64_t pts, bool key);
/// Requests a reference-picture reset and a fresh key frame.
FVP_LIVE_EXPORT void FvpLiveReset(int64_t handle);
/// Returns the local age of unresolved decoder input, or a negative value after a codec failure.
FVP_LIVE_EXPORT int FvpLiveQueued(int64_t handle);
/// Returns cumulative retired compressed inputs, including discarded prediction chains.
FVP_LIVE_EXPORT int64_t FvpLiveRetired(int64_t handle);
/// Reports whether a key frame is required after reset or queue overflow.
FVP_LIVE_EXPORT bool FvpLiveNeedsKey(int64_t handle);
/// Returns the installed hardware decoder name.
FVP_LIVE_EXPORT const char* FvpLiveBackend(int64_t handle);
/// Joins the worker and removes receiver state before texture release.
FVP_LIVE_EXPORT void FvpLiveClose(int64_t handle);

/// Installs a nonblocking callback; null unregisters before callback-owner destruction.
FVP_LIVE_EXPORT void FvpLiveObserve(int64_t handle, void (*callback)());
/// Rearms the coalesced callback before reading the current receiver state.
FVP_LIVE_EXPORT void FvpLiveAcknowledge(int64_t handle);
/// Reads output, reset, discarded-output and outstanding-input counters by index.
FVP_LIVE_EXPORT int64_t FvpLiveMetric(int64_t handle, int kind);
