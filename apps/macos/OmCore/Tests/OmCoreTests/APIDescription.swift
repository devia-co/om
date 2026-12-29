import Foundation

/// The API as `docs/api/openapi.json` describes it, which is generated from
/// the backend's code. Used to check that a request or an answer has the
/// shape the real server expects or gives.
///
/// It understands as much of the OpenAPI format as that file uses.
struct APIDescription {
    private let root: [String: Any]

    /// Reads the description from the repository.
    init() throws {
        let file = URL(filePath: #filePath)
            .deletingLastPathComponent()  // OmCoreTests
            .appending(path: "../../../../../docs/api/openapi.json")
        root = try JSONSerialization.jsonObject(with: Data(contentsOf: file)) as! [String: Any]
    }

    /// One request and its answer, as they went over the network.
    struct Exchange {
        let method: String
        let path: String
        let query: [String]
        let requestType: String?
        let requestBody: Data
        let status: Int
        let answerType: String?
        let answerBody: Data
    }

    /// The route an exchange used, written as in the description, such as
    /// `GET /blobs/{hash}`. `nil` when the description has no such route.
    func route(of exchange: Exchange) -> String? {
        template(for: exchange.path).map { "\(exchange.method) \($0)" }
    }

    /// Everything about an exchange that differs from the description. Empty
    /// when it is as described.
    func problems(in exchange: Exchange) -> [String] {
        let name = "\(exchange.method) \(exchange.path) → \(exchange.status)"
        guard
            let template = template(for: exchange.path),
            let paths = root["paths"] as? [String: Any],
            let operations = paths[template] as? [String: Any],
            let operation = operations[exchange.method.lowercased()] as? [String: Any]
        else { return ["\(name): no such route"] }

        var problems: [String] = []

        // What was asked.
        let declared = (operation["parameters"] as? [[String: Any]] ?? [])
            .filter { $0["in"] as? String == "query" }
            .compactMap { $0["name"] as? String }
        for parameter in exchange.query where !declared.contains(parameter) {
            problems.append("\(name): `\(parameter)` is not a parameter of this route")
        }
        if let body = operation["requestBody"] as? [String: Any], let content = body["content"] as? [String: Any] {
            problems += check(
                exchange.requestBody, of: exchange.requestType, against: content, what: "\(name): request")
        }

        // What was answered.
        guard
            let answers = operation["responses"] as? [String: Any],
            let answer = answers[String(exchange.status)] as? [String: Any]
        else { return problems + ["\(name): the status is not one this route gives"] }
        if let content = answer["content"] as? [String: Any] {
            problems += check(exchange.answerBody, of: exchange.answerType, against: content, what: "\(name): answer")
        } else if !exchange.answerBody.isEmpty {
            problems.append("\(name): an answer with a body, where none is described")
        }
        return problems
    }

    /// Checks a body against the kinds of content described for it.
    private func check(_ body: Data, of type: String?, against content: [String: Any], what: String) -> [String] {
        // `application/json; charset=utf-8` is `application/json`.
        let kind = type?.split(separator: ";").first.map { $0.trimmingCharacters(in: .whitespaces) }
        guard let kind, let described = content[kind] as? [String: Any] else {
            return ["\(what): is `\(type ?? "nothing")`, described as \(content.keys.sorted())"]
        }
        guard kind == "application/json", let schema = described["schema"] as? [String: Any] else {
            return []
        }
        guard let value = try? JSONSerialization.jsonObject(with: body, options: .fragmentsAllowed) else {
            return ["\(what): is not JSON"]
        }
        return problems(in: value, against: schema, at: what)
    }

    /// Finds the described path that `path` is an instance of.
    private func template(for path: String) -> String? {
        let parts = path.split(separator: "/")
        return (root["paths"] as? [String: Any])?.keys.first { template in
            let pattern = template.split(separator: "/")
            return pattern.count == parts.count
                && zip(pattern, parts).allSatisfy { $0.hasPrefix("{") || $0 == $1 }
        }
    }

    // MARK: Shapes

    /// Everything about `value` that differs from `schema`.
    func problems(in value: Any, against schema: [String: Any], at place: String) -> [String] {
        guard let schema = resolved(schema) else {
            return ["\(place): the description refers to an unknown shape"]
        }
        let actual = Self.kind(of: value)
        if let alternatives = schema["oneOf"] as? [[String: Any]] {
            if alternatives.contains(where: { problems(in: value, against: $0, at: place).isEmpty }) {
                return []
            }
            // "This shape, or nothing": say what is wrong with the shape, when
            // the value is at least the right kind of thing for it.
            let sameKind = alternatives.filter { resolved($0)?["type"] as? String == actual }
            if sameKind.count == 1 {
                return problems(in: value, against: sameKind[0], at: place)
            }
            return ["\(place): fits none of the described alternatives"]
        }

        let allowed = (schema["type"] as? [String]) ?? (schema["type"] as? String).map { [$0] } ?? []
        // Every integer is also a number.
        guard allowed.isEmpty || allowed.contains(actual) || (actual == "integer" && allowed.contains("number")) else {
            return ["\(place): is \(actual), described as \(allowed.joined(separator: " or "))"]
        }

        var problems: [String] = []
        if let text = value as? String, let format = schema["format"] as? String {
            let readable =
                switch format {
                case "uuid": UUID(uuidString: text) != nil
                case "date-time": (try? Date(text, strategy: .iso8601)) != nil
                    || (try? Date(text, strategy: Date.ISO8601FormatStyle(includingFractionalSeconds: true))) != nil
                default: true
                }
            if !readable {
                problems.append("\(place): \"\(text)\" is not a \(format)")
            }
        }
        if let object = value as? [String: Any] {
            for key in schema["required"] as? [String] ?? [] where object[key] == nil {
                problems.append("\(place): `\(key)` is missing")
            }
            // A shape with no fields listed, such as a transcript's detail,
            // may hold anything.
            if let fields = schema["properties"] as? [String: [String: Any]] {
                for (key, field) in object.sorted(by: { $0.key < $1.key }) {
                    if let described = fields[key] {
                        problems += self.problems(in: field, against: described, at: "\(place).\(key)")
                    } else {
                        problems.append("\(place): `\(key)` is not a described field")
                    }
                }
            }
        }
        if let list = value as? [Any], let items = schema["items"] as? [String: Any] {
            for (index, item) in list.enumerated() {
                problems += self.problems(in: item, against: items, at: "\(place)[\(index)]")
            }
        }
        return problems
    }

    /// Follows a reference to a named shape. `nil` when it leads nowhere.
    private func resolved(_ schema: [String: Any]) -> [String: Any]? {
        guard let reference = schema["$ref"] as? String else { return schema }
        let name = String(reference.split(separator: "/").last ?? "")
        let components = root["components"] as? [String: Any]
        return (components?["schemas"] as? [String: Any])?[name] as? [String: Any]
    }

    /// The JSON kind of a value, in the description's words.
    private static func kind(of value: Any) -> String {
        switch value {
        case is NSNull: "null"
        case is String: "string"
        case is [String: Any]: "object"
        case is [Any]: "array"
        case let number as NSNumber:
            if CFGetTypeID(number) == CFBooleanGetTypeID() {
                "boolean"
            } else if number.doubleValue == number.doubleValue.rounded() {
                "integer"
            } else {
                "number"
            }
        default: "unknown"
        }
    }
}
