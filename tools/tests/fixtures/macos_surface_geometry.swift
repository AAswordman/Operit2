// Appended to the production capture source by test_macos_surface_geometry.py.
@main struct SurfaceGeometryTests {
    static func main() {
        let work = CGSize(width: 1470, height: 900)
        let portrait = CGSize(width: 230, height: 367)
        precondition(previewSize(content: portrait, workArea: work) == CGSize(width: 135, height: 216))
        precondition(previewSize(content: CGSize(width: 1280, height: 800), workArea: work) == CGSize(width: 280, height: 175))
        let tiny = CGSize(width: 80, height: 120)
        precondition(previewSize(content: tiny, workArea: work) == tiny)
        precondition(previewSize(content: portrait, workArea: CGSize(width: 800, height: 600)).height == 150)
        precondition(previewSize(content: portrait, workArea: work, requestedWidth: 320).width == 320)
        var unsupported = AXError.attributeUnsupported
        precondition(!UiAutomation.usableAttribute(AXValueCreate(.axError, &unsupported)!))
        precondition(!UiAutomation.usableAttribute(NSNull()))
        precondition(UiAutomation.usableAttribute(false))
        precondition(UiAutomation.usableAttribute(true))
        // Offscreen AX descendants may expose sentinel values. Never trap or
        // invent a rectangle at the top left of the selected window.
        for x: CGFloat in [.nan, .infinity, -.infinity, .greatestFiniteMagnitude, CGFloat(Int32.max)] {
            precondition(UiAutomation.bounds(CGRect(x: x, y: 0, width: 12, height: 20)) == nil)
        }
        precondition(UiAutomation.bounds(CGRect(x: -300, y: 60, width: 40, height: 12),
            relativeTo: CGPoint(x: -310, y: 20)) == "[10,40][50,52]")
        // Titles may repeat. Only a unique process and exact frame can receive hosted events.
        let frame = CGRect(x: 300, y: -80, width: 640, height: 480)
        let entry: [String: Any] = [kCGWindowOwnerPID as String: pid_t(42), kCGWindowLayer as String: 0,
                                    kCGWindowBounds as String: frame.dictionaryRepresentation,
                                    kCGWindowNumber as String: CGWindowID(9)]
        let matched = try? DeviceSurfaceInput.windowNumber([entry], pid: 42, frame: frame)
        precondition(matched == 9)
        precondition((try? DeviceSurfaceInput.windowNumber([entry], pid: 43, frame: frame)) == nil)
        precondition((try? DeviceSurfaceInput.windowNumber([entry], pid: 42, frame: frame.offsetBy(dx: 2, dy: 0))) == nil)
        precondition((try? DeviceSurfaceInput.windowNumber([entry, entry], pid: 42, frame: frame)) == nil)
        precondition(surfaceMaxFPS == 120)
        for fps in [1, 15, 30, 60, 90, 120] {
            precondition(abs(CMTimeGetSeconds(surfaceCaptureInterval(fps)) - 0.9 / Double(fps)) < 0.000001)
            precondition(surfaceVideoFrameRate(fps, width: 1920, height: 1080) == fps)
        }
        precondition(surfaceVideoFrameRate(120, width: 3840, height: 2160) == 64)
        precondition(surfaceVideoFrameRate(120, width: 2560, height: 1440) == 120)
        precondition(surfaceVideoFrameRate(120, width: 3840, height: 10000) >= 1)
        let retinaSize = CGSize(width: 1470, height: 956)
        precondition(surfaceVideoPixelSize(retinaSize, scale: 2, maxWidth: 2560) == CGSize(width: 2560, height: 1664))
        precondition(surfaceVideoPixelSize(retinaSize, scale: 2, maxWidth: 3840) == CGSize(width: 2940, height: 1912))
        precondition(surfaceVideoPixelSize(retinaSize, scale: 1, maxWidth: 2560) == retinaSize)
        precondition(surfaceVideoPixelSize(CGSize(width: 1441, height: 901), scale: 2, maxWidth: 1601) == CGSize(width: 1600, height: 1000))
        // Real VideoToolbox length-prefixed NALs, including malformed boundaries.
        for lengthSize in [1, 2, 4] {
            let bytes = [UInt8](repeating: 0, count: lengthSize - 1) + [2, 0x65, 0x88] +
                [UInt8](repeating: 0, count: lengthSize - 1) + [1, 0x41]
            var annexB = Data()
            precondition(bytes.withUnsafeBytes { surfaceAppendAnnexB($0, lengthSize: lengthSize, to: &annexB) })
            precondition(annexB == Data([0, 0, 0, 1, 0x65, 0x88, 0, 0, 0, 1, 0x41]))
        }
        for bytes: [UInt8] in [[], [0, 0], [0, 0, 0, 0], [0, 0, 0, 2, 0x65], [255, 255, 255, 255]] {
            var annexB = Data()
            precondition(!bytes.withUnsafeBytes { surfaceAppendAnnexB($0, lengthSize: 4, to: &annexB) })
        }
        for fps in [0, -1, 121, Int.max] {
            do { try validateSurfaceVideoBudget(fps: fps, bitrate: 4000); preconditionFailure("Accepted invalid FPS") }
            catch { }
        }
        for bitrate in [0, 255, 50_001, Int.max] {
            do { try validateSurfaceVideoBudget(fps: 120, bitrate: bitrate); preconditionFailure("Accepted invalid bitrate") }
            catch { }
        }
        var pixel: CVPixelBuffer?
        precondition(CVPixelBufferCreate(nil, 1470, 956, kCVPixelFormatType_32BGRA, nil, &pixel) == kCVReturnSuccess)
        let buffer = pixel!
        func metadata(_ rect: CGRect, scale: Double, contentScale: Double = 1) -> [SCStreamFrameInfo: Any] {
            [.contentRect: rect.dictionaryRepresentation, .scaleFactor: NSNumber(value: scale),
             .contentScale: NSNumber(value: contentScale)]
        }
        let full = CGRect(x: 0, y: 0, width: 1470, height: 956)
        precondition(!surfaceCanEncodeDirectly(buffer, crop: full, width: 1470, height: 956))
        var nv12: CVPixelBuffer?
        precondition(CVPixelBufferCreate(nil, 1470, 956, kCVPixelFormatType_420YpCbCr8BiPlanarVideoRange, nil, &nv12) == kCVReturnSuccess)
        precondition(surfaceCanEncodeDirectly(nv12!, crop: full, width: 1470, height: 956))
        precondition(surfaceCanEncodeDirectly(nv12!, crop: full.insetBy(dx: 0.7, dy: 0), width: 1470, height: 956))
        precondition(!surfaceCanEncodeDirectly(nv12!, crop: full, width: 1280, height: 832))
        precondition(!surfaceCanEncodeDirectly(nv12!, crop: CGRect(x: 0, y: 0, width: 735, height: 478), width: 1470, height: 956))
        precondition(!surfaceCanEncodeDirectly(nv12!, crop: full.offsetBy(dx: 2, dy: 0), width: 1470, height: 956))
        // Actual Retina metadata: contentScale is already included in contentRect.
        let retina = metadata(CGRect(x: 0, y: 0, width: 735, height: 478), scale: 2, contentScale: 0.5)
        precondition(surfaceFrameCrop(buffer, metadata: retina) == full)
        precondition(surfaceFrameCrop(buffer, metadata: metadata(full, scale: 1)) == full)
        precondition(surfaceFrameCrop(buffer, metadata: metadata(
            CGRect(x: 10, y: 20, width: 300, height: 200), scale: 2)) == CGRect(x: 20, y: 516, width: 600, height: 400))
        precondition(surfaceFrameCrop(buffer, metadata: metadata(
            CGRect(x: -10, y: -20, width: 800, height: 600), scale: 2)) == full)
        for scale in [0.0, -1.0, Double.nan, Double.infinity] {
            precondition(surfaceFrameCrop(buffer, metadata: metadata(full, scale: scale)) == nil)
        }
        precondition(surfaceFrameCrop(buffer, metadata: [:]) == nil)
        precondition(surfaceFrameCrop(buffer, metadata: metadata(.zero, scale: 2)) == nil)
        precondition(surfaceFrameCrop(buffer, metadata: metadata(
            CGRect(x: 2000, y: 0, width: 20, height: 20), scale: 2)) == nil)

        // Render four distinct screen quadrants through the production crop.
        CVPixelBufferLockBaseAddress(buffer, [])
        let bytes = CVPixelBufferGetBaseAddress(buffer)!.assumingMemoryBound(to: UInt8.self)
        let stride = CVPixelBufferGetBytesPerRow(buffer)
        let colors: [[UInt8]] = [[0, 0, 255, 255], [0, 255, 0, 255], [255, 0, 0, 255], [0, 255, 255, 255]]
        for y in 0..<956 {
            for x in 0..<1470 {
                let color = colors[(y >= 478 ? 2 : 0) + (x >= 735 ? 1 : 0)]
                for c in 0..<4 { bytes[y * stride + x * 4 + c] = color[c] }
            }
        }
        CVPixelBufferUnlockBaseAddress(buffer, [])
        let image = CIImage(cvPixelBuffer: buffer).cropped(to: surfaceFrameCrop(buffer, metadata: retina)!)
        let context = CIContext()
        for (index, point) in [CGPoint(x: 100, y: 856), CGPoint(x: 1370, y: 856),
                               CGPoint(x: 100, y: 100), CGPoint(x: 1370, y: 100)].enumerated() {
            var rgba = [UInt8](repeating: 0, count: 4)
            context.render(image, toBitmap: &rgba, rowBytes: 4,
                           bounds: CGRect(origin: point, size: CGSize(width: 1, height: 1)),
                           format: .RGBA8, colorSpace: CGColorSpaceCreateDeviceRGB())
            let expected = colors[index]
            precondition(abs(Int(rgba[0]) - Int(expected[2])) < 5 &&
                         abs(Int(rgba[1]) - Int(expected[1])) < 5 &&
                         abs(Int(rgba[2]) - Int(expected[0])) < 5, "Missing screen quadrant \(index): \(rgba)")
        }
        print("PASS: Retina pixel negotiation, direct NV12 eligibility, Annex-B boundaries, crop and all four rendered quadrants")
    }
}
