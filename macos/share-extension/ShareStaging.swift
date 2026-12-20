import Foundation
import Darwin

// Shared-container staging only. The caller must obtain the root through the
// entitled app-group API, never from a provider, command line or remote peer.
struct ShareLimits {
    let files: Int
    let bytes: Int64
    let batches: Int
    static let standard = ShareLimits(files: 32, bytes: 256 * 1024 * 1024, batches: 8)
}

enum ShareStageError: Error {
    case invalidRoot, busy, queueFull, invalidFile, limit, closed, empty, io
}

struct SharedFile: Codable, Equatable {
    let relativePath: String
    let byteCount: Int64
}

struct SharedBatch: Codable, Equatable {
    let schema: Int
    let files: [SharedFile]
}

// A single serialized writer. Copy provider-owned files synchronously during
// their callbacks; do not retain provider URLs. A batch is visible to the future
// desktop consumer only after publication. No network or transfer API here.
final class ShareBatchWriter {
    private let fm = FileManager.default
    private let partial: URL
    private let ready: URL
    private let limits: ShareLimits
    private var lockFD: Int32 = -1
    private var files: [SharedFile] = []
    private var total: Int64 = 0

    init(root: URL, limits: ShareLimits = .standard) throws {
        guard root.isFileURL, limits.files > 0, limits.bytes >= 0, limits.batches > 0 else {
            throw ShareStageError.invalidRoot
        }
        self.limits = limits
        let id = UUID().uuidString.lowercased()
        partial = root.appendingPathComponent("partial-" + id, isDirectory: true)
        ready = root.appendingPathComponent("ready-" + id, isDirectory: true)
        try fm.createDirectory(at: root, withIntermediateDirectories: true,
                               attributes: [.posixPermissions: 0o700])
        let values = try root.resourceValues(forKeys: [.isDirectoryKey, .isSymbolicLinkKey])
        guard values.isDirectory == true, values.isSymbolicLink != true else {
            throw ShareStageError.invalidRoot
        }
        let lockPath = root.appendingPathComponent(".writer.lock").path
        let fd = Darwin.open(lockPath, O_CREAT | O_RDWR | O_NOFOLLOW | O_CLOEXEC | O_NONBLOCK, mode_t(0o600))
        guard fd >= 0 else { throw ShareStageError.io }
        var adopted = false
        defer { if !adopted { Darwin.close(fd) } }
        var metadata = stat()
        guard fstat(fd, &metadata) == 0, (metadata.st_mode & mode_t(S_IFMT)) == mode_t(S_IFREG) else {
            throw ShareStageError.invalidRoot
        }
        guard flock(fd, LOCK_EX | LOCK_NB) == 0 else { throw ShareStageError.busy }
        // Count abandoned partials too. Never delete another process's data
        // automatically. A later explicit recovery UI can clean them up.
        let entries = try fm.contentsOfDirectory(atPath: root.path)
        let pending = entries.filter { $0.hasPrefix("ready-") || $0.hasPrefix("partial-") }
        guard pending.count < limits.batches else { throw ShareStageError.queueFull }
        try fm.createDirectory(at: partial, withIntermediateDirectories: false,
                               attributes: [.posixPermissions: 0o700])
        lockFD = fd
        adopted = true
    }

    deinit { cancel() }

    private func unlock() {
        if lockFD >= 0 {
            _ = flock(lockFD, LOCK_UN)
            Darwin.close(lockFD)
            lockFD = -1
        }
    }

    func cancel() {
        guard lockFD >= 0 else { return }
        try? fm.removeItem(at: partial)
        unlock()
    }

    func append(_ source: URL) throws {
        guard lockFD >= 0 else { throw ShareStageError.closed }
        do {
            guard files.count < limits.files else { throw ShareStageError.limit }
            let name = source.lastPathComponent
            guard source.isFileURL, !name.isEmpty, name != ".", name != "..",
                  !name.contains("/"), !name.contains("\\"), !name.contains("\0"), name.utf8.count <= 255 else {
                throw ShareStageError.invalidFile
            }
            // O_NONBLOCK prevents a selected FIFO from blocking before fstat;
            // O_NOFOLLOW refuses symlinks. Only regular files are supported.
            let fd = Darwin.open(source.path, O_RDONLY | O_NOFOLLOW | O_NONBLOCK | O_CLOEXEC)
            guard fd >= 0 else { throw ShareStageError.invalidFile }
            let input = FileHandle(fileDescriptor: fd, closeOnDealloc: true)
            defer { try? input.close() }
            var metadata = stat()
            guard fstat(fd, &metadata) == 0, (metadata.st_mode & mode_t(S_IFMT)) == mode_t(S_IFREG),
                  metadata.st_size >= 0 else { throw ShareStageError.invalidFile }
            guard metadata.st_size <= limits.bytes - total else { throw ShareStageError.limit }

            // Separate numbered directories retain equal basenames without
            // overwriting. No path components from the source except its name.
            let directory = String(files.count)
            let folder = partial.appendingPathComponent(directory, isDirectory: true)
            try fm.createDirectory(at: folder, withIntermediateDirectories: false,
                                   attributes: [.posixPermissions: 0o700])
            let target = folder.appendingPathComponent(name)
            let outFD = Darwin.open(target.path, O_WRONLY | O_CREAT | O_EXCL | O_NOFOLLOW | O_CLOEXEC, mode_t(0o600))
            guard outFD >= 0 else { throw ShareStageError.io }
            let output = FileHandle(fileDescriptor: outFD, closeOnDealloc: true)
            defer { try? output.close() }
            var copied: Int64 = 0
            while let chunk = try input.read(upToCount: 64 * 1024), !chunk.isEmpty {
                guard Int64(chunk.count) <= limits.bytes - total - copied else {
                    throw ShareStageError.limit
                }
                try output.write(contentsOf: chunk)
                copied += Int64(chunk.count)
            }
            // Reject an obvious source-size change during the copy.
            guard copied == metadata.st_size else { throw ShareStageError.invalidFile }
            try output.synchronize()
            total += copied
            files.append(SharedFile(relativePath: directory + "/" + name, byteCount: copied))
        } catch {
            cancel()
            throw error
        }
    }

    func publish() throws -> URL {
        guard lockFD >= 0 else { throw ShareStageError.closed }
        do {
            guard !files.isEmpty else { throw ShareStageError.empty }
            let manifest = SharedBatch(schema: 1, files: files)
            let data = try JSONEncoder().encode(manifest)
            let target = partial.appendingPathComponent("manifest.json")
            try data.write(to: target, options: .withoutOverwriting)
            try fm.setAttributes([.posixPermissions: 0o600], ofItemAtPath: target.path)
            // Both directories are in the same private container. Move never
            // intentionally replaces an existing destination.
            try fm.moveItem(at: partial, to: ready)
            unlock()
            return ready
        } catch {
            cancel()
            throw error
        }
    }
}
