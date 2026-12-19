import AppKit
#if WEB_FIXTURE
import WebKit

/// Only report actual DOM events. There is no script entry point for driving the test.
@MainActor final class WebCounter: NSObject, WKScriptMessageHandler {
    func userContentController(_ controller: WKUserContentController, didReceive message: WKScriptMessage) {
        guard let count = message.body as? Int else { return }
        if count == 0 { print("ready \(getpid())") }
        else { print("count \(count) active \(NSApp.isActive)") }
        fflush(stdout)
    }
}
#endif

/// Reports actions from the target's event loop independently of the host response.
@main @MainActor struct AutomationFixture {
    @MainActor final class Counter: NSObject {
        var count = 0
        var marker: NSView?

        @objc func pressed(_ sender: NSButton) {
            count += 1
            sender.title = "Count \(count)"
            marker?.layer?.backgroundColor = (count.isMultiple(of: 2) ? NSColor.black : NSColor.white).cgColor
            // A background window can come to the front without activating its app.
            if CommandLine.arguments.count == 3, CommandLine.arguments[1] == "--behind",
               let cover = Int32(CommandLine.arguments[2]), let window = sender.window {
                let rows = CGWindowListCopyWindowInfo([.optionOnScreenOnly, .excludeDesktopElements], 0)
                    as? [[String: Any]] ?? []
                guard let front = rows.firstIndex(where: {
                    $0[kCGWindowOwnerPID as String] as? Int32 == cover &&
                    $0[kCGWindowLayer as String] as? Int == 0
                }), let back = rows.firstIndex(where: {
                    $0[kCGWindowNumber as String] as? Int == window.windowNumber
                }), front < back else {
                    print("fixture lost background ordering"); fflush(stdout)
                    return
                }
            }
            print("count \(count) active \(NSApp.isActive)")
            fflush(stdout)
        }
    }

    static func main() {
        let app = NSApplication.shared
        app.setActivationPolicy(.accessory)
        let stress = CommandLine.arguments.count == 3 && CommandLine.arguments[1] == "--stress"
        let width = stress ? CGFloat(Int(CommandLine.arguments[2])!) : 420
        let window = NSWindow(contentRect: NSRect(x: 0, y: 0, width: width, height: 180),
                              styleMask: [.titled, .closable], backing: .buffered, defer: false)
        window.title = "Operit UI test"
        let input = NSTextField(frame: NSRect(x: 20, y: 116, width: 380, height: 32))
        input.setAccessibilityIdentifier("test.input")
        let secure = NSSecureTextField(frame: NSRect(x: 20, y: 74, width: 380, height: 32))
        secure.stringValue = "secure fixture content"
        let counter = Counter()
        #if WEB_FIXTURE
        let config = WKWebViewConfiguration()
        config.websiteDataStore = .nonPersistent()
        if #available(macOS 14, *) { config.preferences.inactiveSchedulingPolicy = .none }
        config.userContentController.add(WebCounter(), name: "receipt")
        let web = WKWebView(frame: NSRect(x: 0, y: 0, width: width, height: 72), configuration: config)
        let html = """
        <style>button{position:absolute;top:14px;left:20px;width:160px;height:40px}
        #patch{position:absolute;left:55%;top:6px;width:35%;height:58px;background:black}</style>
        <button>Count 0</button><div id="patch"></div>
        <script>
        let count = 0;
        document.querySelector('button').onclick = function() {
            this.textContent = 'Count ' + (++count);
            document.getElementById('patch').style.backgroundColor = count % 2 ? 'white' : 'black';
            window.webkit.messageHandlers.receipt.postMessage(count);
        };
        window.webkit.messageHandlers.receipt.postMessage(0);
        </script>
        """
        for view in [input, secure, web] { window.contentView!.addSubview(view) }
        #else
        if stress {
            // The test reads this patch from the actual captured pixels, independently
            // of the AX tree and the input reply. It changes on every button action.
            let marker = NSView(frame: NSRect(x: width * 0.55, y: 8, width: width * 0.35, height: 58))
            marker.wantsLayer = true
            marker.layer?.backgroundColor = NSColor.black.cgColor
            window.contentView!.addSubview(marker)
            counter.marker = marker
        }
        let button = NSButton(title: "Count 0", target: counter, action: #selector(Counter.pressed(_:)))
        button.frame = NSRect(x: 20, y: 18, width: 160, height: 40)
        for view in [input, secure, button] { window.contentView!.addSubview(view) }
        #endif
        window.center()
        // Stay behind the user's applications, including when running interactively.
        window.orderBack(nil)
        var ready = false
        NotificationCenter.default.addObserver(forName: NSApplication.didBecomeActiveNotification,
                                              object: app, queue: .main) { _ in
            if ready { print("fixture stole focus"); fflush(stdout) }
        }
        window.makeFirstResponder(input)
        DispatchQueue.global().async {
            while readLine() != nil {}
            DispatchQueue.main.async { NSApp.terminate(nil) }
        }
        DispatchQueue.main.async {
            // AppKit may activate a newly launched bare executable during
            // initialization. Start the input test only after it resigns.
            if !stress { app.deactivate() }
            ready = true
            #if WEB_FIXTURE
            web.loadHTMLString(html, baseURL: nil)
            #else
            print(stress ? "ready \(getpid())" : "ready"); fflush(stdout)
            #endif
        }
        withExtendedLifetime((window, counter)) { app.run() }
    }
}
