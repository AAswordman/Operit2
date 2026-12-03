#include <X11/Xatom.h>
#include <X11/extensions/Xrandr.h>
#include <gio/gio.h>
#include <gdk/gdkx.h>
#include <gtk/gtk.h>
#include <cstdio>
#include <cstring>
#include <string>
#include <unistd.h>

struct PortalReply {
  GDBusConnection *bus;
  std::string sender, path;
  bool create;
};
/// Emits a protocol-correct portal response after the asynchronous request
/// handle has returned.
static gboolean portal_response(gpointer data) {
  auto *pending = static_cast<PortalReply *>(data);
  GVariantBuilder results;
  g_variant_builder_init(&results, G_VARIANT_TYPE_VARDICT);
  if (pending->create)
    g_variant_builder_add(
        &results, "{sv}", "session_handle",
        g_variant_new_string(
            "/org/freedesktop/portal/desktop/session/operit_fixture"));
  g_dbus_connection_emit_signal(
      pending->bus, pending->sender.c_str(), pending->path.c_str(),
      "org.freedesktop.portal.Request", "Response",
      g_variant_new("(u@a{sv})", pending->create ? 0u : 1u,
                    g_variant_builder_end(&results)),
      nullptr);
  delete pending;
  return G_SOURCE_REMOVE;
}
/// Creates a session then denies device authorization to verify cleanup and
/// absence of backend substitution.
static void portal_call(GDBusConnection *bus, const gchar *sender,
                        const gchar *, const gchar *, const gchar *method,
                        GVariant *parameters, GDBusMethodInvocation *invocation,
                        gpointer) {
  if (std::strcmp(method, "Close") == 0) {
    g_dbus_method_invocation_return_value(invocation, nullptr);
    std::puts("{\"closed\":true}");
    std::fflush(stdout);
    return;
  }
  bool create = std::strcmp(method, "CreateSession") == 0;
  GVariant *options = nullptr;
  if (create)
    g_variant_get(parameters, "(@a{sv})", &options);
  else {
    const gchar *session = nullptr;
    g_variant_get(parameters, "(&o@a{sv})", &session, &options);
  }
  const gchar *token = nullptr;
  g_variant_lookup(options, "handle_token", "&s", &token);
  std::string owner = sender + 1;
  for (auto &c : owner)
    if (c == '.')
      c = '_';
  std::string path =
      "/org/freedesktop/portal/desktop/request/" + owner + "/" + token;
  g_dbus_method_invocation_return_value(invocation,
                                        g_variant_new("(o)", path.c_str()));
  auto *pending = new PortalReply{bus, sender, path, create};
  g_timeout_add(10, portal_response, pending);
  g_variant_unref(options);
}
/// Reports name acquisition so the test never races activation of a real
/// desktop portal.
static void portal_ready(GDBusConnection *, const gchar *, gpointer) {
  std::puts("{\"ready\":true}");
  std::fflush(stdout);
}
/// Ends the private portal fixture when its supervising test closes stdin.
static gboolean portal_eof(GIOChannel *, GIOCondition, gpointer data) {
  g_main_loop_quit(static_cast<GMainLoop *>(data));
  return G_SOURCE_REMOVE;
}
/// Hosts the real portal D-Bus signatures without acquiring any screen or input
/// permission.
static int portal_fixture() {
  const char *xml =
      "<node><interface name='org.freedesktop.portal.RemoteDesktop'>"
      "<method name='CreateSession'><arg type='a{sv}' direction='in'/><arg "
      "type='o' direction='out'/></method>"
      "<method name='SelectDevices'><arg type='o' direction='in'/><arg "
      "type='a{sv}' direction='in'/><arg type='o' direction='out'/></method>"
      "</interface><interface name='org.freedesktop.portal.Session'><method "
      "name='Close'/></interface></node>";
  auto *bus = g_bus_get_sync(G_BUS_TYPE_SESSION, nullptr, nullptr);
  auto *info = g_dbus_node_info_new_for_xml(xml, nullptr);
  static const GDBusInterfaceVTable table{
      portal_call, nullptr, nullptr, {nullptr}};
  auto desktop = g_dbus_connection_register_object(
      bus, "/org/freedesktop/portal/desktop", info->interfaces[0], &table,
      nullptr, nullptr, nullptr);
  auto session = g_dbus_connection_register_object(
      bus, "/org/freedesktop/portal/desktop/session/operit_fixture",
      info->interfaces[1], &table, nullptr, nullptr, nullptr);
  auto name = g_bus_own_name_on_connection(
      bus, "org.freedesktop.portal.Desktop", G_BUS_NAME_OWNER_FLAGS_NONE,
      portal_ready, nullptr, nullptr, nullptr);
  auto *loop = g_main_loop_new(nullptr, FALSE);
  auto *input = g_io_channel_unix_new(0);
  g_io_add_watch(input,
                 static_cast<GIOCondition>(G_IO_IN | G_IO_HUP | G_IO_ERR),
                 portal_eof, loop);
  g_main_loop_run(loop);
  g_bus_unown_name(name);
  g_dbus_connection_unregister_object(bus, desktop);
  g_dbus_connection_unregister_object(bus, session);
  g_io_channel_unref(input);
  g_main_loop_unref(loop);
  g_dbus_node_info_unref(info);
  g_object_unref(bus);
  return 0;
}

