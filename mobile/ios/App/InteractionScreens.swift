import SwiftUI
import VisionKit
import UIKit
import GshKit

struct PairingScreen: View {
    let model: GshViewModel
    @State private var code = ""
    @State private var showScanner = false
    @State private var scannerError: String?
    var body: some View {
        Form {
            Section { Text("pairing.instructions"); if DataScannerViewController.isSupported { Button { showScanner = true } label: { Label("pairing.scan", systemImage: "qrcode.viewfinder").frame(minHeight: 44) } } }
            Section("pairing.code") { TextField("pairing.codePlaceholder", text: $code).textInputAutocapitalization(.never).autocorrectionDisabled(); Button("pairing.connect") { Task { await model.pair(code: code, deviceName: UIDevice.current.name) } }.frame(minHeight: 44) }
            Section { LoadingOrError(model: model) }
        }.scrollContentBackground(.hidden).background(GshColors.background).navigationTitle("pairing.title")
            .sheet(isPresented: $showScanner) { QRScanner(onCode: { value in code = value; showScanner = false }, onError: { scannerError = String(localized: "pairing.scannerUnavailable"); showScanner = false }) }
            .alert("pairing.scannerUnavailable", isPresented: Binding(get: { scannerError != nil }, set: { if !$0 { scannerError = nil } })) { Button("common.dismiss", role: .cancel) {} }
    }
}

struct QRScanner: UIViewControllerRepresentable {
    let onCode: (String) -> Void
    let onError: () -> Void
    func makeUIViewController(context: Context) -> DataScannerViewController {
        let scanner = DataScannerViewController(recognizedDataTypes: [.barcode()], qualityLevel: .balanced, isGuidanceEnabled: true, isHighlightingEnabled: true)
        scanner.delegate = context.coordinator
        do { try scanner.startScanning() } catch { onError() }
        return scanner
    }
    func updateUIViewController(_ controller: DataScannerViewController, context: Context) {}
    func makeCoordinator() -> Coordinator { Coordinator(onCode: onCode) }
    final class Coordinator: NSObject, DataScannerViewControllerDelegate {
        let onCode: (String) -> Void
        init(onCode: @escaping (String) -> Void) { self.onCode = onCode }
        func dataScanner(_ dataScanner: DataScannerViewController, didAdd addedItems: [RecognizedItem], allItems: [RecognizedItem]) {
            guard let first = addedItems.first, case .barcode(let barcode) = first, let value = barcode.payloadStringValue else { return }
            onCode(value)
        }
    }
}

struct RequestScreen: View {
    let model: GshViewModel
    let id: String
    let kind: PendingKind
    @State private var answer = ""
    @State private var selectedOption = ""
    @State private var adjustment = ""
    private var request: PendingRequest? { model.state.requests.first { $0.id == id } }
    var body: some View {
        Group {
            if let request {
                ScrollView { VStack(alignment: .leading, spacing: 16) {
                    GshCard { VStack(alignment: .leading, spacing: 8) { Text(request.agentName).font(.caption).foregroundStyle(GshColors.secondary); Text(request.title).font(.title3.bold()); Text(request.body).foregroundStyle(GshColors.secondary) } }
                    if let input = request.input { codeCard(input, title: "request.command") }
                    if let diff = request.diff { codeCard(diff, title: "request.diff") }
                    if kind == .question {
                        if !request.options.isEmpty { Picker("request.answerOption", selection: $selectedOption) { ForEach(request.options, id: \.self) { Text($0).tag($0) } } }
                        TextField("request.answerPlaceholder", text: $answer, axis: .vertical).lineLimit(3...6).padding().background(GshColors.panel, in: RoundedRectangle(cornerRadius: 12))
                    }
                    if kind == .plan { TextField("request.adjustmentPlaceholder", text: $adjustment, axis: .vertical).lineLimit(2...5).padding().background(GshColors.panel, in: RoundedRectangle(cornerRadius: 12)) }
                    HStack {
                        if kind == .question { Button { act(.answer) } label: { Label("request.answer", systemImage: "arrow.up") }.frame(maxWidth: .infinity, minHeight: 48).buttonStyle(.borderedProminent) }
                        if kind == .permission && request.options.contains("deny") { Button { act(.deny) } label: { Label("request.deny", systemImage: "xmark") }.frame(maxWidth: .infinity, minHeight: 48).buttonStyle(.bordered) }
                        if kind == .plan && request.options.contains("adjust") { Button { act(.adjustPlan) } label: { Label("request.requestChanges", systemImage: "pencil") }.frame(maxWidth: .infinity, minHeight: 48).buttonStyle(.bordered) }
                        if request.options.contains("approve") { Button { act(kind == .plan ? .approvePlan : .approve) } label: { Label("request.approve", systemImage: "checkmark") }.frame(maxWidth: .infinity, minHeight: 48).buttonStyle(.borderedProminent) }
                    }
                    if kind == .permission && request.options.contains("always_allow") { Button { act(.alwaysAllow) } label: { Label("request.alwaysAllow", systemImage: "checkmark.shield").frame(maxWidth: .infinity, minHeight: 48) }.buttonStyle(.bordered) }
                    LoadingOrError(model: model)
                }.padding() }
            } else { EmptyState(title: "request.resolved", icon: "checkmark.circle") }
        }.background(GshColors.background).navigationTitle(titleKey)
            .task { if selectedOption.isEmpty { selectedOption = request?.options.first ?? "" } }
    }
    private var titleKey: LocalizedStringKey { kind == .permission ? "request.permissionTitle" : kind == .question ? "request.questionTitle" : "request.planTitle" }
    private func codeCard(_ text: String, title: LocalizedStringKey) -> some View {
        GshCard { VStack(alignment: .leading, spacing: 8) { Text(title).font(.caption.bold()).foregroundStyle(GshColors.secondary); Text(text).font(.custom("JetBrainsMono-Regular", size: 13, relativeTo: .body)).textSelection(.enabled) } }
    }
    private func act(_ action: RequestAction) { Task { await model.perform(action, requestID: id, answer: answer.isEmpty ? selectedOption : answer, adjustment: adjustment) } }
}

#Preview("Pairing") { NavigationStack { PairingScreen(model: GshViewModel(repository: FakeGshRepository())) } }
