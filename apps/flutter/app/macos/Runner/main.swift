import Cocoa

// Every entry point in this bundle must use the same storage/Keychain variant.
#if OPERIT_DEBUG_VARIANT
  precondition(setenv("OPERIT_DEBUG_VARIANT", "1", 1) == 0)
#else
  precondition(setenv("OPERIT_DEBUG_VARIANT", "0", 1) == 0)
#endif

// Match the desktop console commands while keeping no arguments and Flutter's
// window/data-rescue arguments on the GUI path. Core stays in the shared gateway.
let consoleCommands: Set<String> = [
  "gateway", "tui", "cli", "daemon", "rescue", "install", "uninstall",
  "help", "--help", "-h",
]

// Dispatch before NSApplicationMain registers a GUI app or loads MainMenu.xib.
// Console startup does not need an NSApplication, window, or Flutter engine.
if let command = CommandLine.arguments.dropFirst().first,
   consoleCommands.contains(command) {
  let root = Bundle.main.executableURL!.deletingLastPathComponent().path
  exit(root.withCString { operit_desktop_cli_main($0) })
}

// App-started gateways inherit this plugin identity; direct console commands
// retain their inherited instance or derive one from their selected profile.
#if OPERIT_DEBUG_VARIANT
  precondition(setenv("OPERIT_PLUGIN_SDK_INSTANCE", "debug", 1) == 0)
#else
  precondition(setenv("OPERIT_PLUGIN_SDK_INSTANCE", "", 1) == 0)
#endif

exit(NSApplicationMain(CommandLine.argc, CommandLine.unsafeArgv))
