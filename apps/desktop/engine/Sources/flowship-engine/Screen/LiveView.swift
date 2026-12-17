import CoreGraphics
import CoreMedia
import Foundation
import ImageIO
import ScreenCaptureKit
import UniformTypeIdentifiers
import VideoToolbox

/// Flow's live view (Agent speed): while a screen task runs, one window is
/// captured continuously at a low rate with an SCStream, already scaled to
/// the picture the model sees (long edge 1024 or less). Only the newest frame
/// is kept, in memory, never on disk; a look at it costs no capture. The
/// window alone is captured (`desktopIndependentWindow`), so Flow's overlay
/// and cursor are never in it. Needs Screen Recording; Rust asks nothing
/// without it and falls back to text.
///
/// `screen.liveStart` points the stream at a window (or keeps it), `screen.liveFrame`
/// returns the newest frame as JPEG with a 64-bit difference hash, and
/// `screen.liveStop` ends the stream and drops the frame.
final class LiveView: NSObject, SCStreamOutput, SCStreamDelegate, @unchecked Sendable {
    static let shared = LiveView()

    private let lock = NSLock()
    private let queue = DispatchQueue(label: "flowship.liveview")
    private var stream: SCStream?
    /// The window the stream shows and the picture size it delivers.
    private var target: (windowID: CGWindowID, width: Int, height: Int)?
    private var latest: CGImage?
    private var latestAt: Date?
    private var latestFrame: CGRect = .zero

    func start(_ p: Params) async throws -> JSON {
        guard CGPreflightScreenCaptureAccess() else {
            throw EngineError("screen_permission", "FlowShip needs the Screen Recording permission to keep a live view.")
        }
        let pid = try p.int("pid", default: 0)
        let frame = try ScreenLook.rect(p, "frame") ?? .zero
        let width = max(16, min(4096, try p.int("width", default: 1024)))
        let height = max(16, min(4096, try p.int("height", default: 640)))
        let fps = max(0.5, min(8.0, try p.double("fps", default: 3)))

        let content = try await SCShareableContent.excludingDesktopWindows(false, onScreenWindowsOnly: true)
        let displays = ScreenLook.activeDisplayBounds()
        let candidates = content.windows.filter {
            $0.owningApplication?.processID == pid_t(pid) && $0.windowLayer == 0 && $0.isOnScreen && ScreenLook.capturable($0.frame, on: displays)
        }
        guard let window = candidates.min(by: { ScreenLook.distance($0.frame, frame) < ScreenLook.distance($1.frame, frame) }) else {
            throw EngineError("window_not_found", "That window is not on screen.")
        }
        let same: Bool = lock.withLock {
            latestFrame = window.frame
            return stream != nil && target?.windowID == window.windowID && target?.width == width && target?.height == height
        }
        if same {
            return ["running": .bool(true), "changed": .bool(false)]
        }
        let filter = SCContentFilter(desktopIndependentWindow: window)
        let config = SCStreamConfiguration()
        config.width = width
        config.height = height
        config.minimumFrameInterval = CMTime(value: 1000, timescale: CMTimeScale(fps * 1000))
        config.showsCursor = false
        config.ignoreShadowsSingleWindow = true
        config.queueDepth = 3
        config.pixelFormat = kCVPixelFormatType_32BGRA

        let existing: SCStream? = lock.withLock {
            // A new window: the old frame is not of it.
            latest = nil
            latestAt = nil
            target = (window.windowID, width, height)
            return stream
        }
        if let existing {
            try await existing.updateContentFilter(filter)
            try await existing.updateConfiguration(config)
        } else {
            let made = SCStream(filter: filter, configuration: config, delegate: self)
            try made.addStreamOutput(self, type: .screen, sampleHandlerQueue: queue)
            try await made.startCapture()
            lock.withLock { stream = made }
        }
        return ["running": .bool(true), "changed": .bool(true)]
    }

