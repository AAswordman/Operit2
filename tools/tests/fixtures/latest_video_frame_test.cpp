#include "../../../apps/flutter/thirdparty/fvp/windows/latest_frame.h"
#include <array>
#include <atomic>
#include <cassert>
#include <cstdint>
#include <thread>

/// Verifies coalescing, retained frames and slot ownership under concurrent access.
int main() {
    fvp::LatestFrame exchange;
    std::array<std::array<std::uint64_t, 64>, 3> slots{};
    assert(!exchange.consume());
    slots[exchange.writable()].fill(1);
    exchange.publish();
    slots[exchange.writable()].fill(2);
    exchange.publish();
    assert(exchange.consume());
    assert(slots[exchange.readable()][0] == 2);
    const auto retained = exchange.readable();
    assert(!exchange.consume() && exchange.readable() == retained);

    constexpr std::uint64_t count = 200000;
    std::atomic<bool> finished{false};
    std::thread producer([&] {
        for (std::uint64_t sequence = 3; sequence <= count; ++sequence) {
            slots[exchange.writable()].fill(sequence);
            exchange.publish();
        }
        finished.store(true, std::memory_order_release);
    });
    std::uint64_t previous = 2;
    while (previous < count) {
        if (!exchange.consume()) {
            if (finished.load(std::memory_order_acquire)) {
                if (!exchange.consume()) break;
            } else {
                std::this_thread::yield();
                continue;
            }
        }
        const auto& frame = slots[exchange.readable()];
        const auto sequence = frame[0];
        assert(sequence > previous);
        for (const auto value : frame) assert(value == sequence);
        previous = sequence;
    }
    producer.join();
    assert(previous == count);
}
