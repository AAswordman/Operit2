import AppKit

// Observe desktop state externally. Never install an input tap or record coordinates.
let targets = Set(CommandLine.arguments.dropFirst().compactMap { Int32($0) })
let app = NSApplication.shared
app.setActivationPolicy(.prohibited)
let ws = NSWorkspace.shared
var changes = 0, samples = 0, raises = 0, activeSamples = 0, movement = 0, preview = 0
var pointer = NSEvent.mouseLocation
var injected = 0, hardware = 0
var senders = Set<Int64>()
let token = ws.notificationCenter.addObserver(forName: NSWorkspace.didActivateApplicationNotification,
                                             object: nil, queue: .main) { notification in
    let pid = (notification.userInfo?[NSWorkspace.applicationUserInfoKey] as? NSRunningApplication)?.processIdentifier
    changes += 1
    print("activation", pid ?? -1, "target", targets.contains(pid ?? -1))
    fflush(stdout)
}
let monitor = NSEvent.addGlobalMonitorForEvents(matching: [.mouseMoved, .leftMouseDown, .leftMouseUp,
                                                           .rightMouseDown, .leftMouseDragged, .scrollWheel]) { event in
    guard let cg = event.cgEvent else { return }
    let pid = cg.getIntegerValueField(.eventSourceUnixProcessID)
    if pid == 0 { hardware += 1 }
    else { injected += 1; senders.insert(pid) }
}
func observe() {
    samples += 1
    let front = ws.frontmostApplication?.processIdentifier ?? -1
    if targets.contains(front) { activeSamples += 1 }
    let current = NSEvent.mouseLocation
    if current != pointer { movement += 1; pointer = current }
    guard samples % 4 == 1 else { return }
    let rows = CGWindowListCopyWindowInfo([.optionOnScreenOnly, .excludeDesktopElements], 0) as? [[String:Any]] ?? []
    if rows.contains(where: { $0[kCGWindowName as String] as? String == "Operit Window Preview" }) { preview += 1 }
    for row in rows where (row[kCGWindowLayer as String] as? Int) == 0 {
        let owner = row[kCGWindowOwnerPID as String] as? pid_t ?? -1
        if owner == front { break }
        if targets.contains(owner) { raises += 1; break }
    }
}
DispatchQueue.global().async {
    _ = readLine()
    DispatchQueue.main.async {
        print("samples",samples,"active",activeSamples,"aboveFront",raises,"activations",changes,
              "previewSamples",preview,"pointerChanges",movement,"monitor",monitor != nil,
              "zeroPIDEvents",hardware,"nonzeroPIDEvents",injected,"senders",senders.sorted())
        fflush(stdout)
        exit(0)
    }
}
print("ready")
fflush(stdout)
Timer.scheduledTimer(withTimeInterval: 0.008, repeats: true) { _ in observe() }
app.run()