    /// The newest frame: waits up to `waitMs` for one at most `maxAgeMs` old
    /// (a frame from after Flow's last action), else returns the newest there is.
    func frame(_ p: Params) async throws -> JSON {
        let wait = max(0, min(2000, try p.int("waitMs", default: 400)))
        let maxAge = max(0, try p.int("maxAgeMs", default: 60_000))
        let quality = max(0.3, min(0.95, try p.double("quality", default: 0.6)))
        let began = Date()
        var image: CGImage?
        var at: Date?
        while true {
            (image, at) = lock.withLock { (latest, latestAt) }
            let fresh = at.map { Date().timeIntervalSince($0) * 1000 <= Double(maxAge) } ?? false
            if (image != nil && fresh) || Date().timeIntervalSince(began) * 1000 >= Double(wait) { break }
            try await Task.sleep(nanoseconds: 20_000_000)
        }
        guard let image, let at else {
            throw EngineError("no_frame", "The live view has no picture yet.")
        }
        let data = NSMutableData()
        guard let destination = CGImageDestinationCreateWithData(data, UTType.jpeg.identifier as CFString, 1, nil) else {
            throw EngineError("look_failed", "Could not encode the live view.")
        }
        CGImageDestinationAddImage(destination, image, [kCGImageDestinationLossyCompressionQuality: quality] as CFDictionary)
        guard CGImageDestinationFinalize(destination) else { throw EngineError("look_failed", "Could not encode the live view.") }
        let frame = lock.withLock { latestFrame }
        return [
            "mime_type": .string("image/jpeg"),
            "width": .int(image.width),
            "height": .int(image.height),
            "data": .string((data as Data).base64EncodedString()),
            "ageMs": .int(Int(Date().timeIntervalSince(at) * 1000)),
            "hash": .string(String(Self.differenceHash(image), radix: 16)),
            "frame": .array([.rounded(frame.minX, places: 1), .rounded(frame.minY, places: 1), .rounded(frame.width, places: 1), .rounded(frame.height, places: 1)]),
        ]
    }

    /// A live view stream is running now (`engine.status`).
    func running() -> Bool { lock.withLock { stream != nil } }

    func stop() async -> JSON {
        let running: SCStream? = lock.withLock {
            let s = stream
            stream = nil
            target = nil
            latest = nil
            latestAt = nil
            return s
        }
        if let running {
            try? await running.stopCapture()
        }
        return ["running": .bool(false)]
    }

    // MARK: SCStreamOutput

    func stream(_ stream: SCStream, didOutputSampleBuffer sampleBuffer: CMSampleBuffer, of type: SCStreamOutputType) {
        guard type == .screen, sampleBuffer.isValid else { return }
        // Only complete frames carry a picture; idle ones say nothing changed.
        if let attachments = CMSampleBufferGetSampleAttachmentsArray(sampleBuffer, createIfNecessary: false) as? [[SCStreamFrameInfo: Any]],
           let raw = attachments.first?[.status] as? Int,
           let status = SCFrameStatus(rawValue: raw),
           status != .complete
        {
            // Nothing changed on screen: the frame kept is still what the window shows.
            if status == .idle {
                lock.withLock {
                    if latest != nil { latestAt = Date() }
                }
            }
            return
        }
        guard let pixels = sampleBuffer.imageBuffer else { return }
        var made: CGImage?
        VTCreateCGImageFromCVPixelBuffer(pixels, options: nil, imageOut: &made)
        // A copy of our own, so the stream's buffer goes back to its pool at once.
        guard let made, let copy = Self.copy(made) else { return }
        lock.withLock {
            latest = copy
            latestAt = Date()
        }
    }

    // MARK: SCStreamDelegate

    func stream(_ stream: SCStream, didStopWithError error: Error) {
        lock.withLock {
            if self.stream === stream {
                self.stream = nil
                target = nil
                latest = nil
                latestAt = nil
            }
        }
    }

    // MARK: Pictures

    static func copy(_ image: CGImage) -> CGImage? {
        guard let context = CGContext(data: nil, width: image.width, height: image.height, bitsPerComponent: 8, bytesPerRow: 0, space: CGColorSpace(name: CGColorSpace.sRGB)!, bitmapInfo: CGImageAlphaInfo.noneSkipLast.rawValue) else {
            return nil
        }
        context.draw(image, in: CGRect(x: 0, y: 0, width: image.width, height: image.height))
        return context.makeImage()
    }

    /// A 64-bit difference hash: the picture as 9x8 grey, each bit says
    /// whether a pixel is brighter than the one to its right. Two frames
    /// that look alike differ in few bits; Rust decides what counts as a change.
    static func differenceHash(_ image: CGImage) -> UInt64 {
        let (w, h) = (9, 8)
        var grey = [UInt8](repeating: 0, count: w * h)
        let drawn: Bool = grey.withUnsafeMutableBytes { buffer in
            guard let context = CGContext(data: buffer.baseAddress, width: w, height: h, bitsPerComponent: 8, bytesPerRow: w, space: CGColorSpaceCreateDeviceGray(), bitmapInfo: CGImageAlphaInfo.none.rawValue) else {
                return false
            }
            context.interpolationQuality = .medium
            context.draw(image, in: CGRect(x: 0, y: 0, width: w, height: h))
            return true
        }
        guard drawn else { return 0 }
        var hash: UInt64 = 0
        for y in 0..<h {
            for x in 0..<(w - 1) {
                hash <<= 1
                if grey[y * w + x] > grey[y * w + x + 1] { hash |= 1 }
            }
        }
        return hash
    }
}
