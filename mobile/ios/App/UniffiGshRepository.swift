#if canImport(GshCoreFFI)
import Foundation
import Security
import GshKit

/// Adapts the generated UniFFI client to the UI-facing repository protocol.
@MainActor final class UniffiGshRepository: GshKit.GshRepository {
    private let client: MobileClient
    private let listener: MobileSnapshotListener
    private let secureStore: KeychainSecureStore
    private var pairedHostName: String
    private var hasPairedHost: Bool
    private var observers: [UUID: @MainActor @Sendable (GshKit.RepositorySnapshot) -> Void] = [:]

    init() throws {
        let store = KeychainSecureStore()
        let stateListener = MobileSnapshotListener()
        self.client = try MobileClient(store: store, listener: stateListener)
        self.listener = stateListener
        self.secureStore = store
        self.hasPairedHost = try store.load() != nil
        self.pairedHostName = String(localized: "pairing.defaultHost", bundle: .main)
        stateListener.observe { [weak self] value in self?.publish(value) }
        if hasPairedHost { try client.connect() }
    }

    var snapshot: GshKit.RepositorySnapshot { decorate(listener.snapshot) }

    func observe(_ listener: @escaping @MainActor @Sendable (GshKit.RepositorySnapshot) -> Void) {
        observers[UUID()] = listener
        listener(snapshot)
    }

    func refresh() async throws -> GshKit.RepositorySnapshot {
        decorate(MobileSnapshotListener.map(client.snapshot()))
    }

    func approve(_ requestID: String) async throws { try client.approve(requestId: requestID) }
    func deny(_ requestID: String) async throws { try client.deny(requestId: requestID) }
    func alwaysAllow(_ requestID: String) async throws { try client.alwaysAllow(requestId: requestID) }

    func answer(_ requestID: String, text: String) async throws {
        let bytes = try JSONSerialization.data(withJSONObject: ["answer": text], options: [.fragmentsAllowed])
        try client.answerQuestion(requestId: requestID, answerJson: String(decoding: bytes, as: UTF8.self))
    }

    func planDecision(_ requestID: String, decision: GshKit.PlanDecision) async throws {
        switch decision {
        case .approve: try client.planDecision(requestId: requestID, decision: PlanDecision.approve)
        case .adjust(let text): try client.planDecision(requestId: requestID, decision: PlanDecision.adjust(text: text))
        }
    }

    func sendMessage(agentID: String, text: String, destination: GshKit.MessageDestination) async throws {
        let target: MessageTarget = destination == .chat ? .chat : .terminal
        try client.sendMessage(agentId: agentID, text: text, target: target)
    }

    func subscribeFrames(agentID: String, fps: Int, quality: Double) async throws {
        let boundedFPS = UInt8(min(max(fps, 1), 30))
        let boundedQuality = UInt8(min(max(Int((quality * 100).rounded()), 1), 100))
        try client.subscribeFrames(agentId: agentID, fps: boundedFPS, quality: boundedQuality)
    }

    func pair(code: String, deviceName: String) async throws {
        try client.pair(payload: code, deviceName: deviceName)
        pairedHostName = String(localized: "pairing.defaultHost", bundle: .main)
        hasPairedHost = true
    }

    func unpair(deviceID: String) async throws {
        _ = deviceID
        try client.unpair()
        hasPairedHost = false
    }

    private func publish(_ value: GshKit.RepositorySnapshot) {
        let latest = decorate(value)
        Array(observers.values).forEach { $0(latest) }
    }

    private func decorate(_ value: GshKit.RepositorySnapshot) -> GshKit.RepositorySnapshot {
        var result = value
        if hasPairedHost {
            result.devices = [GshKit.PairedDevice(id: "paired-host", name: pairedHostName, lastSeen: Date())]
        }
        return result
    }
}

private final class MobileSnapshotListener: StateListener, @unchecked Sendable {
    private let lock = NSLock()
    private var current = GshKit.RepositorySnapshot()
    private var observers: [UUID: @MainActor @Sendable (GshKit.RepositorySnapshot) -> Void] = [:]

    var snapshot: GshKit.RepositorySnapshot {
        lock.lock(); defer { lock.unlock() }
        return current
    }

    func observe(_ observer: @escaping @MainActor @Sendable (GshKit.RepositorySnapshot) -> Void) {
        lock.lock()
        let id = UUID()
        observers[id] = observer
        let value = current
        lock.unlock()
        Task { @MainActor in observer(value) }
    }

    func onState(snapshot: StateSnapshot) {
        let value = Self.map(snapshot)
        lock.lock()
        current = value
        let callbacks = Array(observers.values)
        lock.unlock()
        callbacks.forEach { callback in Task { @MainActor in callback(value) } }
    }

    func onEvent(event: Event) {}

