import AppKit
import ApplicationServices
import CoreImage
import CoreMedia
import CoreVideo
import ScreenCaptureKit
import VideoToolbox
import Metal

private let surfaceMaxFPS = 120

/// Negotiates physical pixels independently of the logical coordinates used by input.
private func surfaceVideoPixelSize(_ points: CGSize, scale: CGFloat, maxWidth: Int) -> CGSize {
    let nativeWidth = max(2, Int((points.width * scale).rounded()))
    let width = max(2, min(maxWidth, nativeWidth) & ~1)
    let height = max(2, Int(points.height * CGFloat(width) / points.width) & ~1)
    return CGSize(width: width, height: height)
}

/// Skips composition only when the captured NV12 surface already matches the encoder.
private func surfaceCanEncodeDirectly(_ buffer: CVPixelBuffer, crop: CGRect, width: Int, height: Int) -> Bool {
    CVPixelBufferGetPixelFormatType(buffer) == kCVPixelFormatType_420YpCbCr8BiPlanarVideoRange &&
        CVPixelBufferGetWidth(buffer) == width && CVPixelBufferGetHeight(buffer) == height &&
        // Even NV12 dimensions can leave subpixel padding on both sides. Keeping
        // that border avoids a full render/resample just to remove <1 pixel.
        abs(crop.minX) < 1 && abs(crop.minY) < 1 &&
        abs(crop.maxX - CGFloat(width)) < 1 && abs(crop.maxY - CGFloat(height)) < 1
}

/// Copies each NAL once from borrowed VideoToolbox memory into the outgoing access unit.
private func surfaceAppendAnnexB(_ bytes: UnsafeRawBufferPointer, lengthSize: Int, to data: inout Data) -> Bool {
    guard [1, 2, 4].contains(lengthSize) else { return false }
    var offset = 0
    while offset < bytes.count {
        guard bytes.count - offset >= lengthSize else { return false }
        var length = 0
        for _ in 0..<lengthSize { length = length << 8 | Int(bytes[offset]); offset += 1 }
        guard length > 0, length <= bytes.count - offset else { return false }
        data.append(contentsOf: [0, 0, 0, 1])
        data.append(bytes.baseAddress!.advanced(by: offset).assumingMemoryBound(to: UInt8.self), count: length)
        offset += length
    }
    return offset > 0
}

/// Keeps the H.264 level 5.2 macroblock budget valid at every output resolution.
private func surfaceVideoFrameRate(_ requested: Int, width: Int, height: Int) -> Int {
    let blocks = max(1, ((Int64(width) + 15) / 16) * ((Int64(height) + 15) / 16))
    return max(1, min(requested, surfaceMaxFPS, Int(2_073_600 / blocks)))
}

/// Leaves room for WindowServer clock jitter while the encoder paces output.
private func surfaceCaptureInterval(_ fps: Int) -> CMTime {
    CMTime(value: 9, timescale: Int32(max(1, min(surfaceMaxFPS, fps)) * 10))
}

/// Rejects invalid budgets before capture allocation or timer division.
private func validateSurfaceVideoBudget(fps: Int, bitrate: Int) throws {
    guard (1...surfaceMaxFPS).contains(fps), (256...50_000).contains(bitrate) else {
        throw NSError(domain: "DeviceVideo", code: 3, userInfo: [NSLocalizedDescriptionKey: "Video FPS must be 1...120 and bitrate 256...50000 kbps"])
    }
}

/// Converts ScreenCaptureKit content points to CoreImage pixels before cropping.
@available(macOS 12.3, *)
private func surfaceFrameCrop(_ buffer: CVPixelBuffer, metadata: [SCStreamFrameInfo: Any]) -> CGRect? {
    guard let dictionary = metadata[.contentRect] as? [String: Any],
          let content = CGRect(dictionaryRepresentation: dictionary as CFDictionary),
          let scale = (metadata[.scaleFactor] as? NSNumber)?.doubleValue,
          scale.isFinite, scale > 0,
          content.origin.x.isFinite, content.origin.y.isFinite,
          content.width.isFinite, content.height.isFinite,
          content.width > 0, content.height > 0 else { return nil }
    // contentScale is already reflected in contentRect. Applying it again would
    // crop downsampled Retina streams to the upper-left part of the display.
    let pixels = content.applying(CGAffineTransform(scaleX: scale, y: scale))
    let bounds = CGRect(x: 0, y: 0, width: CVPixelBufferGetWidth(buffer), height: CVPixelBufferGetHeight(buffer))
    let clipped = pixels.intersection(bounds)
    guard !clipped.isNull, !clipped.isEmpty else { return nil }
    return CGRect(x: clipped.minX, y: bounds.height - clipped.maxY, width: clipped.width, height: clipped.height)
}

/// Supports local dragging and menus without forwarding mouse events to the source application.
final class PreviewImageView: NSImageView {
    /// Accepts local preview interactions while leaving the source application's focus unchanged.
    override func acceptsFirstMouse(for event: NSEvent?) -> Bool { true }

    /// Moves only the small panel using AppKit's native drag tracking.
    override func mouseDown(with event: NSEvent) { window?.performDrag(with: event) }

    /// Opens the preview actions without activating the captured application.
    override func rightMouseDown(with event: NSEvent) {
        guard let menu = menu else { return }
        NSMenu.popUpContextMenu(menu, with: event, for: self)
    }
}

/// Renders capture frames on the stream queue and delivers images to the AppKit main actor.
@available(macOS 12.3, *)
private final class PreviewStreamOutput: NSObject, SCStreamOutput {
    private let context = CIContext()
    private let sourceHeight: CGFloat
    private let titlebarInset: CGFloat
    private let present: @MainActor @Sendable (CGImage) -> Void
    private let fail: @MainActor @Sendable (String) -> Void

    init(sourceHeight: CGFloat, titlebarInset: CGFloat,
         present: @escaping @MainActor @Sendable (CGImage) -> Void,
         fail: @escaping @MainActor @Sendable (String) -> Void) {
        self.sourceHeight = sourceHeight; self.titlebarInset = titlebarInset
        self.present = present; self.fail = fail
    }

    /// Crops single-window streams using their actual frame metadata rather than sourceRect.
    func stream(_ stream: SCStream, didOutputSampleBuffer sampleBuffer: CMSampleBuffer, of type: SCStreamOutputType) {
        guard type == .screen, CMSampleBufferIsValid(sampleBuffer),
              let attachments = CMSampleBufferGetSampleAttachmentsArray(sampleBuffer, createIfNecessary: false) as? [[SCStreamFrameInfo: Any]],
              let raw = attachments.first?[.status] as? Int, SCFrameStatus(rawValue: raw) == .complete else { return }
        guard let buffer = CMSampleBufferGetImageBuffer(sampleBuffer), let metadata = attachments.first,
              var crop = surfaceFrameCrop(buffer, metadata: metadata) else {
            DispatchQueue.main.async { [fail] in fail("ScreenCaptureKit returned a frame without valid content geometry") }
            return
        }
        crop.size.height -= titlebarInset * crop.height / sourceHeight
        guard crop.height > 0 else { return }
        guard let image = context.createCGImage(CIImage(cvPixelBuffer: buffer), from: crop) else {
            DispatchQueue.main.async { [fail] in fail("ScreenCaptureKit could not render the selected window content") }
            return
        }
        DispatchQueue.main.async { [present] in present(image) }
    }
}

/// Owns one independent window stream while leaving its source visible and interactive.
@available(macOS 12.3, *)
@MainActor
final class WindowPreview: NSObject, SCStreamDelegate, NSWindowDelegate {
    private let imageView = PreviewImageView()
    private let panel = NSPanel(contentRect: NSRect(x: 0, y: 0, width: 320, height: 240),
        styleMask: [.borderless, .nonactivatingPanel], backing: .buffered, defer: false)
    private let frames = DispatchQueue(label: "app.operit.window-preview.frames")
    private var stream: SCStream?
    private var output: PreviewStreamOutput?
    private var sourceApplication: NSRunningApplication?
    private var sourceWindow: AXUIElement?
    private var contentSize = CGSize.zero
    private var expandedFrame = CGRect.zero
    private var ready = false
    private var closing = false
    private var docked = false
    private var lifetime: Timer?
    private var minimizeItem: NSMenuItem?
    private var failed = false

