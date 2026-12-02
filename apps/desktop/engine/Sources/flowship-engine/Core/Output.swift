import Foundation
import Synchronization

/// The only writer of stdout. Every line is one JSON object (a response or an
/// event). Writes are serialized with a mutex so lines never interleave, and
/// they are unbuffered so the Rust side sees events immediately.
final class Output: Sendable {
    static let shared = Output()

    /// Set when stdout is gone (the parent closed the pipe). After that the
    /// process has nobody to talk to and exits.
    private let closed = Mutex(false)

    func respond(id: JSON, result: JSON) {
        send(["id": id, "result": result])
    }

    func respond(id: JSON, error: EngineError) {
        var err: [String: JSON] = ["code": .string(error.code), "message": .string(error.message)]
        if let data = error.data { err["data"] = data }
        send(["id": id, "error": .object(err)])
    }

    func event(_ name: String, _ data: JSON) {
        send(["event": .string(name), "data": data])
    }

    private func send(_ value: JSON) {
        let line = value.serialized() + "\n"
        let failed: Bool = closed.withLock { isClosed in
            if isClosed { return false }
            if !FD.writeAll(1, line) {
                isClosed = true
                return true
            }
            return false
        }
        if failed {
            Log.info("stdout closed; exiting")
            exit(0)
        }
    }
}

/// Logs go to stderr so stdout stays a clean protocol stream.
enum Log {
    static let verbose = ProcessInfo.processInfo.environment["FLOWSHIP_ENGINE_LOG"] == "debug"

    static func info(_ message: @autoclosure () -> String) {
        _ = FD.writeAll(2, "flowship-engine: \(message())\n")
    }

    static func debug(_ message: @autoclosure () -> String) {
        guard verbose else { return }
        _ = FD.writeAll(2, "flowship-engine[debug]: \(message())\n")
    }
}

enum FD {
    /// Writes the whole string to a file descriptor, retrying on partial
    /// writes and EINTR. Returns false if the descriptor is closed.
    static func writeAll(_ fd: Int32, _ text: String) -> Bool {
        var bytes = Array(text.utf8)
        return bytes.withUnsafeMutableBytes { raw -> Bool in
            guard var p = raw.baseAddress else { return true }
            var remaining = raw.count
            while remaining > 0 {
                let n = Darwin.write(fd, p, remaining)
                if n < 0 {
                    if errno == EINTR { continue }
                    return false
                }
                remaining -= n
                p = p.advanced(by: n)
            }
            return true
        }
    }
}
