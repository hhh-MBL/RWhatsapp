import Foundation
import SwiftUI

enum CaptureKind: String, Codable {
    case image = "IMAGE"
    case video = "VIDEO"
    case audio = "AUDIO"
    case doc = "DOC"

    var defaultExtension: String {
        switch self {
        case .image: return "jpg"
        case .video: return "mp4"
        case .audio: return "ogg"
        case .doc: return "bin"
        }
    }
}

enum CaptureState: String, Codable {
    case pending = "PENDING"
    case stored = "STORED"
    case failed = "FAILED"
}

struct CaptureItem: Identifiable, Codable, Equatable {
    let id: String // "\(chatJid)|\(messageId)"
    let chatJid: String
    let messageId: String
    let kind: CaptureKind
    let mimeType: String
    let timestampMs: Int64
    var sizeBytes: Int64
    var localFileName: String?
    var sha256Hex: String?
    var state: CaptureState
    var error: String?
    var durationSecs: Int?
    var waveform: [UInt8]?
}

struct ChatInfo: Identifiable, Codable, Equatable {
    var id: String { jid }
    let jid: String
    var displayName: String
    var notifyEnabled: Bool
}

@MainActor
final class CaptureStore: ObservableObject {
    @Published var captures: [CaptureItem] = []
    @Published var chats: [ChatInfo] = []
    @Published var isPaired: Bool
    @Published var autoArchive: Bool
    @Published var markAsPlayed: Bool
    @Published var captureSinceMs: Int64

    private let defaults = UserDefaults.standard
    private let fm = FileManager.default

    let mediaDir: URL
    let sessionDir: URL
    private let indexURL: URL

    init() {
        let support = fm.urls(for: .applicationSupportDirectory, in: .userDomainMask)[0]
        sessionDir = support.appendingPathComponent("session", isDirectory: true)
        mediaDir = support.appendingPathComponent("media", isDirectory: true)
        indexURL = support.appendingPathComponent("archive_index.json")

        try? fm.createDirectory(at: sessionDir, withIntermediateDirectories: true)
        try? fm.createDirectory(at: mediaDir, withIntermediateDirectories: true)
        try? fm.setAttributes([.protectionKey: FileProtectionType.completeUnlessOpen], ofItemAtPath: sessionDir.path)
        try? fm.setAttributes([.protectionKey: FileProtectionType.completeUnlessOpen], ofItemAtPath: mediaDir.path)

        isPaired = defaults.bool(forKey: "is_paired")
        autoArchive = defaults.object(forKey: "auto_archive") as? Bool ?? true
        markAsPlayed = defaults.bool(forKey: "mark_as_played")

        let storedSince = Int64(defaults.double(forKey: "capture_since_ms"))
        if storedSince > 0 {
            captureSinceMs = storedSince
        } else {
            let now = Int64(Date().timeIntervalSince1970 * 1000)
            captureSinceMs = now
            defaults.set(Double(now), forKey: "capture_since_ms")
        }

        load()
    }

    var totalStoredBytes: Int64 {
        captures.filter { $0.state == .stored }.reduce(0) { $0 + $1.sizeBytes }
    }

    func localURL(for item: CaptureItem) -> URL? {
        guard let name = item.localFileName else { return nil }
        return mediaDir.appendingPathComponent(name)
    }

    func setPaired(_ paired: Bool) {
        isPaired = paired
        defaults.set(paired, forKey: "is_paired")
    }

    func setAutoArchive(_ enabled: Bool) {
        autoArchive = enabled
        defaults.set(enabled, forKey: "auto_archive")
    }

    func setMarkAsPlayed(_ enabled: Bool) {
        markAsPlayed = enabled
        defaults.set(enabled, forKey: "mark_as_played")
    }

    func resetCaptureSinceNow() {
        let now = Int64(Date().timeIntervalSince1970 * 1000)
        captureSinceMs = now
        defaults.set(Double(now), forKey: "capture_since_ms")
    }

    func upsertChat(jid: String, name: String) {
        if let idx = chats.firstIndex(where: { $0.jid == jid }) {
            if !name.isEmpty { chats[idx].displayName = name }
        } else {
            chats.append(ChatInfo(jid: jid, displayName: name, notifyEnabled: true))
        }
        save()
    }

    func setChatNotify(jid: String, enabled: Bool) {
        if let idx = chats.firstIndex(where: { $0.jid == jid }) {
            chats[idx].notifyEnabled = enabled
            save()
        }
    }

    func chatName(for jid: String) -> String {
        chats.first(where: { $0.jid == jid })?.displayName ?? Self.redactJid(jid)
    }

    func upsertCapture(_ item: CaptureItem) {
        if let idx = captures.firstIndex(where: { $0.id == item.id }) {
            if captures[idx].state == .stored { return }
            captures[idx] = item
        } else {
            captures.insert(item, at: 0)
            captures.sort { $0.timestampMs > $1.timestampMs }
        }
        save()
    }

    func purgeAllCaptures() {
        captures.removeAll()
        chats.removeAll()
        if let files = try? fm.contentsOfDirectory(at: mediaDir, includingPropertiesForKeys: nil) {
            for url in files { try? fm.removeItem(at: url) }
        }
        save()
    }

    private struct IndexPayload: Codable {
        let captures: [CaptureItem]
        let chats: [ChatInfo]
    }

    private func load() {
        guard let data = try? Data(contentsOf: indexURL),
              let decoded = try? JSONDecoder().decode(IndexPayload.self, from: data) else {
            return
        }
        captures = decoded.captures.sorted { $0.timestampMs > $1.timestampMs }
        chats = decoded.chats
    }

    private func save() {
        let payload = IndexPayload(captures: captures, chats: chats)
        if let data = try? JSONEncoder().encode(payload) {
            try? data.write(to: indexURL, options: [.atomic, .completeFileProtectionUnlessOpen])
        }
    }

    static func redactJid(_ jid: String) -> String {
        let parts = jid.split(separator: "@")
        guard parts.count == 2 else { return "[redacted]" }
        let tail = String(parts[0].suffix(4))
        return "***\(tail)@\(parts[1])"
    }
}
