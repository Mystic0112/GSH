import Foundation

public enum ConnectionState: Equatable, Sendable {
    case disconnected, connecting, connected(host: String), failed(message: String)
}

public enum AgentStatus: String, CaseIterable, Equatable, Sendable {
    case working, needsYou, idle
}

public struct Workspace: Identifiable, Equatable, Sendable {
    public let id: String
    public var name: String
    public var path: String
    public var agents: [Agent]
    public init(id: String, name: String, path: String = "", agents: [Agent]) {
        self.id = id; self.name = name; self.path = path; self.agents = agents
    }
}

public struct Agent: Identifiable, Equatable, Sendable {
    public let id: String
    public var name: String
    public var status: AgentStatus
    public var detail: String
    public var pendingCount: Int
    public init(id: String, name: String, status: AgentStatus, detail: String, pendingCount: Int = 0) {
        self.id = id; self.name = name; self.status = status; self.detail = detail; self.pendingCount = pendingCount
    }
}

public enum PendingKind: String, Equatable, Sendable { case permission, question, plan }
public struct PendingRequest: Identifiable, Equatable, Sendable {
    public let id: String
    public var kind: PendingKind
    public var agentID: String
    public var agentName: String
    public var title: String
    public var body: String
    public var input: String?
    public var diff: String?
    public var options: [String]
    public init(id: String, kind: PendingKind, agentID: String = "", agentName: String, title: String, body: String, input: String? = nil, diff: String? = nil, options: [String] = []) {
        self.id = id; self.kind = kind; self.agentID = agentID; self.agentName = agentName; self.title = title; self.body = body; self.input = input; self.diff = diff; self.options = options
    }
}

public struct ChatMessage: Identifiable, Equatable, Sendable {
    public let id: String
    public var agentID: String
    public var author: String
    public var markdown: String
    public var isToolCall: Bool
    public init(id: String, agentID: String = "", author: String, markdown: String, isToolCall: Bool = false) {
        self.id = id; self.agentID = agentID; self.author = author; self.markdown = markdown; self.isToolCall = isToolCall
    }
}

public struct BrowserFrame: Identifiable, Equatable, Sendable {
    public let id: Int
    public var agentID: String
    public var generatedAt: Date
    public var caption: String
    public var imageData: Data?
    public var latencyMilliseconds: Int?
    public var sequence: Int { id }
    public init(id: Int, agentID: String = "", generatedAt: Date, caption: String, imageData: Data? = nil, latencyMilliseconds: Int? = nil) { self.id = id; self.agentID = agentID; self.generatedAt = generatedAt; self.caption = caption; self.imageData = imageData; self.latencyMilliseconds = latencyMilliseconds }
}

public struct PairedDevice: Identifiable, Equatable, Sendable {
    public let id: String
    public var name: String
    public var lastSeen: Date
    public init(id: String, name: String, lastSeen: Date) { self.id = id; self.name = name; self.lastSeen = lastSeen }
}

public struct RepositorySnapshot: Sendable {
    public var connection: ConnectionState
    public var workspaces: [Workspace]
    public var requests: [PendingRequest]
    public var messages: [ChatMessage]
    public var frames: [BrowserFrame]
    public var devices: [PairedDevice]
    public init(connection: ConnectionState = .disconnected, workspaces: [Workspace] = [], requests: [PendingRequest] = [], messages: [ChatMessage] = [], frames: [BrowserFrame] = [], devices: [PairedDevice] = []) {
        self.connection = connection; self.workspaces = workspaces; self.requests = requests; self.messages = messages; self.frames = frames; self.devices = devices
    }
}
