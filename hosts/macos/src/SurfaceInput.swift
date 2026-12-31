import AppKit
import ApplicationServices

/// Owns one remote controller's physical input, including cleanup after pipe closure.
@MainActor
final class DeviceSurfaceInput {
    private var keys: Set<Int> = []
    private var capsLock = CGEventSource.flagsState(.combinedSessionState).contains(.maskAlphaShift)
    private var buttons: Set<Int> = []
    private var point = CGPoint.zero
    private var clickPoint = CGPoint.zero
    private var clickButton = -1
    private var clickAt: TimeInterval = 0
    private var clickCount: Int64 = 0
    private let permitted: () -> Bool
    private let displayPost: (CGEvent) throws -> Void
    private var post: (CGEvent) throws -> Void
    private var destination: String?
    private let displayFrame: (String?) throws -> CGRect

    init(permitted: @escaping () -> Bool = { AXIsProcessTrusted() && CGPreflightPostEventAccess() },
         post: @escaping (CGEvent) throws -> Void = { $0.post(tap: .cghidEventTap) },
         displayFrame: @escaping (String?) throws -> CGRect = DeviceSurfaceInput.display) {
        self.permitted = permitted; self.displayPost = post; self.post = post; self.displayFrame = displayFrame
    }

    nonisolated private static func failure(_ message: String) -> NSError {
        NSError(domain: "DeviceSurfaceInput", code: 1, userInfo: [NSLocalizedDescriptionKey: message])
    }

    nonisolated private static func display(_ identity: String?) throws -> CGRect {
        let id: CGDirectDisplayID
        if let identity = identity {
            guard identity.hasPrefix("display:"), let parsed = UInt32(identity.dropFirst(8)) else {
                throw failure("Invalid display identity")
            }
            id = parsed
        } else { id = CGMainDisplayID() }
        guard CGDisplayIsActive(id) != 0 else {
            throw failure(identity == nil
                ? "macOS has no active primary display; wake this Mac or reconnect a display and retry"
                : "UI_WINDOW_UNAVAILABLE: The selected display has disconnected; refresh the screen list")
        }
        let frame = CGDisplayBounds(id)
        guard frame.width > 0, frame.height > 0 else { throw failure("UI_NOT_READY: The selected display has no drawable frame") }
        return frame
    }

    static func requestAccessibilityTree(_ application: AXUIElement) {
        for attribute in ["AXManualAccessibility", "AXEnhancedUserInterface"] {
            AXUIElementSetAttributeValue(application, attribute as CFString, kCFBooleanTrue)
        }
    }

    static func attribute(_ element: AXUIElement, _ name: String) throws -> CFTypeRef {
        var value: CFTypeRef?
        var status = AXUIElementCopyAttributeValue(element, name as CFString, &value)
        // Only a read can be retried safely. Never replay an action with an uncertain result.
        if status == .cannotComplete {
            status = AXUIElementCopyAttributeValue(element, name as CFString, &value)
        }
        guard status == .success, let value else {
            throw failure("Cannot read \(name) on the selected window (AX \(status.rawValue))")
        }
        return value
    }

    static func frame(_ window: AXUIElement) throws -> CGRect {
        let position = try attribute(window, kAXPositionAttribute)
        let size = try attribute(window, kAXSizeAttribute)
        var origin = CGPoint.zero, dimensions = CGSize.zero
        guard CFGetTypeID(position) == AXValueGetTypeID(), CFGetTypeID(size) == AXValueGetTypeID(),
              AXValueGetValue(position as! AXValue, .cgPoint, &origin),
              AXValueGetValue(size as! AXValue, .cgSize, &dimensions), dimensions.width > 0, dimensions.height > 0 else {
            throw failure("UI_NOT_READY: The selected window has no drawable frame")
        }
        return CGRect(origin: origin, size: dimensions)
    }

