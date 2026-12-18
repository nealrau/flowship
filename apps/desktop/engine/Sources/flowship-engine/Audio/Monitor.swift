import CoreAudio
import Foundation

/// Watches every audio device for what a listener hears as a glitch, for
/// `flowship --audio-check` (`audio.monitor`): a sample rate change, a stream
/// or format reconfiguration, a buffer size change, a processor overload, a
/// data source switch, and which devices start and stop running. It only
/// listens to CoreAudio properties; it changes nothing on any device.
final class AudioMonitor: @unchecked Sendable {
    static let shared = AudioMonitor()

    struct Event: Sendable {
        let ms: Int
        let device: String
        let transport: String
        let what: String
        let value: String
        let input: Bool
    }

    private let lock = NSLock()
    private var events: [Event] = []
    private var listeners: [(AudioObjectID, AudioObjectPropertyAddress, AudioObjectPropertyListenerBlock)] = []
    private var began = ContinuousClock.now
    private let queue = DispatchQueue(label: "flowship.audio-monitor")

    private static let watched: [(AudioObjectPropertySelector, String)] = [
        (kAudioDevicePropertyNominalSampleRate, "sampleRate"),
        (kAudioDevicePropertyDeviceIsRunningSomewhere, "runningSomewhere"),
        (kAudioDeviceProcessorOverload, "overload"),
        (kAudioDevicePropertyStreamConfiguration, "streamConfig"),
        (kAudioDevicePropertyStreams, "streams"),
        (kAudioDevicePropertyDataSource, "dataSource"),
        (kAudioDevicePropertyBufferFrameSize, "bufferFrames"),
    ]

    func start() -> JSON {
        _ = stop()
        lock.lock()
        events = []
        began = .now
        lock.unlock()
        var count = 0
        for id in AudioDevices.allDeviceIDs() {
            for (selector, label) in Self.watched {
                for scope in [kAudioObjectPropertyScopeGlobal, kAudioObjectPropertyScopeInput, kAudioObjectPropertyScopeOutput] {
                    var address = AudioObjectPropertyAddress(mSelector: selector, mScope: scope, mElement: kAudioObjectPropertyElementMain)
                    guard AudioObjectHasProperty(id, &address) else { continue }
                    let block: AudioObjectPropertyListenerBlock = { [weak self] _, _ in self?.record(id, label, selector, scope) }
                    if AudioObjectAddPropertyListenerBlock(id, &address, queue, block) == noErr {
                        lock.lock()
                        listeners.append((id, address, block))
                        lock.unlock()
                        count += 1
                    }
                    break
                }
            }
        }
        let system = AudioObjectID(kAudioObjectSystemObject)
        for (selector, label) in [(kAudioHardwarePropertyDefaultOutputDevice, "defaultOutput"), (kAudioHardwarePropertyDefaultInputDevice, "defaultInput"), (kAudioHardwarePropertyDevices, "deviceList")] {
            var address = AudioObjectPropertyAddress(mSelector: selector, mScope: kAudioObjectPropertyScopeGlobal, mElement: kAudioObjectPropertyElementMain)
            let block: AudioObjectPropertyListenerBlock = { [weak self] _, _ in self?.add(Event(ms: self?.elapsed() ?? 0, device: "system", transport: "", what: label, value: "", input: false)) }
            if AudioObjectAddPropertyListenerBlock(system, &address, queue, block) == noErr {
                lock.lock()
                listeners.append((system, address, block))
                lock.unlock()
            }
        }
        return ["watching": .int(count), "devices": .array(AudioDevices.allDeviceIDs().map { id in
            ["name": .string(AudioDevices.name(id)), "transport": .string(AudioDevices.transportOf(id)), "sampleRate": .int(Int(Self.f64(id, kAudioDevicePropertyNominalSampleRate)))]
        })]
    }

    /// Stops watching and returns what was seen.
    func stop() -> JSON {
        lock.lock()
        let all = listeners
        listeners = []
        let seen = events
        lock.unlock()
        for (id, address, block) in all {
            var a = address
            AudioObjectRemovePropertyListenerBlock(id, &a, queue, block)
        }
        return ["events": .array(seen.map { e in
            ["ms": .int(e.ms), "device": .string(e.device), "transport": .string(e.transport), "what": .string(e.what), "value": .string(e.value), "input": .bool(e.input)]
        })]
    }

    private func elapsed() -> Int {
        lock.lock()
        defer { lock.unlock() }
        return (ContinuousClock.now - began).milliseconds
    }

    private func record(_ id: AudioObjectID, _ label: String, _ selector: AudioObjectPropertySelector, _ scope: AudioObjectPropertyScope) {
        var value = ""
        switch selector {
        case kAudioDevicePropertyNominalSampleRate: value = String(Int(Self.f64(id, selector)))
        case kAudioDevicePropertyDeviceIsRunningSomewhere, kAudioDevicePropertyBufferFrameSize: value = String(Self.u32(id, selector))
        default: break
        }
        let input = Self.hasInput(id)
        add(Event(ms: elapsed(), device: AudioDevices.name(id), transport: AudioDevices.transportOf(id), what: label, value: value, input: input))
    }

    private func add(_ e: Event) {
        lock.lock()
        if events.count < 2_000 { events.append(e) }
        lock.unlock()
    }

    static func f64(_ id: AudioObjectID, _ selector: AudioObjectPropertySelector) -> Double {
        var a = AudioObjectPropertyAddress(mSelector: selector, mScope: kAudioObjectPropertyScopeGlobal, mElement: kAudioObjectPropertyElementMain)
        var v: Double = 0
        var size = UInt32(MemoryLayout<Double>.size)
        AudioObjectGetPropertyData(id, &a, 0, nil, &size, &v)
        return v
    }

    static func u32(_ id: AudioObjectID, _ selector: AudioObjectPropertySelector) -> UInt32 {
        var a = AudioObjectPropertyAddress(mSelector: selector, mScope: kAudioObjectPropertyScopeGlobal, mElement: kAudioObjectPropertyElementMain)
        var v: UInt32 = 0
        var size = UInt32(MemoryLayout<UInt32>.size)
        AudioObjectGetPropertyData(id, &a, 0, nil, &size, &v)
        return v
    }

    /// The device has input streams (a microphone): its "runningSomewhere" means a microphone is open.
    static func hasInput(_ id: AudioObjectID) -> Bool {
        var a = AudioObjectPropertyAddress(mSelector: kAudioDevicePropertyStreams, mScope: kAudioObjectPropertyScopeInput, mElement: kAudioObjectPropertyElementMain)
        var size: UInt32 = 0
        return AudioObjectGetPropertyDataSize(id, &a, 0, nil, &size) == noErr && size > 0
    }
}
