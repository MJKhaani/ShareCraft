import Foundation

enum TestFailure: Error { case unexpectedSuccess, mismatch }

func require(_ condition: Bool) throws {
    if !condition { throw TestFailure.mismatch }
}
func reject(_ operation: () throws -> Void) throws {
    do { try operation() }
    catch { return }
    throw TestFailure.unexpectedSuccess
}

@main
struct ShareStagingTests {
    static func main() throws {
        let fm = FileManager.default
        let temp = fm.temporaryDirectory.appendingPathComponent(UUID().uuidString, isDirectory: true)
        try fm.createDirectory(at: temp, withIntermediateDirectories: false)
        defer { try? fm.removeItem(at: temp) }
        let root = temp.appendingPathComponent("queue")
        let first = temp.appendingPathComponent("one")
        let second = temp.appendingPathComponent("two")
        try fm.createDirectory(at: first, withIntermediateDirectories: false)
        try fm.createDirectory(at: second, withIntermediateDirectories: false)
        let a = first.appendingPathComponent("same.txt")
        let b = second.appendingPathComponent("same.txt")
        try Data("one".utf8).write(to: a)
        try Data("two".utf8).write(to: b)
        let limits = ShareLimits(files: 2, bytes: 6, batches: 1)
        let writer = try ShareBatchWriter(root: root, limits: limits)
        try reject { _ = try ShareBatchWriter(root: root, limits: limits) }
        try writer.append(a)
        try writer.append(b)
        try fm.removeItem(at: a)
        try fm.removeItem(at: b)
        let ready = try writer.publish()
        let manifest = try JSONDecoder().decode(SharedBatch.self, from: Data(contentsOf: ready.appendingPathComponent("manifest.json")))
        try require(manifest.schema == 1)
        try require(manifest.files == [SharedFile(relativePath: "0/same.txt", byteCount: 3),
                                       SharedFile(relativePath: "1/same.txt", byteCount: 3)])
        let firstBytes = try Data(contentsOf: ready.appendingPathComponent("0/same.txt"))
        let secondBytes = try Data(contentsOf: ready.appendingPathComponent("1/same.txt"))
        try require(firstBytes == Data("one".utf8) && secondBytes == Data("two".utf8))
        try reject { _ = try ShareBatchWriter(root: root, limits: limits) }
        try fm.removeItem(at: ready)

        let source = temp.appendingPathComponent("source")
        try Data("1234".utf8).write(to: source)
        let overflow = try ShareBatchWriter(root: root, limits: limits)
        try overflow.append(source)
        try reject { try overflow.append(source) }
        try reject { _ = try overflow.publish() }
        let contents = try fm.contentsOfDirectory(atPath: root.path)
        try require(contents == [".writer.lock"])

        let link = temp.appendingPathComponent("symlink")
        try fm.createSymbolicLink(at: link, withDestinationURL: source)
        let symlink = try ShareBatchWriter(root: root, limits: limits)
        try reject { try symlink.append(link) }
        let folder = try ShareBatchWriter(root: root, limits: limits)
        try reject { try folder.append(first) }
        let empty = try ShareBatchWriter(root: root, limits: limits)
        try reject { _ = try empty.publish() }
        let count = try ShareBatchWriter(root: root, limits: ShareLimits(files: 1, bytes: 12, batches: 1))
        try count.append(source)
        try reject { try count.append(source) }
        let cancelled = try ShareBatchWriter(root: root, limits: limits)
        try cancelled.append(source)
        cancelled.cancel()
        let after = try fm.contentsOfDirectory(atPath: root.path)
        try require(after == [".writer.lock"])
        print("Share Extension staging tests passed.")
    }
}
