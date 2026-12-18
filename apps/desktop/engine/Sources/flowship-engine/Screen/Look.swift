import CoreGraphics
import CoreText
import Foundation
import ImageIO
import ScreenCaptureKit
import UniformTypeIdentifiers
import Vision

/// Flow's look (D72): one window captured with ScreenCaptureKit (only that
/// window, so Flow's own overlay is never in it) and read with Vision text
/// recognition at the fast level. Needs Screen Recording for FlowShip.
///
/// Frames are screen points with the origin at the top left of the main
/// display, the same space as the accessibility frames Rust sends.
enum ScreenLook {
    static func permission() -> JSON {
        ["granted": .bool(CGPreflightScreenCaptureAccess())]
    }

    /// Shows the system prompt the first time; afterwards it only reports.
    static func requestPermission() -> JSON {
        ["granted": .bool(CGRequestScreenCaptureAccess())]
    }

    static func look(_ p: Params) async throws -> JSON {
        guard CGPreflightScreenCaptureAccess() else {
            throw EngineError("screen_permission", "FlowShip needs the Screen Recording permission to look at the screen.")
        }
        let pid = try p.int("pid", default: 0)
        let frame = try rect(p, "frame") ?? .zero
        let region = try rect(p, "region")
        let ocr = try p.bool("ocr", default: true)
        let maxEdge = max(64, try p.int("maxEdge", default: 1568))
        // For Flow's locate: the text read carefully (small numbers on a graph's axes), and the
        // picture as raw grey pixels Rust measures (staff lines, axes, keys).
        let accurate = try p.optionalString("ocrLevel") == "accurate"
        let gray = try p.bool("gray", default: false)
        let grayMaxEdge = max(64, min(2400, try p.int("grayMaxEdge", default: 1600)))
        // For Flow's zoom: a grid labelled in the window picture's pixels, so a point can be read off.
        let grid = try gridParams(p)
        let started = Date()

        let content = try await SCShareableContent.excludingDesktopWindows(false, onScreenWindowsOnly: true)
        let displays = activeDisplayBounds()
        let candidates = content.windows.filter {
            $0.owningApplication?.processID == pid_t(pid) && $0.windowLayer == 0 && $0.isOnScreen && capturable($0.frame, on: displays)
        }
        guard let window = candidates.min(by: { distance($0.frame, frame) < distance($1.frame, frame) }) else {
            throw EngineError("window_not_found", "That window is not on screen.")
        }
        let filter = SCContentFilter(desktopIndependentWindow: window)
        let scale = CGFloat(filter.pointPixelScale)
        let config = SCStreamConfiguration()
        config.width = max(1, Int(window.frame.width * scale))
        config.height = max(1, Int(window.frame.height * scale))
        config.showsCursor = false
        config.ignoreShadowsSingleWindow = true
        let full = try await SCScreenshotManager.captureImage(contentFilter: filter, configuration: config)

        // The part to keep, in screen points, and the same part in image pixels.
        var area = window.frame
        var image = full
        if let region, region.width > 0, region.height > 0 {
            let keep = region.intersection(window.frame)
            if !keep.isNull, keep.width > 0, keep.height > 0 {
                let pixels = CGRect(x: (keep.minX - window.frame.minX) * scale, y: (keep.minY - window.frame.minY) * scale, width: keep.width * scale, height: keep.height * scale).integral
                if let cropped = full.cropping(to: pixels) {
                    image = cropped
                    area = keep
                }
            }
        }

        var out: [String: JSON] = [
            "frame": .array([.rounded(area.minX, places: 1), .rounded(area.minY, places: 1), .rounded(area.width, places: 1), .rounded(area.height, places: 1)]),
        ]
        if ocr {
            out["ocr"] = .array(try recognize(image, in: area, accurate: accurate))
        }
        if gray {
            out["gray"] = try grey(image, maxEdge: grayMaxEdge)
        }
        var shown = image
        if let grid, let drawn = drawGrid(on: image, area: area, grid: grid) {
            shown = drawn
        }
        let (data, width, height) = try encode(shown, maxEdge: maxEdge)
        out["image"] = [
            "mime_type": .string("image/jpeg"),
            "width": .int(width),
            "height": .int(height),
            "data": .string(data.base64EncodedString()),
        ]
        out["latencyMs"] = .int(Int(Date().timeIntervalSince(started) * 1000))
        return .object(out)
    }

    /// A window ScreenCaptureKit can capture on its own: a real, finite size,
    /// and some of it on an active display. A window mid-animation, minimized,
    /// or off every display stops the helper inside ScreenCaptureKit (an
    /// assertion in SkyLight's display lookup), so it is never asked for (D91).
    static func capturable(_ frame: CGRect, on displays: [CGRect]) -> Bool {
        let parts = [frame.minX, frame.minY, frame.width, frame.height]
        guard parts.allSatisfy(\.isFinite), frame.width >= 2, frame.height >= 2, frame.width < 100_000, frame.height < 100_000 else {
            return false
        }
        return displays.contains { display in
            let overlap = display.intersection(frame)
            return !overlap.isNull && overlap.width >= 1 && overlap.height >= 1
        }
    }

