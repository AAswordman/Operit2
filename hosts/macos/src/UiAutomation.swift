import AppKit
import ApplicationServices

/// AX and Quartz use the same top-left coordinates in logical points.
enum UiAutomation {
    // A browser's own UI can consume hundreds of nodes before reaching the
    // document. Keep both traversals bounded by time as well as node count.
    private static let nodeLimit = 1024

    static func usableAttribute(_ value: Any) -> Bool {
        if value is NSNull { return false }
        if CFGetTypeID(value as CFTypeRef) == AXValueGetTypeID(),
           AXValueGetType(value as! AXValue) == .axError { return false }
        return true
    }
    private static func failure(_ message: String) -> NSError {
        NSError(domain: "UiAutomation", code: 1, userInfo: [NSLocalizedDescriptionKey: message])
    }

    // AX can use non-finite or sentinel coordinates for offscreen descendants.
    // Keep their semantics but never fabricate a clickable rectangle at (0,0).
    static func bounds(_ frame: CGRect, relativeTo origin: CGPoint = .zero) -> String? {
        let local = frame.offsetBy(dx: -origin.x, dy: -origin.y)
        guard let left = Int32(exactly: local.minX.rounded()),
              let top = Int32(exactly: local.minY.rounded()),
              let right = Int32(exactly: local.maxX.rounded()),
              let bottom = Int32(exactly: local.maxY.rounded()) else { return nil }
        return "[\(left),\(top)][\(right),\(bottom)]"
    }

    /// Batch all attributes per element. Unsupported fields arrive as AXError values.
    private static func attributes(_ element: AXUIElement, _ names: [String]) throws -> [String: Any] {
        var values: CFArray?
        guard AXUIElementCopyMultipleAttributeValues(element, names as CFArray, [], &values) == .success,
              let items = values as? [Any], items.count == names.count else {
            throw failure("Could not read the accessibility element. Refresh the window and retry.")
        }
        return Dictionary(uniqueKeysWithValues: zip(names, items).filter { usableAttribute($0.1) })
    }

    private static func rect(_ values: [String: Any]) -> CGRect? {
        guard let position = values[kAXPositionAttribute], let size = values[kAXSizeAttribute],
              CFGetTypeID(position as CFTypeRef) == AXValueGetTypeID(),
              CFGetTypeID(size as CFTypeRef) == AXValueGetTypeID() else { return nil }
        var point = CGPoint.zero, dimensions = CGSize.zero
        guard AXValueGetValue(position as! AXValue, .cgPoint, &point),
              AXValueGetValue(size as! AXValue, .cgSize, &dimensions) else { return nil }
        return CGRect(origin: point, size: dimensions)
    }

    private static func identity(_ pid: pid_t, _ window: AXUIElement) -> String {
        "\(pid):\(CFHash(window))"
    }

    private struct Owner {
        let pid: pid_t
        let name: String
        let bundle: String
        let active: Bool

        func windows(native: [[String: Any]]) -> [[String: Any]] {
            let app = AXUIElementCreateApplication(pid)
            AXUIElementSetMessagingTimeout(app, 0.12)
            guard let info = try? attributes(app, [kAXWindowsAttribute, kAXFocusedWindowAttribute]),
                  let windows = info[kAXWindowsAttribute] as? [AXUIElement] else { return [] }
            return windows.compactMap { window in
                AXUIElementSetMessagingTimeout(window, 0.12)
                guard let fields = try? attributes(window, [kAXPositionAttribute, kAXSizeAttribute,
                                                           kAXTitleAttribute, kAXMinimizedAttribute]),
                      let frame = rect(fields), !frame.isEmpty,
                      let screenBounds = bounds(frame),
                      let inputBounds = bounds(frame, relativeTo: frame.origin) else { return nil }
                // AX also exposes recording badges and other auxiliary surfaces
                // with no capturable application window. They cannot be targets.
                if fields[kAXMinimizedAttribute] as? Bool != true &&
                    (try? DeviceSurfaceInput.windowNumber(native, pid: pid, frame: frame)) == nil { return nil }
                let focused = active && info[kAXFocusedWindowAttribute].map { CFEqual($0 as CFTypeRef, window) } == true
                return ["windowId": identity(pid, window), "title": fields[kAXTitleAttribute] as? String ?? name,
                        "packageName": bundle, "bounds": screenBounds,
                        "inputBounds": inputBounds,
                        "isActive": focused, "isFocused": focused,
                        "isMinimized": fields[kAXMinimizedAttribute] as? Bool ?? false]
            }
        }
    }

