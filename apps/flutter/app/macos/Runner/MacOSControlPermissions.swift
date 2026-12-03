import AppKit
import ApplicationServices
import Carbon

/// Keeps privacy queries passive; only an explicit Settings action requests consent.
enum MacOSControlPermissions {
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

  static func request(_ requirement: String) throws {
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
      let status = systemEventsAuthorization(ask: true)
      if status == errAEEventNotPermitted || status == errAEEventWouldRequireUserConsent {
        try openPrivacy("Privacy_Automation")
      } else if status != noErr {
        throw NSError(domain: NSOSStatusErrorDomain, code: Int(status), userInfo: [
          NSLocalizedDescriptionKey: "Unable to authorize System Events automation (\(status))."
        ])
      }
    default:
      throw NSError(domain: "MacOSControlPermissions", code: 1, userInfo: [NSLocalizedDescriptionKey: "Unknown macOS control permission"])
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