    /// The PID and the unique matching AX window are the routing authority.
    /// Launch Services metadata can briefly disappear while switching apps.
    static func window(_ identity: String) throws -> (pid_t, AXUIElement) {
        let parts = identity.split(separator: ":", omittingEmptySubsequences: false)
        guard parts.count == 2, let pid = pid_t(parts[0]), pid > 0, let hash = UInt(parts[1]) else {
            throw failure("UI_WINDOW_UNAVAILABLE: Invalid native window identity")
        }
        let owner = AXUIElementCreateApplication(pid)
        AXUIElementSetMessagingTimeout(owner, 0.25)
        let windows = try attribute(owner, kAXWindowsAttribute) as? [AXUIElement] ?? []
        let matches = windows.filter { CFHash($0) == hash }
        var actual: pid_t = 0
        guard matches.count == 1,
              let target = matches.first, AXUIElementGetPid(target, &actual) == .success, actual == pid else {
            throw failure("UI_WINDOW_UNAVAILABLE: The selected window has closed or is ambiguous; refresh the window list")
        }
        return (pid, target)
    }

    static func nativeWindows() -> [[String: Any]] {
        CGWindowListCopyWindowInfo([.optionAll, .excludeDesktopElements], kCGNullWindowID) as? [[String: Any]] ?? []
    }

    /// Resolve the WindowServer number only for pixel capture and raw pointer delivery.
    nonisolated static func windowNumber(_ native: [[String: Any]], pid: pid_t, frame: CGRect) throws -> CGWindowID {
        let matches = native.compactMap { row -> CGWindowID? in
            guard row[kCGWindowOwnerPID as String] as? pid_t == pid, row[kCGWindowLayer as String] as? Int == 0,
                  let geometry = row[kCGWindowBounds as String] as? NSDictionary,
                  let candidate = CGRect(dictionaryRepresentation: geometry),
                  abs(candidate.minX - frame.minX) < 1, abs(candidate.minY - frame.minY) < 1,
                  abs(candidate.width - frame.width) < 1, abs(candidate.height - frame.height) < 1 else { return nil }
            return row[kCGWindowNumber as String] as? CGWindowID
        }
        guard matches.count == 1 else { throw failure("Could not resolve the exact selected capture window") }
        return matches[0]
    }

    static func windowWheel(_ event: CGEvent, number: CGWindowID, location: CGPoint) throws -> CGEvent {
        // A wheel posted to a PID alone arrives with windowNumber 0.
        // Keep AppKit's window binding while replacing the carrier's payload.
        guard let wheel = NSEvent.mouseEvent(with: .mouseMoved, location: location,
            modifierFlags: NSEvent.ModifierFlags(rawValue: UInt(event.flags.rawValue)),
            timestamp: ProcessInfo.processInfo.systemUptime, windowNumber: Int(number),
            context: nil, eventNumber: 0, clickCount: 0, pressure: 0)?.cgEvent else {
            throw Self.failure("Could not bind scroll to the selected window")
        }
        wheel.type = .scrollWheel
        for field: CGEventField in [.scrollWheelEventIsContinuous, .scrollWheelEventDeltaAxis1,
            .scrollWheelEventDeltaAxis2, .scrollWheelEventPointDeltaAxis1, .scrollWheelEventPointDeltaAxis2,
            .scrollWheelEventFixedPtDeltaAxis1, .scrollWheelEventFixedPtDeltaAxis2] {
            wheel.setIntegerValueField(field, value: event.getIntegerValueField(field))
        }
        return wheel
    }