    /// Only query window owners, including off-screen and minimized windows. Web content
    /// processes without windows can each stall a serial AX scan for several seconds.
    @MainActor static func listWindows(_ params: [String: Any]) -> [[String: Any]] {
        let preview = params["preview_process_id"] as? pid_t
        let source = params["preview_window_id"] as? String
        let native = DeviceSurfaceInput.nativeWindows()
        let pids = Set(native.compactMap { $0[kCGWindowOwnerPID as String] as? pid_t })
        let owners = NSWorkspace.shared.runningApplications.compactMap { app -> Owner? in
            let pid = app.processIdentifier
            guard !app.isTerminated, pid != preview, pid != getpid(), pids.contains(pid) else { return nil }
            return Owner(pid: pid, name: app.localizedName ?? "Window", bundle: app.bundleIdentifier ?? "", active: app.isActive)
        }
        let lock = NSLock()
        var batches = Array(repeating: [[String: Any]](), count: owners.count)
        DispatchQueue.concurrentPerform(iterations: owners.count) { index in
            let batch = owners[index].windows(native: native)
            lock.lock()
            batches[index] = batch
            lock.unlock()
        }
        var result = batches.flatMap { $0 }
        if let preview = preview, let source = source,
           let index = result.firstIndex(where: { $0["windowId"] as? String == source }),
           let panel = native.first(where: { $0[kCGWindowOwnerPID as String] as? pid_t == preview &&
                                              $0[kCGWindowLayer as String] as? Int == NSWindow.Level.floating.rawValue }),
           let geometry = panel[kCGWindowBounds as String] as? NSDictionary,
           let frame = CGRect(dictionaryRepresentation: geometry), let previewBounds = bounds(frame) {
            result[index]["bounds"] = previewBounds
        }
        return result
    }

    private static let nodeAttributes = [kAXRoleAttribute, kAXSubroleAttribute, kAXPositionAttribute, kAXSizeAttribute,
        kAXTitleAttribute, kAXValueAttribute, kAXDescriptionAttribute, kAXIdentifierAttribute, kAXEnabledAttribute,
        kAXFocusedAttribute, kAXChildrenAttribute]

    /// Visit siblings before descending into long lists. Preserve the original
    /// tree and sibling order when materializing the bounded observation.
    private static func readTree(_ window: AXUIElement, origin: CGPoint) throws -> ([String: Any], Bool) {
        let deadline = ProcessInfo.processInfo.systemUptime + 0.24
        var pending = [(element: window, parent: -1, depth: 0)]
        var seen: Set<AXUIElement> = [window]
        var nodes = [[String: Any]]()
        var children = [[Int]]()
        var truncated = false
        var cursor = 0
        while cursor < pending.count {
            if cursor > 0 && ProcessInfo.processInfo.systemUptime >= deadline {
                truncated = true
                break
            }
            let item = pending[cursor]
            cursor += 1
            do {
                let (node, descendants) = try readNode(item.element, origin: origin)
                let index = nodes.count
                nodes.append(node)
                children.append([])
                if item.parent >= 0 { children[item.parent].append(index) }
                for child in descendants {
                    if seen.contains(child) { continue }
                    if pending.count >= nodeLimit || item.depth >= 48 {
                        truncated = true
                        break
                    }
                    seen.insert(child)
                    pending.append((child, index, item.depth + 1))
                }
            } catch {
                if item.parent < 0 { throw error }
                truncated = true
            }
        }
        for index in nodes.indices.reversed() {
            let descendants = children[index].map { nodes[$0] }
            nodes[index]["children"] = descendants
        }
        return (nodes[0], truncated)
    }

    private static func readNode(_ element: AXUIElement, origin: CGPoint) throws -> ([String: Any], [AXUIElement]) {
        let fields = try attributes(element, nodeAttributes)
        let role = fields[kAXRoleAttribute] as? String ?? ""
        let subrole = fields[kAXSubroleAttribute] as? String
        let secure = subrole == kAXSecureTextFieldSubrole
        let value = fields[kAXValueAttribute]
        let usesValue = [kAXStaticTextRole, kAXTextFieldRole, kAXTextAreaRole].contains(role)
        var properties: [String: Any] = ["role": role, "isStaticText": role == kAXStaticTextRole]
        properties["subrole"] = subrole
        properties["isEnabled"] = fields[kAXEnabledAttribute] as? Bool
        properties["isFocused"] = fields[kAXFocusedAttribute] as? Bool
        if !secure {
            if let number = value as? NSNumber, number.doubleValue.isFinite { properties["value"] = number }
            else if let text = value as? String { properties["value"] = text }
        }
        var actions: CFArray?
        AXUIElementCopyActionNames(element, &actions)
        let children = fields[kAXChildrenAttribute] as? [AXUIElement] ?? []
        var node: [String: Any] = ["className": role, "properties": properties,
            "isClickable": (actions as? [String])?.contains(kAXPressAction) == true]
        if !secure { node["text"] = (usesValue ? value : fields[kAXTitleAttribute]) as? String }
        node["contentDesc"] = fields[kAXDescriptionAttribute] as? String
        node["resourceId"] = fields[kAXIdentifierAttribute] as? String
        node["bounds"] = rect(fields).flatMap { bounds($0, relativeTo: origin) }
        return (node, children)
    }

