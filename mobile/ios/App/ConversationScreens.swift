import SwiftUI
import UIKit
import GshKit

struct ChatScreen: View {
    let model: GshViewModel
    @State private var message = ""
    @State private var destination: MessageDestination = .chat
    @State private var agentID = "claude"
    private var agents: [Agent] { model.state.workspaces.flatMap(\.agents) }
    var body: some View {
        VStack(spacing: 0) {
            if model.state.messages.isEmpty { EmptyState(title: "chat.empty", icon: "bubble.left") }
            ScrollView { LazyVStack(alignment: .leading, spacing: 12) {
                ForEach(model.state.messages.filter { $0.agentID == agentID || $0.agentID.isEmpty && agentID == "claude" }) { item in
                    VStack(alignment: .leading, spacing: 6) {
                        Text(item.author).font(.caption.bold()).foregroundStyle(GshColors.secondary)
                        Text(.init(item.markdown)).textSelection(.enabled).frame(maxWidth: .infinity, alignment: .leading)
                    }.padding(12).background(item.isToolCall ? GshColors.raised : GshColors.panel, in: RoundedRectangle(cornerRadius: 12))
                }
            }.padding() }
            HStack {
                if !agents.isEmpty { Picker("chat.agent", selection: $agentID) { ForEach(agents) { Text($0.name).tag($0.id) } }.labelsHidden().pickerStyle(.menu).frame(minHeight: 44) }
                Picker("chat.destination", selection: $destination) { Text("chat.toChat").tag(MessageDestination.chat); Text("chat.toTerminal").tag(MessageDestination.terminal) }.labelsHidden().pickerStyle(.menu)
                TextField("chat.messagePlaceholder", text: $message, axis: .vertical).lineLimit(1...4).accessibilityLabel(Text("chat.messagePlaceholder"))
                Button { let current = message; message = ""; Task { await model.send(current, agentID: agentID, to: destination) } } label: { Image(systemName: "arrow.up.circle.fill").font(.title2).frame(width: 44, height: 44) }.accessibilityLabel(Text("chat.send")).disabled(agentID.isEmpty)
            }.padding(.horizontal).padding(.vertical, 8).background(.ultraThinMaterial)
            LoadingOrError(model: model).padding(.horizontal)
        }.background(GshColors.background).navigationTitle("chat.title")
            .task { selectFirstAgent() }
            .onChange(of: agents.map(\.id)) { _, ids in if !ids.contains(agentID) { agentID = ids.first ?? "" } }
    }
    private func selectFirstAgent() { if !agents.contains(where: { $0.id == agentID }) { agentID = agents.first?.id ?? "" } }
}

struct BrowserScreen: View {
    let model: GshViewModel
    @State private var fps = 8.0
    @State private var quality = 0.7
    @State private var agentID = "claude"
    private var agents: [Agent] { model.state.workspaces.flatMap(\.agents) }
    private var framesForAgent: [BrowserFrame] { model.state.frames.filter { $0.agentID == agentID } }
    var body: some View {
        ScrollView { VStack(alignment: .leading, spacing: 16) {
            if framesForAgent.isEmpty { EmptyState(title: "browser.empty", icon: "globe") }
            ForEach(framesForAgent) { frame in
                GshCard { VStack(alignment: .leading, spacing: 12) {
                    Group {
                        if let bytes = frame.imageData, let image = UIImage(data: bytes) {
                            Image(uiImage: image).resizable().scaledToFit()
                        } else { BrowserSampleFrame() }
                    }.frame(maxWidth: .infinity).frame(height: 190).clipShape(RoundedRectangle(cornerRadius: 8)).accessibilityLabel(Text("browser.frame"))
                    HStack { Text("browser.sequence"); Text(verbatim: "\(frame.sequence)"); Spacer(); Text("browser.latency"); Text(frame.latencyMilliseconds.map { String.localizedStringWithFormat(String(localized: "browser.millisecondsValue"), $0) } ?? String(localized: "browser.latencyUnavailable")) }.font(.caption.monospacedDigit()).foregroundStyle(GshColors.secondary)
                } }
            }
            GshCard { VStack(alignment: .leading) {
                Text("browser.controls").font(.headline)
                if !agents.isEmpty { Picker("browser.agent", selection: $agentID) { ForEach(agents) { Text($0.name).tag($0.id) } } }
                LabeledContent("browser.fps", value: "\(Int(fps))")
                Slider(value: $fps, in: 1...30, step: 1).accessibilityLabel(Text("browser.fps"))
                LabeledContent("browser.quality", value: "\(Int(quality * 100))%")
                Slider(value: $quality, in: 0.2...1).accessibilityLabel(Text("browser.quality"))
                Button("browser.apply") { Task { await model.subscribeFrames(agentID: agentID, fps: Int(fps), quality: quality) } }.frame(minHeight: 44)
            } }
            LoadingOrError(model: model)
        }.padding() }.background(GshColors.background).navigationTitle("browser.title")
            .task { selectFirstAgent() }
            .onChange(of: agents.map(\.id)) { _, ids in if !ids.contains(agentID) { agentID = ids.first ?? "" } }
    }
    private func selectFirstAgent() { if !agents.contains(where: { $0.id == agentID }) { agentID = agents.first?.id ?? "" } }
}

private struct BrowserSampleFrame: View {
    var body: some View {
        VStack(spacing: 10) {
            HStack(spacing: 6) { Circle().fill(GshColors.red); Circle().fill(GshColors.amber); Circle().fill(GshColors.green); Text("browser.previewURL").font(.caption.monospaced()); Spacer() }.frame(height: 16)
            Rectangle().fill(GshColors.accent.opacity(0.22)).frame(height: 44).overlay(Text("browser.previewHeading").font(.headline))
            HStack { ForEach(0..<3, id: \.self) { _ in RoundedRectangle(cornerRadius: 6).fill(GshColors.panel).overlay(RoundedRectangle(cornerRadius: 6).stroke(GshColors.border)).frame(height: 54) } }
            Spacer(minLength: 0)
        }.padding(12).frame(maxWidth: .infinity, maxHeight: .infinity).background(GshColors.raised).foregroundStyle(GshColors.secondary)
    }
}

#Preview("Chat") { NavigationStack { ChatScreen(model: GshViewModel(repository: FakeGshRepository())) } }