struct Fixture {
  GtkWidget *window;
  GtkWidget *entry;
  int count = 0;
  bool covered = false;
};
/// Paints a source color that remains identifiable when another native window
/// covers it.
static gboolean draw(GtkWidget *, cairo_t *cr, gpointer data) {
  auto *fixture = static_cast<Fixture *>(data);
  cairo_set_source_rgb(cr,
                       fixture->covered ? 0.2
                       : fixture->count ? 0
                                        : 1,
                       fixture->count ? 1 : 0,
                       fixture->covered ? 0.2
                       : fixture->count ? 0
                                        : 1);
  cairo_paint(cr);
  return FALSE;
}
/// Reports real native button events to the supervising integration test.
static void clicked(GtkWidget *, gpointer data) {
  auto *fixture = static_cast<Fixture *>(data);
  ++fixture->count;
  gtk_widget_queue_draw(fixture->window);
  std::printf("{\"count\":%d}\n", fixture->count);
  std::fflush(stdout);
}
/// Releases fixture resources through the same stdin lifetime used by the
/// production provider.
static gboolean input(GIOChannel *, GIOCondition, gpointer) {
  gtk_main_quit();
  return G_SOURCE_REMOVE;
}
/// Hosts real accessible GTK controls and publishes exact native coordinates.
int main(int argc, char **argv) {
  if (argc > 1 && std::strcmp(argv[1], "--portal-deny") == 0)
    return portal_fixture();
  gtk_init(&argc, &argv);
  Fixture fixture;
  fixture.covered = argc > 1 && std::strcmp(argv[1], "--cover") == 0;
  fixture.window = gtk_window_new(GTK_WINDOW_TOPLEVEL);
  gtk_window_set_title(GTK_WINDOW(fixture.window),
                       fixture.covered ? "Operit cover fixture"
                                       : "Operit native source fixture");
  gtk_window_set_decorated(GTK_WINDOW(fixture.window), FALSE);
  gtk_window_set_default_size(GTK_WINDOW(fixture.window),
                              fixture.covered ? 1024 : 320,
                              fixture.covered ? 768 : 240);
  gtk_window_move(GTK_WINDOW(fixture.window), fixture.covered ? 0 : 120,
                  fixture.covered ? 0 : 100);
  auto *fixed = gtk_fixed_new();
  auto *background = gtk_drawing_area_new();
  gtk_widget_set_size_request(background, fixture.covered ? 1024 : 320,
                              fixture.covered ? 768 : 240);
  gtk_fixed_put(GTK_FIXED(fixed), background, 0, 0);
  g_signal_connect(background, "draw", G_CALLBACK(draw), &fixture);
  if (!fixture.covered) {
    fixture.entry = gtk_entry_new();
    gtk_fixed_put(GTK_FIXED(fixed), fixture.entry, 20, 20);
    auto *button = gtk_button_new_with_label("Count button");
    gtk_widget_set_size_request(button, 140, 40);
    gtk_fixed_put(GTK_FIXED(fixed), button, 60, 80);
    g_signal_connect(button, "clicked", G_CALLBACK(clicked), &fixture);
  }
  gtk_container_add(GTK_CONTAINER(fixture.window), fixed);
  gtk_widget_show_all(fixture.window);
  auto *display = gdk_x11_display_get_xdisplay(gdk_display_get_default());
  auto window = gdk_x11_window_get_xid(gtk_widget_get_window(fixture.window));
  Atom atom = XInternAtom(display, "_NET_CLIENT_LIST", False);
  Window root = DefaultRootWindow(display);
  XChangeProperty(display, root, atom, XA_WINDOW, 32, PropModeAppend,
                  reinterpret_cast<unsigned char *>(&window), 1);
  auto *resources = XRRGetScreenResourcesCurrent(display, root);
  if (resources && resources->noutput)
    XRRSetOutputPrimary(display, root, resources->outputs[0]);
  if (resources)
    XRRFreeScreenResources(resources);
  XRaiseWindow(display, window);
  XSync(display, False);
  std::printf("{\"pid\":%d,\"xid\":%lu}\n", getpid(), window);
  std::fflush(stdout);
  auto *channel = g_io_channel_unix_new(0);
  g_io_add_watch(channel,
                 static_cast<GIOCondition>(G_IO_IN | G_IO_HUP | G_IO_ERR),
                 input, nullptr);
  gtk_main();
  g_io_channel_unref(channel);
  gtk_widget_destroy(fixture.window);
  return 0;
}