    static func map(_ source: StateSnapshot) -> GshKit.RepositorySnapshot {
        let agentNames = source.workspaces.flatMap(\.agents).reduce(into: [String: String]()) { result, agent in
            result[agent.id] = agent.name
        }
        let requestValues = Array(source.pendingRequests.values)
        let pendingCounts = requestValues.reduce(into: [String: Int]()) { counts, request in
            let agentID: String
            switch request {
            case .permission(_, let id, _, _, _, _, _), .question(_, let id, _, _, _), .plan(_, let id, _, _, _): agentID = id
            }
            counts[agentID, default: 0] += 1
        }
        let workspaces = source.workspaces.map { workspace in
            GshKit.Workspace(id: workspace.id, name: workspace.name, agents: workspace.agents.map { agent in
                let status: GshKit.AgentStatus
                let detail: String
                switch agent.state {
                case .working: status = .working; detail = String(localized: "agent.working", bundle: .main)
                case .needsYou: status = .needsYou; detail = String(localized: "agent.needsYou", bundle: .main)
                case .stopped: status = .idle; detail = String(localized: "agent.idle", bundle: .main)
                }
                return GshKit.Agent(id: agent.id, name: agent.name, status: status, detail: detail, pendingCount: pendingCounts[agent.id, default: 0])
            })
        }
        let requests = requestValues.map { request -> GshKit.PendingRequest in
            switch request {
            case .permission(let requestID, let agentID, let tool, let inputJSON, let description, _, let options):
                return GshKit.PendingRequest(id: requestID, kind: .permission, agentID: agentID, agentName: agentNames[agentID] ?? tool, title: tool, body: description ?? "", input: inputJSON, options: options)
            case .question(let requestID, let agentID, let prompt, let detailsJSON, let options):
                return GshKit.PendingRequest(id: requestID, kind: .question, agentID: agentID, agentName: agentNames[agentID] ?? "", title: prompt, body: detailsJSON, options: options)
            case .plan(let requestID, let agentID, let plan, let detailsJSON, let options):
                return GshKit.PendingRequest(id: requestID, kind: .plan, agentID: agentID, agentName: agentNames[agentID] ?? "", title: String(localized: "request.planTitle", bundle: .main), body: plan + (detailsJSON.isEmpty ? "" : "\n\n\(detailsJSON)"), options: options)
            }
        }
        let messages = source.latestMessages.flatMap { agentID, history in
            history.enumerated().map { index, message in
                GshKit.ChatMessage(id: "\(agentID)-\(index)", agentID: agentID, author: agentNames[agentID] ?? message.role, markdown: message.text, isToolCall: message.role == "tool")
            }
        }.sorted { $0.id < $1.id }
        let frames = source.frames.values.map { frame in
            GshKit.BrowserFrame(id: Int(clamping: frame.sequence), agentID: frame.agentId, generatedAt: Date(), caption: String.localizedStringWithFormat(String(localized: "demo.frameCaption", bundle: .main), frame.sequence), imageData: Data(frame.bytes))
        }.sorted { $0.sequence < $1.sequence }
        let connection: GshKit.ConnectionState
        switch source.connection {
        case .disconnected:
            if source.lastFailure == nil { connection = .disconnected }
            else { connection = .failed(message: String(localized: "connection.failed", bundle: .main)) }
        case .connecting, .reconnecting: connection = .connecting
        case .connected: connection = .connected(host: String(localized: "pairing.defaultHost", bundle: .main))
        case .unauthorized: connection = .failed(message: String(localized: "connection.unauthorized", bundle: .main))
        }
        return GshKit.RepositorySnapshot(connection: connection, workspaces: workspaces, requests: requests, messages: messages, frames: frames)
    }
}

private final class KeychainSecureStore: SecureStore, @unchecked Sendable {
    private let service = "com.gorila.gsh.mobile.pairing"
    private let account = "mobile-client"

    func load() throws -> Data? {
        var query = baseQuery
        query[kSecReturnData as String] = true
        query[kSecMatchLimit as String] = kSecMatchLimitOne
        var result: CFTypeRef?
        let status = SecItemCopyMatching(query as CFDictionary, &result)
        if status == errSecItemNotFound { return nil }
        guard status == errSecSuccess, let data = result as? Data else { throw SecureStoreError.unavailable }
        return data
    }

    func save(value: Data) throws {
        let status = SecItemUpdate(baseQuery as CFDictionary, [kSecValueData as String: value] as CFDictionary)
        if status == errSecSuccess { return }
        guard status == errSecItemNotFound else { throw SecureStoreError.unavailable }
        var query = baseQuery
        query[kSecValueData as String] = value
        query[kSecAttrAccessible as String] = kSecAttrAccessibleAfterFirstUnlockThisDeviceOnly
        guard SecItemAdd(query as CFDictionary, nil) == errSecSuccess else { throw SecureStoreError.unavailable }
    }

    func delete() throws {
        let status = SecItemDelete(baseQuery as CFDictionary)
        guard status == errSecSuccess || status == errSecItemNotFound else { throw SecureStoreError.unavailable }
    }

    private var baseQuery: [String: Any] {
        [kSecClass as String: kSecClassGenericPassword, kSecAttrService as String: service, kSecAttrAccount as String: account]
    }
}
#endif
