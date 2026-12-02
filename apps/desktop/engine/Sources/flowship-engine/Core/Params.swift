import Foundation

/// Typed access to a request's `params` object. Missing keys and JSON null
/// count as absent; a present value of the wrong type is an `invalid_params`
/// error so mistakes on the Rust side surface immediately.
struct Params: Sendable {
    let values: [String: JSON]

    init(_ values: [String: JSON] = [:]) { self.values = values }

    private func present(_ key: String) -> JSON? {
        guard let v = values[key] else { return nil }
        if case .null = v { return nil }
        return v
    }

    func string(_ key: String) throws -> String {
        guard let s = try optionalString(key) else {
            throw EngineError.invalidParams("Missing string parameter \"\(key)\".")
        }
        return s
    }

    func optionalString(_ key: String) throws -> String? {
        guard let v = present(key) else { return nil }
        guard case .string(let s) = v else {
            throw EngineError.invalidParams("Parameter \"\(key)\" must be a string.")
        }
        return s
    }

    func bool(_ key: String, default fallback: Bool) throws -> Bool {
        guard let v = present(key) else { return fallback }
        guard case .bool(let b) = v else {
            throw EngineError.invalidParams("Parameter \"\(key)\" must be true or false.")
        }
        return b
    }

    func double(_ key: String, default fallback: Double) throws -> Double {
        guard let v = present(key) else { return fallback }
        guard let d = v.doubleValue else {
            throw EngineError.invalidParams("Parameter \"\(key)\" must be a number.")
        }
        return d
    }

    func int(_ key: String, default fallback: Int) throws -> Int {
        guard let v = present(key) else { return fallback }
        guard let d = v.doubleValue, d == d.rounded() else {
            throw EngineError.invalidParams("Parameter \"\(key)\" must be an integer.")
        }
        return Int(d)
    }

    func stringArray(_ key: String) throws -> [String] {
        guard let v = present(key) else { return [] }
        guard case .array(let items) = v else {
            throw EngineError.invalidParams("Parameter \"\(key)\" must be an array of strings.")
        }
        return try items.map {
            guard case .string(let s) = $0 else {
                throw EngineError.invalidParams("Parameter \"\(key)\" must contain only strings.")
            }
            return s
        }
    }

    func object(_ key: String) throws -> [String: JSON]? {
        guard let v = present(key) else { return nil }
        guard case .object(let o) = v else {
            throw EngineError.invalidParams("Parameter \"\(key)\" must be an object.")
        }
        return o
    }

    func array(_ key: String) throws -> [JSON]? {
        guard let v = present(key) else { return nil }
        guard case .array(let a) = v else {
            throw EngineError.invalidParams("Parameter \"\(key)\" must be an array.")
        }
        return a
    }
}