    /// The active displays' bounds, in the same top-left space as window frames.
    static func activeDisplayBounds() -> [CGRect] {
        var count: UInt32 = 0
        guard CGGetActiveDisplayList(0, nil, &count) == .success, count > 0 else { return [] }
        var ids = [CGDirectDisplayID](repeating: 0, count: Int(count))
        guard CGGetActiveDisplayList(count, &ids, &count) == .success else { return [] }
        return ids.prefix(Int(count)).map { CGDisplayBounds($0) }
    }

    /// Text with boxes in screen points. Vision's boxes are normalized with a
    /// bottom-left origin and approximate.
    static func recognize(_ image: CGImage, in area: CGRect, accurate: Bool = false) throws -> [JSON] {
        let request = VNRecognizeTextRequest()
        request.recognitionLevel = accurate ? .accurate : .fast
        request.usesLanguageCorrection = false
        if accurate {
            // Axis numbers are small: read text down to a few pixels tall.
            request.minimumTextHeight = 0.005
        }
        try VNImageRequestHandler(cgImage: image, options: [:]).perform([request])
        return (request.results ?? []).compactMap { observation -> JSON? in
            guard let best = observation.topCandidates(1).first else { return nil }
            let box = observation.boundingBox
            let x = area.minX + box.minX * area.width
            let y = area.minY + (1 - box.maxY) * area.height
            return [
                "text": .string(best.string),
                "frame": .array([.rounded(x, places: 1), .rounded(y, places: 1), .rounded(box.width * area.width, places: 1), .rounded(box.height * area.height, places: 1)]),
                "confidence": .rounded(Double(best.confidence), places: 2),
            ]
        }
    }

    /// A grid for zoom: lines every `step` pixels of the window picture, where picture pixel v is
    /// screen point `origin + v / scale` (the window picture's own mapping, from Rust).
    struct Grid {
        var step: Double
        var scale: Double
        var origin: CGPoint
    }

    static func gridParams(_ p: Params) throws -> Grid? {
        guard let value = p.values["grid"], case .object(let g) = value else { return nil }
        guard let step = g["step"]?.doubleValue, let scale = g["scale"]?.doubleValue, step > 0, scale > 0,
              case .array(let o)? = g["origin"], o.count == 2, let ox = o[0].doubleValue, let oy = o[1].doubleValue
        else {
            throw EngineError.invalidParams("grid needs step, scale and origin [x, y].")
        }
        return Grid(step: step, scale: scale, origin: CGPoint(x: ox, y: oy))
    }

    /// The capture with the grid drawn over it: thin lines, each labelled with its picture pixel.
    static func drawGrid(on image: CGImage, area: CGRect, grid: Grid) -> CGImage? {
        let (w, h) = (image.width, image.height)
        guard let context = CGContext(data: nil, width: w, height: h, bitsPerComponent: 8, bytesPerRow: 0, space: CGColorSpace(name: CGColorSpace.sRGB)!, bitmapInfo: CGImageAlphaInfo.noneSkipLast.rawValue) else {
            return nil
        }
        context.draw(image, in: CGRect(x: 0, y: 0, width: w, height: h))
        let perPoint = Double(w) / Double(area.width)
        // Picture pixel v to image pixel, on each axis (image y runs down; the context's runs up).
        let toX = { (v: Double) in (grid.origin.x + v / grid.scale - area.minX) * perPoint }
        let toY = { (v: Double) in (grid.origin.y + v / grid.scale - area.minY) * perPoint }
        let first = { (minPoint: Double, origin: Double) in ((minPoint - origin) * grid.scale / grid.step).rounded(.down) * grid.step }
        let fontSize = max(10, min(28, 11 * perPoint))
        let font = CTFontCreateWithName("Menlo" as CFString, fontSize, nil)
        let line = CGColor(red: 1, green: 0, blue: 0.55, alpha: 0.55)
        let label = CGColor(red: 0.75, green: 0, blue: 0.4, alpha: 1)
        let back = CGColor(red: 1, green: 1, blue: 1, alpha: 0.8)
        context.setLineWidth(max(1, perPoint * 0.5))
        func text(_ s: String, x: Double, y: Double) {
            let attributed = CFAttributedStringCreate(nil, s as CFString, [kCTFontAttributeName: font, kCTForegroundColorAttributeName: label] as CFDictionary)!
            let ctLine = CTLineCreateWithAttributedString(attributed)
            let bounds = CTLineGetImageBounds(ctLine, context)
            let px = min(max(1, x), Double(w) - Double(bounds.width) - 2)
            let py = min(max(2, Double(h) - y - Double(bounds.height) - 2), Double(h) - Double(bounds.height) - 2)
            context.setFillColor(back)
            context.fill(CGRect(x: px - 1, y: py - 2, width: Double(bounds.width) + 3, height: Double(bounds.height) + 4))
            context.textPosition = CGPoint(x: px, y: py)
            CTLineDraw(ctLine, context)
        }
        var v = first(Double(area.minX), grid.origin.x)
        while toX(v) <= Double(w) {
            let x = toX(v)
            if x >= 0 {
                context.setStrokeColor(line)
                context.stroke(CGRect(x: x, y: 0, width: 0, height: Double(h)))
                text(String(Int(v.rounded())), x: x + 2, y: 2)
            }
            v += grid.step
        }
        v = first(Double(area.minY), grid.origin.y)
        while toY(v) <= Double(h) {
            let y = toY(v)
            if y >= 0 {
                context.setStrokeColor(line)
                context.stroke(CGRect(x: 0, y: Double(h) - y, width: Double(w), height: 0))
                text(String(Int(v.rounded())), x: 2, y: y + 2)
            }
            v += grid.step
        }
        return context.makeImage()
    }

