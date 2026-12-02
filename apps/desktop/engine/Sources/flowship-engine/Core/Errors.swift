import Foundation

/// An error that maps directly onto the protocol's error object:
/// {"code": "<snake_case>", "message": "<human text>", "data": {...}?}.
struct EngineError: Error, Sendable, CustomStringConvertible {
    let code: String
    let message: String
    var data: JSON?

    init(_ code: String, _ message: String, data: JSON? = nil) {
        self.code = code
        self.message = message
        self.data = data
    }

    var description: String { "\(code): \(message)" }

    static func invalidParams(_ message: String) -> EngineError { .init("invalid_params", message) }
    static func internalError(_ message: String) -> EngineError { .init("internal_error", message) }
    static func timeout(_ message: String = "The request took too long and was abandoned.") -> EngineError {
        .init("timeout", message)
    }
}

/// Runs `operation` and returns its result, or throws `onTimeout` after
/// `milliseconds`, whichever comes first. Unlike a task group, this returns on
/// time even if the operation ignores cancellation; the operation is cancelled
/// and left to wind down in the background.
func withDeadline<T: Sendable>(
    milliseconds: Int,
    onTimeout: EngineError = .timeout(),
    _ operation: @escaping @Sendable () async throws -> T
) async throws -> T {
    let gate = OnceGate<T>()
    return try await withCheckedThrowingContinuation { (continuation: CheckedContinuation<T, Error>) in
        gate.install(continuation)
        let work = Task {
            do {
                gate.finish(.success(try await operation()))
            } catch {
                gate.finish(.failure(error))
            }
        }
        Task {
            try? await Task.sleep(for: .milliseconds(max(1, milliseconds)))
            if gate.finish(.failure(onTimeout)) { work.cancel() }
        }
    }
}

/// Resumes a continuation exactly once, from whichever side finishes first.
private final class OnceGate<T: Sendable>: @unchecked Sendable {
    private let lock = NSLock()
    private var continuation: CheckedContinuation<T, Error>?
    private var pending: Result<T, Error>?
    private var done = false

    func install(_ c: CheckedContinuation<T, Error>) {
        lock.lock()
        if let pending {
            lock.unlock()
            c.resume(with: pending)
            return
        }
        continuation = c
        lock.unlock()
    }

    /// Returns true if this call delivered the result.
    @discardableResult
    func finish(_ result: Result<T, Error>) -> Bool {
        lock.lock()
        if done {
            lock.unlock()
            return false
        }
        done = true
        if let c = continuation {
            continuation = nil
            lock.unlock()
            c.resume(with: result)
        } else {
            pending = result
            lock.unlock()
        }
        return true
    }
}
