#pragma once
#include <atomic>

namespace fvp {
/// Exchanges three fixed slots between one video producer and one raster consumer.
class LatestFrame {
public:
    /// Returns the producer-owned slot, which the consumer cannot currently access.
    unsigned writable() const { return back_; }

    /// Publishes a completed frame and reclaims the previous unconsumed slot.
    void publish() {
        back_ = middle_.exchange(back_ | dirty_, std::memory_order_acq_rel) & indexMask_;
    }

    /// Takes only the latest completed frame without waiting for producer work.
    bool consume() {
        if (!(middle_.load(std::memory_order_acquire) & dirty_)) return false;
        front_ = middle_.exchange(front_, std::memory_order_acq_rel) & indexMask_;
        return true;
    }

    /// Returns the retained consumer slot until the next completed frame is taken.
    unsigned readable() const { return front_; }

private:
    static_assert(std::atomic<unsigned>::is_always_lock_free);
    static constexpr unsigned dirty_ = 4, indexMask_ = 3;
    std::atomic<unsigned> middle_{1};
    unsigned back_ = 2;
    unsigned front_ = 0;
};
}
