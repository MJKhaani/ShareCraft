import Foundation

enum ControllerTestFailure: Error { case unexpectedSuccess, mismatch }
func expectFailure(_ operation: () throws -> Void) throws {
    do { try operation() } catch { return }
    throw ControllerTestFailure.unexpectedSuccess
}
func requireController(_ condition: Bool) throws {
    if !condition { throw ControllerTestFailure.mismatch }
}

@main
struct ControllerTests {
    static func main() throws {
        let url = NSURL(fileURLWithPath: "/tmp/sharecraft-fixture")
        let file = NSItemProvider(item: url, typeIdentifier: ShareInputPolicy.type)
        let text = NSItemProvider(item: "not a file" as NSString, typeIdentifier: "public.plain-text")
        let item = NSExtensionItem()
        item.attachments = [file]
        let accepted = try ShareInputPolicy.providers([item])
        try requireController(accepted.count == 1)
        try expectFailure { _ = try ShareInputPolicy.providers([]) }
        item.attachments = [file, text]
        try expectFailure { _ = try ShareInputPolicy.providers([item]) }
        item.attachments = Array(repeating: file, count: 33)
        try expectFailure { _ = try ShareInputPolicy.providers([item]) }

        let fm = FileManager.default
        let temp = fm.temporaryDirectory.appendingPathComponent(UUID().uuidString)
        try fm.createDirectory(at: temp, withIntermediateDirectories: false)
        defer { try? fm.removeItem(at: temp) }
        let source = temp.appendingPathComponent("fixture.txt")
        try Data("file".utf8).write(to: source)
        let queue = temp.appendingPathComponent("queue")
        let cancelled = try ShareProviderSession(root: queue)
        try cancelled.append(source, index: 0)
        cancelled.cancel()
        try expectFailure { try cancelled.append(source, index: 1) }
        try expectFailure { try cancelled.publish(expected: 1) }

        let session = try ShareProviderSession(root: queue)
        try expectFailure { try session.append(source, index: 1) }
        try session.append(source, index: 0)
        try expectFailure { try session.append(source, index: 0) }
        try expectFailure { try session.publish(expected: 2) }
        try session.publish(expected: 1)
        try expectFailure { try session.publish(expected: 1) }
        let entries = try fm.contentsOfDirectory(atPath: queue.path)
        try requireController(entries.filter { $0.hasPrefix("ready-") }.count == 1)
        try requireController(!entries.contains { $0.hasPrefix("partial-") })
        print("Share Extension provider policy and session tests passed.")
    }
}
