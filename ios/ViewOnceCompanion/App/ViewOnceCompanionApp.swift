import SwiftUI

@main
struct ViewOnceCompanionApp: App {
    @StateObject private var store = CaptureStore()
    @StateObject private var bridge: ViewOnceBridge
    @Environment(\.scenePhase) private var scenePhase

    init() {
        let store = CaptureStore()
        _store = StateObject(wrappedValue: store)
        _bridge = StateObject(wrappedValue: ViewOnceBridge(store: store))
    }

    var body: some Scene {
        WindowGroup {
            Group {
                if store.isPaired {
                    CaptureGridView()
                } else {
                    PairingView()
                }
            }
            .environmentObject(store)
            .environmentObject(bridge)
            .onAppear {
                bridge.requestNotifications()
                if store.isPaired {
                    bridge.connect()
                }
            }
            .onChange(of: scenePhase) { phase in
                if phase == .active && store.isPaired {
                    bridge.connect()
                }
            }
        }
    }
}
