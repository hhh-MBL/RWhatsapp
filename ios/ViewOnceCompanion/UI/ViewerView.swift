import AVKit
import Photos
import SwiftUI
import UIKit

struct ViewerView: View {
    @EnvironmentObject private var store: CaptureStore
    @Environment(\.dismiss) private var dismiss

    let initialId: String
    let onRevealInChat: (String) -> Void

    @State private var currentId: String
    @State private var toast: String?
    @State private var chromeVisible = true

    init(initialId: String, onRevealInChat: @escaping (String) -> Void) {
        self.initialId = initialId
        self.onRevealInChat = onRevealInChat
        _currentId = State(initialValue: initialId)
    }

    private var stored: [CaptureItem] {
        store.captures.filter { $0.state == .stored && store.localURL(for: $0) != nil }
    }

    private var currentItem: CaptureItem? {
        stored.first(where: { $0.id == currentId }) ?? stored.first
    }

    var body: some View {
        NavigationStack {
            ZStack {
                Color.black.ignoresSafeArea()
                if stored.isEmpty {
                    Text("No stored media")
                        .foregroundStyle(.white)
                } else {
                    TabView(selection: $currentId) {
                        ForEach(stored) { item in
                            if let url = store.localURL(for: item) {
                                ViewerPage(item: item, url: url) {
                                    withAnimation(.easeInOut(duration: 0.2)) {
                                        chromeVisible.toggle()
                                    }
                                }
                                .tag(item.id)
                            }
                        }
                    }
                    .tabViewStyle(.page(indexDisplayMode: .never))
                }

                if let toast {
                    VStack {
                        Spacer()
                        Text(toast)
                            .font(.footnote.weight(.medium))
                            .foregroundStyle(.white)
                            .padding(.horizontal, 16)
                            .padding(.vertical, 10)
                            .background(.ultraThinMaterial, in: Capsule())
                            .padding(.bottom, 28)
                    }
                    .transition(.opacity.combined(with: .move(edge: .bottom)))
                }
            }
            .navigationTitle(currentItem.map { store.chatName(for: $0.chatJid) } ?? "Viewer")
            .navigationBarTitleDisplayMode(.inline)
            .toolbarBackground(.visible, for: .navigationBar, .bottomBar)
            .toolbar(chromeVisible ? .visible : .hidden, for: .navigationBar, .bottomBar)
            .preferredColorScheme(.dark)
            .toolbar {
                ToolbarItem(placement: .topBarLeading) {
                    Button("Done") { dismiss() }
                }
                ToolbarItem(placement: .topBarTrailing) {
                    if let currentItem {
                        Button {
                            onRevealInChat(currentItem.chatJid)
                        } label: {
                            Image(systemName: "bubble.left.fill")
                        }
                    }
                }
                ToolbarItemGroup(placement: .bottomBar) {
                    if let currentItem, let url = store.localURL(for: currentItem) {
                        Button {
                            saveToPhotos(item: currentItem, url: url)
                        } label: {
                            Label("Save", systemImage: "square.and.arrow.down")
                                .labelStyle(.titleAndIcon)
                                .font(.caption)
                        }
                        Spacer()
                        Button {
                            copyItem(item: currentItem, url: url)
                        } label: {
                            Label("Copy", systemImage: "doc.on.doc")
                                .labelStyle(.titleAndIcon)
                                .font(.caption)
                        }
                        Spacer()
                        ShareLink(item: url) {
                            Label("Share", systemImage: "square.and.arrow.up")
                                .labelStyle(.titleAndIcon)
                                .font(.caption)
                        }
                    }
                }
            }
        }
    }

