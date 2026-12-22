import SwiftUI

struct SettingsView: View {
    @EnvironmentObject private var store: CaptureStore
    @EnvironmentObject private var bridge: ViewOnceBridge
    @Environment(\.dismiss) private var dismiss

    @State private var showLogoutConfirm = false
    @State private var purgeOnLogout = false

    var body: some View {
        NavigationStack {
            Form {
                Section("Archiving") {
                    Toggle("Auto-archive view-once", isOn: Binding(
                        get: { store.autoArchive },
                        set: { store.setAutoArchive($0) }
                    ))
                    Toggle("Mark as played", isOn: Binding(
                        get: { store.markAsPlayed },
                        set: { store.setMarkAsPlayed($0) }
                    ))
                }

                Section("Storage") {
                    LabeledContent("Archive storage used", value: formatBytes(store.totalStoredBytes))
                }

                if !store.chats.isEmpty {
                    Section("Per-chat notifications") {
                        ForEach(store.chats) { chat in
                            Toggle(chat.displayName, isOn: Binding(
                                get: { chat.notifyEnabled },
                                set: { store.setChatNotify(jid: chat.jid, enabled: $0) }
                            ))
                        }
                    }
                }

                Section {
                    Button("Log out & unlink device", role: .destructive) {
                        showLogoutConfirm = true
                    }
                }
            }
            .navigationTitle("Settings")
            .toolbar {
                ToolbarItem(placement: .topBarTrailing) {
                    Button("Done") { dismiss() }
                }
            }
            .confirmationDialog("Log out?", isPresented: $showLogoutConfirm) {
                Button("Log out (keep saved captures)", role: .destructive) {
                    bridge.logout(purgeCaptures: false)
                    dismiss()
                }
                Button("Log out & purge saved captures", role: .destructive) {
                    bridge.logout(purgeCaptures: true)
                    dismiss()
                }
                Button("Cancel", role: .cancel) {}
            }
        }
    }

    private func formatBytes(_ bytes: Int64) -> String {
        if bytes < 1024 { return "\(bytes) B" }
        if bytes < 1024 * 1024 { return "\(bytes / 1024) KB" }
        return String(format: "%.1f MB", Double(bytes) / (1024.0 * 1024.0))
    }
}
