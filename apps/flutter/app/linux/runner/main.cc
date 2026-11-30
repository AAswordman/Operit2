#include "my_application.h"

#include <unistd.h>

#include <cstdio>
#include <cstring>
#include <string>

namespace {

// Headless verbs handled by the sibling operit2-cli executable instead of the
// GUI, so one app installation serves the window, the TUI, and the gateway.
constexpr const char* const kOperitCliSubcommands[] = {"gateway", "tui",
                                                       "cli",     "daemon",
                                                       "rescue", "install", "uninstall"};

}  // namespace

/// Dispatches console commands before creating any Flutter application state.
int main(int argc, char** argv) {
  if (argc > 1) {
    for (const char* subcommand : kOperitCliSubcommands) {
      if (std::strcmp(argv[1], subcommand) != 0) {
        continue;
      }
      char self_path[4096];
      const ssize_t self_length =
          ::readlink("/proc/self/exe", self_path, sizeof(self_path) - 1);
      if (self_length <= 0 || self_length == sizeof(self_path) - 1) {
        std::fprintf(stderr, "Cannot resolve the desktop CLI launcher path\n");
        return 1;
      }
      self_path[self_length] = '\0';
      std::string cli_path(self_path);
      const size_t slash = cli_path.find_last_of('/');
      cli_path.resize(slash);
      cli_path += "/operit2-cli";
      argv[0] = cli_path.data();
      ::execv(cli_path.c_str(), argv);
      std::fprintf(stderr, "operit2-cli not found next to %s\n", self_path);
      return 127;
    }
  }
  g_autoptr(MyApplication) app = my_application_new();
  return g_application_run(G_APPLICATION(app), argc, argv);
}
