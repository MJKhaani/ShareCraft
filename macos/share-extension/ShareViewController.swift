import AppKit
import Foundation
import Security

enum ShareInputError: Error {
    case unsupported, invalidGroup, stale
}

// Runtime policy is intentionally narrower than the system activation rule.
enum ShareInputPolicy {
    static let type = "public.file-url"

    static func providers(_ items: [Any]) throws -> [NSItemProvider] {
        guard !items.isEmpty, items.count <= ShareLimits.standard.files else {
            throw ShareInputError.unsupported
        }
        var result: [NSItemProvider] = []
        for item in items {
            guard let item = item as? NSExtensionItem, let attachments = item.attachments,
                  !attachments.isEmpty, attachments.count <= ShareLimits.standard.files - result.count else {
                throw ShareInputError.unsupported
            }
            for provider in attachments {
                guard provider.hasItemConformingToTypeIdentifier(type) else {
                    throw ShareInputError.unsupported
                }
                result.append(provider)
            }
        }
        return result
    }
}

enum ShareContainer {
    static func inbox() throws -> URL {
        guard let group = Bundle.main.object(forInfoDictionaryKey: "ShareCraftAppGroup") as? String,
              group.range(of: #"^[A-Z0-9]{10}\.com\.sharecraft\.desktop\.share$"#, options: .regularExpression) != nil,
              let task = SecTaskCreateFromSelf(nil),
              let groups = SecTaskCopyValueForEntitlement(task, "com.apple.security.application-groups" as CFString, nil) as? [String],
              groups.contains(group),
              let container = FileManager.default.containerURL(forSecurityApplicationGroupIdentifier: group) else {
            throw ShareInputError.invalidGroup
        }
        // On macOS an invalid group can still yield a syntactically valid URL.
        // Require the real entitled directory; never construct or create it.
        let values = try container.resourceValues(forKeys: [.isDirectoryKey, .isSymbolicLinkKey])
        guard values.isDirectory == true, values.isSymbolicLink != true,
              FileManager.default.isWritableFile(atPath: container.path) else {
            throw ShareInputError.invalidGroup
        }
        return container.appendingPathComponent("ShareCraftShareInbox-v1", isDirectory: true)
    }
}

// Serialize writer access against cancellation. The provider callback must
// finish its copy before returning so no ephemeral provider URL is retained.
final class ShareProviderSession {
    private let lock = NSLock()
    private let writer: ShareBatchWriter
    private var next = 0
    private var closed = false

    init(root: URL) throws { writer = try ShareBatchWriter(root: root) }

    func append(_ url: URL, index: Int) throws {
        lock.lock()
        defer { lock.unlock() }
        guard !closed, index == next else { throw ShareInputError.stale }
        guard url.isFileURL, url.path.hasPrefix("/"),
              url.host == nil || url.host == "" || url.host == "localhost" else {
            throw ShareInputError.unsupported
        }
        let access = url.startAccessingSecurityScopedResource()
        defer { if access { url.stopAccessingSecurityScopedResource() } }
        try writer.append(url)
        next += 1
    }

    func publish(expected: Int) throws {
        lock.lock()
        defer { lock.unlock() }
        guard !closed, next == expected else { throw ShareInputError.stale }
        _ = try writer.publish()
        closed = true
    }

