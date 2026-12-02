import AVFoundation

/// Microphone permission. When the engine runs as FlowShip's sidecar, macOS
/// attributes the request to FlowShip.app (the responsible process), so the
/// app's Info.plist must carry NSMicrophoneUsageDescription.
enum Permissions {
    static func microphoneStatus() -> String {
        switch AVCaptureDevice.authorizationStatus(for: .audio) {
        case .authorized: return "granted"
        case .denied: return "denied"
        case .restricted: return "restricted"
        case .notDetermined: return "notDetermined"
        @unknown default: return "denied"
        }
    }

    /// Shows the system prompt if the user has not decided yet; otherwise
    /// returns the current status without prompting.
    static func requestMicrophone() async -> String {
        if AVCaptureDevice.authorizationStatus(for: .audio) == .notDetermined {
            _ = await AVCaptureDevice.requestAccess(for: .audio)
        }
        return microphoneStatus()
    }
}
