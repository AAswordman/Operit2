#pragma once
#include <cstddef>
#include <cstdint>
#include <vector>

namespace fvp::live {
struct Nal { const uint8_t* data; size_t size; };
/// Extracts NAL payloads from an already delimited Annex-B access unit.
inline std::vector<Nal> annexB(const uint8_t* data, size_t size) {
    std::vector<Nal> result;
    size_t begin = size;
    for (size_t i = 0; i + 2 < size;) {
        if (data[i] || data[i + 1] || (data[i + 2] != 1 &&
            (i + 3 >= size || data[i + 2] || data[i + 3] != 1))) { ++i; continue; }
        const auto prefix = data[i + 2] == 1 ? 3u : 4u;
        if (begin < i) result.push_back({data + begin, i - begin});
        i += prefix;
        begin = i;
    }
    if (begin < size) result.push_back({data + begin, size - begin});
    return result;
}
}