    /// Both AI and window-scoped manual input bypass the global event tap. The
    /// route stays bound through release, even if the window subsequently closes.
    func routeToWindow(pid: pid_t, window: AXUIElement, frame: CGRect, pointer: Bool) throws {
        let number = pointer ? try Self.windowNumber(Self.nativeWindows(), pid: pid, frame: frame) : nil
        let top = CGDisplayBounds(CGMainDisplayID()).height
        post = { event in
            if event.type == .keyDown || event.type == .keyUp || event.type == .flagsChanged {
                let focused = try Self.attribute(AXUIElementCreateApplication(pid), kAXFocusedWindowAttribute)
                guard CFEqual(focused, window) else { throw Self.failure("UI_FOCUS_REQUIRED: No keyboard destination in the selected window") }
                event.postToPid(pid)
                return
            }
            guard let number = number else { throw Self.failure("Missing pointer destination") }
            // Even PID-targeted mouseDown can raise a covered window without
            // activating its application. Never fall back to it in the background.
            if [.leftMouseDown, .rightMouseDown, .otherMouseDown].contains(event.type) {
                let top = Self.nativeWindows().first {
                    $0[kCGWindowLayer as String] as? Int == 0 && $0[kCGWindowIsOnscreen as String] as? Bool == true
                }
                guard NSWorkspace.shared.frontmostApplication?.processIdentifier == pid,
                      top?[kCGWindowNumber as String] as? CGWindowID == number else {
                    throw Self.failure("UI_INPUT_REJECTED: This control has no supported background action.")
                }
            }
            // The NSEvent bridge flips the window-local ordinate against the main display.
            let location = CGPoint(x: event.location.x - frame.minX, y: top - (event.location.y - frame.minY))
            let native: CGEvent
            if event.type == .scrollWheel {
                native = try Self.windowWheel(event, number: number, location: location)
            } else {
                guard let kind = NSEvent.EventType(rawValue: UInt(event.type.rawValue)),
                      let click = NSEvent.mouseEvent(with: kind, location: location,
                          modifierFlags: NSEvent.ModifierFlags(rawValue: UInt(event.flags.rawValue)),
                          timestamp: ProcessInfo.processInfo.systemUptime, windowNumber: Int(number), context: nil,
                          eventNumber: 1, clickCount: Int(event.getIntegerValueField(.mouseEventClickState)),
                          pressure: [.leftMouseDown, .rightMouseDown, .otherMouseDown].contains(event.type) ? 1 : 0)?.cgEvent
                else { throw Self.failure("Could not create a window-local pointer event") }
                click.setIntegerValueField(.mouseEventButtonNumber, value: event.getIntegerValueField(.mouseEventButtonNumber))
                native = click
            }
            native.setIntegerValueField(.mouseEventWindowUnderMousePointer, value: Int64(number))
            native.setIntegerValueField(.mouseEventWindowUnderMousePointerThatCanHandleThisEvent, value: Int64(number))
            native.postToPid(pid)
        }
    }

    private var flags: CGEventFlags {
        var flags: CGEventFlags = []
        if capsLock { flags.insert(.maskAlphaShift) }
        if !keys.isDisjoint(with: [225, 229]) { flags.insert(.maskShift) }
        if !keys.isDisjoint(with: [224, 228]) { flags.insert(.maskControl) }
        if !keys.isDisjoint(with: [226, 230]) { flags.insert(.maskAlternate) }
        if !keys.isDisjoint(with: [227, 231]) { flags.insert(.maskCommand) }
        return flags
    }

    private func emit(_ event: CGEvent?) throws {
        guard let event = event else { throw Self.failure("macOS could not create a remote input event") }
        event.flags = flags; try post(event)
    }

    private static let usages = ["ENTER":40,"SPACE":44,"TAB":43,"ESCAPE":41,"BACKSPACE":42,"DELETE":76,"HOME":74,"END":77,"LEFT":80,"UP":82,"RIGHT":79,"DOWN":81]
    static let systemKeys = usages.keys.sorted()

    private static let keyCodes: [Int: CGKeyCode] = {
        var codes: [Int: CGKeyCode] = [30:18,31:19,32:20,33:21,34:23,35:22,36:26,37:28,38:25,39:29,
            40:36,41:53,42:51,43:48,44:49,45:27,46:24,47:33,48:30,49:42,51:41,52:39,53:50,54:43,55:47,56:44,57:57,
            58:122,59:120,60:99,61:118,62:96,63:97,64:98,65:100,66:101,67:109,68:103,69:111,
            73:114,74:115,75:116,76:117,77:119,78:121,79:124,80:123,81:125,82:126,
            83:71,84:75,85:67,86:78,87:69,88:76,89:83,90:84,91:85,92:86,93:87,94:88,95:89,96:91,97:92,98:82,99:65,
            103:81,104:105,105:107,106:113,107:106,108:64,109:79,110:80,111:90,
            224:59,225:56,226:58,227:55,228:62,229:60,230:61,231:54]
        let letters: [CGKeyCode] = [0,11,8,2,14,3,5,4,34,38,40,37,46,45,31,35,12,15,1,17,32,9,13,7,16,6]
        for (index, code) in letters.enumerated() { codes[index + 4] = code }
        return codes
    }()

