import Cocoa
import FlutterMacOS
import UserNotifications

class AppDelegate: FlutterAppDelegate, UNUserNotificationCenterDelegate {
  /// Installs the macOS notification delegate before Flutter creates its first window.
  override func applicationDidFinishLaunching(_ notification: Notification) {
    super.applicationDidFinishLaunching(notification)
    UNUserNotificationCenter.current().delegate = self
    installDataRescueMenuItem()
  }

  /// Adds a native menu command that starts a separate maintenance process.
  private func installDataRescueMenuItem() {
    let item = NSMenuItem(
      title: "\(Bundle.main.object(forInfoDictionaryKey: "CFBundleName") as! String) Data Rescue",
      action: #selector(openDataRescue),
      keyEquivalent: ""
    )
    item.target = self
    NSApp.mainMenu?.item(at: 0)?.submenu?.addItem(item)
  }

  /// Launches this bundle with the standalone rescue argument and no normal route.
  @objc private func openDataRescue() {
    launchProcess(arguments: ["--data-rescue"])
  }

  /// Starts a separate GUI process with the same bundle and storage profile.
  private func launchProcess(arguments: [String]) {
    guard let executable = Bundle.main.executableURL else {
      NSApp.presentError(NSError(domain: "Operit2", code: 1, userInfo: [NSLocalizedDescriptionKey: "Operit executable is unavailable."]))
      return
    }
    let process = Process()
    process.executableURL = executable
    process.arguments = arguments
    do {
      try process.run()
    } catch {
      NSApp.presentError(error)
    }
  }

  /// Forwards a local-notification click to the Flutter notification activation receiver.
  func userNotificationCenter(
    _ center: UNUserNotificationCenter,
    didReceive response: UNNotificationResponse,
    withCompletionHandler completionHandler: @escaping () -> Void
  ) {
    let userInfo = response.notification.request.content.userInfo
    guard let activation = userInfo["operitNotificationActivation"] as? [String: Any] else {
      completionHandler()
      return
    }
    AppleRuntimeChannel.receiveNotificationActivation(activation)
    completionHandler()
  }

  /// Keeps the frontend connected to the shared gateway after the final window closes.
  override func applicationShouldTerminateAfterLastWindowClosed(_ sender: NSApplication) -> Bool {
    return false
  }

  /// Routes repeated app launches through the same identity selection as the tray.
  override func applicationShouldHandleReopen(
    _ sender: NSApplication,
    hasVisibleWindows _: Bool
  ) -> Bool {
    if !ProcessInfo.processInfo.arguments.contains("--data-rescue") {
      launchProcess(arguments: [])
      return false
    }
    if let window = sender.windows.first(where: { $0 is MainFlutterWindow }) {
      if window.isMiniaturized { window.deminiaturize(nil) }
      window.makeKeyAndOrderFront(nil)
    }
    return true
  }

  /// Enables secure restoration for persisted macOS window state.
  override func applicationSupportsSecureRestorableState(_ app: NSApplication) -> Bool {
    return true
  }
}
