#include "desktop.h"
#include <stdexcept>
#include <unistd.h>

namespace operit {
namespace {
constexpr auto service = "org.freedesktop.portal.Desktop";
constexpr auto path = "/org/freedesktop/portal/desktop";
constexpr auto remote = "org.freedesktop.portal.RemoteDesktop";
constexpr auto cast = "org.freedesktop.portal.ScreenCast";
struct Pending {
  GMainLoop *loop;
  GVariant *result = nullptr;
  uint32_t code = 2;
  bool timed_out = false;
};
/// Receives one explicitly addressed portal request response.
void response(GDBusConnection *, const gchar *, const gchar *, const gchar *,
              const gchar *, GVariant *parameters, gpointer data) {
  auto &pending = *static_cast<Pending *>(data);
  g_variant_get(parameters, "(u@a{sv})", &pending.code, &pending.result);
  g_main_loop_quit(pending.loop);
}
/// Bounds user authorization without silently switching capture backends.
gboolean timeout(gpointer data) {
  auto &pending = *static_cast<Pending *>(data);
  pending.timed_out = true;
  g_main_loop_quit(pending.loop);
  return G_SOURCE_REMOVE;
}
/// Converts only the documented portal metadata needed by the native desktop
/// owner.
Json metadata(GVariant *dictionary) {
  Json result = Json::object();
  const char *session = nullptr;
  if (g_variant_lookup(dictionary, "session_handle", "&s", &session))
    result["session_handle"] = session;
  guint32 devices = 0;
  if (g_variant_lookup(dictionary, "devices", "u", &devices))
    result["devices"] = devices;
  GVariant *streams = g_variant_lookup_value(dictionary, "streams",
                                             G_VARIANT_TYPE("a(ua{sv})"));
  if (streams) {
    result["streams"] = Json::array();
    for (gsize i = 0; i < g_variant_n_children(streams); ++i) {
      guint32 node = 0;
      GVariant *properties = nullptr;
      auto *stream = g_variant_get_child_value(streams, i);
      g_variant_get(stream, "(u@a{sv})", &node, &properties);
      Json item = {{"node", node}};
      gint32 width = 0, height = 0;
      if (g_variant_lookup(properties, "size", "(ii)", &width, &height)) {
        item["width"] = width;
        item["height"] = height;
      }
      result["streams"].push_back(item);
      g_variant_unref(properties);
      g_variant_unref(stream);
    }
    g_variant_unref(streams);
  }
  return result;
}
} // namespace
/// Leaves the session bus untouched until an operation needs user
/// authorization.
Portal::Portal() = default;
/// Closes exactly this application's portal session and the associated PipeWire
/// permission.
Portal::~Portal() {
  if (bus_ && !session_.empty()) {
    GError *error = nullptr;
    auto *value = g_dbus_connection_call_sync(
        bus_, service, session_.c_str(), "org.freedesktop.portal.Session",
        "Close", nullptr, nullptr, G_DBUS_CALL_FLAGS_NONE, 3000, nullptr,
        &error);
    if (value)
      g_variant_unref(value);
    if (error)
      g_error_free(error);
  }
  if (bus_)
    g_object_unref(bus_);
}
/// Subscribes before issuing a portal call so an immediate response cannot be
/// lost.
Json Portal::request(const char *interface, const char *method,
                     const std::function<GVariant *(GVariant *)> &parameters,
                     const std::function<void(GVariantBuilder &)> &options) {
  if (!bus_) {
    GError *error = nullptr;
    bus_ = g_bus_get_sync(G_BUS_TYPE_SESSION, nullptr, &error);
    check_error(error);
  }
  auto token = "operit_" + owned_text(g_uuid_string_random());
  for (auto &c : token)
    if (c == '-')
      c = '_';
  std::string sender = g_dbus_connection_get_unique_name(bus_);
  sender.erase(0, 1);
  for (auto &c : sender)
    if (c == '.')
      c = '_';
  auto expected =
      "/org/freedesktop/portal/desktop/request/" + sender + "/" + token;
  Pending pending{g_main_loop_new(nullptr, FALSE)};
  guint subscription = g_dbus_connection_signal_subscribe(
      bus_, service, "org.freedesktop.portal.Request", "Response",
      expected.c_str(), nullptr, G_DBUS_SIGNAL_FLAGS_NONE, response, &pending,
      nullptr);
  GVariantBuilder builder;
  g_variant_builder_init(&builder, G_VARIANT_TYPE_VARDICT);
  g_variant_builder_add(&builder, "{sv}", "handle_token",
                        g_variant_new_string(token.c_str()));
  options(builder);
  GError *error = nullptr;
  auto *value = g_dbus_connection_call_sync(
      bus_, service, path, interface, method,
      parameters(g_variant_builder_end(&builder)), G_VARIANT_TYPE("(o)"),
      G_DBUS_CALL_FLAGS_NONE, 10000, nullptr, &error);
  if (error) {
    g_dbus_connection_signal_unsubscribe(bus_, subscription);
    g_main_loop_unref(pending.loop);
    check_error(error);
  }
  const char *actual = nullptr;
  g_variant_get(value, "(&o)", &actual);
  if (expected != actual) {
    g_variant_unref(value);
    g_dbus_connection_signal_unsubscribe(bus_, subscription);
    g_main_loop_unref(pending.loop);
    throw std::runtime_error(
        "The desktop portal returned an unexpected request handle");
  }
  g_variant_unref(value);
  guint timer = g_timeout_add_seconds(90, timeout, &pending);
  g_main_loop_run(pending.loop);
  if (!pending.timed_out)
    g_source_remove(timer);
  g_dbus_connection_signal_unsubscribe(bus_, subscription);
  g_main_loop_unref(pending.loop);
  if (pending.timed_out) {
    auto *close = g_dbus_connection_call_sync(
        bus_, service, expected.c_str(), "org.freedesktop.portal.Request",
        "Close", nullptr, nullptr, G_DBUS_CALL_FLAGS_NONE, 3000, nullptr,
        nullptr);
    if (close)
      g_variant_unref(close);
    throw std::runtime_error("Desktop capture authorization timed out");
  }
  if (pending.code != 0) {
    if (pending.result)
      g_variant_unref(pending.result);
    throw std::runtime_error(
        "Desktop capture and input authorization was cancelled or denied");
  }
  Json result = metadata(pending.result);
  g_variant_unref(pending.result);
  return result;
}
/// Authorizes capture and input once in the same portal session and retains its
/// exact stream ID.
void Portal::ensure() {
  if (!session_.empty())
    return;
  auto token = "operit_session_" + owned_text(g_uuid_string_random());
  for (auto &c : token)
    if (c == '-')
      c = '_';
  auto created = request(
      remote, "CreateSession",
      [](GVariant *options) { return g_variant_new("(@a{sv})", options); },
      [&](GVariantBuilder &b) {
        g_variant_builder_add(&b, "{sv}", "session_handle_token",
                              g_variant_new_string(token.c_str()));
      });
  session_ = created.at("session_handle");
  try {
    request(
        remote, "SelectDevices",
        [&](GVariant *options) {
          return g_variant_new("(o@a{sv})", session_.c_str(), options);
        },
        [](GVariantBuilder &b) {
          g_variant_builder_add(&b, "{sv}", "types", g_variant_new_uint32(3));
        });
    request(
        cast, "SelectSources",
        [&](GVariant *options) {
          return g_variant_new("(o@a{sv})", session_.c_str(), options);
        },
        [](GVariantBuilder &b) {
          g_variant_builder_add(&b, "{sv}", "types", g_variant_new_uint32(3));
          g_variant_builder_add(&b, "{sv}", "multiple",
                                g_variant_new_boolean(FALSE));
          g_variant_builder_add(&b, "{sv}", "cursor_mode",
                                g_variant_new_uint32(2));
        });
    auto started = request(
        remote, "Start",
        [&](GVariant *options) {
          return g_variant_new("(os@a{sv})", session_.c_str(), "", options);
        },
        [](GVariantBuilder &) {});
    if (started.value("devices", 0u) != 3)
      throw std::runtime_error("The desktop portal did not authorize both "
                               "keyboard and pointer control");
    auto streams = started.at("streams");
    if (streams.size() != 1)
      throw std::runtime_error("Select exactly one screen or window in the "
                               "desktop authorization dialog");
    node = streams[0].at("node");
    if (!streams[0].contains("width") ||
        streams[0].at("width").get<int>() <= 0 ||
        streams[0].at("height").get<int>() <= 0)
      throw std::runtime_error(
          "The desktop portal did not expose the logical source size required "
          "for precise pointer control");
    logical_ = {0, 0, streams[0].at("width"), streams[0].at("height")};
    // PipeWire caps provide physical pixels; portal size provides compositor
    // input coordinates.
    int fd = remote_fd();
    GError *error = nullptr;
    auto launch = "pipewiresrc fd=" + std::to_string(fd) +
                  " path=" + std::to_string(node) +
                  " ! appsink name=sink max-buffers=1 drop=true sync=false";
    auto *pipeline = gst_parse_launch(launch.c_str(), &error);
    if (error) {
      if (pipeline)
        gst_object_unref(pipeline);
      close(fd);
      check_error(error);
    }
    auto *sink = gst_bin_get_by_name(GST_BIN(pipeline), "sink");
    gst_element_set_state(pipeline, GST_STATE_PLAYING);
    auto *sample =
        gst_app_sink_try_pull_sample(GST_APP_SINK(sink), 10 * GST_SECOND);
    bool valid = false;
    if (sample) {
      auto *s = gst_caps_get_structure(gst_sample_get_caps(sample), 0);
      valid = gst_structure_get_int(s, "width", &bounds.width) &&
              gst_structure_get_int(s, "height", &bounds.height);
      gst_sample_unref(sample);
    }
    gst_element_set_state(pipeline, GST_STATE_NULL);
    gst_object_unref(sink);
    gst_object_unref(pipeline);
    close(fd);
    if (!valid || bounds.width <= 0 || bounds.height <= 0)
      throw std::runtime_error("The authorized PipeWire source did not expose "
                               "usable video dimensions");
    if (bounds.width > 32768 || bounds.height > 32768 ||
        uint64_t(bounds.width) * bounds.height > 64 * 1024 * 1024)
      throw std::runtime_error(
          "The authorized PipeWire source exceeds the pixel budget");
  } catch (...) {
    auto *value = g_dbus_connection_call_sync(
        bus_, service, session_.c_str(), "org.freedesktop.portal.Session",
        "Close", nullptr, nullptr, G_DBUS_CALL_FLAGS_NONE, 3000, nullptr,
        nullptr);
    if (value)
      g_variant_unref(value);
    session_.clear();
    node = 0;
    throw;
  }
}
/// Opens an independently owned PipeWire connection restricted to the
/// authorized source.
int Portal::remote_fd() {
  if (session_.empty())
    throw std::runtime_error("Desktop capture has not been authorized");
  GVariantBuilder options;
  g_variant_builder_init(&options, G_VARIANT_TYPE_VARDICT);
  GUnixFDList *fds = nullptr;
  GError *error = nullptr;
  auto *result = g_dbus_connection_call_with_unix_fd_list_sync(
      bus_, service, path, cast, "OpenPipeWireRemote",
      g_variant_new("(o@a{sv})", session_.c_str(),
                    g_variant_builder_end(&options)),
      G_VARIANT_TYPE("(h)"), G_DBUS_CALL_FLAGS_NONE, 10000, nullptr, &fds,
      nullptr, &error);
  check_error(error);
  gint index = 0;
  g_variant_get(result, "(h)", &index);
  g_variant_unref(result);
  int fd = g_unix_fd_list_get(fds, index, &error);
  g_object_unref(fds);
  check_error(error);
  return fd;
}
/// Executes input against this exact authorized source instead of a separate
/// portal selection.
void Portal::notify(const char *method, GVariant *parameters) {
  GError *error = nullptr;
  auto *result = g_dbus_connection_call_sync(
      bus_, service, path, remote, method, parameters, nullptr,
      G_DBUS_CALL_FLAGS_NONE, 5000, nullptr, &error);
  check_error(error);
  if (result)
    g_variant_unref(result);
}
/// Positions the pointer in the selected stream's physical coordinate space.
void Portal::motion(double x, double y) {
  ensure();
  GVariantBuilder b;
  g_variant_builder_init(&b, G_VARIANT_TYPE_VARDICT);
  notify("NotifyPointerMotionAbsolute",
         g_variant_new("(o@a{sv}udd)", session_.c_str(),
                       g_variant_builder_end(&b), node,
                       x * logical_.width / bounds.width,
                       y * logical_.height / bounds.height));
}
/// Sends one Linux input-event button transition.
void Portal::button(int code, bool down) {
  GVariantBuilder b;
  g_variant_builder_init(&b, G_VARIANT_TYPE_VARDICT);
  notify("NotifyPointerButton",
         g_variant_new("(o@a{sv}iu)", session_.c_str(),
                       g_variant_builder_end(&b), code, guint32(down)));
}
/// Sends a physical evdev keyboard transition without keymap string guessing.
void Portal::key(int code, bool down) {
  GVariantBuilder b;
  g_variant_builder_init(&b, G_VARIANT_TYPE_VARDICT);
  notify("NotifyKeyboardKeycode",
         g_variant_new("(o@a{sv}iu)", session_.c_str(),
                       g_variant_builder_end(&b), code, guint32(down)));
}
/// Delivers continuous pointer-axis deltas and marks the axis sequence
/// complete.
void Portal::scroll(double dx, double dy) {
  GVariantBuilder b;
  g_variant_builder_init(&b, G_VARIANT_TYPE_VARDICT);
  g_variant_builder_add(&b, "{sv}", "finish", g_variant_new_boolean(TRUE));
  notify("NotifyPointerAxis", g_variant_new("(o@a{sv}dd)", session_.c_str(),
                                            g_variant_builder_end(&b), dx, dy));
}
} // namespace operit
