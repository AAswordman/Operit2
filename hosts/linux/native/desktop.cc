#include "desktop.h"
#include <X11/Xatom.h>
#include <X11/extensions/XTest.h>
#include <X11/extensions/Xcomposite.h>
#include <X11/extensions/Xrandr.h>
#include <X11/keysym.h>
#include <algorithm>
#include <chrono>
#include <csignal>
#include <cstring>
#include <gst/video/video.h>
#include <poll.h>
#include <stdexcept>
#include <sys/ipc.h>
#include <sys/shm.h>
#include <sys/wait.h>
#include <unistd.h>

namespace operit {
namespace {
template <class T> struct Unref {
  void operator()(T *p) const {
    if (p)
      g_object_unref(p);
  }
};
template <class T> using Ref = std::unique_ptr<T, Unref<T>>;
/// Preserves AT-SPI failures instead of silently returning incomplete native
/// trees.
template <class Function, class... Args>
auto spi(Function function, Args... args) {
  GError *error = nullptr;
  auto result = function(args..., &error);
  check_error(error);
  return result;
}
thread_local int x_error = 0;
/// Records asynchronous X errors without allowing Xlib to terminate the
/// provider.
int handle_x_error(Display *, XErrorEvent *event) {
  x_error = event->error_code;
  return 0;
}
/// Checks X protocol completion on the calling thread's private connection.
void sync(Display *display) {
  XSync(display, False);
  if (x_error) {
    int code = x_error;
    x_error = 0;
    throw std::runtime_error("X11 request failed with error " +
                             std::to_string(code));
  }
}
/// Owns copied X11 property bytes through their documented XFree lifetime.
std::vector<unsigned long> property(Display *display, Window window,
                                    const char *name) {
  Atom actual;
  int format;
  unsigned long count, remaining;
  unsigned char *value = nullptr;
  int status = XGetWindowProperty(
      display, window, XInternAtom(display, name, False), 0, 65536, False,
      AnyPropertyType, &actual, &format, &count, &remaining, &value);
  std::vector<unsigned long> result;
  if (status == Success && format == 32 && !remaining && value)
    result.assign(reinterpret_cast<unsigned long *>(value),
                  reinterpret_cast<unsigned long *>(value) + count);
  if (value)
    XFree(value);
  sync(display);
  return result;
}
/// Reads absolute physical window coordinates without changing source geometry.
Rect geometry(Display *display, Window window) {
  XWindowAttributes attributes{};
  if (!XGetWindowAttributes(display, window, &attributes)) {
    sync(display);
    throw std::runtime_error("The selected X11 surface has ended");
  }
  Window child;
  int x, y;
  XTranslateCoordinates(display, window, DefaultRootWindow(display), 0, 0, &x,
                        &y, &child);
  sync(display);
  if (attributes.map_state != IsViewable)
    throw std::runtime_error("The selected X11 surface is not viewable");
  return {x, y, attributes.width, attributes.height};
}
/// Reads optional accessible screen extents without inventing a rectangle.
Rect bounds(AtspiAccessible *accessible) {
  Ref<AtspiComponent> component(
      atspi_accessible_get_component_iface(accessible));
  if (!component)
    return {};
  GError *error = nullptr;
  AtspiRect *value = atspi_component_get_extents(
      component.get(), ATSPI_COORD_TYPE_SCREEN, &error);
  check_error(error);
  if (!value)
    throw std::runtime_error("AT-SPI returned no component bounds");
  Rect result{value->x, value->y, value->width, value->height};
  g_free(value);
  return result;
}
/// Preserves the existing rectangle wire representation.
Json bounds_json(const Rect &rect, int x = 0, int y = 0) {
  if (rect.width <= 0 || rect.height <= 0)
    return nullptr;
  return "[" + std::to_string(rect.x - x) + "," + std::to_string(rect.y - y) +
         "][" + std::to_string(rect.x + rect.width - x) + "," +
         std::to_string(rect.y + rect.height - y) + "]";
}
/// Reads one native accessible state with explicit reference ownership.
bool state(AtspiAccessible *node, AtspiStateType value) {
  Ref<AtspiStateSet> states(atspi_accessible_get_state_set(node));
  return states && atspi_state_set_contains(states.get(), value);
}
/// Initializes native AT-SPI only for operations requiring accessibility.
void accessibility() {
  static bool initialized = false;
  if (!initialized) {
    if (atspi_init() != 0)
      throw std::runtime_error(
          "The desktop accessibility service could not be initialized");
    atspi_set_timeout(3000, 10000);
    initialized = true;
  }
}
/// Enumerates process-qualified accessibility identities compatible with
/// existing callers.
std::vector<Accessible> windows() {
  accessibility();
  Ref<AtspiAccessible> desktop(atspi_get_desktop(0));
  if (!desktop)
    throw std::runtime_error(
        "The desktop accessibility service is unavailable");
  std::vector<Accessible> result;
  int apps = atspi_accessible_get_child_count(desktop.get(), nullptr);
  for (int i = 0; i < apps; ++i) {
    Ref<AtspiAccessible> app(
        atspi_accessible_get_child_at_index(desktop.get(), i, nullptr));
    if (!app)
      continue;
    auto pid = atspi_accessible_get_process_id(app.get(), nullptr);
    int count = atspi_accessible_get_child_count(app.get(), nullptr);
    for (int j = 0; j < count; ++j) {
      auto *window = atspi_accessible_get_child_at_index(app.get(), j, nullptr);
      if (!window)
        continue;
      Accessible item;
      item.app = static_cast<AtspiAccessible *>(g_object_ref(app.get()));
      item.window = window;
      item.id = std::to_string(pid) + ":" + ATSPI_OBJECT(window)->path;
      result.push_back(std::move(item));
    }
  }
  return result;
}
/// Reads complete native trees while bounding malformed cyclic or excessively
/// deep providers.
Json read_node(AtspiAccessible *node, Rect origin, size_t &count,
               unsigned depth = 0) {
  if (++count > 100000 || depth > 512)
    throw std::runtime_error(
        "The accessibility tree exceeds native traversal limits");
  std::string name = owned_text(spi(atspi_accessible_get_name, node));
  std::string role = owned_text(spi(atspi_accessible_get_role_name, node));
  Json text = nullptr;
  if (spi(atspi_accessible_get_role, node) != ATSPI_ROLE_PASSWORD_TEXT) {
    Ref<AtspiText> content(atspi_accessible_get_text_iface(node));
    std::string contents =
        content ? owned_text(spi(atspi_text_get_text, content.get(), 0, -1))
                : "";
    if (!contents.empty() && contents != name)
      name += (name.empty() ? "" : "\n") + contents;
    if (!name.empty())
      text = name;
  }
  Ref<AtspiAction> action(atspi_accessible_get_action_iface(node));
  Json interfaces = Json::array();
  GArray *exposed = atspi_accessible_get_interfaces(node);
  if (exposed) {
    for (guint i = 0; i < exposed->len; ++i)
      interfaces.push_back(g_array_index(exposed, char *, i));
    g_array_unref(exposed);
  }
  Json children = Json::array();
  int length = spi(atspi_accessible_get_child_count, node);
  for (int i = 0; i < length; ++i) {
    Ref<AtspiAccessible> child(
        spi(atspi_accessible_get_child_at_index, node, i));
    if (child)
      children.push_back(read_node(child.get(), origin, count, depth + 1));
  }
  return {
      {"className", role},
      {"text", text},
      {"contentDesc", owned_text(spi(atspi_accessible_get_description, node))},
      {"resourceId", ATSPI_OBJECT(node)->path},
      {"bounds", bounds_json(bounds(node), origin.x, origin.y)},
      {"isClickable",
       action && spi(atspi_action_get_n_actions, action.get()) > 0},
      {"properties",
       {{"role", role},
        {"isEnabled", state(node, ATSPI_STATE_ENABLED)},
        {"isFocused", state(node, ATSPI_STATE_FOCUSED)},
        {"isFocusable", state(node, ATSPI_STATE_FOCUSABLE)},
        {"isEditable", state(node, ATSPI_STATE_EDITABLE)},
        {"isShowing", state(node, ATSPI_STATE_SHOWING)},
        {"interfaces", interfaces}}},
      {"children", children}};
}
/// Finds focused or explicitly identified editable fields with exact native
/// object paths.
void find_inputs(AtspiAccessible *node, const Json &resource,
                 std::vector<Ref<AtspiAccessible>> &result,
                 unsigned depth = 0) {
  if (depth > 512)
    throw std::runtime_error(
        "The accessibility tree exceeds native traversal limits");
  bool selected = resource.is_null()
                      ? state(node, ATSPI_STATE_FOCUSED)
                      : resource.get<std::string>() == ATSPI_OBJECT(node)->path;
  Ref<AtspiEditableText> editable(
      atspi_accessible_get_editable_text_iface(node));
  if (selected && editable)
    result.emplace_back(static_cast<AtspiAccessible *>(g_object_ref(node)));
  for (int i = 0, count = atspi_accessible_get_child_count(node, nullptr);
       i < count; ++i) {
    Ref<AtspiAccessible> child(
        atspi_accessible_get_child_at_index(node, i, nullptr));
    if (child)
      find_inputs(child.get(), resource, result, depth + 1);
  }
}
/// Maps supported physical USB keyboard usages to Linux evdev codes.
int evdev(unsigned usage) {
  static const int letters[] = {30, 48, 46, 32, 18, 33, 34, 35, 23,
                                36, 37, 38, 50, 49, 24, 25, 16, 19,
                                31, 20, 22, 47, 17, 45, 21, 44};
  if (usage >= 4 && usage <= 29)
    return letters[usage - 4];
  if (usage >= 30 && usage <= 39)
    return usage - 28;
  if (usage >= 58 && usage <= 67)
    return usage + 1;
  static const std::map<unsigned, int> codes = {
      {40, 28},  {41, 1},   {42, 14},   {43, 15},  {44, 57},  {45, 12},
      {46, 13},  {47, 26},  {48, 27},   {49, 43},  {51, 39},  {52, 40},
      {53, 41},  {54, 51},  {55, 52},   {56, 53},  {57, 58},  {68, 87},
      {69, 88},  {73, 110}, {74, 102},  {75, 104}, {76, 111}, {77, 107},
      {78, 109}, {79, 106}, {80, 105},  {81, 108}, {82, 103}, {224, 29},
      {225, 42}, {226, 56}, {227, 125}, {228, 97}, {229, 54}, {230, 100},
      {231, 126}};
  auto it = codes.find(usage);
  if (it == codes.end())
    throw std::runtime_error("Unsupported physical USB keyboard usage");
  return it->second;
}
} // namespace

/// Transfers native accessible references without duplicating their ownership.
Accessible::Accessible(Accessible &&other) noexcept
    : app(other.app), window(other.window), id(std::move(other.id)) {
  other.app = nullptr;
  other.window = nullptr;
}
/// Releases the application's and window's native references together.
Accessible::~Accessible() {
  if (app)
    g_object_unref(app);
  if (window)
    g_object_unref(window);
}
/// Installs X error handling without requiring a desktop connection for
/// capability queries.
Desktop::Desktop() { XSetErrorHandler(handle_x_error); }
/// Releases any held transitions before closing this native connection.
Desktop::~Desktop() {
  stop_preview();
  try {
    release();
  } catch (...) {
  }
  if (display_ && clipboard_window_)
    XDestroyWindow(display_, clipboard_window_);
  if (display_)
    XCloseDisplay(display_);
}
/// Releases only this preview's lifetime pipe and reaps its native process.
void Desktop::stop_preview() {
  if (preview_input_ >= 0) {
    close(preview_input_);
    preview_input_ = -1;
  }
  if (preview_pid_) {
    auto deadline = std::chrono::steady_clock::now() + std::chrono::seconds(3);
    int status;
    while (waitpid(preview_pid_, &status, WNOHANG) == 0 &&
           std::chrono::steady_clock::now() < deadline)
      std::this_thread::sleep_for(std::chrono::milliseconds(10));
    if (waitpid(preview_pid_, &status, WNOHANG) == 0) {
      kill(preview_pid_, SIGKILL);
      waitpid(preview_pid_, &status, 0);
    }
    g_spawn_close_pid(preview_pid_);
    preview_pid_ = 0;
  }
  preview_id_.clear();
}
/// Reuses only a live preview of the exact selected X11 accessible window.
void Desktop::show_preview(const Json &target) {
  if (wayland())
    return;
  if (target.is_null()) {
    stop_preview();
    return;
  }
  int status;
  if (preview_pid_ && preview_id_ == target &&
      waitpid(preview_pid_, &status, WNOHANG) == 0)
    return;
  stop_preview();
  std::string executable =
      owned_text(g_file_read_link("/proc/self/exe", nullptr));
  std::string id = target;
  gchar *arguments[] = {executable.data(), const_cast<gchar *>("--preview"),
                        id.data(), nullptr};
  int output = -1;
  GError *error = nullptr;
  GPid pid = 0;
  bool spawned = g_spawn_async_with_pipes(
      nullptr, arguments, nullptr, G_SPAWN_DO_NOT_REAP_CHILD, nullptr, nullptr,
      &pid, &preview_input_, &output, nullptr, &error);
  check_error(error);
  if (!spawned)
    throw std::runtime_error("Could not start the native window preview");
  preview_pid_ = pid;
  pollfd descriptor{output, POLLIN, 0};
  int ready = poll(&descriptor, 1, 12000);
  char response[8192]{};
  ssize_t size = ready > 0 ? read(output, response, sizeof(response) - 1) : 0;
  close(output);
  if (size <= 0) {
    stop_preview();
    throw std::runtime_error(
        "The native window preview did not report startup readiness");
  }
  auto result = Json::parse(std::string(response, size));
  if (!result.value("ready", false)) {
    stop_preview();
    throw std::runtime_error(
        result.value("error", std::string("Native preview failed")));
  }
  preview_id_ = id;
}
/// Opens only the X11 backend selected by the actual desktop session.
Display *Desktop::display() {
  if (wayland())
    throw std::runtime_error("This operation requires an X11 window; select a "
                             "Wayland source through the desktop portal");
  if (!display_)
    display_ = XOpenDisplay(nullptr);
  if (!display_)
    throw std::runtime_error("The native X11 display is unavailable");
  return display_;
}
/// Resolves one exact process-qualified accessibility identity or the active
/// window.
Accessible Desktop::selected(const Json &id) {
  Window native = 0;
  std::vector<Accessible> native_matches;
  if (!id.is_null() && id.get<std::string>().rfind("x11:", 0) == 0)
    native = target_window(id);
  for (auto &item : windows()) {
    bool exact = !id.is_null() && item.id == id.get<std::string>();
    if (native) {
      auto pid = property(display(), native, "_NET_WM_PID");
      auto frame = geometry(display(), native);
      auto accessible = bounds(item.window);
      auto extents = property(display(), native, "_NET_FRAME_EXTENTS");
      bool client = frame.x == accessible.x && frame.y == accessible.y &&
                    frame.width == accessible.width &&
                    frame.height == accessible.height;
      bool decorated =
          extents.size() == 4 && frame.x - int(extents[0]) == accessible.x &&
          frame.y - int(extents[2]) == accessible.y &&
          frame.width + int(extents[0] + extents[1]) == accessible.width &&
          frame.height + int(extents[2] + extents[3]) == accessible.height;
      exact = pid.size() == 1 &&
              pid[0] == atspi_accessible_get_process_id(item.app, nullptr) &&
              (client || decorated);
      if (exact)
        native_matches.push_back(std::move(item));
      continue;
    }
    if (exact || (id.is_null() && state(item.window, ATSPI_STATE_ACTIVE)))
      return std::move(item);
  }
  if (native_matches.size() == 1)
    return std::move(native_matches[0]);
  throw std::runtime_error(
      "The selected accessible window is unavailable; enable desktop "
      "accessibility and refresh the window list");
}
/// Lists physical displays without loading the Python accessibility stack.
Json Desktop::displays() {
  if (wayland()) {
    portal.ensure();
    return Json::array({{{"displayId", "portal"},
                         {"title", "Desktop portal selection"},
                         {"width", portal.bounds.width},
                         {"height", portal.bounds.height},
                         {"isPrimary", true}}});
  }
  auto *d = display();
  int count = 0;
  auto *monitors = XRRGetMonitors(d, DefaultRootWindow(d), True, &count);
  Json result = Json::array();
  for (int i = 0; i < count; ++i) {
    auto &m = monitors[i];
    char *name = XGetAtomName(d, m.name);
    result.push_back({{"displayId", std::to_string(m.name)},
                      {"title", name ? name : ""},
                      {"width", m.width},
                      {"height", m.height},
                      {"isPrimary", bool(m.primary)}});
    if (name)
      XFree(name);
  }
  if (monitors)
    XRRFreeMonitors(monitors);
  if (result.empty())
    throw std::runtime_error("No active XRandR monitors are available");
  return result;
}
/// Resolves an explicit monitor or window into physical input coordinates.
Rect Desktop::target_bounds(const Json &target) {
  if (wayland()) {
    if (!target.is_null() && target != "display:portal")
      throw std::runtime_error(
          "Select the Wayland screen or window through the desktop portal");
    portal.ensure();
    return portal.bounds;
  }
  if (!target.is_null() && target.get<std::string>().rfind("display:", 0) != 0)
    return geometry(display(), target_window(target));
  auto *d = display();
  int count = 0;
  auto *monitors = XRRGetMonitors(d, DefaultRootWindow(d), True, &count);
  Rect result;
  bool found = false;
  for (int i = 0; i < count; ++i) {
    bool match = target.is_null()
                     ? bool(monitors[i].primary)
                     : target == "display:" + std::to_string(monitors[i].name);
    if (match) {
      auto &m = monitors[i];
      result = {m.x, m.y, m.width, m.height};
      found = true;
      break;
    }
  }
  if (monitors)
    XRRFreeMonitors(monitors);
  if (!found)
    throw std::runtime_error(
        "The selected XRandR monitor is unavailable; refresh the display list");
  return result;
}
/// Matches the exact accessible process and rectangle to a single native
/// client.
Window Desktop::target_window(const Json &target) {
  if (!target.is_null() && target.get<std::string>().rfind("x11:", 0) == 0) {
    auto text = target.get<std::string>().substr(4);
    size_t consumed = 0;
    auto value = std::stoul(text, &consumed);
    if (consumed != text.size() || value == 0)
      throw std::runtime_error("Invalid native X11 window identity");
    auto clients =
        property(display(), DefaultRootWindow(display()), "_NET_CLIENT_LIST");
    if (std::find(clients.begin(), clients.end(), value) == clients.end())
      throw std::runtime_error("The selected native X11 window has ended");
    return value;
  }
  auto accessible = selected(target);
  auto rect = bounds(accessible.window);
  auto pid = atspi_accessible_get_process_id(accessible.app, nullptr);
  auto *d = display();
  std::vector<Window> matches;
  for (auto window : property(d, DefaultRootWindow(d), "_NET_CLIENT_LIST")) {
    auto process = property(d, window, "_NET_WM_PID");
    if (process.size() != 1 || process[0] != pid)
      continue;
    auto r = geometry(d, window);
    auto extents = property(d, window, "_NET_FRAME_EXTENTS");
    bool client = r.x == rect.x && r.y == rect.y && r.width == rect.width &&
                  r.height == rect.height;
    bool frame = extents.size() == 4 && r.x - int(extents[0]) == rect.x &&
                 r.y - int(extents[2]) == rect.y &&
                 r.width + int(extents[0] + extents[1]) == rect.width &&
                 r.height + int(extents[2] + extents[3]) == rect.height;
    if (client || frame)
      matches.push_back(window);
  }
  if (matches.size() != 1)
    throw std::runtime_error(
        "The accessible window cannot be matched to one native X11 client");
  return matches[0];
}
/// Allocates one MIT-SHM capture image for the exact XComposite window or
/// physical monitor.
Capture::Capture(const Json &target) {
  shm_.shmid = -1;
  try {
    Desktop desktop;
    bounds = desktop.target_bounds(target);
    if (bounds.width < 1 || bounds.height < 1 || bounds.width > 32768 ||
        bounds.height > 32768 ||
        uint64_t(bounds.width) * bounds.height > 64 * 1024 * 1024)
      throw std::runtime_error(
          "The selected native capture surface exceeds the pixel budget");
    display_ = XOpenDisplay(nullptr);
    if (!display_)
      throw std::runtime_error("The native X11 display is unavailable");
    window_ = DefaultRootWindow(display_);
    if (!target.is_null() &&
        target.get<std::string>().rfind("display:", 0) != 0) {
      window_ = desktop.target_window(target);
      int event, error, major = 0, minor = 0;
      if (!XCompositeQueryExtension(display_, &event, &error) ||
          !XCompositeQueryVersion(display_, &major, &minor) ||
          (major == 0 && minor < 2))
        throw std::runtime_error(
            "The X server does not support XComposite window capture");
      XCompositeRedirectWindow(display_, window_, CompositeRedirectAutomatic);
      sync(display_);
      redirected_ = true;
      pixmap_ = XCompositeNameWindowPixmap(display_, window_);
      sync(display_);
    }
    if (!XShmQueryExtension(display_))
      throw std::runtime_error("The X server does not support MIT-SHM capture");
    XWindowAttributes attributes{};
    XGetWindowAttributes(display_, window_, &attributes);
    sync(display_);
    image_ =
        XShmCreateImage(display_, attributes.visual, attributes.depth, ZPixmap,
                        nullptr, &shm_, bounds.width, bounds.height);
    if (!image_ || image_->bits_per_pixel != 32 ||
        image_->red_mask != 0xff0000 || image_->green_mask != 0xff00 ||
        image_->blue_mask != 0xff || image_->byte_order != LSBFirst)
      throw std::runtime_error(
          "The selected native pixel format is unsupported");
    shm_.shmid = shmget(IPC_PRIVATE, image_->bytes_per_line * image_->height,
                        IPC_CREAT | 0600);
    if (shm_.shmid < 0)
      throw std::runtime_error(
          "Could not allocate native capture shared memory");
    shm_.shmaddr = static_cast<char *>(shmat(shm_.shmid, nullptr, 0));
    if (shm_.shmaddr == reinterpret_cast<char *>(-1))
      throw std::runtime_error("Could not map native capture shared memory");
    image_->data = shm_.shmaddr;
    shm_.readOnly = False;
    if (!XShmAttach(display_, &shm_))
      throw std::runtime_error(
          "The X server rejected native capture shared memory");
    sync(display_);
    attached_ = true;
    shmctl(shm_.shmid, IPC_RMID, nullptr);
  } catch (...) {
    if (display_ && attached_)
      XShmDetach(display_, &shm_);
    if (image_) {
      image_->data = nullptr;
      XDestroyImage(image_);
    }
    if (shm_.shmaddr && shm_.shmaddr != reinterpret_cast<char *>(-1))
      shmdt(shm_.shmaddr);
    if (shm_.shmid >= 0)
      shmctl(shm_.shmid, IPC_RMID, nullptr);
    if (display_ && pixmap_)
      XFreePixmap(display_, pixmap_);
    if (display_ && redirected_)
      XCompositeUnredirectWindow(display_, window_, CompositeRedirectAutomatic);
    if (display_)
      XCloseDisplay(display_);
    throw;
  }
}
/// Unmaps only owned native resources without changing the source window.
Capture::~Capture() {
  if (attached_) {
    XShmDetach(display_, &shm_);
    XSync(display_, False);
  }
  if (image_) {
    image_->data = nullptr;
    XDestroyImage(image_);
  }
  if (shm_.shmaddr && shm_.shmaddr != reinterpret_cast<char *>(-1))
    shmdt(shm_.shmaddr);
  if (pixmap_)
    XFreePixmap(display_, pixmap_);
  if (redirected_)
    XCompositeUnredirectWindow(display_, window_, CompositeRedirectAutomatic);
  if (display_)
    XCloseDisplay(display_);
}
/// Reads one shared-memory image directly into a single native video buffer
/// allocation.
GstBuffer *Capture::frame() {
  auto r = geometry(display_, window_);
  if (pixmap_ && (r.width != bounds.width || r.height != bounds.height))
    throw SourceGeometryChanged();
  if (!XShmGetImage(display_, pixmap_ ? pixmap_ : window_, image_,
                    pixmap_ ? 0 : bounds.x, pixmap_ ? 0 : bounds.y,
                    AllPlanes)) {
    sync(display_);
    throw std::runtime_error(
        "MIT-SHM could not read the selected native surface");
  }
  sync(display_);
  auto *buffer = gst_buffer_new_allocate(
      nullptr, bounds.width * bounds.height * 4, nullptr);
  GstMapInfo map{};
  if (!buffer || !gst_buffer_map(buffer, &map, GST_MAP_WRITE)) {
    if (buffer)
      gst_buffer_unref(buffer);
    throw std::runtime_error("Could not allocate a native capture buffer");
  }
  for (int y = 0; y < bounds.height; ++y)
    std::memcpy(map.data + y * bounds.width * 4,
                image_->data + y * image_->bytes_per_line, bounds.width * 4);
  gst_buffer_unmap(buffer, &map);
  return buffer;
}
/// Captures stills through the same native source ownership used by video.
Json Desktop::screenshot(const Json &target, int max_width, int quality,
                         bool png) {
  if (max_width < 1 || max_width > 32768 || quality < 1 || quality > 100)
    throw std::runtime_error("Invalid native still-image budget");
  Rect source = target_bounds(target);
  GstSample *sample = nullptr;
  GstElement *pipeline = nullptr;
  GstBuffer *buffer = nullptr;
  if (wayland()) {
    int fd = portal.remote_fd();
    GError *error = nullptr;
    std::string launch =
        "pipewiresrc fd=" + std::to_string(fd) +
        " path=" + std::to_string(portal.node) +
        " do-timestamp=true ! videoconvert ! video/x-raw,format=BGRx ! appsink "
        "name=sink max-buffers=1 drop=true sync=false";
    pipeline = gst_parse_launch(launch.c_str(), &error);
    if (error) {
      if (pipeline)
        gst_object_unref(pipeline);
      close(fd);
      check_error(error);
    }
    auto *sink = gst_bin_get_by_name(GST_BIN(pipeline), "sink");
    gst_element_set_state(pipeline, GST_STATE_PLAYING);
    sample = gst_app_sink_try_pull_sample(GST_APP_SINK(sink), 10 * GST_SECOND);
    gst_object_unref(sink);
    if (sample) {
      buffer = gst_buffer_ref(gst_sample_get_buffer(sample));
      auto *caps = gst_sample_get_caps(sample);
      auto *structure = gst_caps_get_structure(caps, 0);
      gst_structure_get_int(structure, "width", &source.width);
      gst_structure_get_int(structure, "height", &source.height);
    }
    gst_element_set_state(pipeline, GST_STATE_NULL);
    gst_object_unref(pipeline);
    close(fd);
    if (sample)
      gst_sample_unref(sample);
    if (!buffer)
      throw std::runtime_error(
          "The authorized PipeWire source produced no frame");
  } else {
    Capture capture(target);
    source = capture.bounds;
    buffer = capture.frame();
  }
  GstMapInfo map{};
  if (!gst_buffer_map(buffer, &map, GST_MAP_READ)) {
    gst_buffer_unref(buffer);
    throw std::runtime_error("Could not map native still pixels");
  }
  auto *pixels =
      gdk_pixbuf_new(GDK_COLORSPACE_RGB, FALSE, 8, source.width, source.height);
  if (!pixels) {
    gst_buffer_unmap(buffer, &map);
    gst_buffer_unref(buffer);
    throw std::runtime_error("Could not allocate native still pixels");
  }
  auto *metadata = gst_buffer_get_video_meta(buffer);
  int source_stride = metadata ? metadata->stride[0] : source.width * 4;
  size_t source_offset = metadata ? metadata->offset[0] : 0;
  if (source_stride < source.width * 4 ||
      source_offset + size_t(source.height - 1) * source_stride +
              source.width * 4 >
          map.size) {
    g_object_unref(pixels);
    gst_buffer_unmap(buffer, &map);
    gst_buffer_unref(buffer);
    throw std::runtime_error(
        "The native still frame has an invalid pixel stride");
  }
  auto *destination = gdk_pixbuf_get_pixels(pixels);
  int stride = gdk_pixbuf_get_rowstride(pixels);
  for (int y = 0; y < source.height; ++y)
    for (int x = 0; x < source.width; ++x) {
      auto *p = map.data + source_offset + y * source_stride + x * 4;
      auto *q = destination + y * stride + x * 3;
      q[0] = p[2];
      q[1] = p[1];
      q[2] = p[0];
    }
  gst_buffer_unmap(buffer, &map);
  gst_buffer_unref(buffer);
  int width = std::min(source.width, max_width),
      height = std::max(1, source.height * width / source.width);
  GdkPixbuf *scaled =
      gdk_pixbuf_scale_simple(pixels, width, height, GDK_INTERP_BILINEAR);
  g_object_unref(pixels);
  gchar *encoded = nullptr;
  gsize length = 0;
  GError *error = nullptr;
  if (png)
    gdk_pixbuf_save_to_buffer(scaled, &encoded, &length, "png", &error,
                              nullptr);
  else
    gdk_pixbuf_save_to_buffer(scaled, &encoded, &length, "jpeg", &error,
                              "quality", std::to_string(quality).c_str(),
                              nullptr);
  g_object_unref(scaled);
  check_error(error);
  auto base64 =
      owned_text(g_base64_encode(reinterpret_cast<guchar *>(encoded), length));
  g_free(encoded);
  if (png)
    return {{"pngBase64", base64}};
  return {{"jpegBase64", base64},
          {"width", width},
          {"height", height},
          {"sourceWidth", source.width},
          {"sourceHeight", source.height}};
}
/// Inserts Unicode at the native focused caret without replacing unrelated
/// text.
void Desktop::text(const Json &target, const std::string &value, bool replace,
                   const Json &resource) {
  auto window = selected(target);
  std::vector<Ref<AtspiAccessible>> matches;
  find_inputs(window.window, resource, matches);
  if (matches.size() != 1)
    throw std::runtime_error("Select one unique editable accessible element");
  auto *field = matches[0].get();
  Ref<AtspiEditableText> editable(
      atspi_accessible_get_editable_text_iface(field));
  GError *error = nullptr;
  if (replace) {
    bool ok = atspi_editable_text_set_text_contents(editable.get(),
                                                    value.c_str(), &error);
    check_error(error);
    if (!ok)
      throw std::runtime_error("AT-SPI rejected text replacement");
    return;
  }
  Ref<AtspiText> contents(atspi_accessible_get_text_iface(field));
  if (!contents)
    throw std::runtime_error(
        "The focused accessible field does not expose a caret");
  int selections = atspi_text_get_n_selections(contents.get(), &error);
  check_error(error);
  if (selections > 1)
    throw std::runtime_error(
        "Remote insertion requires a single caret or selection");
  int start = atspi_text_get_caret_offset(contents.get(), &error);
  check_error(error);
  int characters = atspi_text_get_character_count(contents.get(), &error);
  check_error(error);
  if (selections == 1) {
    auto *selection = atspi_text_get_selection(contents.get(), 0, &error);
    check_error(error);
    if (!selection)
      throw std::runtime_error("AT-SPI returned no focused selection");
    start = selection->start_offset;
    int end = selection->end_offset;
    g_free(selection);
    if (start < 0 || end < start || end > characters)
      throw std::runtime_error(
          "AT-SPI returned an invalid focused text selection");
    bool ok =
        atspi_editable_text_delete_text(editable.get(), start, end, &error);
    check_error(error);
    if (!ok)
      throw std::runtime_error("AT-SPI rejected deleting the selection");
  }
  if (start < 0 || start > characters)
    throw std::runtime_error("AT-SPI returned an invalid caret");
  bool ok = atspi_editable_text_insert_text(
      editable.get(), start, value.c_str(), value.size(), &error);
  check_error(error);
  if (!ok)
    throw std::runtime_error("AT-SPI rejected text insertion");
  ok = atspi_text_set_caret_offset(
      contents.get(), start + g_utf8_strlen(value.c_str(), value.size()),
      &error);
  check_error(error);
  if (!ok)
    throw std::runtime_error("AT-SPI rejected the new caret position");
}
bool Desktop::serve_clipboard_requests() {
  auto *d = display();
  bool served_data = false;
  while (XPending(d)) {
    XEvent event{};
    XNextEvent(d, &event);
    if (event.type != SelectionRequest)
      continue;
    const auto &request = event.xselectionrequest;
    XSelectionEvent response{};
    response.type = SelectionNotify;
    response.display = request.display;
    response.requestor = request.requestor;
    response.selection = request.selection;
    response.target = request.target;
    response.time = request.time;
    Atom property = request.property == None ? request.target : request.property;
    if (request.selection != clipboard_atom_ || property == None) {
      response.property = None;
    } else if (request.target == targets_atom_) {
      Atom targets[] = {targets_atom_, utf8_atom_, XA_STRING};
      XChangeProperty(d, request.requestor, property, XA_ATOM, 32,
                      PropModeReplace, reinterpret_cast<unsigned char *>(targets),
                      sizeof(targets) / sizeof(targets[0]));
      response.property = property;
    } else if (request.target == utf8_atom_ || request.target == XA_STRING) {
      XChangeProperty(d, request.requestor, property, request.target, 8,
                      PropModeReplace,
                      reinterpret_cast<const unsigned char *>(clipboard_text_.data()),
                      clipboard_text_.size());
      response.property = property;
      served_data = true;
    } else {
      response.property = None;
    }
    XSendEvent(d, request.requestor, False, 0,
               reinterpret_cast<XEvent *>(&response));
  }
  XFlush(d);
  return served_data;
}
void Desktop::type_text(const std::string &value) {
  if (value.empty())
    return;
  auto *d = display();
  if (!clipboard_window_) {
    clipboard_window_ = XCreateSimpleWindow(d, DefaultRootWindow(d), 0, 0, 1, 1,
                                             0, 0, 0);
    clipboard_atom_ = XInternAtom(d, "CLIPBOARD", False);
    targets_atom_ = XInternAtom(d, "TARGETS", False);
    utf8_atom_ = XInternAtom(d, "UTF8_STRING", False);
  }
  clipboard_text_ = value;
  XSetSelectionOwner(d, clipboard_atom_, clipboard_window_, CurrentTime);
  if (XGetSelectionOwner(d, clipboard_atom_) != clipboard_window_)
    throw std::runtime_error("The X11 clipboard could not be acquired");
  const auto control = evdev(224);
  const auto paste = evdev(25);
  XTestFakeKeyEvent(d, control + 8, True, 0);
  XTestFakeKeyEvent(d, paste + 8, True, 0);
  XTestFakeKeyEvent(d, paste + 8, False, 0);
  XTestFakeKeyEvent(d, control + 8, False, 0);
  XFlush(d);
  const auto deadline = std::chrono::steady_clock::now() +
                        std::chrono::milliseconds(100);
  while (!serve_clipboard_requests() &&
         std::chrono::steady_clock::now() < deadline) {
    pollfd descriptor{ConnectionNumber(d), POLLIN, 0};
    auto remaining = std::chrono::duration_cast<std::chrono::milliseconds>(
        deadline - std::chrono::steady_clock::now());
    poll(&descriptor, 1, static_cast<int>(remaining.count()));
  }
  sync(d);
}
/// Releases exactly the physical transitions owned by this provider.
void Desktop::release() {
  if (keys_.empty() && buttons_.empty())
    return;
  for (auto key : keys_) {
    if (wayland())
      portal.key(key, false);
    else
      XTestFakeKeyEvent(display(), key + 8, False, 0);
  }
  for (auto button : buttons_) {
    if (wayland())
      portal.button(button, false);
    else
      XTestFakeButtonEvent(display(), button, False, 0);
  }
  keys_.clear();
  buttons_.clear();
  if (!wayland())
    XFlush(display());
}
/// Dispatches explicit-target physical input through XTest or the shared
/// authorized portal session.
void Desktop::input(const Json &target, const Json &events) {
  if (events.size() == 1 && events[0].at("type") == "release") {
    release();
    input_window_ = 0;
    input_browser_ = false;
    input_target_.clear();
    input_bounds_valid_ = false;
    return;
  }
  Rect rect;
  Window target_native = 0;
  if (!wayland() && !target.is_null() &&
      target.get<std::string>().rfind("display:", 0) != 0) {
    const auto target_id = target.get<std::string>();
    const bool cached = input_bounds_valid_ && input_target_ == target_id &&
                        input_window_ != 0;
    if (cached) {
      target_native = input_window_;
      rect = input_bounds_;
    } else {
      target_native = target_window(target);
      rect = geometry(display(), target_native);
      XClassHint hint{};
      input_browser_ = false;
      if (XGetClassHint(display(), target_native, &hint)) {
        const std::string name = hint.res_class ? hint.res_class : "";
        input_browser_ = name == "Google-chrome" || name == "Chromium" ||
                         name == "Google-chrome-stable" || name == "Microsoft-edge";
        if (hint.res_name)
          XFree(hint.res_name);
        if (hint.res_class)
          XFree(hint.res_class);
      }
      input_window_ = target_native;
      input_target_ = target_id;
      input_bounds_ = rect;
      input_bounds_valid_ = true;
    }
    if (!cached) {
      auto frame = target_native;
      for (unsigned depth = 0; depth < 128; ++depth) {
        Window root, parent, *children = nullptr;
        unsigned count = 0;
        if (!XQueryTree(display(), frame, &root, &parent, &children, &count)) {
          if (children)
            XFree(children);
          sync(display());
          throw std::runtime_error("The selected input window has ended");
        }
        if (children)
          XFree(children);
        if (parent == root || parent == 0)
          break;
        frame = parent;
      }
      XRaiseWindow(display(), frame);
      XSetInputFocus(display(), target_native, RevertToParent, CurrentTime);
      sync(display());
    }
  } else {
    rect = target_bounds(target);
    input_browser_ = false;
    input_bounds_valid_ = false;
  }
  try {
    for (size_t index = 0; index < events.size(); ++index) {
      const auto &event = events[index];
      auto type = event.at("type").get<std::string>();
      if (type == "release") {
        release();
        continue;
      }
      if (type == "pointer" || type == "scroll") {
        double x = event.at("x"), y = event.at("y");
        if (x < 0 || y < 0 || x >= rect.width || y >= rect.height)
          throw std::runtime_error(
              "Input coordinate is outside the selected source");
        if (wayland())
          portal.motion(x, y);
        else if (!XTestFakeMotionEvent(display(), -1, rect.x + x, rect.y + y,
                                       0))
          throw std::runtime_error("XTest rejected pointer motion");
      }
      if (type == "pointer" && event.at("phase") != "move") {
        unsigned index = event.at("button");
        if (index > 2)
          throw std::runtime_error("Unsupported pointer button");
        int button = wayland() ? std::vector<int>{272, 273, 274}[index]
                               : std::vector<int>{1, 3, 2}[index];
        bool down = event.at("phase") == "down";
        if (wayland())
          portal.button(button, down);
        else if (!XTestFakeButtonEvent(display(), button, down, 0))
          throw std::runtime_error("XTest rejected a pointer button");
        if (down)
          buttons_.insert(button);
        else
          buttons_.erase(button);
      } else if (type == "key") {
        int code = evdev(event.at("usage"));
        bool down = event.at("down");
        if (wayland())
          portal.key(code, down);
        else if (!XTestFakeKeyEvent(display(), code + 8, down, 0))
          throw std::runtime_error("XTest rejected a key transition");
        if (down)
          keys_.insert(code);
        else
          keys_.erase(code);
      } else if (type == "scroll") {
        double dx = event.at("dx"), dy = event.at("dy");
        if (wayland())
          portal.scroll(dx, dy);
        else
          for (auto axis :
               std::vector<std::pair<double, int>>{{dy, 4}, {dx, 6}})
            for (int i = 0;
                 i < std::min(24, int(std::abs(axis.first) / 40 + 0.5)); ++i) {
              int button = axis.second + (axis.first > 0 ? 1 : 0);
              XTestFakeButtonEvent(display(), button, True, 0);
              XTestFakeButtonEvent(display(), button, False, 0);
            }
      } else if (type == "text") {
        std::string value = event.at("text");
        while (index + 1 < events.size() &&
               events[index + 1].at("type") == "text") {
          value += events[++index].at("text").get<std::string>();
        }
        if (wayland())
          text(target.is_null() ||
                       target.get<std::string>().rfind("display:", 0) == 0
                   ? Json(nullptr)
                   : target,
               value, false, nullptr);
        else
          type_text(value);
      }
      else if (type == "action") {
        auto p = event.at("action").at("parameters");
        p["window_id"] = target;
        action(event.at("action").at("operation"), p);
      }
    }
    if (!wayland())
      sync(display());
  } catch (...) {
    release();
    input_window_ = 0;
    input_target_.clear();
    input_bounds_valid_ = false;
    throw;
  }
}
/// Executes validated automation actions using the same native input and
/// accessibility owner.
void Desktop::action(const std::string &operation, const Json &p) {
  Json target = p.value("window_id", Json(nullptr));
  if (operation == "set_input_text") {
    text(target, p.at("text"), true, p.value("resource_id", Json(nullptr)));
    return;
  }
  if (operation == "focus_window") {
    if (!target.is_null()) {
      auto w = selected(target);
      if (state(w.window, ATSPI_STATE_ICONIFIED))
        throw std::runtime_error(
            "Restore the minimized source window before operating it");
    }
    show_preview(target);
    return;
  }
  if (operation == "press_key") {
    static const std::map<std::string, unsigned> keys = {
        {"ENTER", 40},  {"TAB", 43},   {"ESCAPE", 41}, {"BACKSPACE", 42},
        {"DELETE", 76}, {"HOME", 74},  {"END", 77},    {"LEFT", 80},
        {"UP", 82},     {"RIGHT", 79}, {"DOWN", 81}};
    auto name = owned_text(
        g_ascii_strup(p.at("key_code").get<std::string>().c_str(), -1));
    auto found = keys.find(name);
    if (found == keys.end())
      throw std::runtime_error("Unsupported system key: " + name);
    auto key = found->second;
    input(target,
          Json::array({{{"type", "key"}, {"usage", key}, {"down", true}},
                       {{"type", "key"}, {"usage", key}, {"down", false}}}));
    return;
  }
  if (operation == "tap" || operation == "long_press") {
    double x = p.at("x"), y = p.at("y");
    input(target, Json::array({{{"type", "pointer"},
                                {"x", x},
                                {"y", y},
                                {"phase", "down"},
                                {"button", 0}}}));
    if (operation == "long_press")
      std::this_thread::sleep_for(std::chrono::milliseconds(600));
    input(target, Json::array({{{"type", "pointer"},
                                {"x", x},
                                {"y", y},
                                {"phase", "up"},
                                {"button", 0}}}));
    return;
  }
  if (operation == "swipe") {
    double sx = p.at("start_x"), sy = p.at("start_y"), ex = p.at("end_x"),
           ey = p.at("end_y");
    input(target, Json::array({{{"type", "pointer"},
                                {"x", sx},
                                {"y", sy},
                                {"phase", "down"},
                                {"button", 0}}}));
    for (int i = 1; i <= 30; ++i) {
      input(target, Json::array({{{"type", "pointer"},
                                  {"x", sx + (ex - sx) * i / 30},
                                  {"y", sy + (ey - sy) * i / 30},
                                  {"phase", "move"},
                                  {"button", 0}}}));
      std::this_thread::sleep_for(
          std::chrono::milliseconds(p.at("duration").get<unsigned>() / 30));
    }
    input(target, Json::array({{{"type", "pointer"},
                                {"x", ex},
                                {"y", ey},
                                {"phase", "up"},
                                {"button", 0}}}));
    return;
  }
  throw std::runtime_error("Unknown native desktop operation: " + operation);
}
/// Implements structured native operations without interpreter startup or
/// optional Python modules.
Json Desktop::invoke(const std::string &operation, const Json &p) {
  if (operation == "check_selection") {
    if (wayland())
      return Json::object();
    int status;
    if (!preview_pid_ || preview_id_ != p.at("window_id") ||
        waitpid(preview_pid_, &status, WNOHANG) != 0)
      throw std::runtime_error(
          "The native window preview was closed; select the window again or "
          "clear selection before automation continues");
    return Json::object();
  }
  if (operation == "begin_surface_control") {
    stop_preview();
    release();
    return Json::object();
  }
  if (operation == "surface_capabilities")
    return {{"maxFps", 120},
            {"physicalKeyboard", true},
            {"systemKeys",
             {"ENTER", "TAB", "ESCAPE", "BACKSPACE", "DELETE", "HOME", "END",
              "LEFT", "UP", "RIGHT", "DOWN"}},
            {"textMode", "insert"}};
  if (operation == "list_displays")
    return displays();
  if (operation == "list_surface_windows") {
    Json result = Json::array();
    if (wayland())
      return result;
    auto *d = display();
    for (auto window : property(d, DefaultRootWindow(d), "_NET_CLIENT_LIST")) {
      auto pid = property(d, window, "_NET_WM_PID");
      if (pid.size() == 1 && pid[0] == static_cast<unsigned long>(preview_pid_))
        continue;
      auto hidden = property(d, window, "_NET_WM_STATE");
      auto minimized = std::find(hidden.begin(), hidden.end(),
                                 XInternAtom(d, "_NET_WM_STATE_HIDDEN",
                                             False)) != hidden.end();
      XWindowAttributes attributes{};
      if (!XGetWindowAttributes(d, window, &attributes)) {
        sync(d);
        continue;
      }
      if (attributes.map_state != IsViewable || minimized)
        continue;
      Rect rect = geometry(d, window);
      XTextProperty title{};
      std::string name;
      if (XGetTextProperty(d, window, &title,
                           XInternAtom(d, "_NET_WM_NAME", False)) &&
          title.value) {
        name.assign(reinterpret_cast<char *>(title.value), title.nitems);
        XFree(title.value);
      }
      XClassHint hint{};
      std::string app;
      if (XGetClassHint(d, window, &hint)) {
        app = hint.res_class ? hint.res_class : "";
        if (hint.res_name)
          XFree(hint.res_name);
        if (hint.res_class)
          XFree(hint.res_class);
      }
      auto active = property(d, DefaultRootWindow(d), "_NET_ACTIVE_WINDOW");
      bool focused = active.size() == 1 && active[0] == window;
      result.push_back({{"windowId", "x11:" + std::to_string(window)},
                        {"title", name},
                        {"packageName", app},
                        {"bounds", bounds_json(rect)},
                        {"isActive", focused},
                        {"isFocused", focused},
                        {"isMinimized", false}});
    }
    return result;
  }
  if (operation == "list_windows") {
    Json result = Json::array();
    for (auto &w : windows()) {
      if (atspi_accessible_get_process_id(w.app, nullptr) ==
          static_cast<unsigned>(preview_pid_))
        continue;
      result.push_back(
          {{"windowId", w.id},
           {"title", owned_text(atspi_accessible_get_name(w.window, nullptr))},
           {"packageName",
            owned_text(atspi_accessible_get_name(w.app, nullptr))},
           {"bounds", bounds_json(bounds(w.window))},
           {"isActive", state(w.window, ATSPI_STATE_ACTIVE)},
           {"isFocused", state(w.window, ATSPI_STATE_ACTIVE)},
           {"isMinimized", state(w.window, ATSPI_STATE_ICONIFIED)}});
    }
    return result;
  }
  if (operation == "get_page_info") {
    auto target = p.value("window_id", Json(nullptr));
    auto w = selected(target);
    Rect origin = target.is_null()
                      ? Rect{}
                      : (wayland() ? bounds(w.window) : target_bounds(target));
    size_t count = 0;
    Json result = {
        {"windowId", w.id},
        {"packageName", owned_text(atspi_accessible_get_name(w.app, nullptr))},
        {"activityName",
         owned_text(atspi_accessible_get_name(w.window, nullptr))},
        {"uiElements", read_node(w.window, origin, count)},
        {"scope", target.is_null() ? "desktop" : "window"},
        {"truncated", false}};
    if (!target.is_null())
      show_preview(target);
    return result;
  }
  if (operation == "capture_surface")
    return screenshot(p.value("target_window_id", Json(nullptr)),
                      p.at("max_width"), p.at("quality"), false);
  if (operation == "capture_screenshot")
    return screenshot(p.value("window_id", Json(nullptr)), 32768, 100, true);
  if (operation == "interact_surface") {
    input(p.value("target_window_id", Json(nullptr)), p.at("inputs"));
    return Json{{"browserInput", input_browser_}};
  }
  action(operation, p);
  return Json::object();
}
} // namespace operit
