import Foundation

/// Streams 16 kHz mono 16-bit PCM to a WAV file. The header is written with
/// zero sizes first and patched in `finish()`, so a crash leaves a file that
/// is still readable up to the last flush. Not thread-safe: one owner.
final class WAVWriter {
    let url: URL
    private var fd: Int32
    private var pending: [UInt8] = []
    private(set) var frames = 0
    /// About 200 ms of audio: FlowShip's live words read the recording as it
    /// grows (L45), so new audio is on disk within about a fifth of a second.
    /// Only the size of each write changes; the file's bytes are the same.
    static let flushBytes = 6_400

    init(url: URL) throws {
        self.url = url
        try FileManager.default.createDirectory(
            at: url.deletingLastPathComponent(), withIntermediateDirectories: true,
            attributes: [.posixPermissions: 0o700])
        fd = open(url.path, O_WRONLY | O_CREAT | O_TRUNC, 0o600)
        guard fd >= 0 else {
            throw EngineError("audio_file_error", "Could not create \(url.path): \(String(cString: strerror(errno))).")
        }
        pending.reserveCapacity(WAVWriter.flushBytes + 4096)
        pending.append(contentsOf: WAVWriter.header(dataBytes: 0))
        flush()
    }

    deinit {
        if fd >= 0 { close(fd) }
    }

    /// Appends samples in [-1, 1]. Values outside are clamped.
    func append(_ samples: [Float]) {
        guard fd >= 0, !samples.isEmpty else { return }
        for s in samples {
            let v = Int16(clamping: Int((max(-1, min(1, s)) * 32767).rounded()))
            pending.append(UInt8(truncatingIfNeeded: v))
            pending.append(UInt8(truncatingIfNeeded: v >> 8))
        }
        frames += samples.count
        if pending.count >= WAVWriter.flushBytes { flush() }
    }

    /// Flushes, writes the final sizes into the header, and closes the file.
    func finish() {
        guard fd >= 0 else { return }
        flush()
        let dataBytes = UInt32(clamping: frames * 2)
        var riff = (36 + dataBytes).littleEndian
        var data = dataBytes.littleEndian
        _ = withUnsafeBytes(of: &riff) { pwrite(fd, $0.baseAddress, 4, 4) }
        _ = withUnsafeBytes(of: &data) { pwrite(fd, $0.baseAddress, 4, 40) }
        close(fd)
        fd = -1
    }

    private func flush() {
        guard fd >= 0, !pending.isEmpty else { return }
        pending.withUnsafeBytes { raw in
            var p = raw.baseAddress!
            var remaining = raw.count
            while remaining > 0 {
                let n = Darwin.write(fd, p, remaining)
                if n < 0 {
                    if errno == EINTR { continue }
                    Log.info("WAV write failed: \(String(cString: strerror(errno)))")
                    return
                }
                remaining -= n
                p = p.advanced(by: n)
            }
        }
        pending.removeAll(keepingCapacity: true)
    }

    static func header(dataBytes: UInt32, sampleRate: UInt32 = 16_000) -> [UInt8] {
        var h: [UInt8] = []
        func u32(_ v: UInt32) { withUnsafeBytes(of: v.littleEndian) { h.append(contentsOf: $0) } }
        func u16(_ v: UInt16) { withUnsafeBytes(of: v.littleEndian) { h.append(contentsOf: $0) } }
        h.append(contentsOf: Array("RIFF".utf8)); u32(36 + dataBytes)
        h.append(contentsOf: Array("WAVE".utf8))
        h.append(contentsOf: Array("fmt ".utf8)); u32(16)
        u16(1)                    // PCM
        u16(1)                    // mono
        u32(sampleRate)
        u32(sampleRate * 2)       // byte rate
        u16(2)                    // block align
        u16(16)                   // bits per sample
        h.append(contentsOf: Array("data".utf8)); u32(dataBytes)
        return h
    }

    /// Writes a complete WAV file in one go (used for rendering sounds).
    static func write(_ samples: [Float], sampleRate: UInt32, to url: URL) throws {
        var bytes = header(dataBytes: UInt32(samples.count * 2), sampleRate: sampleRate)
        bytes.reserveCapacity(bytes.count + samples.count * 2)
        for s in samples {
            let v = Int16(clamping: Int((max(-1, min(1, s)) * 32767).rounded()))
            bytes.append(UInt8(truncatingIfNeeded: v))
            bytes.append(UInt8(truncatingIfNeeded: v >> 8))
        }
        try Data(bytes).write(to: url)
    }
}
