#pragma once
#include "wire.h"
#include <X11/Xlib.h>
#include <X11/Xutil.h>
#include <X11/extensions/XShm.h>
#include <atomic>
#include <atspi/atspi.h>
#include <chrono>
#include <condition_variable>
#include <functional>
#include <gio/gunixfdlist.h>
#include <gst/app/gstappsink.h>
#include <gst/app/gstappsrc.h>
#include <gtk/gtk.h>
#include <map>
#include <memory>
#include <mutex>
#include <nlohmann/json.hpp>
#include <set>
#include <string>
#include <thread>
#include <vector>

namespace operit {
using Json = nlohmann::json;
/// Returns owned text from a GLib allocation.
std::string owned_text(char *value);
/// Throws a contextual native error and releases the GLib error allocation.
void check_error(GError *error);
/// Produces framed replies shared by command and native video threads.
void output(uint32_t kind, uint64_t id, const Bytes &bytes);
/// Encodes a JSON control response without passing compressed data through
/// JSON.
void reply(uint64_t id, const Json &value);
/// Tests the session type once within the Linux platform boundary.
bool wayland();
/// Runs an isolated native window preview whose stdin owns its exact lifetime.
int run_preview(const Json &target);

struct Rect {
  int x = 0, y = 0, width = 0, height = 0;
};
struct SourceGeometryChanged : std::runtime_error {
  /// Identifies a native source resize without interpreting error strings.
  SourceGeometryChanged()
      : std::runtime_error(
            "Surface geometry changed; reopen the video session") {}
};
struct Accessible {
  AtspiAccessible *app = nullptr;
  AtspiAccessible *window = nullptr;
  std::string id;
  Accessible() = default;
  Accessible(const Accessible &) = delete;
  Accessible &operator=(const Accessible &) = delete;
  Accessible(Accessible &&other) noexcept;
  ~Accessible();
};
/// Owns one desktop-portal remote-desktop session shared by capture and input.
class Portal {
public:
  Portal();
  ~Portal();
  void ensure();
  void motion(double x, double y);
  void button(int code, bool down);
  void key(int code, bool down);
  void scroll(double dx, double dy);
  int remote_fd();
  uint32_t node = 0;
  Rect bounds;

private:
  GDBusConnection *bus_ = nullptr;
  std::string session_;
  Rect logical_;
  Json request(const char *interface, const char *method,
               const std::function<GVariant *(GVariant *)> &parameters,
               const std::function<void(GVariantBuilder &)> &options);
  void notify(const char *method, GVariant *parameters);
};

/// Owns exact XComposite pixmaps and shared-memory pixels without Python or
/// per-frame copies.
class Capture {
public:
  explicit Capture(const Json &target);
  ~Capture();
  GstBuffer *frame();
  /// Returns the exact client owned by this capture for explicit user menu
  /// actions.
  Window native_window() const { return window_; }
  Rect bounds;

private:
  Display *display_ = nullptr;
  Window window_ = 0;
  Pixmap pixmap_ = 0;
  XImage *image_ = nullptr;
  XShmSegmentInfo shm_{};
  bool attached_ = false, redirected_ = false;
};

/// Provides native discovery, accessibility, screenshots and explicit-target
/// input.
class Desktop {
public:
  Desktop();
  ~Desktop();
  Json invoke(const std::string &operation, const Json &parameters);
  Json displays();
  Accessible selected(const Json &id);
  Rect target_bounds(const Json &target);
  Window target_window(const Json &target);
  Json screenshot(const Json &target, int max_width, int quality, bool png);
  void release();
  Portal portal;

private:
  Display *display_ = nullptr;
  int preview_pid_ = 0, preview_input_ = -1;
  std::string preview_id_;
  Window clipboard_window_ = 0;
  Atom clipboard_atom_ = None, targets_atom_ = None, utf8_atom_ = None;
  std::string clipboard_text_;
  Window input_window_ = 0;
  bool input_browser_ = false;
  std::string input_target_;
  Rect input_bounds_;
  bool input_bounds_valid_ = false;
  std::set<int> keys_, buttons_;
  Display *display();
  void input(const Json &target, const Json &events);
  void type_text(const std::string &text);
  bool serve_clipboard_requests();
  void text(const Json &target, const std::string &text, bool replace,
            const Json &resource);
  void action(const std::string &operation, const Json &parameters);
  void show_preview(const Json &target);
  void stop_preview();
};

/// Keeps a hardware pipeline and bounded receiver-credit state for one video
/// viewer.
class Video {
public:
  Video(Desktop &desktop, uint64_t id, const Json &parameters);
  ~Video();
  Json description() const;
  void start();
  void update(const Json &feedback);

private:
  uint64_t id_, sequence_ = 0, retired_ = 0, epoch_ = 1;
  Rect source_;
  int width_ = 0, height_ = 0, fps_ = 0, bitrate_ = 0;
  std::string encoder_name_;
  GstElement *pipeline_ = nullptr;
  GstElement *encoder_ = nullptr;
  GstElement *source_element_ = nullptr;
  GstElement *sink_ = nullptr;
  std::unique_ptr<Capture> capture_;
  int pipewire_fd_ = -1;
  std::atomic<bool> stop_{false};
  bool started_ = false, paused_ = true, reset_ = true, key_ = true;
  std::mutex mutex_;
  std::condition_variable changed_;
  std::thread thread_;
  std::chrono::steady_clock::time_point last_feedback_ =
      std::chrono::steady_clock::now();
  void run();
};
} // namespace operit
