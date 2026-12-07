import Foundation

@MainActor public final class FakeGshRepository: GshRepository {
    public private(set) var snapshot: RepositorySnapshot {
        didSet { Array(observers.values).forEach { $0(snapshot) } }
    }
    public private(set) var lastMessageDestination: MessageDestination?
    public private(set) var lastMessageAgentID: String?
    public private(set) var lastPlanDecision: PlanDecision?
    private var observers: [UUID: @MainActor @Sendable (RepositorySnapshot) -> Void] = [:]

    public init() {
        let now = Date()
        let agents = [
            Agent(id: "claude", name: "Claude Code", status: .working, detail: String(localized: "demo.agent.working", bundle: .main)),
            Agent(id: "codex", name: "Codex", status: .needsYou, detail: String(localized: "demo.agent.needsYou", bundle: .main), pendingCount: 3),
            Agent(id: "cursor", name: "Cursor", status: .idle, detail: String(localized: "demo.agent.idle", bundle: .main))
        ]
        snapshot = RepositorySnapshot(
            connection: .connected(host: "GSH Studio"),
            workspaces: [
                Workspace(id: "gsh", name: "GSH", path: "~/projetos/GSH", agents: agents),
                Workspace(id: "api", name: "Pet Vida API", path: "~/projetos/pet-vida", agents: [Agent(id: "api-claude", name: "Claude Code", status: .working, detail: String(localized: "demo.agent.reviewing", bundle: .main))]),
                Workspace(id: "site", name: "Portal", path: "~/projetos/portal", agents: [Agent(id: "site-codex", name: "Codex", status: .idle, detail: String(localized: "demo.agent.stopped", bundle: .main))])
            ],
            requests: [
                PendingRequest(id: "permission-bash", kind: .permission, agentID: "codex", agentName: "Codex", title: String(localized: "demo.permission.title", bundle: .main), body: String(localized: "demo.permission.body", bundle: .main), input: "cargo test -p gsh-core", diff: "+ cargo test -p gsh-core", options: ["approve", "deny", "always_allow"]),
                PendingRequest(id: "question-db", kind: .question, agentID: "claude", agentName: "Claude Code", title: String(localized: "demo.question.title", bundle: .main), body: String(localized: "demo.question.body", bundle: .main), options: ["PostgreSQL", "SQLite"]),
                PendingRequest(id: "plan-refactor", kind: .plan, agentID: "codex", agentName: "Codex", title: String(localized: "demo.plan.title", bundle: .main), body: String(localized: "demo.plan.body", bundle: .main), options: ["approve", "adjust"])
            ],
            messages: [
                ChatMessage(id: "m1", agentID: "claude", author: "Claude Code", markdown: String(localized: "demo.message.one", bundle: .main)),
                ChatMessage(id: "m2", agentID: "codex", author: "Codex", markdown: String(localized: "demo.message.two", bundle: .main)),
                ChatMessage(id: "m3", agentID: "codex", author: String(localized: "demo.toolAuthor", bundle: .main), markdown: String(localized: "demo.toolOutput", bundle: .main), isToolCall: true)
            ],
            frames: (1...3).map { index in BrowserFrame(id: index, agentID: "claude", generatedAt: now.addingTimeInterval(Double(-index)), caption: String.localizedStringWithFormat(String(localized: "demo.frameCaption", bundle: .main), index), latencyMilliseconds: 42) },
            devices: [PairedDevice(id: "host-demo", name: String(localized: "demo.hostName", bundle: .main), lastSeen: now)]
        )
    }

    public func observe(_ listener: @escaping @MainActor @Sendable (RepositorySnapshot) -> Void) {
        observers[UUID()] = listener
        listener(snapshot)
    }
    public func refresh() async throws -> RepositorySnapshot { snapshot }
    public func approve(_ requestID: String) async throws { remove(requestID) }
    public func deny(_ requestID: String) async throws { remove(requestID) }
    public func alwaysAllow(_ requestID: String) async throws { remove(requestID) }
    public func answer(_ requestID: String, text: String) async throws { remove(requestID) }
    public func planDecision(_ requestID: String, decision: PlanDecision) async throws { lastPlanDecision = decision; remove(requestID) }
    public func sendMessage(agentID: String, text: String, destination: MessageDestination) async throws {
        lastMessageDestination = destination
        lastMessageAgentID = agentID
        var next = snapshot
        next.messages.append(ChatMessage(id: UUID().uuidString, agentID: agentID, author: String(localized: "demo.you", bundle: .main), markdown: text))
        snapshot = next
    }
    public func subscribeFrames(agentID: String, fps: Int, quality: Double) async throws {}
    public func pair(code: String, deviceName: String) async throws {
        var next = snapshot
        next.connection = .connected(host: String(localized: "pairing.defaultHost", bundle: .main))
        next.devices.append(PairedDevice(id: UUID().uuidString, name: String(localized: "demo.hostName", bundle: .main), lastSeen: Date()))
        snapshot = next
    }
    public func unpair(deviceID: String) async throws {
        var next = snapshot
        next.devices.removeAll { $0.id == deviceID }
        if next.devices.isEmpty { next.connection = .disconnected }
        snapshot = next
    }
    private func remove(_ id: String) { var next = snapshot; next.requests.removeAll { $0.id == id }; snapshot = next }
}
