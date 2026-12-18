// A test app for scripts/fullscreen/check.sh: one window, put into native
// full screen half a second after launch, held for the given seconds, then
// out of full screen, and the app quits. It touches nothing else.
import AppKit

let hold = Double(CommandLine.arguments.dropFirst().first ?? "8") ?? 8
let app = NSApplication.shared
app.setActivationPolicy(.regular)

final class Probe: NSObject, NSApplicationDelegate {
    var window: NSWindow!

    func applicationDidFinishLaunching(_ note: Notification) {
        window = NSWindow(contentRect: NSRect(x: 200, y: 200, width: 600, height: 400), styleMask: [.titled, .closable, .resizable], backing: .buffered, defer: false)
        window.title = "FSProbe"
        window.collectionBehavior = [.fullScreenPrimary]
        window.backgroundColor = .darkGray
        window.makeKeyAndOrderFront(nil)
        NSApp.activate(ignoringOtherApps: true)
        DispatchQueue.main.asyncAfter(deadline: .now() + 0.5) { self.window.toggleFullScreen(nil) }
        DispatchQueue.main.asyncAfter(deadline: .now() + 0.5 + hold) {
            if self.window.styleMask.contains(.fullScreen) { self.window.toggleFullScreen(nil) }
        }
        DispatchQueue.main.asyncAfter(deadline: .now() + 2.0 + hold) { NSApp.terminate(nil) }
    }
}

let probe = Probe()
app.delegate = probe
app.run()
