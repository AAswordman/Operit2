#include "desktop.h"
#include <csignal>
#include <iostream>
#include <stdexcept>
#include <unistd.h>

namespace operit {
/// Transfers a GLib-owned string into standard C++ storage.
std::string owned_text(char *value) {
  std::string result = value ? value : "";
  g_free(value);
  return result;
}
/// Preserves the platform's actual error at the native boundary.
void check_error(GError *error) {
  if (!error)
    return;
  std::string message = error->message;
  g_error_free(error);
  throw std::runtime_error(message);
}
/// Writes one bounded frame atomically relative to other provider threads.
void output(uint32_t kind, uint64_t id, const Bytes &bytes) {
  static std::mutex writer;
  if (bytes.size() > 16 * 1024 * 1024)
    throw std::runtime_error("Native output exceeds protocol limit");
  Bytes header{'O', 'L', 'U', '1'};
  integer(header, kind, 4);
  integer(header, id, 8);
  integer(header, bytes.size(), 4);
  std::lock_guard<std::mutex> guard(writer);
  const Bytes *parts[] = {&header, &bytes};
  for (const auto *part : parts) {
    size_t position = 0;
    while (position < part->size()) {
      ssize_t count = write(STDOUT_FILENO, part->data() + position,
                            part->size() - position);
      if (count < 0 && errno == EINTR)
        continue;
      if (count <= 0)
        _exit(0);
      position += static_cast<size_t>(count);
    }
  }
}
/// Encodes only small command metadata as JSON.
void reply(uint64_t id, const Json &value) {
  const auto text = value.dump();
  output(0, id, Bytes(text.begin(), text.end()));
}
/// Selects the actual desktop backend at the Linux Host boundary.
bool wayland() {
  const char *session = std::getenv("XDG_SESSION_TYPE");
  return (session && std::string(session) == "wayland") ||
         std::getenv("WAYLAND_DISPLAY");
}
} // namespace operit

/// Runs one authorization owner with independent bounded native video workers.
int main(int argc, char **argv) {
  using namespace operit;
  signal(SIGPIPE, SIG_IGN);
  XInitThreads();
  gst_init(nullptr, nullptr);
  if (argc == 3 && std::string(argv[1]) == "--preview")
    return run_preview(argv[2]);
  Desktop desktop;
  std::map<uint64_t, std::unique_ptr<Video>> videos;
  uint64_t next_video = 0;
  std::string line;
  while (std::getline(std::cin, line)) {
    uint64_t request_id = 0;
    try {
      if (line.size() > 1024 * 1024)
        throw std::runtime_error("Native command exceeds size limit");
      Json request = Json::parse(line);
      request_id = request.at("id").get<uint64_t>();
      const auto operation = request.at("operation").get<std::string>();
      const auto &parameters = request.at("parameters");
      Json result;
      if (operation == "open_surface_video") {
        if (videos.size() >= 4)
          throw std::runtime_error(
              "This device already has four live video viewers");
        auto id = ++next_video;
        auto video = std::make_unique<Video>(desktop, id, parameters);
        result = video->description();
        videos.emplace(id, std::move(video));
      } else if (operation == "start_surface_video" ||
                 operation == "update_surface_video" ||
                 operation == "close_surface_video") {
        auto id = std::stoull(parameters.at("session_id").get<std::string>());
        auto it = videos.find(id);
        if (it == videos.end())
          throw std::runtime_error("The native video session has ended");
        if (operation == "start_surface_video")
          it->second->start();
        else if (operation == "update_surface_video")
          it->second->update(parameters.at("feedback"));
        else
          videos.erase(it);
        result = Json::object();
      } else
        result = desktop.invoke(operation, parameters);
      reply(request_id, {{"result", result}});
    } catch (const std::exception &error) {
      reply(request_id, {{"error", error.what()}});
    }
  }
  desktop.release();
  videos.clear();
  return 0;
}
