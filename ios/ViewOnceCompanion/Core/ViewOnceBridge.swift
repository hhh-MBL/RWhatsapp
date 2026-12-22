import Foundation
import Photos
import UserNotifications

/// Wraps the shared UniFFI Rust core (`rwhatsapp_android_ffi`, compiled as
/// `RWhatsappAndroidFFI.xcframework` for iOS) on a dedicated background queue.
/// All protocol, noise handshake, Signal encryption, and media decryption are
/// handled identically by the Rust core with the Android 13 companion profile.
@MainActor
final class ViewOnceBridge: ObservableObject {
    @Published var connectionLabel: String = "Disconnected"
    @Published var lastError: String?
    @Published var activePairCode: String?
    @Published var latestQrCode: String?

    let store: CaptureStore
    private let workerQueue = DispatchQueue(label: "com.rwhatsapp.viewonce.rust", qos: .userInitiated)
    private var core: ViewOnceCore?

    init(store: CaptureStore) {
        self.store = store
    }

    private func dbPath() -> String {
        store.sessionDir.appendingPathComponent("rwhatsapp_companion.db").path
    }

    private func ensureCore() throws -> ViewOnceCore {
        if let core { return core }
        let listener = ListenerAdapter(bridge: self)
        let instance = try ViewOnceCore(dbPath: dbPath(), listener: listener)
        core = instance
        return instance
    }

    func requestNotifications() {
        UNUserNotificationCenter.current().requestAuthorization(options: [.alert, .sound, .badge]) { _, _ in }
    }

    func connect() {
        workerQueue.async { [weak self] in
            guard let self else { return }
            Task { @MainActor in
                do {
                    let instance = try self.ensureCore()
                    self.workerQueue.async {
                        do {
                            try instance.connect()
                        } catch {
                            Task { @MainActor in self.lastError = error.localizedDescription }
                        }
                    }
                } catch {
                    self.lastError = error.localizedDescription
                }
            }
        }
    }

    func pairWithCode(phone: String) async throws -> String {
        let instance = try ensureCore()
        return try await withCheckedThrowingContinuation { cont in
            workerQueue.async {
                do {
                    let session = try instance.pairWithCode(phone: phone)
                    Task { @MainActor in
                        self.activePairCode = session.pairCode
                        self.lastError = nil
                    }
                    cont.resume(returning: session.pairCode)
                } catch {
                    cont.resume(throwing: error)
                }
            }
        }
    }

    func startQrPairing() {
        do {
            let instance = try ensureCore()
            workerQueue.async {
                try? instance.startQrPairing()
            }
        } catch {
            lastError = error.localizedDescription
        }
    }

    func disconnect() {
        let current = core
        workerQueue.async { current?.disconnect() }
    }

    func logout(purgeCaptures: Bool) {
        let current = core
        workerQueue.async {
            try? current?.logout()
        }
        store.setPaired(false)
        store.resetCaptureSinceNow()
        if purgeCaptures {
            store.purgeAllCaptures()
        }
        activePairCode = nil
        latestQrCode = nil
        connectionLabel = "Logged out"
    }

    fileprivate func handleStateChanged(state: ConnectionState, detail: String?) {
        switch state {
        case .disconnected: connectionLabel = "Disconnected"
        case .connecting: connectionLabel = "Connecting…"
        case .connected: connectionLabel = "Connected"
        case .paired:
            connectionLabel = "Connected"
            store.setPaired(true)
        case .loggedOut:
            connectionLabel = "Logged out"
            store.setPaired(false)
        }
        if let detail, !detail.isEmpty { lastError = detail }
    }

    fileprivate func handlePairResult(result: PairResult) {
        if result.success {
            store.setPaired(true)
            lastError = nil
        } else {
            lastError = result.error ?? "Pairing failed"
        }
    }

    fileprivate func handleQrFrame(frame: QrFrame) {
        latestQrCode = frame.code
    }

    fileprivate func handleViewOnceArrived(event: ViewOnceArrivedEvent) {
        // Future-only, keyed captures (same fast behavior as Android).
        if event.isStub { return }
        if event.timestampMs < store.captureSinceMs - 60_000 { return }

        let key = "\(event.chatJid)|\(event.messageId)"
        if store.captures.contains(where: { $0.id == key && $0.state == .stored }) { return }

        let displayName = event.chatName?.isEmpty == false ? event.chatName! :
            (event.senderName?.isEmpty == false ? event.senderName! : CaptureStore.redactJid(event.chatJid))
        store.upsertChat(jid: event.chatJid, name: displayName)

        let kind: CaptureKind
        switch event.kind {
        case .image: kind = .image
        case .video: kind = .video
        case .audio: kind = .audio
        case .doc: kind = .doc
        }

        let item = CaptureItem(
            id: key,
            chatJid: event.chatJid,
            messageId: event.messageId,
            kind: kind,
            mimeType: event.mimeType,
            timestampMs: event.timestampMs,
            sizeBytes: 0,
            localFileName: nil,
            sha256Hex: nil,
            state: .pending,
            error: nil,
            durationSecs: event.durationSecs.map(Int.init),
            waveform: event.waveform
        )
        store.upsertCapture(item)

        guard store.autoArchive else { return }
        archiveItem(item, event: event, displayName: displayName)
    }