    /// Reads a required AX attribute without substituting another window or process.
    private func attribute(_ element: AXUIElement, _ key: CFString) throws -> CFTypeRef {
        var result: CFTypeRef?
        let status = AXUIElementCopyAttributeValue(element, key, &result)
        guard status == .success, let value = result else {
            throw NSError(domain: "OperitWindowPreview", code: Int(status.rawValue),
                userInfo: [NSLocalizedDescriptionKey: "The selected window's accessibility attributes are unavailable"])
        }
        return value
    }

    /// Omits the source's native title controls from the viewing surface using their actual AX bounds.
    private func titleInset(_ window: AXUIElement, frame: CGRect) -> CGFloat {
        var bottom = frame.minY
        for key in [kAXCloseButtonAttribute, kAXMinimizeButtonAttribute, kAXZoomButtonAttribute] {
            var button: CFTypeRef?
            guard AXUIElementCopyAttributeValue(window, key as CFString, &button) == .success, let button = button else { continue }
            let element = button as! AXUIElement
            guard let position = try? attribute(element, kAXPositionAttribute as CFString),
                  let size = try? attribute(element, kAXSizeAttribute as CFString) else { continue }
            var origin = CGPoint.zero, dimensions = CGSize.zero
            if AXValueGetValue(position as! AXValue, .cgPoint, &origin), AXValueGetValue(size as! AXValue, .cgSize, &dimensions) {
                bottom = max(bottom, origin.y + dimensions.height + 7)
            }
        }
        return min(max(0, bottom - frame.minY), max(0, frame.height - 1))
    }

    /// Closes the preview when the host closes its pipe, including during capture startup.
    func watchOwner() {
        DispatchQueue.global(qos: .utility).async { [weak self] in
            _ = FileHandle.standardInput.readDataToEndOfFile()
            DispatchQueue.main.async { self?.shutdown() }
        }
    }