    private static func screenshot(_ frame: CGRect, window: CGWindowID?) throws -> [String: String] {
        guard CGPreflightScreenCaptureAccess() else { throw failure("UI_PERMISSION_DENIED: Grant Screen Recording permission to Operit") }
        guard let image = CGWindowListCreateImage(window == nil ? frame : .null,
                  window == nil ? .optionOnScreenOnly : .optionIncludingWindow, window ?? kCGNullWindowID,
                  [.boundsIgnoreFraming, .nominalResolution]),
              let data = NSBitmapImageRep(cgImage: image).representation(using: .png, properties: [:]) else {
            throw failure("macOS could not capture the requested surface")
        }
        return ["pngBase64": data.base64EncodedString()]
    }

    @MainActor private static func desktopFrame() throws -> CGRect {
        let desktop = NSScreen.screens.reduce(CGRect.null) { frame, screen in
            guard let id = screen.deviceDescription[NSDeviceDescriptionKey("NSScreenNumber")] as? NSNumber else { return frame }
            return frame.union(CGDisplayBounds(id.uint32Value))
        }
        guard !desktop.isEmpty else { throw failure("macOS has no active screen") }
        return desktop
    }

    /// A process-targeted mouseDown can still order a background window above
    /// the user's window. Hit-test within the owner and press the exact target.
    @MainActor static func pressAtPoint(_ point: CGPoint, window: AXUIElement) throws -> Bool {
        func activation(_ element: AXUIElement) -> String? {
            var actions: CFArray?
            AXUIElementCopyActionNames(element, &actions)
            if (actions as? [String])?.contains(kAXPressAction) == true { return kAXPressAction }
            var settable = DarwinBoolean(false)
            if AXUIElementIsAttributeSettable(element, kAXSelectedAttribute as CFString, &settable) == .success,
               settable.boolValue { return kAXSelectedAttribute }
            return nil
        }
        func activate(_ element: AXUIElement, action: String) throws {
            guard (try? DeviceSurfaceInput.attribute(element, kAXEnabledAttribute)) as? Bool != false
                else { throw failure("UI_INPUT_REJECTED: The control is disabled.") }
            let status = action == kAXSelectedAttribute ?
                AXUIElementSetAttributeValue(element, kAXSelectedAttribute as CFString, kCFBooleanTrue) :
                AXUIElementPerformAction(element, action as CFString)
            guard status == .success else { throw failure("Could not confirm the accessibility activation (\(status.rawValue))") }
        }
        var owner: pid_t = 0
        AXUIElementGetPid(window, &owner)
        var hit: AXUIElement?
        let app = AXUIElementCreateApplication(owner)
        AXUIElementCopyElementAtPosition(app, Float(point.x), Float(point.y), &hit)
        if let hit,
           let container = try? DeviceSurfaceInput.attribute(hit, kAXWindowAttribute),
           CFEqual(container, window),
           let box = try? DeviceSurfaceInput.frame(hit), box.contains(point) {
            if let action = activation(hit) {
                try activate(hit, action: action)
                return true
            }
        }
        // Some background renderers report only the top-level window for
        // hit tests. Descend within the selected tree, pruning other regions.
        let deadline = ProcessInfo.processInfo.systemUptime + 0.24
        var seen = Set<AXUIElement>()
        func find(_ node: AXUIElement, depth: Int) throws -> AXUIElement? {
            guard depth <= 48, seen.count < nodeLimit, seen.insert(node).inserted else { return nil }
            guard ProcessInfo.processInfo.systemUptime < deadline else { throw failure("Hit test timed out") }
            let fields = try attributes(node, [kAXPositionAttribute, kAXSizeAttribute, kAXChildrenAttribute,
                                                kAXEnabledAttribute, kAXRoleAttribute])
            let box = rect(fields)
            if let box, !box.isEmpty, !box.contains(point) { return nil }
            for child in fields[kAXChildrenAttribute] as? [AXUIElement] ?? [] {
                if let target = try find(child, depth: depth + 1) { return target }
            }
            guard box?.contains(point) == true else { return nil }
            guard activation(node) != nil else { return nil }
            guard fields[kAXEnabledAttribute] as? Bool != false else { throw failure("UI_INPUT_REJECTED: The control is disabled.") }
            return node
        }
        guard let element = try find(window, depth: 0) else { return false }
        guard try DeviceSurfaceInput.frame(element).contains(point) else { throw failure("UI_INPUT_REJECTED: The hit target moved") }
        guard let action = activation(element) else { throw failure("UI_INPUT_REJECTED: Target no longer supports activation") }
        // A timed-out AX call may already have delivered the action. Never replay it.
        try activate(element, action: action)
        return true
    }

