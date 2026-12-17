import CoreAudio
import Foundation

/// Input device enumeration through CoreAudio. Listing devices needs no
/// microphone permission. Device ids are CoreAudio UIDs: stable across
/// reboots and reconnects, unlike numeric AudioDeviceIDs.
enum AudioDevices {
    struct Device: Sendable {
        let audioID: AudioDeviceID
        let uid: String
        let name: String
        let transport: String
        let isDefault: Bool

        var json: JSON {
            ["id": .string(uid), "name": .string(name), "isDefault": .bool(isDefault), "transport": .string(transport)]
        }
    }

    static func inputDevices() -> [Device] {
        let system = AudioObjectID(kAudioObjectSystemObject)
        var address = AudioObjectPropertyAddress(
            mSelector: kAudioHardwarePropertyDevices,
            mScope: kAudioObjectPropertyScopeGlobal,
            mElement: kAudioObjectPropertyElementMain)
        var size: UInt32 = 0
        guard AudioObjectGetPropertyDataSize(system, &address, 0, nil, &size) == noErr, size > 0 else { return [] }
        var ids = [AudioDeviceID](repeating: 0, count: Int(size) / MemoryLayout<AudioDeviceID>.size)
        guard AudioObjectGetPropertyData(system, &address, 0, nil, &size, &ids) == noErr else { return [] }

        let defaultID = defaultInputID()
        return ids.compactMap { id in
            guard inputChannelCount(id) > 0, let uid = stringProperty(id, kAudioDevicePropertyDeviceUID) else { return nil }
            let name = stringProperty(id, kAudioObjectPropertyName) ?? uid
            return Device(audioID: id, uid: uid, name: name, transport: transport(id), isDefault: id == defaultID)
        }
    }

    static func defaultInputID() -> AudioDeviceID? {
        var address = AudioObjectPropertyAddress(
            mSelector: kAudioHardwarePropertyDefaultInputDevice,
            mScope: kAudioObjectPropertyScopeGlobal,
            mElement: kAudioObjectPropertyElementMain)
        var id = AudioDeviceID(0)
        var size = UInt32(MemoryLayout<AudioDeviceID>.size)
        let status = AudioObjectGetPropertyData(AudioObjectID(kAudioObjectSystemObject), &address, 0, nil, &size, &id)
        return status == noErr && id != kAudioObjectUnknown ? id : nil
    }

    /// The microphone to use when the person has not picked one. Normally the
    /// system's default input (nil: leave the engine on it). When that is a
    /// Bluetooth headset and the Mac has a built-in microphone, the built-in
    /// one: opening a headset's microphone switches it to call audio, which
    /// makes music and videos sound muffled for as long as Flow listens (owner,
    /// 2026-12-17: "ensure that I can still hear the audio... make sure
    /// everything functions as normal, even with flow on").
    static func automaticInput() -> Device? {
        let inputs = inputDevices()
        guard let current = inputs.first(where: { $0.isDefault }), current.transport == "bluetooth" else { return nil }
        return inputs.first(where: { $0.transport == "builtIn" })
    }

    /// The microphone a recording uses, always one named device (never "whatever the default is"), so a
    /// default that changes under a running engine (AirPods put in or taken out) is a decision here, not a
    /// surprise: the person's own choice when it exists; else the default input, except that a Bluetooth
    /// default gives way to the built-in microphone (opening a headset's microphone switches it to call
    /// audio, which drops and muffles its music). Pure, so the rules are checked (`flowship-engine selfcheck`).
    static func choose(explicit uid: String?, from inputs: [Device]) -> Device? {
        if let uid, let chosen = inputs.first(where: { $0.uid == uid }) { return chosen }
        let current = inputs.first(where: { $0.isDefault })
        if let current, current.transport == "bluetooth", let builtIn = inputs.first(where: { $0.transport == "builtIn" }) {
            return builtIn
        }
        return current ?? inputs.first(where: { $0.transport == "builtIn" }) ?? inputs.first
    }

    /// The device a running engine should move to after the devices changed, or nil to stay where it is: it
    /// moves only when the choice changed and the device it is on is not still the right one.
    static func moveTo(current: AudioDeviceID?, explicit uid: String?, inputs: [Device]) -> Device? {
        guard let wanted = choose(explicit: uid, from: inputs) else { return nil }
        return wanted.audioID == current ? nil : wanted
    }

    static func defaultOutputID() -> AudioDeviceID? {
        var address = AudioObjectPropertyAddress(
            mSelector: kAudioHardwarePropertyDefaultOutputDevice,
            mScope: kAudioObjectPropertyScopeGlobal,
            mElement: kAudioObjectPropertyElementMain)
        var id = AudioDeviceID(0)
        var size = UInt32(MemoryLayout<AudioDeviceID>.size)
        let status = AudioObjectGetPropertyData(AudioObjectID(kAudioObjectSystemObject), &address, 0, nil, &size, &id)
        return status == noErr && id != kAudioObjectUnknown ? id : nil
    }

