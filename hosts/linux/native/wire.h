#pragma once
#include <cstdint>
#include <stdexcept>
#include <string>
#include <vector>

namespace operit {
using Bytes = std::vector<uint8_t>;
/// Appends an explicitly little-endian integer without native structure
/// padding.
inline void integer(Bytes &bytes, uint64_t value, unsigned count) {
  for (unsigned i = 0; i < count; ++i)
    bytes.push_back((value >> (8 * i)) & 255);
}
/// Encodes one complete access unit using the shared ODV2 video contract.
inline Bytes video_packet(uint32_t width, uint32_t height, uint64_t sequence,
                          uint64_t pts, bool key, uint64_t epoch,
                          const uint8_t *data, size_t size) {
  if (size == 0 || size > 8 * 1024 * 1024)
    throw std::runtime_error(
        "Hardware encoder returned an invalid access unit size");
  Bytes bytes{'O', 'D', 'V', '2'};
  bytes.reserve(size + 60);
  integer(bytes, 1, 4);
  integer(bytes, 48 + size, 4);
  integer(bytes, width, 4);
  integer(bytes, height, 4);
  integer(bytes, epoch, 8);
  integer(bytes, 0, 4);
  integer(bytes, 1, 4);
  integer(bytes, sequence, 8);
  integer(bytes, pts, 8);
  integer(bytes, key ? 1 : 0, 4);
  integer(bytes, size, 4);
  bytes.insert(bytes.end(), data, data + size);
  return bytes;
}
/// Preserves a native encoder diagnostic as a bounded control frame on its
/// video stream.
inline Bytes video_error(const std::string &json) {
  if (json.size() > 64 * 1024)
    throw std::runtime_error("Native video error exceeds protocol limit");
  Bytes bytes{'O', 'D', 'V', '2'};
  integer(bytes, 0, 4);
  integer(bytes, json.size(), 4);
  bytes.insert(bytes.end(), json.begin(), json.end());
  return bytes;
}
} // namespace operit