    private func saveToPhotos(item: CaptureItem, url: URL) {
        guard item.kind == .image || item.kind == .video else {
            showToast("Use Share → Save to Files for audio/docs")
            return
        }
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
                if ok {
                    UINotificationFeedbackGenerator().notificationOccurred(.success)
                }
                showToast(ok ? "Saved to Photos" : "Save failed")
            }
        }
    }

    private func copyItem(item: CaptureItem, url: URL) {
        if item.kind == .image, let img = UIImage(contentsOfFile: url.path) {
            UIPasteboard.general.image = img
            UINotificationFeedbackGenerator().notificationOccurred(.success)
            showToast("Image copied")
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

private struct ViewerPage: View {
    let item: CaptureItem
    let url: URL
    let onTap: () -> Void

    @State private var scale: CGFloat = 1.0
    @State private var lastScale: CGFloat = 1.0
    @State private var offset: CGSize = .zero
    @State private var lastOffset: CGSize = .zero

    var body: some View {
        switch item.kind {
        case .image:
            if let img = UIImage(contentsOfFile: url.path) {
                Image(uiImage: img)
                    .resizable()
                    .scaledToFit()
                    .scaleEffect(scale)
                    .offset(offset)
                    .gesture(
                        MagnificationGesture()
                            .onChanged { value in
                                scale = min(max(lastScale * value, 1.0), 5.0)
                            }
                            .onEnded { _ in
                                if scale < 1.1 {
                                    withAnimation(.spring(duration: 0.25)) {
                                        scale = 1.0
                                        offset = .zero
                                    }
                                    lastScale = 1.0
                                    lastOffset = .zero
                                } else {
                                    lastScale = scale
                                }
                            }
                    )
                    .simultaneousGesture(
                        scale > 1.05 ? DragGesture()
                            .onChanged { value in
                                offset = CGSize(
                                    width: lastOffset.width + value.translation.width,
                                    height: lastOffset.height + value.translation.height
                                )
                            }
                            .onEnded { _ in lastOffset = offset }
                        : nil
                    )
                    .onTapGesture(count: 2) {
                        withAnimation(.spring(duration: 0.25)) {
                            if scale > 1.1 {
                                scale = 1.0
                                lastScale = 1.0
                                offset = .zero
                                lastOffset = .zero
                            } else {
                                scale = 2.5
                                lastScale = 2.5
                            }
                        }
                    }
                    .onTapGesture(count: 1, perform: onTap)
            }
        case .video:
            VideoPlayer(player: AVPlayer(url: url))
        case .audio:
            AudioWaveformView(url: url, waveform: item.waveform)
        case .doc:
            VStack(spacing: 12) {
                Image(systemName: "doc.fill")
                    .font(.system(size: 54))
                    .foregroundStyle(.white)
                Text(url.lastPathComponent)
                    .foregroundStyle(.white)
                    .font(.subheadline)
            }
        }
    }
}

private struct AudioWaveformView: View {
    let url: URL
    let waveform: [UInt8]?
    @State private var player: AVPlayer?
    @State private var isPlaying = false

    private var bars: [CGFloat] {
        if let waveform, !waveform.isEmpty {
            return waveform.map { CGFloat(max(4, min(100, Int($0)))) / 100.0 }
        }
        return Array(repeating: 0.35, count: 32)
    }

    var body: some View {
        VStack(spacing: 24) {
            HStack(spacing: 3) {
                ForEach(Array(bars.enumerated()), id: \.offset) { _, amp in
                    Capsule()
                        .fill(Color.accentColor)
                        .frame(width: 4, height: max(8, amp * 88))
                }
            }
            .frame(height: 96)

            Button {
                UIImpactFeedbackGenerator(style: .light).impactOccurred()
                if player == nil {
                    player = AVPlayer(url: url)
                }
                if isPlaying {
                    player?.pause()
                    isPlaying = false
                } else {
                    player?.play()
                    isPlaying = true
                }
            } label: {
                Image(systemName: isPlaying ? "pause.circle.fill" : "play.circle.fill")
                    .font(.system(size: 60))
                    .foregroundStyle(.white)
            }

            Text("Raw .ogg/Opus voice notes: use Share → VLC or Files if AVPlayer cannot play.")
                .font(.caption2)
                .foregroundStyle(.white.opacity(0.65))
                .multilineTextAlignment(.center)
                .padding(.horizontal, 24)
        }
        .onDisappear {
            player?.pause()
            player = nil
        }
    }
}