    func retryDownload(item: CaptureItem) {
        guard let instance = core else { return }
        let fileName = "capture_\(UUID().uuidString).\(item.kind.defaultExtension)"
        let destURL = store.mediaDir.appendingPathComponent(fileName)
        var pending = item
        pending.state = .pending
        pending.error = nil
        store.upsertCapture(pending)
        let displayName = store.chatName(for: item.chatJid)
        workerQueue.async { [weak self] in
            guard let self else { return }
            do {
                let res = try instance.downloadMediaById(
                    chatJid: item.chatJid,
                    msgId: item.messageId,
                    destPath: destURL.path
                )
                Task { @MainActor in
                    var stored = item
                    stored.localFileName = fileName
                    stored.sizeBytes = Int64(res.sizeBytes)
                    stored.sha256Hex = res.sha256Hex
                    stored.state = .stored
                    stored.error = nil
                    self.store.upsertCapture(stored)
                    self.postNotification(chatName: displayName, kind: item.kind, chatJid: item.chatJid)
                    if self.store.markAsPlayed { self.sendPlayed(chatJid: item.chatJid, msgId: item.messageId) }
                }
            } catch {
                Task { @MainActor in
                    var failed = item
                    failed.state = .failed
                    failed.error = error.localizedDescription
                    self.store.upsertCapture(failed)
                }
            }
        }
    }

    private func archiveItem(_ item: CaptureItem, event: ViewOnceArrivedEvent, displayName: String) {
        let fileName = "capture_\(UUID().uuidString).\(item.kind.defaultExtension)"
        let destURL = store.mediaDir.appendingPathComponent(fileName)

        if let bytes = event.inlineBytes, !bytes.isEmpty {
            let data = Data(bytes)
            do {
                try data.write(to: destURL, options: [.atomic, .completeFileProtectionUnlessOpen])
                var stored = item
                stored.localFileName = fileName
                stored.sizeBytes = Int64(data.count)
                stored.state = .stored
                store.upsertCapture(stored)
                postNotification(chatName: displayName, kind: item.kind, chatJid: item.chatJid)
                if store.markAsPlayed { sendPlayed(chatJid: item.chatJid, msgId: item.messageId) }
                return
            } catch {
                // Fall through to downloadRequest if inline write failed.
            }
        }

        guard let req = event.downloadRequest, let instance = core else { return }
        workerQueue.async { [weak self] in
            guard let self else { return }
            do {
                let res: MediaDownloadResult
                do {
                    res = try instance.downloadAndDecryptMedia(req: req, destPath: destURL.path)
                } catch let firstErr {
                    let msg = firstErr.localizedDescription.lowercased()
                    if msg.contains("403") || msg.contains("410") || msg.contains("expired") || msg.contains("rejected") {
                        // Auto-refresh expired CDN path via primary phone's media_reupload (Android parity).
                        res = try instance.downloadMediaById(
                            chatJid: item.chatJid,
                            msgId: item.messageId,
                            destPath: destURL.path
                        )
                    } else {
                        throw firstErr
                    }
                }
                Task { @MainActor in
                    var stored = item
                    stored.localFileName = fileName
                    stored.sizeBytes = Int64(res.sizeBytes)
                    stored.sha256Hex = res.sha256Hex
                    stored.state = .stored
                    self.store.upsertCapture(stored)
                    self.postNotification(chatName: displayName, kind: item.kind, chatJid: item.chatJid)
                    if self.store.markAsPlayed { self.sendPlayed(chatJid: item.chatJid, msgId: item.messageId) }
                }
            } catch {
                Task { @MainActor in
                    var failed = item
                    failed.state = .failed
                    failed.error = error.localizedDescription
                    self.store.upsertCapture(failed)
                }
            }
        }
    }

    private func sendPlayed(chatJid: String, msgId: String) {
        guard let instance = core else { return }
        workerQueue.async {
            try? instance.sendPlayedReceipt(chatJid: chatJid, msgId: msgId)
        }
    }

    private func postNotification(chatName: String, kind: CaptureKind, chatJid: String) {
        guard store.chats.first(where: { $0.jid == chatJid })?.notifyEnabled ?? true else { return }
        let content = UNMutableNotificationContent()
        content.title = chatName
        switch kind {
        case .image: content.body = "Photo archived"
        case .video: content.body = "Video archived"
        case .audio: content.body = "Voice message archived"
        case .doc: content.body = "Document archived"
        }
        content.sound = .default
        let req = UNNotificationRequest(identifier: UUID().uuidString, content: content, trigger: nil)
        UNUserNotificationCenter.current().add(req)
    }
}

private final class ListenerAdapter: ViewOnceEventListener, @unchecked Sendable {
    private weak var bridge: ViewOnceBridge?

    init(bridge: ViewOnceBridge) {
        self.bridge = bridge
    }

    func onViewOnceArrived(event: ViewOnceArrivedEvent) {
        Task { @MainActor in self.bridge?.handleViewOnceArrived(event: event) }
    }

    func onStateChanged(state: ConnectionState, detail: String?) {
        Task { @MainActor in self.bridge?.handleStateChanged(state: state, detail: detail) }
    }

    func onPairResult(result: PairResult) {
        Task { @MainActor in self.bridge?.handlePairResult(result: result) }
    }

    func onQrFrame(frame: QrFrame) {
        Task { @MainActor in self.bridge?.handleQrFrame(frame: frame) }
    }
}
