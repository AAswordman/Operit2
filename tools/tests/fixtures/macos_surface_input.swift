import AppKit
import ApplicationServices
import Carbon

/// Exercises production Quartz event construction without posting events to the user's desktop.
@main @MainActor
struct MacOSSurfaceInputTests {
    static func batch(_ inputs: [[String: Any]], target: String? = "display:42") -> [String: Any] {
        var request: [String: Any] = ["inputs": inputs]
        if let target = target { request["target_window_id"] = target }
        return request
    }

    static func expectFailure(_ message: String, _ operation: () async throws -> Void) async {
        do { try await operation(); preconditionFailure("Expected failure: \(message)") }
        catch { precondition(error.localizedDescription.contains(message), error.localizedDescription) }
    }

    static func main() async throws {
        // Consent must launch the target first, and -600 is retried as a launch race.
        var authorizationSteps: [String] = []
        var authorizationStatuses: [OSStatus] = [OSStatus(procNotFound), noErr]
        try await MacOSControlPermissions.authorizeSystemEvents(
            launch: { authorizationSteps.append("launch") },
            determine: { authorizationSteps.append("determine"); return authorizationStatuses.removeFirst() },
            openSettings: { preconditionFailure("Granted consent must not open Settings") }
        )
        precondition(authorizationSteps == ["launch", "determine", "launch", "determine"])
        for status in [OSStatus(errAEEventNotPermitted), OSStatus(errAEEventWouldRequireUserConsent)] {
            var settingsOpened = 0
            try await MacOSControlPermissions.authorizeSystemEvents(
                launch: {}, determine: { status }, openSettings: { settingsOpened += 1 }
            )
            precondition(settingsOpened == 1)
        }
        var launchAttempts = 0, queryAttempts = 0
        await expectFailure("System Events could not start") {
            try await MacOSControlPermissions.authorizeSystemEvents(
                launch: { launchAttempts += 1 },
                determine: { queryAttempts += 1; return OSStatus(procNotFound) },
                openSettings: { preconditionFailure("Launch failure is not denied consent") }
            )
        }
        precondition(launchAttempts == 3 && queryAttempts == 3)
        await expectFailure("launch unavailable") {
            try await MacOSControlPermissions.authorizeSystemEvents(
                launch: { throw NSError(domain: "test", code: 1, userInfo: [NSLocalizedDescriptionKey: "launch unavailable"]) },
                determine: { preconditionFailure("Do not request consent after a launch failure") },
                openSettings: { preconditionFailure("Do not open Settings after a launch failure") }
            )
        }
        var permission = false, connected = true
        var events: [CGEvent] = []
        let input = DeviceSurfaceInput(permitted: { permission }, post: { events.append($0) }, displayFrame: { identity in
            precondition(identity == "display:42" || identity == nil)
            guard connected else { throw NSError(domain: "test", code: 1, userInfo: [NSLocalizedDescriptionKey: "Display disconnected"]) }
            return CGRect(x: -800, y: 100, width: 800, height: 600)
        })
        await expectFailure("Accessibility") {
            try await input.interact(["check_permissions": true, "inputs": [["type": "release"]]])
        }
        await expectFailure("Accessibility") {
            try await input.interact(batch([["type": "key", "usage": 4, "down": true]]))
        }
        precondition(events.isEmpty)
        permission = true
        try await input.interact(["check_permissions": true, "inputs": [["type": "release"]]])
        try await input.interact(batch([
            ["type": "pointer", "phase": "down", "button": 1, "x": 20.0, "y": 30.0],
            ["type": "pointer", "phase": "move", "button": 0, "x": 40.0, "y": 50.0],
        ]))
        precondition(events[0].type == .rightMouseDown && events[0].location == CGPoint(x: -780, y: 130))
        precondition(events[1].type == .rightMouseDragged)
        precondition(events[1].getIntegerValueField(.mouseEventButtonNumber) == 1)
        connected = false
        try await input.interact(batch([["type": "release"]], target: nil))
        precondition(events.last!.type == .rightMouseUp && events.last!.location == CGPoint(x: -760, y: 150))
        connected = true
        events.removeAll()
        try await input.interact(batch([
            ["type": "key", "usage": 227, "down": true],
            ["type": "key", "usage": 4, "down": true],
            ["type": "key", "usage": 4, "down": false],
            ["type": "key", "usage": 227, "down": false],
        ]))
        precondition(events[1].flags.contains(.maskCommand) && events[1].getIntegerValueField(.keyboardEventKeycode) == 0)
        precondition(!events.last!.flags.contains(.maskCommand))
        events.removeAll()
        try await input.interact(batch([["type": "key", "usage": 88, "down": true], ["type": "key", "usage": 88, "down": false]]))
        precondition(events[0].getIntegerValueField(.keyboardEventKeycode) == 76)
        events.removeAll()
        precondition(DeviceSurfaceInput.systemKeys.contains("SPACE"))
        try await input.perform(["operation": "press_key", "parameters": ["key_code": "SPACE"]],
                                frame: CGRect(x: 0, y: 0, width: 100, height: 100), target: nil)
        precondition(events.count == 2)
        precondition(events.allSatisfy { $0.getIntegerValueField(.keyboardEventKeycode) == 49 })
        events.removeAll()
        try await input.interact(batch([
            ["type": "key", "usage": 57, "down": true], ["type": "key", "usage": 57, "down": false],
            ["type": "key", "usage": 4, "down": true], ["type": "key", "usage": 4, "down": false],
        ]))
        let locked = events[0].flags.contains(.maskAlphaShift)
        precondition(events[2].flags.contains(.maskAlphaShift) == locked)
        try await input.interact(batch([["type": "key", "usage": 57, "down": true], ["type": "key", "usage": 57, "down": false]]))
        precondition(events.last!.flags.contains(.maskAlphaShift) != locked)
        events.removeAll()
        let unicode = String(repeating: "中", count: 19) + "😀文🙂本"
        try await input.interact(batch([["type": "text", "text": unicode]]))
        var decoded: [UniChar] = []
        for event in events where event.type == .keyDown {
            var count = 0
            var units = [UniChar](repeating: 0, count: 32)
            event.keyboardGetUnicodeString(maxStringLength: units.count, actualStringLength: &count, unicodeString: &units)
            decoded.append(contentsOf: units.prefix(count))
            precondition(count <= 20)
            precondition(!(0xD800...0xDBFF).contains(units[count - 1]))
        }
        precondition(String(utf16CodeUnits: decoded, count: decoded.count) == unicode)
        events.removeAll()
        try await input.interact(batch([["type": "scroll", "dx": 3.0, "dy": -7.0]]))
        precondition(events[0].type == .scrollWheel)
        precondition(events[0].getIntegerValueField(.scrollWheelEventPointDeltaAxis1) == 7)
        precondition(events[0].getIntegerValueField(.scrollWheelEventPointDeltaAxis2) == -3)
        events.removeAll()
        for (direction, dx, dy) in [("down", 0, -240), ("up", 0, 240), ("left", 320, 0), ("right", -320, 0)] {
            var params: [String: Any] = ["direction": direction]
            if dx != 0 { params["x"] = 30.0; params["y"] = 60.0 }
            try await input.interact(batch([["type": "action", "action": ["operation": "scroll", "parameters": params]]]))
            precondition(events.count == 1 && events[0].type == .scrollWheel)
            precondition(events[0].location == (dx == 0 ? CGPoint(x: -400, y: 400) : CGPoint(x: -770, y: 160)))
            precondition(events[0].getIntegerValueField(.scrollWheelEventPointDeltaAxis1) == dy)
            precondition(events[0].getIntegerValueField(.scrollWheelEventPointDeltaAxis2) == dx)
            let bound = try DeviceSurfaceInput.windowWheel(events[0], number: 12345, location: .zero)
            let delivered = NSEvent(cgEvent: bound)!
            precondition(delivered.windowNumber == 12345 && delivered.type == .scrollWheel)
            precondition(delivered.scrollingDeltaX == CGFloat(dx) && delivered.scrollingDeltaY == CGFloat(dy))
            events.removeAll()
        }
        try await input.interact(batch([["type": "action", "action": ["operation": "tap", "parameters": ["x": 5.0, "y": 6.0]]]]))
        precondition(events[0].location == CGPoint(x: -795, y: 106) && events.last!.type == .leftMouseUp)
        events.removeAll()
        try await input.interact(batch([["type": "action", "action": ["operation": "swipe", "parameters": [
            "start_x": 1.0, "start_y": 2.0, "end_x": 100.0, "end_y": 200.0, "duration": UInt64(1),
        ]]]]))
        precondition(events.count == 32 && events[1].type == .leftMouseDragged)
        precondition(events.last!.type == .leftMouseUp && events.last!.location == CGPoint(x: -700, y: 300))
        events.removeAll()
        try await input.interact(batch([["type": "key", "usage": 225, "down": true]]))
        permission = false
        await expectFailure("Accessibility") {
            try await input.interact(batch([["type": "pointer", "phase": "move", "x": 5.0, "y": 6.0]]))
        }
        precondition(events.last!.type == .flagsChanged && !events.last!.flags.contains(.maskShift))
        permission = true
        events.removeAll()
        try await input.interact(batch([["type": "pointer", "phase": "down", "x": 4.0, "y": 5.0]]))
        await expectFailure("outside") {
            try await input.interact(batch([["type": "pointer", "phase": "move", "x": 800.0, "y": 0.0]]))
        }
        precondition(events.last!.type == .leftMouseUp)
        connected = false
        await expectFailure("disconnected") {
            try await input.interact(batch([["type": "release"]]))
        }
        // Reading the permissions snapshot must not request consent.
        let snapshot = MacOSControlPermissions.snapshot()
        precondition(Set(snapshot.keys) == ["macos.screenRecording", "macos.accessibility", "macos.automation"])
        print("PASS: denied takeover, display coordinates, right drag, modifier release, Unicode, scroll, semantic tap, revoked permission, bounds rejection, disconnected cleanup, passive permissions")
    }
}
