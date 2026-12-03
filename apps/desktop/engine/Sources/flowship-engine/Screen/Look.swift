import CoreGraphics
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
            out["ocr"] = .array(try recognize(image, in: area))
        }
        let (data, width, height) = try encode(image, maxEdge: maxEdge)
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
    static func recognize(_ image: CGImage, in area: CGRect) throws -> [JSON] {
        let request = VNRecognizeTextRequest()
        request.recognitionLevel = .fast
        request.usesLanguageCorrection = false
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
