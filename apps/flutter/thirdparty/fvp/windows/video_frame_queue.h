#pragma once
#include <array>
#include <atomic>
#include <cstdint>

namespace fvp {
/// Buffers at most two decoded pictures for raster pacing without waiting on either thread.
class VideoFrameQueue {
public:
    /// Checks capacity before the producer begins GPU conversion.
    bool canWrite() const { return write_ - read_.load(std::memory_order_acquire) < 2; }

    /// Returns a producer-owned surface outside the published queue.
    unsigned writable() const { return static_cast<unsigned>(write_ % 3); }

    /// Publishes GPU commands and their local arrival time with release ordering.
    void publish(int64_t nowUs) {
        times_[writable()] = nowUs;
        published_.store(++write_, std::memory_order_release);
    }

    /// Discards stale decoded pictures after a stalled raster consumer resumes.
    bool peek(int64_t nowUs) {
        while (front_ != published_.load(std::memory_order_acquire)) {
            if (nowUs - times_[readable()] <= 50000) return true;
            consume();
        }
        return false;
    }

    /// Returns the oldest ready picture without giving its surface back to the producer.
    unsigned readable() const { return static_cast<unsigned>(front_ % 3); }

    /// Releases a surface only after the raster copy enters the protected GPU command stream.
    void consume() { read_.store(++front_, std::memory_order_release); }

private:
    static_assert(std::atomic<uint64_t>::is_always_lock_free);
    uint64_t write_ = 0, front_ = 0;
    std::atomic<uint64_t> read_{0}, published_{0};
    std::array<int64_t, 3> times_{};
};
}
