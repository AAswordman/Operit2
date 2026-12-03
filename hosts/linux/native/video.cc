#include "desktop.h"
#include <algorithm>
#include <chrono>
#include <gst/video/video-event.h>
#include <stdexcept>
#include <unistd.h>

namespace operit {
namespace {
/// Finds hardware registered by GStreamer's actual device probes, without
/// software substitution.
std::string hardware_encoder() {
  auto *va = gst_element_factory_find("vah264enc");
  auto *nv = gst_element_factory_find("nvh264enc");
  std::string result;
  if (va && nv)
    result = gst_plugin_feature_get_rank(GST_PLUGIN_FEATURE(va)) >=
                     gst_plugin_feature_get_rank(GST_PLUGIN_FEATURE(nv))
                 ? "vah264enc"
                 : "nvh264enc";
  else if (va)
    result = "vah264enc";
  else if (nv)
    result = "nvh264enc";
  if (va)
    gst_object_unref(va);
  if (nv)
    gst_object_unref(nv);
  if (result.empty())
    throw std::runtime_error(
        "No supported hardware H.264 encoder is available; check GPU "
        "video-encode support and its system driver");
  return result;
}
/// Reads and preserves a native media pipeline failure instead of reporting a
/// closed channel.
void check_pipeline(GstElement *pipeline) {
  auto *bus = gst_element_get_bus(pipeline);
  auto *message = gst_bus_pop_filtered(
      bus, static_cast<GstMessageType>(GST_MESSAGE_ERROR | GST_MESSAGE_EOS));
  gst_object_unref(bus);
  if (!message)
    return;
  std::string diagnostic = "The native capture source has ended";
  if (GST_MESSAGE_TYPE(message) == GST_MESSAGE_ERROR) {
    GError *error = nullptr;
    gchar *debug = nullptr;
    gst_message_parse_error(message, &error, &debug);
    diagnostic = error ? error->message : "Native video pipeline failed";
    if (debug)
      diagnostic += " (" + std::string(debug) + ")";
    if (error)
      g_error_free(error);
    g_free(debug);
  }
  gst_message_unref(message);
  throw std::runtime_error(diagnostic);
}
} // namespace
/// Opens the exact source and one hardware pipeline with bounded encoder and
/// receiver queues.
Video::Video(Desktop &desktop, uint64_t id, const Json &parameters) : id_(id) {
  try {
    auto config = parameters.at("config");
    fps_ = config.at("fps");
    bitrate_ = config.at("bitrateKbps");
    int maximum = config.at("maxWidth");
    if (fps_ < 1 || fps_ > 120 || bitrate_ < 1 || bitrate_ > 200000 ||
        maximum < 2 || maximum > 8192)
      throw std::runtime_error("Invalid native video budget");
    auto target = parameters.value("target_window_id", Json(nullptr));
    source_ = desktop.target_bounds(target);
    width_ = std::min(source_.width, maximum) & ~1;
    height_ = std::max(2, source_.height * width_ / source_.width) & ~1;
    encoder_name_ = hardware_encoder();
    std::string launch;
    if (wayland()) {
      pipewire_fd_ = desktop.portal.remote_fd();
      launch = "pipewiresrc fd=" + std::to_string(pipewire_fd_) +
               " path=" + std::to_string(desktop.portal.node) +
               " do-timestamp=true ! queue max-size-buffers=1 max-size-bytes=0 "
               "max-size-time=0 leaky=downstream ! videorate drop-only=true ! "
               "capsfilter name=rate ";
    } else {
      capture_ = std::make_unique<Capture>(target);
      source_ = capture_->bounds;
      launch = "appsrc name=source is-live=true format=time block=true "
               "max-buffers=1 caps=video/x-raw,format=BGRx,width=" +
               std::to_string(source_.width) +
               ",height=" + std::to_string(source_.height) +
               ",framerate=" + std::to_string(fps_) + "/1 ";
    }
    if (encoder_name_ == "vah264enc")
      launch +=
          "! vapostproc ! video/x-raw(memory:VAMemory),format=NV12,width=" +
          std::to_string(width_) + ",height=" + std::to_string(height_) +
          " ! vah264enc name=encoder b-frames=0 key-int-max=60 bitrate=" +
          std::to_string(bitrate_);
    else
      launch += "! cudaupload ! cudaconvert ! cudascale ! "
                "video/x-raw(memory:CUDAMemory),format=NV12,width=" +
                std::to_string(width_) + ",height=" + std::to_string(height_) +
                " ! nvh264enc name=encoder zerolatency=true "
                "gop-size=60 bitrate=" +
                std::to_string(bitrate_);
    launch += " ! h264parse config-interval=-1 ! "
              "video/x-h264,stream-format=byte-stream,alignment=au ! appsink "
              "name=sink sync=false max-buffers=1 drop=false";
    GError *error = nullptr;
    pipeline_ = gst_parse_launch(launch.c_str(), &error);
    check_error(error);
    if (!pipeline_)
      throw std::runtime_error(
          "Could not construct the native hardware pipeline");
    encoder_ = gst_bin_get_by_name(GST_BIN(pipeline_), "encoder");
    if (encoder_name_ == "nvh264enc" &&
        g_object_class_find_property(G_OBJECT_GET_CLASS(encoder_), "bframes"))
      g_object_set(encoder_, "bframes", 0u, nullptr);
    sink_ = gst_bin_get_by_name(GST_BIN(pipeline_), "sink");
    source_element_ = gst_bin_get_by_name(GST_BIN(pipeline_), "source");
    if (gst_element_set_state(pipeline_, GST_STATE_READY) ==
        GST_STATE_CHANGE_FAILURE) {
      check_pipeline(pipeline_);
      throw std::runtime_error("The GPU encoder could not initialize");
    }
  } catch (...) {
    if (pipeline_)
      gst_element_set_state(pipeline_, GST_STATE_NULL);
    if (encoder_)
      gst_object_unref(encoder_);
    if (sink_)
      gst_object_unref(sink_);
    if (source_element_)
      gst_object_unref(source_element_);
    if (pipeline_)
      gst_object_unref(pipeline_);
    if (pipewire_fd_ >= 0)
      close(pipewire_fd_);
    throw;
  }
}
/// Stops capture before joining and releasing any native encoder or
/// shared-memory resources.
Video::~Video() {
  stop_ = true;
  changed_.notify_all();
  if (pipeline_)
    gst_element_set_state(pipeline_, GST_STATE_NULL);
  if (thread_.joinable())
    thread_.join();
  if (encoder_)
    gst_object_unref(encoder_);
  if (sink_)
    gst_object_unref(sink_);
  if (source_element_)
    gst_object_unref(source_element_);
  if (pipeline_)
    gst_object_unref(pipeline_);
  if (pipewire_fd_ >= 0)
    close(pipewire_fd_);
}
/// Reports the actual encoder and the unscaled native coordinate space.
Json Video::description() const {
  return {{"sessionId", std::to_string(id_)},
          {"codec", "h264"},
          {"encoder", encoder_name_},
          {"cursorMode", wayland() ? "embedded" : "none"},
          {"width", width_},
          {"height", height_},
          {"sourceWidth", source_.width},
          {"sourceHeight", source_.height}};
}
/// Attaches exactly one output worker while keeping native command processing
/// independent.
void Video::start() {
  if (started_)
    throw std::runtime_error("Native video already has an output subscriber");
  started_ = true;
  thread_ = std::thread([this] { run(); });
}
/// Validates monotonic retirement and updates the encoder's independent
/// receiver-credit window.
void Video::update(const Json &feedback) {
  std::lock_guard<std::mutex> guard(mutex_);
  uint64_t retired = feedback.at("acknowledgedSequence");
  int fps = feedback.at("fps"), bitrate = feedback.at("bitrateKbps");
  if (retired < retired_ || retired > sequence_)
    throw std::runtime_error("Invalid native video acknowledgement");
  if (fps < 1 || fps > 120 || bitrate < 1 || bitrate > 200000)
    throw std::runtime_error("Invalid native encoder feedback budget");
  retired_ = retired;
  last_feedback_ = std::chrono::steady_clock::now();
  fps_ = fps;
  bitrate_ = bitrate;
  paused_ = feedback.at("paused");
  if (feedback.at("discardPending").get<bool>()) {
    ++epoch_;
    reset_ = true;
    key_ = true;
  }
  key_ |= feedback.at("requestKeyFrame").get<bool>();
  changed_.notify_all();
}
/// Captures only while the receiver has credits and emits complete hardware
/// access units.
void Video::run() {
  auto start = std::chrono::steady_clock::now();
  bool playing = false, waiting_key = true;
  int applied_fps = 0, applied_bitrate = 0;
  try {
    while (!stop_) {
      int fps, bitrate;
      bool request_key, reset;
      uint64_t capture_epoch;
      {
        std::unique_lock<std::mutex> guard(mutex_);
        if (std::chrono::steady_clock::now() - last_feedback_ >
            std::chrono::seconds(15))
          throw std::runtime_error("The native video feedback lease expired");
        if (paused_ || sequence_ - retired_ >= 3) {
          guard.unlock();
          if (playing) {
            gst_element_set_state(pipeline_, GST_STATE_PAUSED);
            playing = false;
            waiting_key = true;
          }
          guard.lock();
          changed_.wait_for(guard, std::chrono::milliseconds(500), [&] {
            return stop_ || (!paused_ && sequence_ - retired_ < 3);
          });
          continue;
        }
        fps = fps_;
        bitrate = bitrate_;
        request_key = key_;
        key_ = false;
        reset = reset_;
        reset_ = false;
        capture_epoch = epoch_;
      }
      if (reset)
        waiting_key = true;
      if (applied_fps != fps) {
        auto text = std::string(capture_ ? "video/x-raw,format=BGRx,"
                                         : "video/x-raw(ANY),") +
                    "width=" + std::to_string(source_.width) +
                    ",height=" + std::to_string(source_.height) + "," +
                    "framerate=" + std::to_string(fps) + "/1";
        auto *caps = gst_caps_from_string(text.c_str());
        if (capture_)
          gst_app_src_set_caps(GST_APP_SRC(source_element_), caps);
        else {
          auto *filter = gst_bin_get_by_name(GST_BIN(pipeline_), "rate");
          g_object_set(filter, "caps", caps, nullptr);
          gst_object_unref(filter);
        }
        gst_caps_unref(caps);
        applied_fps = fps;
      }
      if (applied_bitrate != bitrate) {
        g_object_set(encoder_, "bitrate", bitrate, nullptr);
        applied_bitrate = bitrate;
      }
      if (stop_)
        break;
      if (!playing) {
        if (gst_element_set_state(pipeline_, GST_STATE_PLAYING) ==
            GST_STATE_CHANGE_FAILURE) {
          check_pipeline(pipeline_);
          throw std::runtime_error(
              "The native hardware pipeline could not start");
        }
        playing = true;
        request_key = true;
      }
      if (request_key && sequence_ > 0) {
        auto *pad = gst_element_get_static_pad(encoder_, "src");
        bool accepted =
            gst_pad_send_event(pad, gst_video_event_new_upstream_force_key_unit(
                                        GST_CLOCK_TIME_NONE, TRUE, 0));
        gst_object_unref(pad);
        if (!accepted)
          throw std::runtime_error(
              "The hardware encoder rejected a key-frame request");
      }
      check_pipeline(pipeline_);
      auto before = std::chrono::steady_clock::now();
      if (capture_) {
        auto *buffer = capture_->frame();
        GST_BUFFER_PTS(buffer) =
            std::chrono::duration_cast<std::chrono::nanoseconds>(before - start)
                .count();
        GST_BUFFER_DURATION(buffer) = GST_SECOND / fps;
        if (gst_app_src_push_buffer(GST_APP_SRC(source_element_), buffer) !=
            GST_FLOW_OK)
          throw std::runtime_error(
              "The hardware encoder rejected a native capture buffer");
      }
      auto deadline =
          std::chrono::steady_clock::now() + std::chrono::seconds(10);
      GstSample *sample = nullptr;
      while (!stop_ && !sample) {
        sample = gst_app_sink_try_pull_sample(GST_APP_SINK(sink_),
                                              500 * GST_MSECOND);
        if (!sample) {
          check_pipeline(pipeline_);
          if (std::chrono::steady_clock::now() >= deadline)
            throw std::runtime_error("The hardware encoder produced no access "
                                     "unit within its deadline");
        }
      }
      if (stop_) {
        if (sample)
          gst_sample_unref(sample);
        break;
      }
      auto *buffer = gst_sample_get_buffer(sample);
      bool key = !GST_BUFFER_FLAG_IS_SET(buffer, GST_BUFFER_FLAG_DELTA_UNIT);
      if (waiting_key && !key) {
        gst_sample_unref(sample);
        continue;
      }
      waiting_key = false;
      GstMapInfo map{};
      if (!gst_buffer_map(buffer, &map, GST_MAP_READ)) {
        gst_sample_unref(sample);
        throw std::runtime_error("Could not map a hardware access unit");
      }
      uint64_t sequence, epoch;
      {
        std::lock_guard<std::mutex> guard(mutex_);
        if (capture_epoch != epoch_ || paused_) {
          gst_buffer_unmap(buffer, &map);
          gst_sample_unref(sample);
          waiting_key = true;
          continue;
        }
        sequence = ++sequence_;
        epoch = epoch_;
      }
      auto bytes = video_packet(source_.width, source_.height, sequence,
                                GST_BUFFER_PTS(buffer) / 1000, key, epoch,
                                map.data, map.size);
      gst_buffer_unmap(buffer, &map);
      gst_sample_unref(sample);
      output(1, id_, bytes);
      if (capture_) {
        std::unique_lock<std::mutex> guard(mutex_);
        changed_.wait_until(guard,
                            before + std::chrono::nanoseconds(GST_SECOND / fps),
                            [&] { return bool(stop_) || paused_; });
      }
    }
  } catch (const std::exception &error) {
    output(1, id_, video_error(Json({{"error", error.what()}}).dump()));
  }
  gst_element_set_state(pipeline_, GST_STATE_NULL);
  stop_ = true;
}
} // namespace operit