    /// Every audio device's id (inputs and outputs), for the monitor.
    static func allDeviceIDs() -> [AudioDeviceID] {
        var address = AudioObjectPropertyAddress(
            mSelector: kAudioHardwarePropertyDevices,
            mScope: kAudioObjectPropertyScopeGlobal,
            mElement: kAudioObjectPropertyElementMain)
        var size: UInt32 = 0
        guard AudioObjectGetPropertyDataSize(AudioObjectID(kAudioObjectSystemObject), &address, 0, nil, &size) == noErr, size > 0 else { return [] }
        var ids = [AudioDeviceID](repeating: 0, count: Int(size) / MemoryLayout<AudioDeviceID>.size)
        guard AudioObjectGetPropertyData(AudioObjectID(kAudioObjectSystemObject), &address, 0, nil, &size, &ids) == noErr else { return [] }
        return ids
    }

    static func name(_ id: AudioDeviceID) -> String {
        stringProperty(id, kAudioObjectPropertyName) ?? "device \(id)"
    }

    static func transportOf(_ id: AudioDeviceID) -> String {
        transport(id)
    }

    static func find(uid: String) -> Device? {
        inputDevices().first { $0.uid == uid }
    }

    private static func inputChannelCount(_ id: AudioDeviceID) -> Int {
        var address = AudioObjectPropertyAddress(
            mSelector: kAudioDevicePropertyStreamConfiguration,
            mScope: kAudioObjectPropertyScopeInput,
            mElement: kAudioObjectPropertyElementMain)
        var size: UInt32 = 0
        guard AudioObjectGetPropertyDataSize(id, &address, 0, nil, &size) == noErr, size > 0 else { return 0 }
        let raw = UnsafeMutableRawPointer.allocate(byteCount: Int(size), alignment: MemoryLayout<AudioBufferList>.alignment)
        defer { raw.deallocate() }
        guard AudioObjectGetPropertyData(id, &address, 0, nil, &size, raw) == noErr else { return 0 }
        let list = UnsafeMutableAudioBufferListPointer(raw.assumingMemoryBound(to: AudioBufferList.self))
        return list.reduce(0) { $0 + Int($1.mNumberChannels) }
    }

    private static func stringProperty(_ id: AudioDeviceID, _ selector: AudioObjectPropertySelector) -> String? {
        var address = AudioObjectPropertyAddress(
            mSelector: selector,
            mScope: kAudioObjectPropertyScopeGlobal,
            mElement: kAudioObjectPropertyElementMain)
        var value: Unmanaged<CFString>?
        var size = UInt32(MemoryLayout<Unmanaged<CFString>?>.size)
        let status = withUnsafeMutablePointer(to: &value) { ptr in
            AudioObjectGetPropertyData(id, &address, 0, nil, &size, ptr)
        }
        guard status == noErr, let value else { return nil }
        return value.takeRetainedValue() as String
    }

    private static func transport(_ id: AudioDeviceID) -> String {
        var address = AudioObjectPropertyAddress(
            mSelector: kAudioDevicePropertyTransportType,
            mScope: kAudioObjectPropertyScopeGlobal,
            mElement: kAudioObjectPropertyElementMain)
        var value: UInt32 = 0
        var size = UInt32(MemoryLayout<UInt32>.size)
        guard AudioObjectGetPropertyData(id, &address, 0, nil, &size, &value) == noErr else { return "unknown" }
        switch value {
        case kAudioDeviceTransportTypeBuiltIn: return "builtIn"
        case kAudioDeviceTransportTypeUSB: return "usb"
        case kAudioDeviceTransportTypeBluetooth, kAudioDeviceTransportTypeBluetoothLE: return "bluetooth"
        case kAudioDeviceTransportTypeAggregate, kAudioDeviceTransportTypeAutoAggregate: return "aggregate"
        case kAudioDeviceTransportTypeVirtual: return "virtual"
        case kAudioDeviceTransportTypeContinuityCaptureWired, kAudioDeviceTransportTypeContinuityCaptureWireless: return "continuity"
        case kAudioDeviceTransportTypeHDMI, kAudioDeviceTransportTypeDisplayPort: return "display"
        case kAudioDeviceTransportTypeThunderbolt, kAudioDeviceTransportTypeFireWire, kAudioDeviceTransportTypePCI: return "wired"
        case kAudioDeviceTransportTypeAirPlay: return "airplay"
        default: return "other"
        }
    }
}
