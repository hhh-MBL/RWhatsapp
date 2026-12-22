import CoreImage.CIFilterBuiltins
import SwiftUI
import UIKit

struct PairingView: View {
    @EnvironmentObject private var bridge: ViewOnceBridge
    @State private var mode = 0
    @State private var phoneInput = ""
    @State private var isLoading = false
    @State private var localError: String?
    @State private var copiedCode = false
    @FocusState private var phoneFocused: Bool

    var body: some View {
        NavigationStack {
            ScrollView {
                VStack(spacing: 20) {
                    VStack(spacing: 8) {
                        Image(systemName: "photo.on.rectangle.angled")
                            .font(.system(size: 44))
                            .foregroundStyle(.tint)
                            .padding(.top, 8)
                        Text("Link your WhatsApp")
                            .font(.title2.bold())
                        Text("Pairs as an Android 13 companion so every new view-once photo, video, voice note, and document saves here automatically — without marking it opened on your main phone.")
                            .font(.subheadline)
                            .foregroundStyle(.secondary)
                            .multilineTextAlignment(.center)
                    }
                    .padding(.horizontal, 8)

                    Picker("Link method", selection: $mode) {
                        Text("Pair Code").tag(0)
                        Text("QR Code").tag(1)
                    }
                    .pickerStyle(.segmented)
                    .onChange(of: mode) { newValue in
                        if newValue == 1 {
                            phoneFocused = false
                            bridge.startQrPairing()
                        }
                    }

                    if mode == 0 {
                        VStack(spacing: 12) {
                            TextField("Phone number (e.g. 0501234567)", text: $phoneInput)
                                .keyboardType(.phonePad)
                                .textContentType(.telephoneNumber)
                                .focused($phoneFocused)
                                .padding(14)
                                .background(Color(.secondarySystemGroupedBackground), in: RoundedRectangle(cornerRadius: 14))

                            Button {
                                phoneFocused = false
                                localError = nil
                                copiedCode = false
                                isLoading = true
                                let normalized = normalizePhone(phoneInput)
                                Task {
                                    do {
                                        _ = try await bridge.pairWithCode(phone: normalized)
                                        UINotificationFeedbackGenerator().notificationOccurred(.success)
                                    } catch {
                                        localError = error.localizedDescription
                                        UINotificationFeedbackGenerator().notificationOccurred(.error)
                                    }
                                    isLoading = false
                                }
                            } label: {
                                Group {
                                    if isLoading {
                                        ProgressView().tint(.white)
                                    } else {
                                        Text("Get Pairing Code").font(.headline)
                                    }
                                }
                                .frame(maxWidth: .infinity)
                                .frame(height: 50)
                            }
                            .buttonStyle(.borderedProminent)
                            .clipShape(RoundedRectangle(cornerRadius: 14))
                            .disabled(isLoading || phoneInput.trimmingCharacters(in: .whitespaces).isEmpty)

                            if let code = bridge.activePairCode {
                                VStack(spacing: 12) {
                                    Text("Your Pairing Code")
                                        .font(.caption.weight(.semibold))
                                        .foregroundStyle(.secondary)
                                    Text(formatCode(code))
                                        .font(.system(size: 36, weight: .bold, design: .monospaced))
                                        .textSelection(.enabled)

                                    Button {
                                        UIPasteboard.general.string = code
                                        UIImpactFeedbackGenerator(style: .light).impactOccurred()
                                        withAnimation { copiedCode = true }
                                        DispatchQueue.main.asyncAfter(deadline: .now() + 2) {
                                            withAnimation { copiedCode = false }
                                        }
                                    } label: {
                                        Label(
                                            copiedCode ? "Copied!" : "Copy Code",
                                            systemImage: copiedCode ? "checkmark" : "doc.on.doc"
                                        )
                                        .font(.subheadline.weight(.medium))
                                    }
                                    .buttonStyle(.bordered)
                                    .clipShape(Capsule())

                                    VStack(alignment: .leading, spacing: 6) {
                                        stepRow("1", "Open WhatsApp on your phone")
                                        stepRow("2", "Tap Linked Devices → Link a Device")
                                        stepRow("3", "Choose \"Link with phone number\" & paste")
                                    }
                                    .font(.caption)
                                    .foregroundStyle(.secondary)
                                    .padding(.top, 4)
                                }
                                .padding(20)
                                .frame(maxWidth: .infinity)
                                .background(Color(.secondarySystemGroupedBackground), in: RoundedRectangle(cornerRadius: 18))
                                .transition(.opacity.combined(with: .scale(scale: 0.96)))
                            }
                        }
                    } else {
                        VStack(spacing: 12) {
                            if let qr = bridge.latestQrCode, let img = renderQr(qr) {
                                Image(uiImage: img)
                                    .interpolation(.none)
                                    .resizable()
                                    .scaledToFit()
                                    .frame(width: 240, height: 240)
                                    .padding(16)
                                    .background(.white, in: RoundedRectangle(cornerRadius: 18))
                                Text("Scan in WhatsApp → Linked Devices → Link a Device")
                                    .font(.caption)
                                    .foregroundStyle(.secondary)
                            } else {
                                ProgressView("Generating QR code…")
                                    .padding(32)
                            }
                        }
                        .frame(maxWidth: .infinity)
                        .padding(16)
                        .background(Color(.secondarySystemGroupedBackground), in: RoundedRectangle(cornerRadius: 18))
                    }

                    if let err = localError ?? bridge.lastError {
                        HStack(alignment: .top, spacing: 8) {
                            Image(systemName: "exclamationmark.circle.fill")
                                .foregroundStyle(.red)
                            Text(err)
                                .font(.footnote)
                                .foregroundStyle(.red)
                        }
                        .padding(12)
                        .frame(maxWidth: .infinity, alignment: .leading)
                        .background(Color.red.opacity(0.1), in: RoundedRectangle(cornerRadius: 12))
                    }
                }
                .padding(20)
            }
            .background(Color(.systemGroupedBackground))
            .navigationTitle("ViewOnce")
            .toolbar {
                ToolbarItemGroup(placement: .keyboard) {
                    Spacer()
                    Button("Done") { phoneFocused = false }
                }
            }
        }
    }

    private func stepRow(_ num: String, _ text: String) -> some View {
        HStack(spacing: 8) {
            Text(num)
                .font(.caption2.bold())
                .frame(width: 20, height: 20)
                .background(Color.accentColor.opacity(0.16), in: Circle())
                .foregroundStyle(.tint)
            Text(text)
        }
    }

    private func formatCode(_ code: String) -> String {
        let clean = code.replacingOccurrences(of: "-", with: "")
        guard clean.count == 8 else { return code }
        let idx = clean.index(clean.startIndex, offsetBy: 4)
        return "\(clean[..<idx])-\(clean[idx...])"
    }

    private func normalizePhone(_ raw: String) -> String {
        let digits = raw.filter(\.isNumber)
        if digits.hasPrefix("0") && digits.count == 10 {
            return "972" + digits.dropFirst()
        }
        return digits
    }

    private func renderQr(_ string: String) -> UIImage? {
        let context = CIContext()
        let filter = CIFilter.qrCodeGenerator()
        filter.message = Data(string.utf8)
        guard let output = filter.outputImage else { return nil }
        let scaled = output.transformed(by: CGAffineTransform(scaleX: 10, y: 10))
        guard let cgImage = context.createCGImage(scaled, from: scaled.extent) else { return nil }
        return UIImage(cgImage: cgImage)
    }
}
