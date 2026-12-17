import CoreAudio
import Foundation
let start = Date()
func t() -> String { String(format: "%6.2fs", Date().timeIntervalSince(start)) }
func name(_ id: AudioObjectID) -> String { var a = AudioObjectPropertyAddress(mSelector: kAudioObjectPropertyName, mScope: kAudioObjectPropertyScopeGlobal, mElement: 0); var n: CFString = "" as CFString; var s = UInt32(MemoryLayout<CFString>.size); AudioObjectGetPropertyData(id, &a, 0, nil, &s, &n); return n as String }
func f64(_ id: AudioObjectID, _ sel: AudioObjectPropertySelector) -> Double { var a = AudioObjectPropertyAddress(mSelector: sel, mScope: kAudioObjectPropertyScopeGlobal, mElement: 0); var v: Double = 0; var s = UInt32(8); AudioObjectGetPropertyData(id, &a, 0, nil, &s, &v); return v }
func u32(_ id: AudioObjectID, _ sel: AudioObjectPropertySelector, _ scope: AudioObjectPropertyScope = kAudioObjectPropertyScopeGlobal) -> UInt32 { var a = AudioObjectPropertyAddress(mSelector: sel, mScope: scope, mElement: 0); var v: UInt32 = 0; var s = UInt32(4); AudioObjectGetPropertyData(id, &a, 0, nil, &s, &v); return v }
func devices() -> [AudioObjectID] { var a = AudioObjectPropertyAddress(mSelector: kAudioHardwarePropertyDevices, mScope: kAudioObjectPropertyScopeGlobal, mElement: 0); var s: UInt32 = 0; AudioObjectGetPropertyDataSize(AudioObjectID(kAudioObjectSystemObject), &a, 0, nil, &s); var arr = [AudioObjectID](repeating: 0, count: Int(s)/4); AudioObjectGetPropertyData(AudioObjectID(kAudioObjectSystemObject), &a, 0, nil, &s, &arr); return arr }
let watch: [(AudioObjectPropertySelector, String)] = [(kAudioDevicePropertyNominalSampleRate,"sampleRate"),(kAudioDevicePropertyDeviceIsRunning,"isRunning"),(kAudioDevicePropertyDeviceIsRunningSomewhere,"runningSomewhere"),(kAudioDeviceProcessorOverload,"OVERLOAD"),(kAudioDevicePropertyStreamConfiguration,"streamConfig"),(kAudioDevicePropertyStreams,"streams"),(kAudioDevicePropertyDataSource,"dataSource"),(kAudioDevicePropertyBufferFrameSize,"bufferFrames"),(kAudioDevicePropertyDeviceIsAlive,"alive")]
func listen(_ id: AudioObjectID) {
  for (sel, label) in watch {
    for scope in [kAudioObjectPropertyScopeGlobal, kAudioObjectPropertyScopeOutput, kAudioObjectPropertyScopeInput] {
      var a = AudioObjectPropertyAddress(mSelector: sel, mScope: scope, mElement: 0)
      if !AudioObjectHasProperty(id, &a) { continue }
      AudioObjectAddPropertyListenerBlock(id, &a, DispatchQueue.main) { _, _ in
        let extra = sel == kAudioDevicePropertyNominalSampleRate ? " = \(f64(id, sel))" : (sel == kAudioDevicePropertyDeviceIsRunningSomewhere || sel == kAudioDevicePropertyDeviceIsRunning ? " = \(u32(id, sel))" : "")
        print("\(t()) [\(name(id)) #\(id) \(Int(f64(id, kAudioDevicePropertyNominalSampleRate)))Hz] \(label)\(extra)"); fflush(stdout)
      }
      break
    }
  }
}
for d in devices() { listen(d); print("watching #\(d) \(name(d)) at \(f64(d, kAudioDevicePropertyNominalSampleRate)) Hz") }
for (sel, label) in [(kAudioHardwarePropertyDefaultOutputDevice,"DEFAULT OUTPUT CHANGED"),(kAudioHardwarePropertyDefaultInputDevice,"DEFAULT INPUT CHANGED"),(kAudioHardwarePropertyDevices,"DEVICE LIST CHANGED")] {
  var a = AudioObjectPropertyAddress(mSelector: sel, mScope: kAudioObjectPropertyScopeGlobal, mElement: 0)
  AudioObjectAddPropertyListenerBlock(AudioObjectID(kAudioObjectSystemObject), &a, DispatchQueue.main) { _, _ in print("\(t()) \(label)"); fflush(stdout) }
}
fflush(stdout)
DispatchQueue.main.asyncAfter(deadline: .now() + Double(CommandLine.arguments.dropFirst().first ?? "30")!) { exit(0) }
RunLoop.main.run()
