import Foundation

/// Entry point. With no arguments (or `serve`) the engine speaks the JSON-lines
/// protocol on stdio (docs/engine-protocol.md). Other arguments select the
/// command-line modes used for tests and benchmarks.
@main
enum FlowShipEngine {
    static func main() {
        let args = Array(CommandLine.arguments.dropFirst())
        if args.isEmpty || args == ["serve"] {
            Server().run()
        }
        CLI.run(args)
    }
}
