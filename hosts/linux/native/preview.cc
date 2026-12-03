#include "desktop.h"
#include <algorithm>
#include <cmath>
#include <cstdio>
#include <gdk/gdkx.h>

namespace operit {
namespace {
struct Preview {
  Json target;
  std::unique_ptr<Capture> capture;
  GtkWidget *image = nullptr, *window = nullptr, *menu = nullptr,
            *dock = nullptr;
  GstBuffer *buffer = nullptr;
  GdkRectangle workarea{};
  int requested_width = 320, width = 320, height = 240;
  bool docked = false, ready = false;
};
/// Constructs the same rounded outline for source pixels, input shape and
/// shadow.
void outline(cairo_t *cr, double x, double y, double width, double height,
             double radius) {
  cairo_new_sub_path(cr);
  cairo_arc(cr, x + width - radius, y + radius, radius, -G_PI / 2, 0);
  cairo_arc(cr, x + width - radius, y + height - radius, radius, 0, G_PI / 2);
  cairo_arc(cr, x + radius, y + height - radius, radius, G_PI / 2, G_PI);
  cairo_arc(cr, x + radius, y + radius, radius, G_PI, 3 * G_PI / 2);
  cairo_close_path(cr);
}
/// Resizes only the viewing card and excludes its alpha shadow from pointer
/// input.
void resize(Preview &p) {
  auto source = p.capture->bounds;
  double ratio = std::min(double(p.requested_width) / source.width,
                          p.workarea.height * 0.7 / source.height);
  p.width = p.docked ? 64 : std::max(64, int(std::round(source.width * ratio)));
  p.height =
      p.docked ? 64 : std::max(64, int(std::round(source.height * ratio)));
  gtk_widget_set_size_request(p.image, p.width + 36, p.height + 36);
  gtk_window_resize(GTK_WINDOW(p.window), p.width + 36, p.height + 36);
  double radius = std::min({22.0, p.width / 2.0, p.height / 2.0});
  auto *region = cairo_region_create();
  for (int y = 0; y < p.height; ++y) {
    double distance =
        std::max({0.0, radius - (y + 0.5), (y + 0.5) - (p.height - radius)});
    int inset = std::ceil(
        radius -
        std::sqrt(std::max(0.0, radius * radius - distance * distance)));
    cairo_rectangle_int_t row{18 + inset, 18 + y,
                              std::max(1, p.width - inset * 2), 1};
    cairo_region_union_rectangle(region, &row);
  }
  gtk_widget_input_shape_combine_region(p.window, region);
  cairo_region_destroy(region);
}
/// Paints exact native pixels into an RGBA rounded card without changing the
/// original window.
gboolean draw(GtkWidget *, cairo_t *cr, gpointer data) {
  auto &p = *static_cast<Preview *>(data);
  cairo_set_operator(cr, CAIRO_OPERATOR_SOURCE);
  cairo_set_source_rgba(cr, 0, 0, 0, 0);
  cairo_paint(cr);
  cairo_set_operator(cr, CAIRO_OPERATOR_OVER);
  double radius = std::min({22.0, p.width / 2.0, p.height / 2.0});
  for (int spread = 12; spread > 0; --spread) {
    outline(cr, 18 - spread, 20 - spread, p.width + spread * 2,
            p.height + spread * 2, radius + spread);
    cairo_set_source_rgba(cr, 0, 0, 0, 2.0 / 255);
    cairo_fill(cr);
  }
  if (!p.buffer)
    return FALSE;
  GstMapInfo map{};
  if (!gst_buffer_map(p.buffer, &map, GST_MAP_READ))
    return FALSE;
  auto size = p.capture->bounds;
  auto *surface = cairo_image_surface_create_for_data(
      map.data, CAIRO_FORMAT_RGB24, size.width, size.height, size.width * 4);
  cairo_save(cr);
  outline(cr, 18, 18, p.width, p.height, radius);
  cairo_clip(cr);
  cairo_translate(cr, 18, 18);
  cairo_scale(cr, double(p.width) / size.width, double(p.height) / size.height);
  cairo_set_source_surface(cr, surface, 0, 0);
  cairo_paint(cr);
  cairo_restore(cr);
  cairo_surface_destroy(surface);
  gst_buffer_unmap(p.buffer, &map);
  if (!p.ready) {
    p.ready = true;
    std::puts("{\"ready\":true}");
    std::fflush(stdout);
  }
  return FALSE;
}
/// Rebinds a resized native source through a typed geometry event and releases
/// the old pixmap.
gboolean refresh(gpointer data) {
  auto &p = *static_cast<Preview *>(data);
  try {
    GstBuffer *next = nullptr;
    try {
      next = p.capture->frame();
    } catch (const SourceGeometryChanged &) {
      p.capture.reset();
      p.capture = std::make_unique<Capture>(p.target);
      next = p.capture->frame();
      resize(p);
    }
    if (p.buffer)
      gst_buffer_unref(p.buffer);
    p.buffer = next;
    gtk_widget_queue_draw(p.image);
    return G_SOURCE_CONTINUE;
  } catch (const std::exception &error) {
    std::fprintf(stderr, "Native preview: %s\n", error.what());
    gtk_main_quit();
    return G_SOURCE_REMOVE;
  }
}
/// Treats owner EOF as release of the viewing card rather than closure of the
/// source application.
gboolean eof(GIOChannel *, GIOCondition, gpointer) {
  gtk_main_quit();
  return G_SOURCE_REMOVE;
}
/// Ends the GTK viewing loop when its close control is used.
void closed(GtkWidget *, gpointer) { gtk_main_quit(); }
/// Opens or fullscreens the original only when the user selects that explicit
/// menu action.
void original(GtkWidget *item, gpointer data) {
  auto &p = *static_cast<Preview *>(data);
  auto *window = gdk_x11_window_foreign_new_for_display(
      gtk_widget_get_display(p.window), p.capture->native_window());
  if (!window)
    return;
  if (g_object_get_data(G_OBJECT(item), "fullscreen"))
    gdk_window_fullscreen(window);
  gdk_window_focus(window, GDK_CURRENT_TIME);
  g_object_unref(window);
  gtk_main_quit();
}
/// Changes only the preview's requested display width.
void change_size(GtkWidget *item, gpointer data) {
  auto &p = *static_cast<Preview *>(data);
  p.requested_width =
      GPOINTER_TO_INT(g_object_get_data(G_OBJECT(item), "width"));
  p.docked = false;
  gtk_menu_item_set_label(GTK_MENU_ITEM(p.dock), "Minimize preview");
  resize(p);
}
/// Docks the viewing card without minimizing or resizing its original.
void dock(GtkWidget *, gpointer data) {
  auto &p = *static_cast<Preview *>(data);
  p.docked = !p.docked;
  gtk_menu_item_set_label(GTK_MENU_ITEM(p.dock),
                          p.docked ? "Restore preview" : "Minimize preview");
  resize(p);
  gtk_window_move(GTK_WINDOW(p.window),
                  p.workarea.x + p.workarea.width - p.width - 34,
                  p.workarea.y - 2);
}
/// Supports native card dragging and the existing preview context menu.
gboolean pressed(GtkWidget *, GdkEventButton *event, gpointer data) {
  auto &p = *static_cast<Preview *>(data);
  if (event->button == 3) {
    gtk_menu_popup_at_pointer(GTK_MENU(p.menu),
                              reinterpret_cast<GdkEvent *>(event));
    return TRUE;
  }
  if (event->button == 1) {
    gtk_window_begin_move_drag(GTK_WINDOW(p.window), event->button,
                               event->x_root, event->y_root, event->time);
    return TRUE;
  }
  return FALSE;
}
/// Creates one native context-menu action with scoped callback data.
GtkWidget *menu_item(Preview &p, const char *label, GCallback callback) {
  auto *item = gtk_menu_item_new_with_label(label);
  gtk_menu_shell_append(GTK_MENU_SHELL(p.menu), item);
  g_signal_connect(item, "activate", callback, &p);
  return item;
}
} // namespace
/// Displays the existing rounded live preview using bundled native GTK and
/// shared-memory capture.
int run_preview(const Json &target) {
  Preview p;
  p.target = target;
  try {
    if (wayland())
      throw std::runtime_error(
          "Wayland previews belong to the authorized desktop portal source");
    Desktop desktop;
    g_setenv("GDK_BACKEND", "x11", TRUE);
    if (!gtk_init_check(nullptr, nullptr))
      throw std::runtime_error("The native GTK display is unavailable");
    auto *screen = gdk_screen_get_default();
    auto *visual = gdk_screen_get_rgba_visual(screen);
    if (!gdk_screen_is_composited(screen) || !visual)
      throw std::runtime_error("Rounded native window previews require an X11 "
                               "compositing window manager");
    p.capture = std::make_unique<Capture>(target);
    p.buffer = p.capture->frame();
    p.window = gtk_window_new(GTK_WINDOW_TOPLEVEL);
    g_object_ref(p.window);
    gtk_window_set_title(GTK_WINDOW(p.window), "Operit Window Preview");
    gtk_window_set_wmclass(GTK_WINDOW(p.window), "operit-window-preview",
                           "OperitWindowPreview");
    gtk_window_set_decorated(GTK_WINDOW(p.window), FALSE);
    gtk_window_set_resizable(GTK_WINDOW(p.window), FALSE);
    gtk_window_set_accept_focus(GTK_WINDOW(p.window), FALSE);
    gtk_window_set_focus_on_map(GTK_WINDOW(p.window), FALSE);
    gtk_window_set_skip_taskbar_hint(GTK_WINDOW(p.window), TRUE);
    gtk_window_set_skip_pager_hint(GTK_WINDOW(p.window), TRUE);
    gtk_window_set_keep_above(GTK_WINDOW(p.window), TRUE);
    gtk_widget_set_app_paintable(p.window, TRUE);
    gtk_widget_set_visual(p.window, visual);
    gtk_widget_add_events(p.window, GDK_BUTTON_PRESS_MASK);
    auto *monitor =
        gdk_display_get_primary_monitor(gtk_widget_get_display(p.window));
    if (!monitor)
      throw std::runtime_error("The desktop has no primary preview monitor");
    gdk_monitor_get_workarea(monitor, &p.workarea);
    p.image = gtk_drawing_area_new();
    gtk_container_add(GTK_CONTAINER(p.window), p.image);
    p.menu = gtk_menu_new();
    g_object_ref_sink(p.menu);
    menu_item(p, "Open original window", G_CALLBACK(original));
    auto *full = menu_item(p, "Fullscreen", G_CALLBACK(original));
    g_object_set_data(G_OBJECT(full), "fullscreen", GINT_TO_POINTER(1));
    p.dock = menu_item(p, "Minimize preview", G_CALLBACK(dock));
    for (auto width : {320, 480, 720}) {
      auto label = std::to_string(width) + " px";
      auto *item = menu_item(p, label.c_str(), G_CALLBACK(change_size));
      g_object_set_data(G_OBJECT(item), "width", GINT_TO_POINTER(width));
    }
    menu_item(p, "Close preview", G_CALLBACK(closed));
    gtk_widget_show_all(p.menu);
    g_signal_connect(p.image, "draw", G_CALLBACK(draw), &p);
    g_signal_connect(p.window, "destroy", G_CALLBACK(closed), nullptr);
    g_signal_connect(p.window, "button-press-event", G_CALLBACK(pressed), &p);
    resize(p);
    gtk_window_move(GTK_WINDOW(p.window),
                    p.workarea.x + p.workarea.width - p.width - 34,
                    p.workarea.y - 2);
    gtk_widget_show_all(p.window);
    auto timer = g_timeout_add(66, refresh, &p);
    auto *input = g_io_channel_unix_new(0);
    auto watch = g_io_add_watch(
        input, static_cast<GIOCondition>(G_IO_IN | G_IO_HUP | G_IO_ERR), eof,
        nullptr);
    gtk_main();
    if (g_main_context_find_source_by_id(nullptr, timer))
      g_source_remove(timer);
    if (g_main_context_find_source_by_id(nullptr, watch))
      g_source_remove(watch);
    g_io_channel_unref(input);
    gtk_widget_destroy(p.window);
    g_object_unref(p.window);
    gtk_widget_destroy(p.menu);
    g_object_unref(p.menu);
    gst_buffer_unref(p.buffer);
    return 0;
  } catch (const std::exception &error) {
    std::puts(Json({{"ready", false}, {"error", error.what()}}).dump().c_str());
    std::fflush(stdout);
    if (p.menu) {
      gtk_widget_destroy(p.menu);
      g_object_unref(p.menu);
    }
    if (p.window) {
      gtk_widget_destroy(p.window);
      g_object_unref(p.window);
    }
    if (p.buffer)
      gst_buffer_unref(p.buffer);
    return 1;
  }
}
} // namespace operit