    private func key(_ usage: Int, down: Bool) throws {
        guard let code = Self.keyCodes[usage] else { throw Self.failure("UI_UNSUPPORTED_KEY: Unsupported physical USB keyboard usage: \(usage)") }
        if usage == 57 && down && !keys.contains(usage) { capsLock.toggle() }
        if down { keys.insert(usage) } else { keys.remove(usage) }
        try emit(CGEvent(keyboardEventSource: nil, virtualKey: code, keyDown: down))
    }

    private func pointer(_ location: CGPoint, phase: String, button: Int) throws {
        guard (0...2).contains(button), ["move", "down", "up"].contains(phase) else { throw Self.failure("Invalid pointer transition") }
        let type: CGEventType
        let nativeButton: CGMouseButton
        if phase == "move" {
            let dragging = buttons.contains(0) ? 0 : buttons.contains(1) ? 1 : buttons.contains(2) ? 2 : nil
            type = dragging.map { [.leftMouseDragged, .rightMouseDragged, .otherMouseDragged][$0] } ?? .mouseMoved
            nativeButton = CGMouseButton(rawValue: UInt32(dragging ?? button))!
        } else {
            type = [[.leftMouseDown, .leftMouseUp], [.rightMouseDown, .rightMouseUp], [.otherMouseDown, .otherMouseUp]][button][phase == "down" ? 0 : 1]
            nativeButton = CGMouseButton(rawValue: UInt32(button))!
        }
        if phase == "down" {
            let now = ProcessInfo.processInfo.systemUptime
            clickCount = button == clickButton && now - clickAt < NSEvent.doubleClickInterval &&
                abs(location.x - clickPoint.x) < 5 && abs(location.y - clickPoint.y) < 5 ? clickCount + 1 : 1
            clickAt = now; clickPoint = location; clickButton = button
        }
        let event = CGEvent(mouseEventSource: nil, mouseType: type, mouseCursorPosition: location, mouseButton: nativeButton)
        if phase != "move" { event?.setIntegerValueField(.mouseEventClickState, value: clickCount) }
        try emit(event)
        point = location
        if phase == "down" { buttons.insert(button) }
        if phase == "up" { buttons.remove(button) }
    }

    /// Preserves UTF-16 surrogate pairs and inserts committed text without Apple Events or clipboard mutation.
    private func text(_ text: String) throws {
        let units = Array(text.utf16)
        var start = 0
        while start < units.count {
            var end = min(start + 20, units.count)
            if end < units.count && (0xD800...0xDBFF).contains(units[end - 1]) { end -= 1 }
            let chunk = Array(units[start..<end])
            for down in [true, false] {
                guard let event = CGEvent(keyboardEventSource: nil, virtualKey: 0, keyDown: down) else {
                    throw Self.failure("macOS could not create a Unicode input event")
                }
                chunk.withUnsafeBufferPointer { event.keyboardSetUnicodeString(stringLength: chunk.count, unicodeString: $0.baseAddress!) }
                event.flags = []; try post(event)
            }
            start = end
        }
    }

    /// Cleanup uses the remembered physical position even when its display/window has disappeared.
    func release() throws {
        var failure: Error?
        for usage in keys.sorted() { do { try key(usage, down: false) } catch { failure = failure ?? error } }
        for button in buttons.sorted() { do { try pointer(point, phase: "up", button: button) } catch { failure = failure ?? error } }
        keys.removeAll(); buttons.removeAll()
        if let failure = failure { throw failure }
    }

    /// Validates permissions before takeover and before each input batch; release always remains available.
    func interact(_ parameters: [String: Any]) async throws {
        do { try await dispatch(parameters) }
        catch { try? release(); throw error }
    }