    /// The capture as 8-bit grey, one byte a pixel, rows top to bottom, at most `maxEdge` on the long side.
    static func grey(_ image: CGImage, maxEdge: Int) throws -> JSON {
        let longest = max(image.width, image.height)
        let ratio = longest > maxEdge ? Double(maxEdge) / Double(longest) : 1
        let w = max(1, Int(Double(image.width) * ratio))
        let h = max(1, Int(Double(image.height) * ratio))
        var pixels = [UInt8](repeating: 255, count: w * h)
        let drawn: Bool = pixels.withUnsafeMutableBytes { buffer in
            guard let context = CGContext(data: buffer.baseAddress, width: w, height: h, bitsPerComponent: 8, bytesPerRow: w, space: CGColorSpaceCreateDeviceGray(), bitmapInfo: CGImageAlphaInfo.none.rawValue) else {
                return false
            }
            context.interpolationQuality = .high
            context.draw(image, in: CGRect(x: 0, y: 0, width: w, height: h))
            return true
        }
        guard drawn else { throw EngineError("look_failed", "Could not read the capture's pixels.") }
        return ["width": .int(w), "height": .int(h), "data": .string(Data(pixels).base64EncodedString())]
    }

    /// JPEG at most `maxEdge` pixels on the long side.
    static func encode(_ image: CGImage, maxEdge: Int) throws -> (Data, Int, Int) {
        var source = image
        let longest = max(image.width, image.height)
        if longest > maxEdge {
            let ratio = Double(maxEdge) / Double(longest)
            let w = max(1, Int(Double(image.width) * ratio))
            let h = max(1, Int(Double(image.height) * ratio))
            guard let context = CGContext(data: nil, width: w, height: h, bitsPerComponent: 8, bytesPerRow: 0, space: CGColorSpace(name: CGColorSpace.sRGB)!, bitmapInfo: CGImageAlphaInfo.noneSkipLast.rawValue) else {
                throw EngineError("look_failed", "Could not scale the capture.")
            }
            context.interpolationQuality = .high
            context.draw(image, in: CGRect(x: 0, y: 0, width: w, height: h))
            guard let scaled = context.makeImage() else { throw EngineError("look_failed", "Could not scale the capture.") }
            source = scaled
        }
        let data = NSMutableData()
        guard let destination = CGImageDestinationCreateWithData(data, UTType.jpeg.identifier as CFString, 1, nil) else {
            throw EngineError("look_failed", "Could not encode the capture.")
        }
        CGImageDestinationAddImage(destination, source, [kCGImageDestinationLossyCompressionQuality: 0.8] as CFDictionary)
        guard CGImageDestinationFinalize(destination) else { throw EngineError("look_failed", "Could not encode the capture.") }
        return (data as Data, source.width, source.height)
    }

    /// `[x, y, width, height]` in points, or nil when absent.
    static func rect(_ p: Params, _ key: String) throws -> CGRect? {
        guard let value = p.values[key], value != .null else { return nil }
        guard case .array(let items) = value, items.count == 4 else {
            throw EngineError.invalidParams("\(key) must be [x, y, width, height].")
        }
        let numbers = items.compactMap { $0.doubleValue }
        guard numbers.count == 4 else { throw EngineError.invalidParams("\(key) must hold four numbers.") }
        return CGRect(x: numbers[0], y: numbers[1], width: numbers[2], height: numbers[3])
    }

    static func distance(_ a: CGRect, _ b: CGRect) -> CGFloat {
        abs(a.minX - b.minX) + abs(a.minY - b.minY) + abs(a.width - b.width) + abs(a.height - b.height)
    }
}