    func cancel() {
        lock.lock()
        defer { lock.unlock() }
        closed = true
        writer.cancel()
    }
}

@objc(ShareCraftShareViewController)
final class ShareCraftShareViewController: NSViewController {
    private let status = NSTextField(wrappingLabelWithString: "Checking selected files…")
    private lazy var stageButton = NSButton(title: "Stage for review", target: self, action: #selector(stage))
    private lazy var closeButton = NSButton(title: "Cancel", target: self, action: #selector(close))
    private var providers: [NSItemProvider] = []
    private var session: ShareProviderSession?
    private var timeout: DispatchWorkItem?
    private var initialized = false
    private var completed = false
    private var cleaning = false

    override func loadView() {
        let root = NSView(frame: NSRect(x: 0, y: 0, width: 380, height: 170))
        let title = NSTextField(labelWithString: "Share with ShareCraft")
        title.font = .boldSystemFont(ofSize: 15)
        stageButton.isEnabled = false
        let buttons = NSStackView(views: [closeButton, stageButton])
        buttons.orientation = .horizontal
        buttons.spacing = 8
        let stack = NSStackView(views: [title, status, buttons])
        stack.orientation = .vertical
        stack.alignment = .leading
        stack.spacing = 12
        stack.translatesAutoresizingMaskIntoConstraints = false
        root.addSubview(stack)
        NSLayoutConstraint.activate([
            stack.leadingAnchor.constraint(equalTo: root.leadingAnchor, constant: 20),
            stack.trailingAnchor.constraint(equalTo: root.trailingAnchor, constant: -20),
            stack.topAnchor.constraint(equalTo: root.topAnchor, constant: 20),
            status.widthAnchor.constraint(equalTo: stack.widthAnchor),
        ])
        view = root
    }

    override func viewWillAppear() {
        super.viewWillAppear()
        guard !initialized else { return }
        initialized = true
        do {
            providers = try ShareInputPolicy.providers(extensionContext?.inputItems ?? [])
            status.stringValue = "\(providers.count) selected file(s). Stage a private copy, then review it in ShareCraft. Nothing is sent automatically."
            stageButton.isEnabled = true
        } catch {
            status.stringValue = "Select up to 32 local regular files. Folders, links and other content are not supported."
        }
    }

    @objc private func stage() {
        guard session == nil, !completed, !cleaning, !providers.isEmpty else { return }
        stageButton.isEnabled = false
        do {
            let current = try ShareProviderSession(root: ShareContainer.inbox())
            session = current
            let deadline = DispatchWorkItem { [weak self, weak current] in
                guard let self = self, let current = current, self.session === current else { return }
                self.fail(current, "Staging timed out. No batch was published.")
            }
            timeout = deadline
            DispatchQueue.main.asyncAfter(deadline: .now() + 120, execute: deadline)
            request(0, current)
        } catch {
            status.stringValue = "Private staging is unavailable or full. Check the signed application and pending batches."
            stageButton.isEnabled = true
        }
    }

    private func request(_ index: Int, _ current: ShareProviderSession) {
        guard session === current else { return }
        if index == providers.count {
            do {
                try current.publish(expected: providers.count)
                timeout?.cancel()
                timeout = nil
                session = nil
                completed = true
                status.stringValue = "Files staged privately. Open ShareCraft separately to review them."
                closeButton.title = "Done"
            } catch {
                fail(current, "Staging failed. No batch was published.")
            }
            return
        }
        status.stringValue = "Staging file \(index + 1) of \(providers.count)…"
        providers[index].loadItem(forTypeIdentifier: ShareInputPolicy.type, options: nil) { [weak self, weak current] item, error in
            guard let current = current else { return }
            let success: Bool
            do {
                guard error == nil, let url = item as? URL else {
                    throw ShareInputError.unsupported
                }
                try current.append(url, index: index)
                success = true
            } catch {
                success = false
            }
            DispatchQueue.main.async { [weak self] in
                guard let self = self, self.session === current else { return }
                if success { self.request(index + 1, current) }
                else { self.fail(current, "A file could not be staged or the selection exceeded the limit. No batch was published.") }
            }
        }
    }

    // Detach before cancelling so late callbacks cannot publish anything.
    private func fail(_ current: ShareProviderSession, _ message: String) {
        guard session === current else { return }
        detach(current) { [weak self] in
            self?.status.stringValue = message
            self?.stageButton.isEnabled = true
        }
    }

    private func detach(_ current: ShareProviderSession, completion: @escaping () -> Void) {
        session = nil
        timeout?.cancel()
        timeout = nil
        cleaning = true
        stageButton.isEnabled = false
        closeButton.isEnabled = false
        status.stringValue = "Discarding incomplete staging…"
        DispatchQueue.global(qos: .utility).async { [weak self] in
            current.cancel()
            DispatchQueue.main.async {
                self?.cleaning = false
                self?.closeButton.isEnabled = true
                completion()
            }
        }
    }

    @objc private func close() {
        guard !cleaning else { return }
        if completed {
            extensionContext?.completeRequest(returningItems: nil, completionHandler: nil)
        } else if let current = session {
            detach(current) { [weak self] in self?.cancelHost() }
        } else {
            cancelHost()
        }
    }

    private func cancelHost() {
        extensionContext?.cancelRequest(withError: NSError(domain: NSCocoaErrorDomain, code: NSUserCancelledError))
    }
}