    private func dispatch(_ parameters: [String: Any]) async throws {
        guard let inputs = parameters["inputs"] as? [[String: Any]] else { throw Self.failure("Invalid remote input batch") }
        let active = inputs.contains { $0["type"] as? String != "release" }
        if active || parameters["check_permissions"] as? Bool == true {
            guard permitted() else {
                throw Self.failure("UI_PERMISSION_DENIED: Grant Accessibility permission to Operit in System Settings → Privacy & Security → Accessibility, then retry taking control")
            }
        }
        // A release must never depend on a still-connected source or on permission still being granted.
        let identity = parameters["target_window_id"] as? String
        if !active {
            try release()
            if let identity = identity {
                if identity.hasPrefix("display:") { _ = try displayFrame(identity) }
                else {
                    let (_, window) = try Self.window(identity)
                    guard (try Self.attribute(window, kAXMinimizedAttribute)) as? Bool != true else {
                        throw Self.failure("The selected window is minimized; restore it before taking control")
                    }
                    _ = try Self.frame(window)
                }
            }
            return
        }
        if destination != identity {
            try release()
            destination = identity
            clickButton = -1
            point = .zero
        }
        var target: AXUIElement?
        let frame: CGRect
        if let identity = identity, !identity.hasPrefix("display:") {
            let (pid, window) = try Self.window(identity)
            guard (try Self.attribute(window, kAXMinimizedAttribute)) as? Bool != true else {
                throw Self.failure("The selected window is minimized; restore it before taking control")
            }
            frame = try Self.frame(window); target = window
            try routeToWindow(pid: pid, window: window, frame: frame, pointer: true)
        } else {
            frame = try displayFrame(identity)
            post = displayPost
        }
        do {
            for input in inputs {
                switch input["type"] as? String {
                case "pointer":
                    let location = try coordinate(input, x: "x", y: "y", frame: frame)
                    try pointer(location, phase: input["phase"] as? String ?? "", button: input["button"] as? Int ?? 0)
                case "key":
                    guard let usage = input["usage"] as? Int, let down = input["down"] as? Bool else { throw Self.failure("Invalid key transition") }
                    try key(usage, down: down)
                case "scroll":
                    guard let dx = input["dx"] as? Double, let dy = input["dy"] as? Double, dx.isFinite, dy.isFinite,
                          abs(dx) <= 100000, abs(dy) <= 100000 else { throw Self.failure("Invalid scroll delta") }
                    let location = target == nil ? nil : try coordinate(input, x: "x", y: "y", frame: frame)
                    try wheel(dx, dy, at: location)
                case "text":
                    guard let value = input["text"] as? String else { throw Self.failure("Invalid text input") }
                    try text(value)
                case "release": try release()
                case "action":
                    guard let action = input["action"] as? [String: Any] else { throw Self.failure("Invalid semantic input") }
                    try await perform(action, frame: frame, target: target)
                default: throw Self.failure("Unknown device surface input")
                }
            }
        } catch {
            try? release()
            throw error
        }
    }

    private func wheel(_ dx: Double, _ dy: Double, at location: CGPoint?) throws {
        let event = CGEvent(scrollWheelEvent2Source: nil, units: .pixel, wheelCount: 2,
                            wheel1: Int32(-dy.rounded()), wheel2: Int32(-dx.rounded()), wheel3: 0)
        if let location { event?.location = location }
        try emit(event)
    }

    private func coordinate(_ input: [String: Any], x: String, y: String, frame: CGRect) throws -> CGPoint {
        guard let px = input[x] as? Double, let py = input[y] as? Double,
              px.isFinite, py.isFinite, px >= 0, py >= 0, px < frame.width, py < frame.height else {
            throw Self.failure("Pointer is outside the requested surface")
        }
        return CGPoint(x: px + frame.minX, y: py + frame.minY)
    }