    /// Resolves the same opaque AX identity used by the host and starts its exact native window stream.
    func start(_ identity: String) async throws {
        guard CGPreflightScreenCaptureAccess(), AXIsProcessTrusted() else {
            throw NSError(domain: "OperitWindowPreview", code: 1,
                userInfo: [NSLocalizedDescriptionKey: "Grant Accessibility and Screen Recording permission to Operit before opening a window preview"])
        }
        let parts = identity.split(separator: ":", omittingEmptySubsequences: false)
        guard parts.count == 2, let pid = Int32(parts[0]), let hash = UInt(parts[1]),
              let application = NSRunningApplication(processIdentifier: pid) else {
            throw NSError(domain: "OperitWindowPreview", code: 2, userInfo: [NSLocalizedDescriptionKey: "Invalid source window identity"])
        }
        let appElement = AXUIElementCreateApplication(pid)
        let windows = try attribute(appElement, kAXWindowsAttribute as CFString) as! [AXUIElement]
        let matches = windows.filter { CFHash($0) == hash }
        guard matches.count == 1 else {
            throw NSError(domain: "OperitWindowPreview", code: 3, userInfo: [NSLocalizedDescriptionKey: "The selected AX window no longer exists"])
        }
        let position = try attribute(matches[0], kAXPositionAttribute as CFString) as! AXValue
        let size = try attribute(matches[0], kAXSizeAttribute as CFString) as! AXValue
        var origin = CGPoint.zero, dimensions = CGSize.zero
        guard AXValueGetValue(position, .cgPoint, &origin), AXValueGetValue(size, .cgSize, &dimensions),
              dimensions.width > 0, dimensions.height > 0 else {
            throw NSError(domain: "OperitWindowPreview", code: 4, userInfo: [NSLocalizedDescriptionKey: "The selected AX window has no drawable frame"])
        }
        let frame = CGRect(origin: origin, size: dimensions)
        let content = try await SCShareableContent.excludingDesktopWindows(false, onScreenWindowsOnly: false)
        let native = content.windows.filter { $0.owningApplication?.processID == pid && $0.windowLayer == 0 &&
            abs($0.frame.minX - frame.minX) < 1 && abs($0.frame.minY - frame.minY) < 1 &&
            abs($0.frame.width - frame.width) < 1 && abs($0.frame.height - frame.height) < 1 }
        guard native.count == 1 else {
            throw NSError(domain: "OperitWindowPreview", code: 5, userInfo: [NSLocalizedDescriptionKey: "The exact selected capture window is unavailable"])
        }
        sourceApplication = application; sourceWindow = matches[0]
        let inset = titleInset(matches[0], frame: frame)
        contentSize = CGSize(width: frame.width, height: frame.height - inset)
        panel.title = "Operit Window Preview"
        panel.isFloatingPanel = true; panel.level = .floating
        panel.hidesOnDeactivate = false; panel.isReleasedWhenClosed = false
        panel.isOpaque = false; panel.backgroundColor = .clear; panel.hasShadow = true
        panel.collectionBehavior = [.canJoinAllSpaces, .fullScreenAuxiliary]
        panel.delegate = self
        imageView.imageScaling = .scaleProportionallyUpOrDown
        imageView.autoresizingMask = [.width, .height]
        imageView.wantsLayer = true
        imageView.layer?.cornerRadius = 22
        imageView.layer?.masksToBounds = true
        imageView.layer?.backgroundColor = NSColor(calibratedRed: 0.145, green: 0.165, blue: 0.2, alpha: 1).cgColor
        panel.contentView = imageView
        installActions(); try setPreviewWidth(320)
        if let screen = NSScreen.main {
            panel.setFrameTopLeftPoint(NSPoint(x: screen.visibleFrame.maxX - panel.frame.width - 16, y: screen.visibleFrame.maxY - 16))
        }
        let configuration = SCStreamConfiguration()
        configuration.width = max(1, Int(frame.width.rounded()))
        configuration.height = max(1, Int(frame.height.rounded()))
        if #available(macOS 14.0, *) {
            configuration.ignoreShadowsSingleWindow = true
            configuration.ignoreGlobalClipSingleWindow = true
        }
        configuration.pixelFormat = kCVPixelFormatType_32BGRA
        configuration.minimumFrameInterval = CMTime(value: 1, timescale: 15)
        configuration.queueDepth = 3; configuration.showsCursor = false
        let capture = SCStream(filter: SCContentFilter(desktopIndependentWindow: native[0]), configuration: configuration, delegate: self)
        let output = PreviewStreamOutput(sourceHeight: frame.height, titlebarInset: inset,
            present: { [weak self] image in self?.present(image) },
            fail: { [weak self] message in self?.fail(message) })
        try capture.addStreamOutput(output, type: .screen, sampleHandlerQueue: frames)
        self.output = output
        stream = capture
        try await capture.startCapture()
        lifetime = Timer.scheduledTimer(withTimeInterval: 0.5, repeats: true) { [weak self] _ in
            MainActor.assumeIsolated {
                guard let self = self, let window = self.sourceWindow else { return }
                var role: CFTypeRef?
                if self.sourceApplication?.isTerminated == true || AXUIElementCopyAttributeValue(window, kAXRoleAttribute as CFString, &role) != .success {
                    self.shutdown()
                }
            }
        }
    }

    /// Builds compact context actions without adding title bars, buttons or resize handles.
    private func installActions() {
        let menu = NSMenu()
        for (title, action) in [("Open original window", #selector(openOriginal)), ("Fullscreen", #selector(fullscreen)),
                                ("Minimize preview", #selector(toggleMinimize))] {
            let item = NSMenuItem(title: title, action: action, keyEquivalent: ""); item.target = self; menu.addItem(item)
            if action == #selector(toggleMinimize) { minimizeItem = item }
        }
        let sizes = NSMenu(); let sizeItem = NSMenuItem(title: "Preview size", action: nil, keyEquivalent: "")
        for width in [240, 320, 480] {
            let item = NSMenuItem(title: "\(width) px", action: #selector(resizePreview(_:)), keyEquivalent: "")
            item.target = self; item.tag = width; sizes.addItem(item)
        }
        sizeItem.submenu = sizes; menu.addItem(sizeItem); menu.addItem(.separator())
        let close = NSMenuItem(title: "Close preview", action: #selector(closePreview), keyEquivalent: "")
        close.target = self; menu.addItem(close); imageView.menu = menu
    }

    /// Changes only the viewing size while preserving the source application's layout.
    private func setPreviewWidth(_ width: CGFloat) throws {
        guard let screen = NSScreen.main else {
            throw NSError(domain: "OperitWindowPreview", code: 8, userInfo: [NSLocalizedDescriptionKey: "macOS has no available preview display"])
        }
        let limit = screen.visibleFrame.height * 0.7
        let scale = min(width / contentSize.width, limit / contentSize.height)
        panel.setContentSize(NSSize(width: max(64, contentSize.width * scale), height: max(64, contentSize.height * scale)))
        panel.invalidateShadow()
    }

    /// Applies a size chosen from the context menu.
    @objc private func resizePreview(_ sender: NSMenuItem) {
        docked = false; minimizeItem?.title = "Minimize preview"
        do { try setPreviewWidth(CGFloat(sender.tag)) } catch { fail(error.localizedDescription) }
    }

    /// Docks into the top-right corner and restores from the same context menu.
    @objc private func toggleMinimize() {
        if docked { panel.setFrame(expandedFrame, display: true) }
        else {
            expandedFrame = panel.frame; panel.setContentSize(NSSize(width: 64, height: 64))
            if let screen = NSScreen.main {
                panel.setFrameTopLeftPoint(NSPoint(x: screen.visibleFrame.maxX - 80, y: screen.visibleFrame.maxY - 16))
            }
        }
        docked.toggle(); minimizeItem?.title = docked ? "Restore preview" : "Minimize preview"; panel.invalidateShadow()
    }

    /// Raises the original window only when the user explicitly requests it.
    @objc private func openOriginal() {
        if let window = sourceWindow { AXUIElementPerformAction(window, kAXRaiseAction as CFString) }
        sourceApplication?.activate(options: [.activateIgnoringOtherApps]); shutdown()
    }

    /// Hands the original native window back to the user before requesting native fullscreen.
    @objc private func fullscreen() {
        if let window = sourceWindow {
            let result = AXUIElementSetAttributeValue(window, "AXFullScreen" as CFString, kCFBooleanTrue)
            if result != .success { fail("The selected application does not support native fullscreen"); return }
        }
        sourceApplication?.activate(options: [.activateIgnoringOtherApps]); shutdown()
    }

    /// Closes only the preview and leaves the original application running.
    @objc private func closePreview() { shutdown() }

    /// Presents complete frames directly, without encoding a screenshot for every refresh.
    private func present(_ image: CGImage) {
        guard !closing else { return }
        imageView.image = NSImage(cgImage: image, size: NSSize(width: CGFloat(image.width), height: CGFloat(image.height)))
        if !ready {
            panel.orderFrontRegardless(); panel.invalidateShadow()
            ready = true
            print("{\"ready\":true}"); fflush(stdout)
        }
    }

    /// Reports the actual capture failure and closes the viewing panel.
    nonisolated func stream(_ stream: SCStream, didStopWithError error: Error) {
        DispatchQueue.main.async { self.fail(error.localizedDescription) }
    }

    /// Releases preview resources when AppKit closes the small viewing panel.
    func windowWillClose(_ notification: Notification) { shutdown() }

    /// Publishes startup failures as structured data and later failures on stderr.
    func fail(_ message: String) {
        failed = true
        if !ready {
            let data = try! JSONSerialization.data(withJSONObject: ["ready": false, "error": message])
            print(String(data: data, encoding: .utf8)!); fflush(stdout)
        } else { FileHandle.standardError.write(Data((message + "\n").utf8)) }
        shutdown()
    }

    /// Releases only the viewing panel and stream when its host or preview closes.
    func shutdown() {
        guard !closing else { return }
        closing = true; lifetime?.invalidate(); panel.orderOut(nil)
        if failed { exit(1) }
        NSApplication.shared.terminate(nil)
    }
}

/// Retains only the latest complete ScreenCaptureKit buffer, never a growing frame queue.
private struct DeviceCapturedFrame {
    // ScreenCaptureKit owns the IOSurface through the sample, including while VT reads it.
    let sample: CMSampleBuffer
    let buffer: CVPixelBuffer
    let crop: CGRect
    let revision: UInt64
}

@available(macOS 12.3, *)
private final class DeviceFrameOutput: NSObject, SCStreamOutput, SCStreamDelegate {
    private let lock = NSLock()
    private var frame: DeviceCapturedFrame?
    private var failure: String?
    private var revision: UInt64 = 0

    /// Replaces an older complete frame without encoding until the viewer requests pixels.
    func stream(_ stream: SCStream, didOutputSampleBuffer sampleBuffer: CMSampleBuffer, of type: SCStreamOutputType) {
        guard type == .screen, CMSampleBufferIsValid(sampleBuffer),
              let attachments = CMSampleBufferGetSampleAttachmentsArray(sampleBuffer, createIfNecessary: false) as? [[SCStreamFrameInfo: Any]],
              let status = attachments.first?[.status] as? Int, status == SCFrameStatus.complete.rawValue,
              let buffer = CMSampleBufferGetImageBuffer(sampleBuffer), let metadata = attachments.first,
              let crop = surfaceFrameCrop(buffer, metadata: metadata) else { return }
        lock.lock(); revision &+= 1
        frame = DeviceCapturedFrame(sample: sampleBuffer, buffer: buffer, crop: crop, revision: revision)
        lock.unlock()
    }

    /// Preserves permission revocation or native capture failure for the next viewer request.
    func stream(_ stream: SCStream, didStopWithError error: Error) {
        lock.lock(); failure = error.localizedDescription; lock.unlock()
    }

    /// Returns the newest immutable native buffer or its actual capture error.
    func latest() throws -> (CVPixelBuffer, CGRect)? {
        try latestVideo().map { ($0.buffer, $0.crop) }
    }

    /// Reads the sample, geometry and revision atomically to avoid encoding one frame twice.
    func latestVideo() throws -> DeviceCapturedFrame? {
        lock.lock(); defer { lock.unlock() }
        if let failure = failure { throw NSError(domain: "DeviceSurface", code: 1, userInfo: [NSLocalizedDescriptionKey: failure]) }
        return frame
    }

    /// Identifies source updates so an unchanged desktop consumes no encoder work.
    func version() -> UInt64 { lock.lock(); defer { lock.unlock() }; return revision }
}

/// Retains compressed bytes without any text encoding or JSON packet objects.
private struct DeviceVideoPacket {
    let data: Data
    let pts: UInt64
    let sequence: UInt64
    let key: Bool
    let queuedAt = ProcessInfo.processInfo.systemUptime
}

/// Appends an explicitly sized little-endian field without native struct padding.
private func appendVideoInteger<T: FixedWidthInteger>(_ value: T, to data: inout Data) {
    var encoded = value.littleEndian
    withUnsafeBytes(of: &encoded) { data.append(contentsOf: $0) }
}

/// Starts the same versioned video response used by every desktop Host.
private func videoResponseHeader(kind: UInt32, length: UInt32) -> Data {
    var data = Data("ODV2".utf8)
    appendVideoInteger(kind, to: &data); appendVideoInteger(length, to: &data)
    return data
}

private let videoOutputLock = NSLock()

/// Writes one complete control message without interleaving video bytes.
private func writeVideoControl(_ reply: [String: Any]) {
    let data = try! JSONSerialization.data(withJSONObject: reply)
    videoOutputLock.lock(); defer { videoOutputLock.unlock() }
    FileHandle.standardOutput.write(videoResponseHeader(kind: 0, length: UInt32(data.count)))
    FileHandle.standardOutput.write(data)
}

/// Owns a drained batch so the encoder lock is released before any blocking pipe write.
private struct DeviceVideoBatch {
    let packets: [DeviceVideoPacket]
    let width: UInt32, height: UInt32, epoch: UInt64, thermal: UInt32

    /// Writes compressed Data directly, allocating only the small protocol headers.
    func write(to output: FileHandle) {
        videoOutputLock.lock(); defer { videoOutputLock.unlock() }
        let length = 24 + packets.reduce(0) { $0 + 24 + $1.data.count }
        var header = videoResponseHeader(kind: 1, length: UInt32(length))
        appendVideoInteger(width, to: &header); appendVideoInteger(height, to: &header)
        appendVideoInteger(epoch, to: &header); appendVideoInteger(thermal, to: &header)
        appendVideoInteger(UInt32(packets.count), to: &header)
        output.write(header)
        for packet in packets {
            var metadata = Data()
            appendVideoInteger(packet.sequence, to: &metadata); appendVideoInteger(packet.pts, to: &metadata)
            appendVideoInteger(UInt32(packet.key ? 1 : 0), to: &metadata)
            appendVideoInteger(UInt32(packet.data.count), to: &metadata)
            output.write(metadata); output.write(packet.data)
        }
    }
}

/// Encodes retained NV12 capture surfaces directly, with Metal composition as a fallback.
@available(macOS 12.3, *)
private final class DeviceHardwareVideo {
    let id = UUID().uuidString
    private let sources: [(DeviceFrameOutput, CGRect)]
    private let frame: CGRect
    private let context: CIContext
    private let queue = DispatchQueue(label: "app.operit.device-video.encoder")
    private let lock = NSCondition()
    private var session: VTCompressionSession?
    private var pool: CVPixelBufferPool?
    private var timer: DispatchSourceTimer?
    private var packets: [DeviceVideoPacket] = []
    private var bytes = 0, pending = 0, sequence: UInt64 = 0, epoch: UInt64 = 1
    private var waitingForKey = true, forceKey = true, stopped = false, paused = true
    private var failure: String?
    private var lastVersion: UInt64 = 0
    private var lastRead = ProcessInfo.processInfo.systemUptime
    private let start = ProcessInfo.processInfo.systemUptime
    private let width: Int, height: Int
    private var fps: Int, bitrate: Int
    private var directFrames = 0, composedFrames = 0
    private var lowLatency = false

    /// Requires both Metal rendering and a hardware VideoToolbox encoder before starting capture delivery.
    init(sources: [(DeviceFrameOutput, CGRect)], frame: CGRect, config: [String: Any], pixelSize: CGSize? = nil) throws {
        guard let metal = MTLCreateSystemDefaultDevice(), let maxWidth = config["maxWidth"] as? Int,
              (320...3840).contains(maxWidth), frame.width > 0, frame.height > 0,
              let rate = config["fps"] as? Int, let budget = config["bitrateKbps"] as? Int else {
            throw NSError(domain: "DeviceVideo", code: 1, userInfo: [NSLocalizedDescriptionKey: "Metal video capture is unavailable or the video budget is invalid"])
        }
        try validateSurfaceVideoBudget(fps: rate, bitrate: budget)
        self.sources = sources; self.frame = frame; self.context = CIContext(mtlDevice: metal)
        let pixels = pixelSize ?? surfaceVideoPixelSize(frame.size, scale: 1, maxWidth: maxWidth)
        width = Int(pixels.width); height = Int(pixels.height)
        fps = surfaceVideoFrameRate(rate, width: width, height: height); bitrate = budget
        func createSession(lowLatency: Bool) -> OSStatus {
            var specification: [CFString: Any] = [kVTVideoEncoderSpecification_RequireHardwareAcceleratedVideoEncoder: true]
            if lowLatency { specification[kVTVideoEncoderSpecification_EnableLowLatencyRateControl] = true }
            return VTCompressionSessionCreate(allocator: nil, width: Int32(width), height: Int32(height), codecType: kCMVideoCodecType_H264,
            encoderSpecification: specification as CFDictionary,
            imageBufferAttributes: [kCVPixelBufferPixelFormatTypeKey: kCVPixelFormatType_420YpCbCr8BiPlanarVideoRange,
                kCVPixelBufferWidthKey: width, kCVPixelBufferHeightKey: height,
                kCVPixelBufferIOSurfacePropertiesKey: [:], kCVPixelBufferMetalCompatibilityKey: true] as CFDictionary,
            compressedDataAllocator: nil, outputCallback: { owner, source, status, _, sample in
                if let source = source { Unmanaged<CMSampleBuffer>.fromOpaque(source).release() }
                guard let owner = owner else { return }
                Unmanaged<DeviceHardwareVideo>.fromOpaque(owner).takeUnretainedValue().encoded(status, sample: sample)
            }, refcon: Unmanaged.passUnretained(self).toOpaque(), compressionSessionOut: &session)
        }
        var status: OSStatus
        #if arch(arm64)
        status = createSession(lowLatency: true)
        lowLatency = status == noErr
        if !lowLatency { status = createSession(lowLatency: false) }
        #else
        status = createSession(lowLatency: false)
        #endif
        try check(status)
        do {
            try property(kVTCompressionPropertyKey_RealTime, kCFBooleanTrue)
            try property(kVTCompressionPropertyKey_AllowFrameReordering, kCFBooleanFalse)
            // Capture, fallback composition and the AVC VUI must agree; a display
            // P3 surface tagged as unspecified YUV shifts colors after decoding.
            try property(kVTCompressionPropertyKey_ColorPrimaries, kCVImageBufferColorPrimaries_ITU_R_709_2)
            try property(kVTCompressionPropertyKey_TransferFunction, kCVImageBufferTransferFunction_ITU_R_709_2)
            try property(kVTCompressionPropertyKey_YCbCrMatrix, kCVImageBufferYCbCrMatrix_ITU_R_709_2)
            // Long-term references in Apple's low-latency mode are incompatible with some receivers.
            if lowLatency { try property(kVTCompressionPropertyKey_EnableLTR, kCFBooleanFalse) }
            try property(kVTCompressionPropertyKey_ProfileLevel, kVTProfileLevel_H264_High_AutoLevel)
            try property(kVTCompressionPropertyKey_MaxKeyFrameInterval, NSNumber(value: fps * 2))
            try property(kVTCompressionPropertyKey_ExpectedFrameRate, NSNumber(value: fps))
            try property(kVTCompressionPropertyKey_AverageBitRate, NSNumber(value: bitrate * 1000))
            try check(VTCompressionSessionPrepareToEncodeFrames(session!))
            pool = VTCompressionSessionGetPixelBufferPool(session!)
            guard pool != nil else { throw NSError(domain: "DeviceVideo", code: 2, userInfo: [NSLocalizedDescriptionKey: "Hardware encoder did not provide an IOSurface pool"]) }
            let clock = DispatchSource.makeTimerSource(queue: queue)
            clock.schedule(deadline: .now(), repeating: .nanoseconds(1_000_000_000 / fps), leeway: .microseconds(250))
            clock.setEventHandler { [weak self] in self?.encode() }; timer = clock; clock.resume()
        } catch { if let session = session { VTCompressionSessionInvalidate(session) }; throw error }
    }

    /// Preserves native codec configuration errors instead of changing encoding modes.
    private func check(_ status: OSStatus) throws {
        guard status == noErr else { throw NSError(domain: NSOSStatusErrorDomain, code: Int(status)) }
    }

    /// Sets one required low-latency hardware codec property.
    private func property(_ name: CFString, _ value: CFTypeRef) throws {
        try check(VTSessionSetProperty(session!, key: name, value: value))
    }

    /// Submits one primary display/window directly when its capture surface matches the encoder.
    private func encode() {
        lock.lock()
        if stopped || failure != nil || paused || pending + packets.count >= 3 { lock.unlock(); return }
        if ProcessInfo.processInfo.systemUptime - lastRead > 15 { failure = "Video reader lease expired"; lock.unlock(); timer?.cancel(); return }
        let revision = sources.reduce(UInt64(0)) { $0 &+ $1.0.version() }
        if revision == lastVersion && !forceKey { lock.unlock(); return }
        let key = forceKey; forceKey = false; lock.unlock()
        do {
            let buffers = try sources.compactMap { try $0.0.latestVideo() }
            guard buffers.count == sources.count else { return }
            let pixel: CVPixelBuffer
            let retainedSample: UnsafeMutableRawPointer?
            if buffers.count == 1, surfaceCanEncodeDirectly(buffers[0].buffer, crop: buffers[0].crop, width: width, height: height) {
                pixel = buffers[0].buffer
                retainedSample = Unmanaged.passRetained(buffers[0].sample).toOpaque()
                directFrames += 1
            } else {
                var allocated: CVPixelBuffer?
                try check(CVPixelBufferPoolCreatePixelBuffer(nil, pool!, &allocated))
                guard let allocated = allocated else { return }
                pixel = allocated; retainedSample = nil; composedFrames += 1
                CVBufferSetAttachment(pixel, kCVImageBufferColorPrimariesKey, kCVImageBufferColorPrimaries_ITU_R_709_2, .shouldPropagate)
                CVBufferSetAttachment(pixel, kCVImageBufferTransferFunctionKey, kCVImageBufferTransferFunction_ITU_R_709_2, .shouldPropagate)
                CVBufferSetAttachment(pixel, kCVImageBufferYCbCrMatrixKey, kCVImageBufferYCbCrMatrix_ITU_R_709_2, .shouldPropagate)
                let scale = CGFloat(width) / frame.width
                let output = CGRect(x: 0, y: 0, width: CGFloat(width), height: CGFloat(height))
                var composed = CIImage(color: .black).cropped(to: output)
                for (index, source) in sources.enumerated() {
                    let image = CIImage(cvPixelBuffer: buffers[index].buffer).cropped(to: buffers[index].crop)
                    let target = source.1
                    let transform = CGAffineTransform(translationX: -image.extent.minX, y: -image.extent.minY)
                        .concatenating(CGAffineTransform(scaleX: target.width * scale / image.extent.width, y: target.height * scale / image.extent.height))
                        .concatenating(CGAffineTransform(translationX: (target.minX - frame.minX) * scale, y: (frame.maxY - target.maxY) * scale))
                    composed = image.transformed(by: transform).composited(over: composed)
                }
                context.render(composed, to: pixel, bounds: output, colorSpace: CGColorSpace(name: CGColorSpace.itur_709)!)
            }
            let pts = CMTime(seconds: ProcessInfo.processInfo.systemUptime - start, preferredTimescale: 1_000_000)
            lock.lock(); pending += 1; lock.unlock()
            let status = VTCompressionSessionEncodeFrame(session!, imageBuffer: pixel, presentationTimeStamp: pts,
                duration: CMTime(value: 1, timescale: Int32(fps)), frameProperties: key ? [kVTEncodeFrameOptionKey_ForceKeyFrame: true] as CFDictionary : nil,
                sourceFrameRefcon: retainedSample, infoFlagsOut: nil)
            if status != noErr {
                if let retainedSample = retainedSample { Unmanaged<CMSampleBuffer>.fromOpaque(retainedSample).release() }
                lock.lock(); pending -= 1; lock.unlock(); try check(status)
            }
            lastVersion = buffers.reduce(UInt64(0)) { $0 &+ $1.revision }
        } catch { lock.lock(); failure = error.localizedDescription; lock.broadcast(); lock.unlock() }
    }

    /// Converts length-prefixed compressed NAL units to independently decodable Annex-B access units.
    private func encoded(_ status: OSStatus, sample: CMSampleBuffer?) {
        lock.lock(); defer { lock.broadcast(); lock.unlock() }; pending -= 1
        guard status == noErr, let sample = sample, let block = CMSampleBufferGetDataBuffer(sample),
              let format = CMSampleBufferGetFormatDescription(sample) else {
            if status != noErr { failure = "Hardware encoder failed: \(status)"; lock.broadcast() }; return
        }
        let attachments = CMSampleBufferGetSampleAttachmentsArray(sample, createIfNecessary: false) as? [[CFString: Any]]
        let key = attachments?.first?[kCMSampleAttachmentKey_NotSync] as? Bool != true
        let compressedSize = CMBlockBufferGetDataLength(block)
        var data = Data()
        data.reserveCapacity(compressedSize + 256)
        var parameterCount = 0, nalLength: Int32 = 0
        if CMVideoFormatDescriptionGetH264ParameterSetAtIndex(format, parameterSetIndex: 0, parameterSetPointerOut: nil,
            parameterSetSizeOut: nil, parameterSetCountOut: &parameterCount, nalUnitHeaderLengthOut: &nalLength) != noErr {
            failure = "Hardware AVC configuration is unavailable"; return
        }
        guard [1, 2, 4].contains(Int(nalLength)) else { failure = "Invalid AVC NAL length configuration"; return }
        if key {
            for index in 0..<parameterCount {
                var pointer: UnsafePointer<UInt8>?, size = 0
                if CMVideoFormatDescriptionGetH264ParameterSetAtIndex(format, parameterSetIndex: index, parameterSetPointerOut: &pointer,
                    parameterSetSizeOut: &size, parameterSetCountOut: nil, nalUnitHeaderLengthOut: nil) != noErr { failure = "Invalid AVC parameter set"; return }
                data.append(contentsOf: [0, 0, 0, 1]); data.append(pointer!, count: size)
            }
        }
        var contiguous = 0, total = 0
        var pointer: UnsafeMutablePointer<Int8>?
        let borrowed = CMBlockBufferGetDataPointer(block, atOffset: 0, lengthAtOffsetOut: &contiguous, totalLengthOut: &total, dataPointerOut: &pointer)
        let valid: Bool
        if borrowed == noErr, let pointer = pointer, contiguous == compressedSize {
            valid = surfaceAppendAnnexB(UnsafeRawBufferPointer(start: pointer, count: compressedSize), lengthSize: Int(nalLength), to: &data)
        } else {
            var avcc = Data(count: compressedSize)
            let copied = avcc.withUnsafeMutableBytes { CMBlockBufferCopyDataBytes(block, atOffset: 0, dataLength: compressedSize, destination: $0.baseAddress!) }
            guard copied == noErr else { failure = "Could not read compressed AVC packet"; return }
            valid = avcc.withUnsafeBytes { surfaceAppendAnnexB($0, lengthSize: Int(nalLength), to: &data) }
        }
        guard valid else { failure = "Invalid AVC access unit"; return }
        if packets.count >= 3 || bytes + data.count > 8 * 1024 * 1024 {
            packets.removeAll(); bytes = 0; epoch += 1; waitingForKey = true; forceKey = true
        }
        if waitingForKey && !key { return }; waitingForKey = false
        sequence += 1; bytes += data.count
        packets.append(DeviceVideoPacket(data: data, pts: UInt64(CMTimeGetSeconds(CMSampleBufferGetPresentationTimeStamp(sample)) * 1_000_000),
            sequence: sequence, key: key)); lock.broadcast()
    }

    /// Describes the negotiated encoder and exact native input geometry.
    func description() -> [String: Any] {
        ["sessionId": id, "codec": "h264", "encoder": "VideoToolbox hardware AVC\(lowLatency ? " low latency" : "")", "cursorMode": "embedded", "width": width, "height": height,
         "sourceWidth": Int(frame.width), "sourceHeight": Int(frame.height)]
    }

    /// Returns the output budget after resolution-dependent codec limits.
    func frameRate(for requested: Int) -> Int {
        surfaceVideoFrameRate(requested, width: width, height: height)
    }

    /// Measures the actual raw-frame path without assuming that hardware encode is zero-copy.
    func framePaths() -> (direct: Int, composed: Int) {
        queue.sync { (directFrames, composedFrames) }
    }

    /// Applies encoder feedback without waiting for encoded output.
    func update(_ feedback: [String: Any]) throws {
        guard let requested = feedback["fps"] as? Int, let budget = feedback["bitrateKbps"] as? Int,
              let isPaused = feedback["paused"] as? Bool else {
            throw NSError(domain: "DeviceVideo", code: 3, userInfo: [NSLocalizedDescriptionKey: "Invalid video feedback"])
        }
        try validateSurfaceVideoBudget(fps: requested, bitrate: budget)
        let rate = frameRate(for: requested)
        try queue.sync {
            if bitrate != budget { try property(kVTCompressionPropertyKey_AverageBitRate, NSNumber(value: budget * 1000)); bitrate = budget }
            if fps != rate {
                try property(kVTCompressionPropertyKey_ExpectedFrameRate, NSNumber(value: rate))
                try property(kVTCompressionPropertyKey_MaxKeyFrameInterval, NSNumber(value: rate * 2)); fps = rate
                timer?.schedule(deadline: .now(), repeating: .nanoseconds(1_000_000_000 / fps), leeway: .microseconds(250))
            }
        }
        lock.lock(); defer { lock.unlock() }; lastRead = ProcessInfo.processInfo.systemUptime
        paused = isPaused
        if feedback["requestKeyFrame"] as? Bool == true { forceKey = true }
        if feedback["discardPending"] as? Bool == true {
            packets.removeAll(); bytes = 0; epoch += 1; waitingForKey = true; forceKey = true
        }
    }

    /// Waits on encoder notifications outside the MainActor and native encoder queue.
    func next() throws -> DeviceVideoBatch? {
        lock.lock(); defer { lock.unlock() }
        while failure == nil && !stopped {
            if let packet = packets.first {
                if ProcessInfo.processInfo.systemUptime - packet.queuedAt <= 0.2 { break }
                packets.removeAll(); bytes = 0; epoch += 1; waitingForKey = true; forceKey = true
            }
            lock.wait()
        }
        if stopped { return nil }
        if let failure = failure { throw NSError(domain: "DeviceVideo", code: 4, userInfo: [NSLocalizedDescriptionKey: failure]) }
        let result = Array(packets.prefix(1)); packets.removeFirst(result.count)
        bytes -= result.reduce(0) { $0 + $1.data.count }
        let thermal: Int
        switch ProcessInfo.processInfo.thermalState { case .nominal: thermal = 0; case .fair: thermal = 1; case .serious: thermal = 3; case .critical: thermal = 4; @unknown default: thermal = 0 }
        return DeviceVideoBatch(packets: result, width: UInt32(frame.width), height: UInt32(frame.height), epoch: epoch, thermal: UInt32(thermal))
    }

    /// Completes callbacks before invalidating hardware resources referenced by the encoder owner.
    func close() {
        lock.lock(); stopped = true; lock.broadcast(); lock.unlock(); timer?.cancel(); timer = nil
        queue.sync { if let session = session { VTCompressionSessionCompleteFrames(session, untilPresentationTimeStamp: .invalid); VTCompressionSessionInvalidate(session) }; session = nil; pool = nil }
    }
}

/// Owns the live ScreenCaptureKit configuration and applies rate changes in place.
@available(macOS 12.3, *)
@MainActor private final class DeviceCaptureSource {
    let stream: SCStream
    let output: DeviceFrameOutput
    let size: CGSize
    let pixelSize: CGSize
    let pixelFormat: OSType
    private let configuration: SCStreamConfiguration
    private(set) var fps: Int

    init(stream: SCStream, output: DeviceFrameOutput, size: CGSize, configuration: SCStreamConfiguration, fps: Int) {
        self.stream = stream; self.output = output; self.size = size
        self.configuration = configuration; self.fps = fps
        pixelSize = CGSize(width: configuration.width, height: configuration.height)
        pixelFormat = configuration.pixelFormat
    }

    func updateFrameRate(_ rate: Int) async throws {
        guard fps != rate else { return }
        configuration.minimumFrameInterval = surfaceCaptureInterval(rate)
        do { try await stream.updateConfiguration(configuration); fps = rate }
        catch { configuration.minimumFrameInterval = surfaceCaptureInterval(fps); throw error }
    }
}

/// Owns demand-encoded desktop/window streams in the same helper as local native previews.
@available(macOS 12.3, *)
@MainActor private final class DeviceSurfaceCapture {
    private let input = DeviceSurfaceInput()
    private var streams: [String: DeviceCaptureSource] = [:]
    private var idleRelease: Task<Void, Never>?
    private let queue = DispatchQueue(label: "app.operit.device-surface.frames")
    private let context = CIContext()
    private var video: DeviceHardwareVideo?
    private var videoOwner = false
    private var outputStarted = false

    /// Binds continuous video to the same exact native sources used by explicit UI capture.
    private func openVideo(_ parameters: [String: Any]) async throws -> [String: Any] {
        guard video == nil, CGPreflightScreenCaptureAccess(), let config = parameters["config"] as? [String: Any] else {
            throw NSError(domain: "DeviceVideo", code: 5, userInfo: [NSLocalizedDescriptionKey: "Grant Screen Recording permission and close any existing video session"])
        }
        guard let rate = config["fps"] as? Int, let budget = config["bitrateKbps"] as? Int,
              let maxWidth = config["maxWidth"] as? Int, (320...3840).contains(maxWidth) else {
            throw NSError(domain: "DeviceVideo", code: 3, userInfo: [NSLocalizedDescriptionKey: "Invalid video budget"])
        }
        try validateSurfaceVideoBudget(fps: rate, bitrate: budget)
        let content = try await SCShareableContent.excludingDesktopWindows(false, onScreenWindowsOnly: false)
        var targets: [(DeviceFrameOutput, CGRect)] = [], frame = CGRect.null
        let identity = parameters["target_window_id"] as? String
        if let identity = identity, !identity.hasPrefix("display:") {
            let (output, size) = try await source(identity, display: nil, content: content, fps: rate, maxWidth: maxWidth)
            frame = CGRect(origin: .zero, size: size); targets.append((output, frame))
        } else {
            let display = try selectedDisplay(identity, content: content)
            let (output, _) = try await source(nil, display: display, content: content, fps: rate, maxWidth: maxWidth)
            frame = display.frame; targets.append((output, frame))
        }
        guard !targets.isEmpty else { throw NSError(domain: "DeviceVideo", code: 6, userInfo: [NSLocalizedDescriptionKey: "No authorized desktop display is available"]) }
        guard let selected = streams.values.first(where: { $0.output === targets[0].0 }) else {
            throw NSError(domain: "DeviceVideo", code: 6, userInfo: [NSLocalizedDescriptionKey: "The selected capture stream is unavailable"])
        }
        let encoder = try DeviceHardwareVideo(sources: targets, frame: frame, config: config, pixelSize: selected.pixelSize)
        do {
            for source in streams.values { try await source.updateFrameRate(encoder.frameRate(for: rate)) }
        } catch { encoder.close(); throw error }
        video = encoder; videoOwner = true; return encoder.description()
    }

    /// Applies feedback to the actual capture source before updating encoder pacing.
    private func updateVideo(_ feedback: [String: Any]) async throws {
        guard let video = video, let rate = feedback["fps"] as? Int,
              let budget = feedback["bitrateKbps"] as? Int, feedback["paused"] is Bool else {
            throw NSError(domain: "DeviceVideo", code: 3, userInfo: [NSLocalizedDescriptionKey: "Invalid video feedback"])
        }
        try validateSurfaceVideoBudget(fps: rate, bitrate: budget)
        for source in streams.values { try await source.updateFrameRate(video.frameRate(for: rate)) }
        try video.update(feedback)
    }

    /// Resolves an explicit display or the primary display without joining surfaces.
    private func selectedDisplay(_ identity: String?, content: SCShareableContent) throws -> SCDisplay {
        let id: CGDirectDisplayID
        if let identity = identity {
            guard identity.hasPrefix("display:"), let parsed = UInt32(identity.dropFirst(8)) else {
                throw NSError(domain: "DeviceSurface", code: 10, userInfo: [NSLocalizedDescriptionKey: "Invalid display identity"])
            }
            id = parsed
        } else { id = CGMainDisplayID() }
        guard let display = content.displays.first(where: { $0.displayID == id }) else {
            let message = identity == nil && content.displays.isEmpty
                ? "macOS has no active capturable display; wake this Mac or reconnect a display and retry"
                : "The selected display is unavailable; refresh the screen list"
            throw NSError(domain: "DeviceSurface", code: 10, userInfo: [NSLocalizedDescriptionKey: message])
        }
        return display
    }

    /// Resolves the exact AX window identity without matching a window title.
    private func resolve(_ identity: String, content: SCShareableContent) throws -> SCWindow {
        let parts = identity.split(separator: ":")
        guard parts.count == 2, let pid = Int32(parts[0]), let hash = UInt(parts[1]) else {
            throw NSError(domain: "DeviceSurface", code: 2, userInfo: [NSLocalizedDescriptionKey: "Invalid native window identity"])
        }
        let app = AXUIElementCreateApplication(pid)
        var value: CFTypeRef?
        guard AXUIElementCopyAttributeValue(app, kAXWindowsAttribute as CFString, &value) == .success,
              let windows = value as? [AXUIElement], let window = windows.first(where: { CFHash($0) == hash }) else {
            throw NSError(domain: "DeviceSurface", code: 3, userInfo: [NSLocalizedDescriptionKey: "The requested AX window no longer exists"])
        }
        var position: CFTypeRef?, size: CFTypeRef?, origin = CGPoint.zero, dimensions = CGSize.zero
        guard AXUIElementCopyAttributeValue(window, kAXPositionAttribute as CFString, &position) == .success,
              AXUIElementCopyAttributeValue(window, kAXSizeAttribute as CFString, &size) == .success,
              let position = position, let size = size,
              AXValueGetValue(position as! AXValue, .cgPoint, &origin), AXValueGetValue(size as! AXValue, .cgSize, &dimensions) else {
            throw NSError(domain: "DeviceSurface", code: 4, userInfo: [NSLocalizedDescriptionKey: "The requested window has no native frame"])
        }
        let matches = content.windows.filter { $0.owningApplication?.processID == pid && $0.windowLayer == 0 &&
            abs($0.frame.minX-origin.x)<1 && abs($0.frame.minY-origin.y)<1 && abs($0.frame.width-dimensions.width)<1 && abs($0.frame.height-dimensions.height)<1 }
        guard matches.count == 1 else { throw NSError(domain: "DeviceSurface", code: 5, userInfo: [NSLocalizedDescriptionKey: "The exact capture window is unavailable"] ) }
        return matches[0]
    }

    /// Starts one native stream per selected display/window and retains only its latest buffer.
    private func source(_ identity: String?, display: SCDisplay?, content: SCShareableContent, fps: Int = 30, maxWidth: Int? = nil) async throws -> (DeviceFrameOutput, CGSize) {
        let key = identity ?? "display-\(display!.displayID)"
        let filter: SCContentFilter, size: CGSize
        if let identity = identity {
            let window = try resolve(identity, content: content)
            filter = SCContentFilter(desktopIndependentWindow: window); size = window.frame.size
        } else {
            let display = display!
            filter = SCContentFilter(display: display, excludingWindows: [])
            size = display.frame.size
        }
        var pixelSize = size
        if let maxWidth = maxWidth {
            let scale: CGFloat
            if #available(macOS 14.0, *) { scale = CGFloat(filter.pointPixelScale) }
            else {
                let bounds = identity == nil ? display!.frame : try resolve(identity!, content: content).frame
                scale = NSScreen.screens.first(where: { screen in
                    guard let id = screen.deviceDescription[NSDeviceDescriptionKey("NSScreenNumber")] as? NSNumber else { return false }
                    return CGDisplayBounds(id.uint32Value).intersects(bounds)
                })?.backingScaleFactor ?? 1
            }
            pixelSize = surfaceVideoPixelSize(size, scale: max(1, scale), maxWidth: maxWidth)
        }
        let pixelFormat = maxWidth == nil ? kCVPixelFormatType_32BGRA : kCVPixelFormatType_420YpCbCr8BiPlanarVideoRange
        if let existing = streams[key], existing.size == size, existing.pixelSize == pixelSize,
           existing.pixelFormat == pixelFormat {
            try await existing.updateFrameRate(fps)
            return (existing.output, size)
        }
        if let existing = streams.removeValue(forKey: key) { try await existing.stream.stopCapture() }
        let configuration = SCStreamConfiguration()
        configuration.width = max(1, Int(pixelSize.width.rounded())); configuration.height = max(1, Int(pixelSize.height.rounded()))
        configuration.pixelFormat = pixelFormat
        if maxWidth != nil {
            configuration.colorSpaceName = CGColorSpace.itur_709
            configuration.colorMatrix = kCVImageBufferYCbCrMatrix_ITU_R_709_2
        }
        configuration.scalesToFit = true
        configuration.minimumFrameInterval = surfaceCaptureInterval(fps)
        // Capture surfaces also cover the latest buffer, rendering and encoder references.
        // The encoded packet queue remains independently bounded to three frames.
        configuration.queueDepth = 5; configuration.showsCursor = true
        if #available(macOS 14.0, *) {
            configuration.ignoreShadowsSingleWindow = true
            configuration.captureResolution = .best
            configuration.preservesAspectRatio = true
        }
        let output = DeviceFrameOutput()
        let stream = SCStream(filter: filter, configuration: configuration, delegate: output)
        try stream.addStreamOutput(output, type: .screen, sampleHandlerQueue: queue)
        try await stream.startCapture()
        streams[key] = DeviceCaptureSource(stream: stream, output: output, size: size, configuration: configuration, fps: fps)
        return (output, size)
    }

    /// Captures one selected display or explicit window and encodes one bounded JPEG.
    func capture(_ parameters: [String: Any]) async throws -> [String: Any] {
        guard CGPreflightScreenCaptureAccess() else { throw NSError(domain: "DeviceSurface", code: 6, userInfo: [NSLocalizedDescriptionKey: "Grant Screen Recording permission to Operit"]) }
        let identity = parameters["target_window_id"] as? String
        let content = try await SCShareableContent.excludingDesktopWindows(false, onScreenWindowsOnly: false)
        var sources: [(DeviceFrameOutput, CGRect)] = []
        var frame = CGRect.null
        let isWindow = identity != nil && !identity!.hasPrefix("display:")
        let display: SCDisplay? = try (isWindow ? nil : selectedDisplay(identity, content: content))
        let wanted: Set<String> = isWindow ? Set([identity!]) : Set(["display-\(display!.displayID)"])
        for key in Array(streams.keys) where !wanted.contains(key) {
            if let removed = streams.removeValue(forKey: key) { try await removed.stream.stopCapture() }
        }
        if let identity = identity, isWindow {
            let (output,size) = try await source(identity, display: nil, content: content)
            frame = CGRect(origin: .zero, size: size); sources.append((output,frame))
        } else {
            let (output,_) = try await source(nil, display: display!, content: content)
            frame = display!.frame; sources.append((output,frame))
        }
        guard !sources.isEmpty, frame.width > 0, frame.height > 0,
              let maxWidth = parameters["max_width"] as? Int, let quality = parameters["quality"] as? Int else {
            throw NSError(domain: "DeviceSurface", code: 7, userInfo: [NSLocalizedDescriptionKey: "Invalid capture geometry or encoding request"])
        }
        let deadline = ProcessInfo.processInfo.systemUptime + 5
        var buffers: [(CVPixelBuffer, CGRect)] = []
        while true {
            buffers = try sources.compactMap { try $0.0.latest() }
            if buffers.count == sources.count { break }
            guard ProcessInfo.processInfo.systemUptime < deadline else { throw NSError(domain: "DeviceSurface", code: 8, userInfo: [NSLocalizedDescriptionKey: "ScreenCaptureKit produced no complete frame"]) }
            try await Task.sleep(nanoseconds: 10_000_000)
        }
        let width = min(maxWidth, Int(frame.width.rounded())), height = max(1, Int(frame.height * CGFloat(width)/frame.width))
        let scale = CGFloat(width)/frame.width
        var composed = CIImage(color: CIColor(red: 0, green: 0, blue: 0)).cropped(to: CGRect(x:0,y:0,width:CGFloat(width),height:CGFloat(height)))
        for (index,source) in sources.enumerated() {
            let image = CIImage(cvPixelBuffer: buffers[index].0).cropped(to: buffers[index].1)
            let geometry = source.1
            let transform = CGAffineTransform(translationX:-image.extent.minX,y:-image.extent.minY)
                .concatenating(CGAffineTransform(scaleX:geometry.width*scale/image.extent.width,y:geometry.height*scale/image.extent.height))
                .concatenating(CGAffineTransform(translationX:(geometry.minX-frame.minX)*scale,y:(frame.maxY-geometry.maxY)*scale))
            composed = image.transformed(by:transform).composited(over:composed)
        }
        guard let image = context.createCGImage(composed, from: CGRect(x:0,y:0,width:CGFloat(width),height:CGFloat(height))),
              let data = NSBitmapImageRep(cgImage:image).representation(using:.jpeg,properties:[.compressionFactor:Double(quality)/100]) else {
            throw NSError(domain: "DeviceSurface", code: 9, userInfo: [NSLocalizedDescriptionKey: "macOS could not encode the device frame"])
        }
        return ["jpegBase64":data.base64EncodedString(),"width":width,"height":height,"sourceWidth":Int(frame.width.rounded()),"sourceHeight":Int(frame.height.rounded())]
    }

    /// Replies to a bounded owner request without exposing AppKit objects across the pipe.
    func execute(_ line: String, binaryVideo: Bool) async {
        idleRelease?.cancel()
        let reply: [String: Any]?
        do {
            guard let data=line.data(using:.utf8), let request=try JSONSerialization.jsonObject(with:data) as? [String:Any],
                  let operation=request["operation"] as? String else { throw NSError(domain:"DeviceSurface",code:10,userInfo:[NSLocalizedDescriptionKey:"Invalid capture request"]) }
            switch operation {
            case "interact_surface":
                try await input.interact(request["parameters"] as? [String: Any] ?? [:])
                reply = ["result": [:]]
            case "list_surface_windows": reply = ["result": DeviceSurfaceInput.listWindows()]
            case "list_displays":
                // Display inventory does not require capture or accessibility authorization.
                var count: UInt32 = 0
                guard CGGetActiveDisplayList(0, nil, &count) == .success else {
                    throw NSError(domain: "DeviceSurface", code: 12, userInfo: [NSLocalizedDescriptionKey: "macOS could not enumerate attached displays"])
                }
                var displays = [CGDirectDisplayID](repeating: 0, count: Int(count))
                guard CGGetActiveDisplayList(count, &displays, &count) == .success else {
                    throw NSError(domain: "DeviceSurface", code: 12, userInfo: [NSLocalizedDescriptionKey: "macOS display inventory changed; refresh the screen list"])
                }
                reply = ["result": ["displays": displays.prefix(Int(count)).map { id -> [String: Any] in
                    let frame = CGDisplayBounds(id)
                    return ["displayId": String(id), "title": "Display \(id)",
                     "width": Int(frame.width.rounded()), "height": Int(frame.height.rounded()),
                     "isPrimary": id == CGMainDisplayID()]
                }]]
            case "open_surface_video": reply = ["result": try await openVideo(request["parameters"] as? [String: Any] ?? [:])]
            case "start_surface_video":
                guard binaryVideo, !outputStarted, let video = video,
                      let parameters = request["parameters"] as? [String: Any], parameters["session_id"] as? String == video.id else {
                    throw NSError(domain: "DeviceVideo", code: 7, userInfo: [NSLocalizedDescriptionKey: "Invalid video subscription"])
                }
                outputStarted = true
                DispatchQueue.global(qos: .userInitiated).async {
                    do { while let batch = try video.next() { batch.write(to: .standardOutput) } }
                    catch { writeVideoControl(["error": error.localizedDescription]) }
                }
                reply = nil
            case "update_surface_video":
                guard let video = video, let parameters = request["parameters"] as? [String: Any], parameters["session_id"] as? String == video.id,
                      let feedback = parameters["feedback"] as? [String: Any] else { throw NSError(domain: "DeviceVideo", code: 7, userInfo: [NSLocalizedDescriptionKey: "Unknown video session"]) }
                try await updateVideo(feedback)
                reply = nil
            case "close_surface_video": await stop(); reply = ["result": [:]]
            case "surface_capabilities": reply=["result":["maxFps":surfaceMaxFPS,"physicalKeyboard":true,"systemKeys":["ENTER","TAB","ESCAPE","BACKSPACE","DELETE","HOME","END","LEFT","UP","RIGHT","DOWN"],"textMode":"insert"]]
            case "capture_surface": reply=["result":try await capture(request["parameters"] as? [String:Any] ?? [:])]
            default: throw NSError(domain:"DeviceSurface",code:11,userInfo:[NSLocalizedDescriptionKey:"Unknown native capture operation"])
            }
        } catch { reply=["error":error.localizedDescription] }
        if let reply = reply {
            if binaryVideo { writeVideoControl(reply) }
            else {
                let data = try! JSONSerialization.data(withJSONObject: reply)
                FileHandle.standardOutput.write(data); FileHandle.standardOutput.write(Data([10]))
            }
        }
        // Input state belongs to the owner pipe, not to the capture inactivity timer.
        // A long key hold must survive until key-up or owner disconnect.
        if streams.isEmpty && !videoOwner { return }
        idleRelease = Task { @MainActor [weak self] in
            do { try await Task.sleep(nanoseconds:15_000_000_000) }
            catch { return }
            await self?.stop()
            if self?.videoOwner == true { NSApplication.shared.terminate(nil) }
        }
    }

    /// Stops every display/window stream when the owner closes the input lifetime pipe.
    func stop() async {
        do { try input.release() }
        catch { FileHandle.standardError.write(Data("Could not release remote input: \(error.localizedDescription)\n".utf8)) }
        video?.close(); video = nil
        let stopping = streams
        streams.removeAll()
        for (_,entry) in stopping { try? await entry.stream.stopCapture() }
    }
}

/// Runs the native helper under the host-owned pipe rather than creating an independent user session.
@main @MainActor struct WindowPreviewMain {
    private static var controller: AnyObject?

    /// Starts only after validating the explicit source request and supported system capture API.
    static func main() {
        guard let line = readLine(), let data = line.data(using: .utf8),
              let request = try? JSONSerialization.jsonObject(with: data) as? [String: Any],
              let parameters = request["parameters"] as? [String: Any] else {
            print("{\"ready\":false,\"error\":\"Invalid native preview request\"}"); return
        }
        guard #available(macOS 12.3, *) else {
            print("{\"ready\":false,\"error\":\"Window previews require macOS 12.3 or later\"}"); return
        }
        let application = NSApplication.shared
        application.setActivationPolicy(.accessory)
        let operation = request["operation"] as? String
        if operation == "surface_worker" || operation == "video_worker" {
            let binaryVideo = operation == "video_worker"
            let capture=DeviceSurfaceCapture(); controller=capture
            DispatchQueue.global(qos:.userInitiated).async {
                while let line=readLine() {
                    let completed=DispatchSemaphore(value:0)
                    Task { @MainActor in await capture.execute(line, binaryVideo: binaryVideo); completed.signal() }
                    completed.wait()
                }
                Task { @MainActor in await capture.stop(); NSApplication.shared.terminate(nil) }
            }
            application.run(); return
        }
        guard let identity=parameters["window_id"] as? String else { print("{\"ready\":false,\"error\":\"Missing preview window identity\"}"); return }
        let preview = WindowPreview(); controller = preview; preview.watchOwner()
        Task { @MainActor in
            do { try await preview.start(identity) }
            catch { preview.fail(error.localizedDescription) }
        }
        application.run()
    }
}
