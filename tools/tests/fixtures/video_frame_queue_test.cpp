#include "../../../apps/flutter/thirdparty/fvp/windows/video_frame_queue.h"
#include <array>
#include <atomic>
#include <cassert>
#include <cstdint>
#include <thread>

/// Verifies burst pacing, stale recovery and untorn GPU-slot ownership under concurrent work.
int main() {
    fvp::VideoFrameQueue queue;
    std::array<std::array<std::uint64_t, 64>, 3> slots{};
    assert(!queue.peek(0));
    slots[queue.writable()].fill(1); queue.publish(100);
    slots[queue.writable()].fill(2); queue.publish(101);
    assert(!queue.canWrite());
    assert(queue.peek(102) && slots[queue.readable()][0] == 1);
    queue.consume();
    assert(queue.canWrite());
    assert(queue.peek(102) && slots[queue.readable()][0] == 2);
    queue.consume();
    slots[queue.writable()].fill(3); queue.publish(103);
    assert(!queue.peek(50104) && queue.canWrite());

    constexpr std::uint64_t count = 200000;
    std::thread producer([&] {
        for (std::uint64_t sequence = 4; sequence <= count; ++sequence) {
            while (!queue.canWrite()) std::this_thread::yield();
            slots[queue.writable()].fill(sequence);
            queue.publish(50105);
        }
    });
    std::uint64_t previous = 3;
    while (previous < count) {
        if (!queue.peek(50105)) {
            std::this_thread::yield();
            continue;
        }
        const auto& frame = slots[queue.readable()];
        const auto sequence = frame[0];
        assert(sequence == previous + 1);
        for (const auto value : frame) assert(value == sequence);
        previous = sequence;
        queue.consume();
    }
    producer.join();
    assert(!queue.peek(50105));
}
