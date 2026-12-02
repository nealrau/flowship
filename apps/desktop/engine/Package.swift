// swift-tools-version: 6.2
//
// flowship-engine: FlowShip's Swift helper process. It owns microphone capture,
// Apple on-device speech recognition, synthesized interface sounds, and the
// on-device Foundation Models calls, and talks to the Rust core over stdio
// (JSON lines). See docs/engine-protocol.md.
//
// Builds with the Command Line Tools only (no Xcode, no macros, no packages):
//   swift build -c release --package-path apps/desktop/engine
import PackageDescription

// Embedding an Info.plist gives the helper a stable bundle identifier for code
// signing and a microphone usage string if it is ever launched on its own.
let infoPlist = Context.packageDirectory + "/Support/Info.plist"

let package = Package(
    name: "flowship-engine",
    platforms: [.macOS(.v26)],
    targets: [
        .executableTarget(
            name: "flowship-engine",
            path: "Sources/flowship-engine",
            swiftSettings: [
                // Optimize for size in release builds; nothing here is hot enough to need -O.
                .unsafeFlags(["-Osize"], .when(configuration: .release)),
            ],
            linkerSettings: [
                .unsafeFlags([
                    "-Xlinker", "-sectcreate",
                    "-Xlinker", "__TEXT",
                    "-Xlinker", "__info_plist",
                    "-Xlinker", infoPlist,
                ]),
            ]
        ),
    ]
)
