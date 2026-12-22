import Photos
import SwiftUI
import UIKit

struct CaptureGridView: View {
    @EnvironmentObject private var store: CaptureStore
    @EnvironmentObject private var bridge: ViewOnceBridge

    @State private var filterChatJid: String?
    @State private var selectedItem: CaptureItem?
    @State private var showSettings = false
    @State private var toast: String?

    private let columns = [GridItem(.adaptive(minimum: 112), spacing: 6)]

    private var filtered: [CaptureItem] {
        guard let filterChatJid else { return store.captures }
        return store.captures.filter { $0.chatJid == filterChatJid }
    }

    private var grouped: [(String, [CaptureItem])] {
        let fmt = DateFormatter()
        fmt.dateStyle = .medium
        fmt.timeStyle = .none
        let dict = Dictionary(grouping: filtered) { item in
            let date = Date(timeIntervalSince1970: Double(item.timestampMs) / 1000.0)
            return "\(store.chatName(for: item.chatJid)) · \(fmt.string(from: date))"
        }
        return dict.sorted { lhs, rhs in
            (lhs.value.first?.timestampMs ?? 0) > (rhs.value.first?.timestampMs ?? 0)
        }
    }

    var body: some View {
        NavigationStack {
            ZStack {
                Color(.systemGroupedBackground).ignoresSafeArea()

                if filtered.isEmpty {
                    VStack(spacing: 12) {
                        Image(systemName: "lock.open.display")
                            .font(.system(size: 46))
                            .foregroundStyle(.tint)
                        Text("Ready for new view-once media")
                            .font(.title3.weight(.semibold))
                        Text("Any new view-once photo, video, voice note, or document sent in any chat will be archived here automatically.")
                            .font(.subheadline)
                            .foregroundStyle(.secondary)
                            .multilineTextAlignment(.center)
                    }
                    .padding(28)
                    .background(Color(.secondarySystemGroupedBackground), in: RoundedRectangle(cornerRadius: 20))
                    .padding(24)
                } else {
                    ScrollView {
                        VStack(spacing: 10) {
                            if filterChatJid != nil {
                                Button {
                                    withAnimation(.spring(duration: 0.25)) { filterChatJid = nil }
                                } label: {
                                    Label("Filtered to chat · Show all", systemImage: "xmark.circle.fill")
                                        .font(.caption.weight(.medium))
                                }
                                .buttonStyle(.bordered)
                                .clipShape(Capsule())
                                .padding(.top, 6)
                            }

                            LazyVGrid(columns: columns, spacing: 6) {
                                ForEach(grouped, id: \.0) { header, items in
                                    Section {
                                        ForEach(items) { item in
                                            CaptureTile(
                                                item: item,
                                                onOpen: {
                                                    UIImpactFeedbackGenerator(style: .light).impactOccurred()
                                                    selectedItem = item
                                                },
                                                onSave: { saveToPhotos(item) },
                                                onCopy: { copyItem(item) },
                                                onRevealInChat: {
                                                    withAnimation { filterChatJid = item.chatJid }
                                                }
                                            )
                                        }
                                    } header: {
                                        Text(header)
                                            .font(.subheadline.weight(.semibold))
                                            .foregroundStyle(.primary)
                                            .frame(maxWidth: .infinity, alignment: .leading)
                                            .padding(.top, 10)
                                            .padding(.bottom, 2)
                                    }
                                }
                            }
                            .padding(.horizontal, 12)
                            .padding(.bottom, 24)
                        }
                    }
                }

                if let toast {
                    VStack {
                        Spacer()
                        Text(toast)
                            .font(.footnote.weight(.medium))
                            .padding(.horizontal, 16)
                            .padding(.vertical, 10)
                            .background(.ultraThinMaterial, in: Capsule())
                            .shadow(radius: 6)
                            .padding(.bottom, 20)
                    }
                    .transition(.move(edge: .bottom).combined(with: .opacity))
                }
            }
            .navigationTitle("ViewOnce Archive")
            .toolbar {
                ToolbarItem(placement: .topBarLeading) {
                    statusPill
                }
                ToolbarItem(placement: .topBarTrailing) {
                    Button {
                        showSettings = true
                    } label: {
                        Image(systemName: "gearshape.fill")
                    }
                }
            }
            .sheet(isPresented: $showSettings) {
                SettingsView()
            }
            .fullScreenCover(item: $selectedItem) { item in
                ViewerView(
                    initialId: item.id,
                    onRevealInChat: { jid in
                        filterChatJid = jid
                        selectedItem = nil
                    }
                )
            }
        }
    }

    private var statusPill: some View {
        let color: Color = {
            switch bridge.connectionLabel {
            case "Connected": return .green
            case "Connecting…": return .orange
            default: return .gray
            }
        }()
        return HStack(spacing: 6) {
            Circle().fill(color).frame(width: 8, height: 8)
            Text(bridge.connectionLabel)
                .font(.caption.weight(.medium))
                .foregroundStyle(.secondary)
        }
        .padding(.horizontal, 10)
        .padding(.vertical, 4)
        .background(Color(.tertiarySystemFill), in: Capsule())
    }

    private func saveToPhotos(_ item: CaptureItem) {
        guard let url = store.localURL(for: item) else { return }
        PHPhotoLibrary.requestAuthorization(for: .addOnly) { status in
            guard status == .authorized || status == .limited else {
                showToast("Allow Photos access in Settings")
                return
            }
            PHPhotoLibrary.shared().performChanges({
                if item.kind == .image, let img = UIImage(contentsOfFile: url.path) {
                    PHAssetChangeRequest.creationRequestForAsset(from: img)
                } else if item.kind == .video {
                    PHAssetChangeRequest.creationRequestForAssetFromVideo(atFileURL: url)
                }
            }) { ok, _ in
                showToast(ok ? "Saved to Photos" : "Save failed")
            }
        }
    }

