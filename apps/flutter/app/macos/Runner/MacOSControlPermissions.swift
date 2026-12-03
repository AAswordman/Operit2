import AppKit
import ApplicationServices
import Carbon

/// Keeps privacy queries passive; only an explicit Settings action requests consent.
enum MacOSControlPermissions {
  @MainActor private static var automationRequest: Task<Void, Error>?
  static var sandboxed: Bool {
    Bundle.main.object(forInfoDictionaryKey: "OperitDistributionType") as? String == "sandbox"
  }

  static func snapshot() -> [String: [String: String]] {
    let statuses = [
      "macos.screenRecording": CGPreflightScreenCaptureAccess() ? "Satisfied" : "Missing",
      "macos.accessibility": sandboxed ? "Unavailable" :
        (AXIsProcessTrusted() && CGPreflightPostEventAccess() ? "Satisfied" : "Missing"),
      "macos.automation": sandboxed ? "Unavailable" :
        (systemEventsAuthorization(ask: false) == noErr ? "Satisfied" : "Missing"),
    ]
    return Dictionary(uniqueKeysWithValues: statuses.map { ($0.key, ["id": $0.key, "status": $0.value]) })
  }

  /// Queries the same System Events target used by the AI accessibility provider.
  static func systemEventsAuthorization(ask: Bool) -> OSStatus {
    let identifier = "com.apple.systemevents"
    var target = AEAddressDesc()
    let status = identifier.withCString {
      AECreateDesc(DescType(typeApplicationBundleID), $0, identifier.utf8.count, &target)
    }
    guard status == noErr else { return OSStatus(status) }
    defer { AEDisposeDesc(&target) }
    return AEDeterminePermissionToAutomateTarget(&target, AEEventClass(typeWildCard), AEEventID(typeWildCard), ask)
  }

  @MainActor static func request(_ requirement: String) async throws {
    switch requirement {
    case "macos.screenRecording":
      if !CGPreflightScreenCaptureAccess() && !CGRequestScreenCaptureAccess() {
        try openPrivacy("Privacy_ScreenCapture")
      }
    case "macos.accessibility":
      try requireDesktopDistribution()
      let options = [kAXTrustedCheckOptionPrompt.takeUnretainedValue() as String: true] as CFDictionary
      if !AXIsProcessTrustedWithOptions(options) || !CGPreflightPostEventAccess() {
        try openPrivacy("Privacy_Accessibility")
      }
    case "macos.automation":
      try requireDesktopDistribution()
      // Coalesce requests across pages while macOS displays its consent dialog.
      if let pending = automationRequest { try await pending.value; return }
      let pending = Task { @MainActor in
        try await authorizeSystemEvents(
          launch: launchSystemEvents,
          determine: { await Task.detached { systemEventsAuthorization(ask: true) }.value },
          openSettings: { try openPrivacy("Privacy_Automation") }
        )
      }
      automationRequest = pending
      defer { automationRequest = nil }
      try await pending.value
    default:
      throw NSError(domain: "MacOSControlPermissions", code: 1, userInfo: [NSLocalizedDescriptionKey: "Unknown macOS control permission"])
    }
  }

  /// Apple returns procNotFound when the target is stopped; it does not launch it.
  /// Keep this explicit consent flow separate from the passive snapshot query.
  @MainActor static func authorizeSystemEvents(
    launch: () async throws -> Void,
    determine: () async -> OSStatus,
    openSettings: () throws -> Void
  ) async throws {
    for attempt in 0..<3 {
      try await launch()
      let status = await determine()
      if status == noErr { return }
      if status == errAEEventNotPermitted || status == errAEEventWouldRequireUserConsent {
        try openSettings(); return
      }
      if status == procNotFound && attempt < 2 {
        // The launched service can still be registering its Apple Event endpoint.
        try await Task.sleep(nanoseconds: 150_000_000)
        continue
      }
      let message = status == procNotFound
        ? "System Events could not start. Please retry application automation authorization."
        : "macOS could not request application automation authorization (\(status))."
      throw NSError(domain: NSOSStatusErrorDomain, code: Int(status), userInfo: [NSLocalizedDescriptionKey: message])
    }
  }

  /// Starts the installed system service without activating it or prompting for consent.
  @MainActor static func launchSystemEvents() async throws {
    guard let url = NSWorkspace.shared.urlForApplication(withBundleIdentifier: "com.apple.systemevents") else {
      throw NSError(domain: "MacOSControlPermissions", code: 4, userInfo: [
        NSLocalizedDescriptionKey: "macOS System Events is unavailable on this Mac."
      ])
    }
    let configuration = NSWorkspace.OpenConfiguration()
    configuration.activates = false
    configuration.addsToRecentItems = false
    configuration.hides = true
    try await withCheckedThrowingContinuation { (completion: CheckedContinuation<Void, Error>) in
      NSWorkspace.shared.openApplication(at: url, configuration: configuration) { application, error in
        if let error = error { completion.resume(throwing: error) }
        else if application != nil { completion.resume(returning: ()) }
        else {
          completion.resume(throwing: NSError(domain: "MacOSControlPermissions", code: 4, userInfo: [
            NSLocalizedDescriptionKey: "macOS could not start System Events."
          ]))
        }
      }
    }
  }

  private static func requireDesktopDistribution() throws {
    if sandboxed {
      throw NSError(domain: "MacOSControlPermissions", code: 2, userInfo: [
        NSLocalizedDescriptionKey: "System control requires the unrestricted macOS desktop distribution."
      ])
    }
  }

  private static func openPrivacy(_ pane: String) throws {
    let url = URL(string: "x-apple.systempreferences:com.apple.preference.security?\(pane)")!
    let opened = Thread.isMainThread ? NSWorkspace.shared.open(url) : DispatchQueue.main.sync { NSWorkspace.shared.open(url) }
    guard opened else {
      throw NSError(domain: "MacOSControlPermissions", code: 3, userInfo: [NSLocalizedDescriptionKey: "Unable to open macOS Privacy & Security settings"])
    }
  }
}
