#include "wire.h"
#include <iostream>
#include <limits>
/// Exercises the production native encoders without opening a desktop or a
/// hardware codec.
int main() {
  operit::Bytes payload;
  for (unsigned i = 0; i < 256; ++i)
    payload.push_back(i);
  auto packet = operit::video_packet(
      1920, 1080, std::numeric_limits<uint64_t>::max(), uint64_t(1) << 60, true,
      uint64_t(1) << 63, payload.data(), payload.size());
  std::cout.write(reinterpret_cast<const char *>(packet.data()), packet.size());
  auto error = operit::video_error("{\"error\":\"native encoder 中文\"}");
  std::cout.write(reinterpret_cast<const char *>(error.data()), error.size());
  for (size_t size : {size_t(0), size_t(8 * 1024 * 1024 + 1)}) {
    try {
      operit::video_packet(1, 1, 1, 1, true, 1, nullptr, size);
      return 1;
    } catch (const std::runtime_error &) {
    }
  }
  return 0;
}