    private func copyItem(_ item: CaptureItem) {
        guard let url = store.localURL(for: item) else { return }
        if item.kind == .image, let img = UIImage(contentsOfFile: url.path) {
            UIPasteboard.general.image = img
            UINotificationFeedbackGenerator().notificationOccurred(.success)
            showToast("Copied to clipboard")
        } else if let data = try? Data(contentsOf: url) {
            UIPasteboard.general.setData(data, forPasteboardType: item.mimeType)
            UINotificationFeedbackGenerator().notificationOccurred(.success)
            showToast("File copied")
        }
    }

    private func showToast(_ msg: String) {
        DispatchQueue.main.async {
            withAnimation { toast = msg }
            DispatchQueue.main.asyncAfter(deadline: .now() + 1.8) {
                if toast == msg { withAnimation { toast = nil } }
            }
        }
    }
}

private enum ThumbnailCache {
    static let shared: NSCache<NSString, UIImage> = {
        let c = NSCache<NSString, UIImage>()
        c.countLimit = 250
        return c
    }()

    static func cached(for url: URL) -> UIImage? {
        shared.object(forKey: url.path as NSString)
    }

    static func loadAsync(url: URL, completion: @escaping (UIImage?) -> Void) {
        let key = url.path as NSString
        if let hit = shared.object(forKey: key) {
            completion(hit)
            return
        }
        DispatchQueue.global(qos: .userInitiated).async {
            guard let full = UIImage(contentsOfFile: url.path) else {
                DispatchQueue.main.async { completion(nil) }
                return
            }
            let maxDim: CGFloat = 320
            let scale = min(1.0, maxDim / max(full.size.width, full.size.height))
            let target = CGSize(width: max(1, full.size.width * scale), height: max(1, full.size.height * scale))
            let thumb = UIGraphicsImageRenderer(size: target).image { _ in
                full.draw(in: CGRect(origin: .zero, size: target))
            }
            shared.setObject(thumb, forKey: key)
            DispatchQueue.main.async { completion(thumb) }
        }
    }
}

private struct CaptureTile: View {
    @EnvironmentObject private var store: CaptureStore
    @EnvironmentObject private var bridge: ViewOnceBridge
    let item: CaptureItem
    let onOpen: () -> Void
    let onSave: () -> Void
    let onCopy: () -> Void
    let onRevealInChat: () -> Void

    @State private var thumb: UIImage?

    var body: some View {
        ZStack {
            Color(.secondarySystemGroupedBackground)
            switch item.state {
            case .stored:
                if item.kind == .image {
                    if let img = thumb {
                        Image(uiImage: img)
                            .resizable()
                            .scaledToFill()
                    } else {
                        ProgressView().scaleEffect(0.8)
                    }
                } else if item.kind == .video {
                    VStack(spacing: 4) {
                        Image(systemName: "play.circle.fill")
                            .font(.system(size: 36))
                            .foregroundStyle(.tint)
                        Text("VIDEO")
                            .font(.caption2.weight(.semibold))
                            .foregroundStyle(.secondary)
                    }
                } else if item.kind == .audio {
                    VStack(spacing: 4) {
                        Image(systemName: "waveform")
                            .font(.system(size: 30))
                            .foregroundStyle(.tint)
                        Text("VOICE")
                            .font(.caption2.weight(.semibold))
                            .foregroundStyle(.secondary)
                    }
                } else {
                    VStack(spacing: 4) {
                        Image(systemName: "doc.fill")
                            .font(.system(size: 30))
                            .foregroundStyle(.tint)
                        Text("DOC")
                            .font(.caption2.weight(.semibold))
                            .foregroundStyle(.secondary)
                    }
                }
            case .pending:
                ProgressView()
            case .failed:
                VStack(spacing: 4) {
                    Image(systemName: "exclamationmark.triangle.fill")
                        .foregroundStyle(.red)
                    Text(item.error ?? "Failed")
                        .font(.caption2)
                        .lineLimit(2)
                        .multilineTextAlignment(.center)
                    Button("Retry") {
                        bridge.retryDownload(item: item)
                    }
                    .font(.caption2.bold())
                }
                .padding(6)
            }
        }
        .aspectRatio(1, contentMode: .fit)
        .clipShape(RoundedRectangle(cornerRadius: 12))
        .contentShape(RoundedRectangle(cornerRadius: 12))
        .onTapGesture {
            if item.state == .stored { onOpen() }
        }
        .contextMenu {
            if item.state == .stored {
                Button(action: onOpen) { Label("Open", systemImage: "eye") }
                if item.kind == .image || item.kind == .video {
                    Button(action: onSave) { Label("Save to Photos", systemImage: "square.and.arrow.down") }
                }
                Button(action: onCopy) { Label("Copy", systemImage: "doc.on.doc") }
                if let url = store.localURL(for: item) {
                    ShareLink(item: url) { Label("Share", systemImage: "square.and.arrow.up") }
                }
                Button(action: onRevealInChat) { Label("Show only this chat", systemImage: "bubble.left") }
            }
        }
        .onAppear {
            if item.state == .stored && item.kind == .image,
               let url = store.localURL(for: item) {
                if let hit = ThumbnailCache.cached(for: url) {
                    thumb = hit
                } else {
                    ThumbnailCache.loadAsync(url: url) { loaded in
                        thumb = loaded
                    }
                }
            }
        }
    }
}
