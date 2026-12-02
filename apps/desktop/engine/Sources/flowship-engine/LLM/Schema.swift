import Foundation
import FoundationModels

/// A tool offered to `llm.plan`, as sent by the Rust side.
struct PlanTool: Sendable {
    let name: String
    let description: String
    let parameters: [String: JSON]
}

/// Builds guided-generation schemas without macros (the @Generable macro
/// needs Xcode's FoundationModelsMacros plugin, which the Command Line Tools
/// do not ship), and converts generated content back to JSON.
enum SchemaBuilder {
    static func sanitize(_ name: String) -> String {
        let cleaned = String(name.map { $0.isLetter || $0.isNumber ? $0 : "_" })
        return cleaned.isEmpty ? "x" : cleaned
    }

    /// Converts the commonly used subset of JSON Schema: object (properties,
    /// required), array (items, minItems, maxItems), string (enum, format),
    /// integer and number (minimum, maximum), boolean, and nullable unions.
    /// Anything else becomes a string.
    static func convert(_ schema: [String: JSON], name: String, depth: Int = 0) -> DynamicGenerationSchema {
        var type = schema["type"]?.stringValue
        if type == nil, let union = schema["type"]?.arrayValue?.compactMap(\.stringValue) {
            type = union.first { $0 != "null" }
        }
        if type == nil {
            if schema["properties"] != nil { type = "object" }
            else if schema["items"] != nil { type = "array" }
            else { type = "string" }
        }
        if depth > 6 { return DynamicGenerationSchema(type: String.self) }

        switch type {
        case "object":
            let properties = schema["properties"]?.objectValue ?? [:]
            let required = Set(schema["required"]?.arrayValue?.compactMap(\.stringValue) ?? [])
            let keys = properties.keys.sorted { (required.contains($0) ? 0 : 1, $0) < (required.contains($1) ? 0 : 1, $1) }
            let props: [DynamicGenerationSchema.Property] = keys.map { key in
                let sub = properties[key]?.objectValue ?? [:]
                return DynamicGenerationSchema.Property(
                    name: key,
                    description: describe(sub),
                    schema: convert(sub, name: "\(name)_\(sanitize(key))", depth: depth + 1),
                    isOptional: !required.contains(key))
            }
            return DynamicGenerationSchema(name: name, description: schema["description"]?.stringValue, properties: props)
        case "array":
            let items = schema["items"]?.objectValue ?? ["type": "string"]
            return DynamicGenerationSchema(
                arrayOf: convert(items, name: "\(name)_item", depth: depth + 1),
                minimumElements: schema["minItems"]?.doubleValue.map { Int($0) },
                maximumElements: schema["maxItems"]?.doubleValue.map { Int($0) })
        case "integer":
            var guides: [GenerationGuide<Int>] = []
            if let lo = schema["minimum"]?.doubleValue { guides.append(.minimum(Int(lo))) }
            if let hi = schema["maximum"]?.doubleValue { guides.append(.maximum(Int(hi))) }
            return DynamicGenerationSchema(type: Int.self, guides: guides)
        case "number":
            var guides: [GenerationGuide<Double>] = []
            if let lo = schema["minimum"]?.doubleValue { guides.append(.minimum(lo)) }
            if let hi = schema["maximum"]?.doubleValue { guides.append(.maximum(hi)) }
            return DynamicGenerationSchema(type: Double.self, guides: guides)
        case "boolean":
            return DynamicGenerationSchema(type: Bool.self)
        default:
            let options = schema["enum"]?.arrayValue?.compactMap(\.stringValue) ?? []
            if !options.isEmpty {
                return DynamicGenerationSchema(type: String.self, guides: [.anyOf(options)])
            }
            return DynamicGenerationSchema(type: String.self)
        }
    }

    private static func describe(_ schema: [String: JSON]) -> String? {
        let description = schema["description"]?.stringValue
        guard let format = schema["format"]?.stringValue else { return description }
        return [description, "Format: \(format)."].compactMap { $0 }.joined(separator: " ")
    }

    /// The `llm.plan` schema. Each step is one of a set of per-tool shapes,
    /// and each shape pins `tool` to that tool's name with a constant guide,
    /// so the model can only name real tools and only with matching args.
    static func planSchema(tools: [PlanTool], maxSteps: Int) throws -> GenerationSchema {
        var used = Set<String>()
        let choices: [DynamicGenerationSchema] = tools.map { tool in
            var base = "Step_\(sanitize(tool.name))"
            while used.contains(base) { base += "_" }
            used.insert(base)
            var args = tool.parameters
            if args["type"] == nil, args["properties"] == nil { args = ["type": "object", "properties": .object(args)] }
            return DynamicGenerationSchema(name: base, description: "Call \(tool.name). \(tool.description)", properties: [
                .init(name: "title", description: "A short imperative title for this step, shown to the user.",
                      schema: DynamicGenerationSchema(type: String.self)),
                .init(name: "tool", description: "The tool to call.",
                      schema: DynamicGenerationSchema(type: String.self, guides: [.constant(tool.name)])),
                .init(name: "args", description: "Arguments for \(tool.name).",
                      schema: convert(args, name: "\(base)_args")),
                .init(name: "detail", description: "Optional extra detail for the user about this step.",
                      schema: DynamicGenerationSchema(type: String.self), isOptional: true),
            ])
        }
        let step = DynamicGenerationSchema(name: "Step", description: "One tool call.", anyOf: choices)
        let plan = DynamicGenerationSchema(name: "Plan", description: "A plan of tool calls for the executor.", properties: [
            .init(name: "reasoning", description: "One or two short sentences on how the steps achieve the request.",
                  schema: DynamicGenerationSchema(type: String.self)),
            .init(name: "steps", description: "The tool calls, in order. Empty when the tools cannot do the request.",
                  schema: DynamicGenerationSchema(arrayOf: step, minimumElements: 0, maximumElements: max(1, maxSteps))),
            .init(name: "summary", description: "One sentence telling the user what will happen.",
                  schema: DynamicGenerationSchema(type: String.self)),
        ])
        return try GenerationSchema(root: plan, dependencies: [])
    }

    static func shapeTaskSchema() throws -> GenerationSchema {
        let root = DynamicGenerationSchema(name: "CodingTask", description: "A coding task for an AI agent.", properties: [
            .init(name: "goal", description: "One sentence: what to build, fix, or change.",
                  schema: DynamicGenerationSchema(type: String.self)),
            .init(name: "context", description: "Background the speaker gave, with exact file and function names. Empty if none.",
                  schema: DynamicGenerationSchema(type: String.self)),
            .init(name: "constraints", description: "Requirements or limits the speaker stated.",
                  schema: DynamicGenerationSchema(arrayOf: DynamicGenerationSchema(type: String.self), minimumElements: 0, maximumElements: 10)),
            .init(name: "doneWhen", description: "Checkable conditions that mean the task is finished.",
                  schema: DynamicGenerationSchema(arrayOf: DynamicGenerationSchema(type: String.self), minimumElements: 1, maximumElements: 8)),
        ])
        return try GenerationSchema(root: root, dependencies: [])
    }

    static func json(_ content: GeneratedContent) -> JSON {
        switch content.kind {
        case .null:
            return .null
        case .bool(let b):
            return .bool(b)
        case .number(let d):
            return d == d.rounded() && abs(d) < 1e15 ? .int(Int(d)) : .double(d)
        case .string(let s):
            return .string(s)
        case .array(let items):
            return .array(items.map(json))
        case .structure(let properties, _):
            return .object(properties.mapValues(json))
        @unknown default:
            return .null
        }
    }
}