    @MainActor static func execute(_ operation: String, _ params: [String: Any]) async throws -> Any {
        if !["list_windows", "list_surface_windows"].contains(operation),
           let session = CGSessionCopyCurrentDictionary() as? [String: Any],
           session["CGSSessionScreenIsLocked"] as? Bool == true {
            throw failure("UI_INPUT_REJECTED: The desktop session is locked. Unlock the device to continue.")
        }
        if operation == "list_surface_windows" && !AXIsProcessTrusted() { return [[String: Any]]() }
        let selected = params["window_id"] as? String
        // A lost selection must never redirect automation to the user's desktop.
        if selected == nil && !["list_windows", "list_surface_windows", "get_page_info", "capture_screenshot"].contains(operation) {
            throw failure("UI_SELECTION_REQUIRED: Select a window before sending input. macOS automation cannot control the system pointer.")
        }
        if operation == "capture_screenshot", selected == nil { return try screenshot(desktopFrame(), window: nil) }
        guard AXIsProcessTrusted() else { throw failure("UI_PERMISSION_DENIED: Grant Accessibility permission to Operit in System Settings") }
        if operation == "list_windows" || operation == "list_surface_windows" { return listWindows(params) }
        let pid: pid_t, window: AXUIElement
        if let selected = selected {
            (pid, window) = try DeviceSurfaceInput.window(selected)
        } else {
            guard let active = NSWorkspace.shared.frontmostApplication else { throw failure("UI_NOT_READY: No active application") }
            pid = active.processIdentifier
            let current = try DeviceSurfaceInput.attribute(AXUIElementCreateApplication(pid), kAXFocusedWindowAttribute)
            guard CFGetTypeID(current) == AXUIElementGetTypeID() else { throw failure("UI_NOT_READY: No active window") }
            window = current as! AXUIElement
        }
        let minimized = (try? DeviceSurfaceInput.attribute(window, kAXMinimizedAttribute)) as? Bool == true
        if minimized && operation == "focus_window" {
            // Restore this exact AX window without activating an unrelated application.
            _ = AXUIElementSetAttributeValue(window, kAXMinimizedAttribute as CFString, kCFBooleanFalse)
        } else if minimized {
            throw failure("UI_FOCUS_REQUIRED: Cannot automate a minimized window without restoring it")
        }
        if operation == "focus_window" {
            // Ask the selected application to expose lazy web content without
            // raising its window or changing the system keyboard destination.
            DeviceSurfaceInput.requestAccessibilityTree(AXUIElementCreateApplication(pid))
            return [String: Any]()
        }
        let frame = try selected == nil ? desktopFrame() : DeviceSurfaceInput.frame(window)
        if operation == "get_page_info" {
            var (root, truncated) = try readTree(window, origin: frame.origin)
            var properties = root["properties"] as? [String: Any] ?? [:]
            properties["systemKeys"] = DeviceSurfaceInput.systemKeys
            root["properties"] = properties
            return ["windowId": identity(pid, window), "packageName": NSRunningApplication(processIdentifier: pid)?.bundleIdentifier ?? "",
                    "activityName": root["text"] as? String ?? "", "uiElements": root,
                    "scope": selected == nil ? "desktop" : "window", "truncated": truncated] as [String: Any]
        }
        if operation == "capture_screenshot" {
            return try screenshot(frame, window: DeviceSurfaceInput.windowNumber(DeviceSurfaceInput.nativeWindows(), pid: pid, frame: frame))
        }
        guard CGPreflightPostEventAccess() else { throw failure("UI_PERMISSION_DENIED: Grant Accessibility permission to Operit in System Settings") }
        let action: [String: Any] = ["operation": operation, "parameters": params]
        let input = DeviceSurfaceInput(post: { _ in throw failure("Missing window input destination") })
        if operation != "set_input_text" {
            try input.routeToWindow(pid: pid, window: window, frame: frame, pointer: operation != "press_key")
        }
        defer { try? input.release() }
        try await input.perform(action, frame: frame, target: window)
        return [String: Any]()
    }
}