    /// Keeps semantic actions on the stream's exact display/window instead of the AI's selected window.
    func perform(_ action: [String: Any], frame: CGRect, target: AXUIElement?) async throws {
        guard let params = action["parameters"] as? [String: Any] else { throw Self.failure("Invalid semantic input parameters") }
        switch action["operation"] as? String {
        case "tap", "long_press":
            let location = try coordinate(params, x: "x", y: "y", frame: frame)
            if let target, action["operation"] as? String == "tap",
               try UiAutomation.pressAtPoint(location, window: target) { return }
            try pointer(location, phase: "down", button: 0)
            if action["operation"] as? String == "long_press" { try await Task.sleep(nanoseconds: 600_000_000) }
            try pointer(location, phase: "up", button: 0)
        case "scroll":
            let location = params["x"] == nil && params["y"] == nil
                ? CGPoint(x: frame.midX, y: frame.midY)
                : try coordinate(params, x: "x", y: "y", frame: frame)
            let dx = min(360, frame.width * 0.4), dy = min(360, frame.height * 0.4)
            switch params["direction"] as? String {
            case "down": try wheel(0, dy, at: location)
            case "up": try wheel(0, -dy, at: location)
            case "right": try wheel(dx, 0, at: location)
            case "left": try wheel(-dx, 0, at: location)
            default: throw Self.failure("Invalid scroll direction")
            }
        case "swipe":
            let start = try coordinate(params, x: "start_x", y: "start_y", frame: frame)
            let end = try coordinate(params, x: "end_x", y: "end_y", frame: frame)
            guard let duration = params["duration"] as? UInt64, duration <= 60000 else { throw Self.failure("Invalid swipe duration") }
            try pointer(start, phase: "down", button: 0)
            for step in 1...30 {
                try pointer(CGPoint(x: start.x + (end.x-start.x)*Double(step)/30, y: start.y + (end.y-start.y)*Double(step)/30), phase: "move", button: 0)
                try await Task.sleep(nanoseconds: duration * 1_000_000 / 30)
            }
            try pointer(end, phase: "up", button: 0)
        case "press_key":
            guard let name = params["key_code"] as? String, let usage = Self.usages[name.uppercased()] else {
                throw Self.failure("UI_UNSUPPORTED_KEY: Unsupported UI key: " + (params["key_code"] as? String ?? "?") + ". Supported: " + Self.systemKeys.joined(separator: ", "))
            }
            try key(usage, down: true); try key(usage, down: false)
        case "set_input_text":
            guard let value = params["text"] as? String else { throw Self.failure("Invalid input text") }
            let element: AXUIElement
            if let identifier = params["resource_id"] as? String {
                guard let target = target else { throw Self.failure("UI_SELECTION_REQUIRED: Select a window before using a resource ID") }
                var pending = [target], matches: [AXUIElement] = []
                while let next = pending.popLast() {
                    if (try? Self.attribute(next, kAXIdentifierAttribute)) as? String == identifier { matches.append(next) }
                    if let children = (try? Self.attribute(next, kAXChildrenAttribute)) as? [AXUIElement] { pending.append(contentsOf: children) }
                }
                guard matches.count == 1 else { throw Self.failure("UI_INPUT_TARGET: Select one unique input resource ID") }
                element = matches[0]
            } else {
                var owner = AXUIElementCreateSystemWide()
                if let target = target {
                    var pid: pid_t = 0
                    guard AXUIElementGetPid(target, &pid) == .success else { throw Self.failure("Invalid window owner") }
                    owner = AXUIElementCreateApplication(pid)
                }
                var field = try? Self.attribute(owner, kAXFocusedUIElementAttribute)
                if field == nil, let target {
                    // Browsers may expose the window before their renderer publishes
                    // its accessibility tree. Request it only for the selected app.
                    Self.requestAccessibilityTree(owner)
                    for delay in [20, 40, 80, 160, 320, 400] {
                        try await Task.sleep(nanoseconds: UInt64(delay) * 1_000_000)
                        let current = try Self.attribute(owner, kAXFocusedWindowAttribute)
                        guard CFEqual(current, target) else { throw Self.failure("UI_INPUT_TARGET: Focus an input in the selected window") }
                        field = try? Self.attribute(owner, kAXFocusedUIElementAttribute)
                        if field != nil { break }
                    }
                }
                guard let focused = field, CFGetTypeID(focused) == AXUIElementGetTypeID() else {
                    throw Self.failure("UI_INPUT_TARGET: No focused editable element in the selected window")
                }
                element = focused as! AXUIElement
                if let target = target {
                    guard let window = try? Self.attribute(element, kAXWindowAttribute), CFEqual(window, target)
                    else { throw Self.failure("UI_INPUT_TARGET: Focus an input in the selected window") }
                }
            }
            guard AXUIElementSetAttributeValue(element, kAXValueAttribute as CFString, value as CFString) == .success else {
                throw Self.failure("UI_INPUT_TARGET: The selected accessibility value is not editable")
            }
        default: throw Self.failure("Unsupported semantic action for the locked device surface")
        }
    }
}
