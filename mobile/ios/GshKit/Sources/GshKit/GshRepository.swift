import Foundation
import Observation

@MainActor public protocol GshRepository: AnyObject {
    var snapshot: RepositorySnapshot { get }
    func observe(_ listener: @escaping @MainActor @Sendable (RepositorySnapshot) -> Void)
    func refresh() async throws -> RepositorySnapshot
    func approve(_ requestID: String) async throws
    func deny(_ requestID: String) async throws
    func alwaysAllow(_ requestID: String) async throws
    func answer(_ requestID: String, text: String) async throws
    func planDecision(_ requestID: String, decision: PlanDecision) async throws
    func sendMessage(agentID: String, text: String, destination: MessageDestination) async throws
    func subscribeFrames(agentID: String, fps: Int, quality: Double) async throws
    func pair(code: String, deviceName: String) async throws
    func unpair(deviceID: String) async throws
}

public enum MessageDestination: Hashable, Sendable { case chat, terminal }
public enum PlanDecision: Equatable, Sendable { case approve, adjust(String) }

@MainActor @Observable
public final class GshViewModel {
    public private(set) var state: RepositorySnapshot
    public private(set) var isLoading = false
    public var errorMessage: String?
    private let repository: GshRepository

    public init(repository: GshRepository, initialError: String? = nil) {
        self.repository = repository
        self.state = repository.snapshot
        self.errorMessage = initialError
        repository.observe { [weak self] snapshot in self?.state = snapshot }
    }

    public func refresh() async {
        isLoading = true; errorMessage = nil
        defer { isLoading = false }
        do { state = try await repository.refresh() }
        catch { errorMessage = Self.localizedError(error) }
    }

    public func perform(_ action: RequestAction, requestID: String, answer: String = "", adjustment: String = "") async {
        errorMessage = nil
        do {
            if action == .answer && answer.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty {
                errorMessage = String(localized: "request.answerRequired", bundle: .main)
                return
            }
            switch action {
            case .approve: try await repository.approve(requestID)
            case .deny: try await repository.deny(requestID)
            case .alwaysAllow: try await repository.alwaysAllow(requestID)
            case .answer: try await repository.answer(requestID, text: answer)
            case .approvePlan: try await repository.planDecision(requestID, decision: .approve)
            case .adjustPlan:
                let value = adjustment.trimmingCharacters(in: .whitespacesAndNewlines)
                guard !value.isEmpty else { errorMessage = String(localized: "request.adjustmentRequired", bundle: .main); return }
                try await repository.planDecision(requestID, decision: .adjust(value))
            }
            state = try await repository.refresh()
        } catch { errorMessage = Self.localizedError(error) }
    }

    public func send(_ text: String, agentID: String, to destination: MessageDestination) async {
        let trimmed = text.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty else { return }
        do { try await repository.sendMessage(agentID: agentID, text: trimmed, destination: destination); state = try await repository.refresh() }
        catch { errorMessage = Self.localizedError(error) }
    }

    public func subscribeFrames(agentID: String, fps: Int, quality: Double) async {
        do { try await repository.subscribeFrames(agentID: agentID, fps: min(max(fps, 1), 30), quality: min(max(quality, 0.1), 1)); state = try await repository.refresh() }
        catch { errorMessage = Self.localizedError(error) }
    }

    public func pair(code: String, deviceName: String) async {
        let value = code.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !value.isEmpty else { errorMessage = String(localized: "pairing.emptyCode", bundle: .main); return }
        do { try await repository.pair(code: value, deviceName: deviceName); state = try await repository.refresh() }
        catch { errorMessage = Self.localizedError(error) }
    }

    public func unpair(deviceID: String) async {
        do { try await repository.unpair(deviceID: deviceID); state = try await repository.refresh() }
        catch { errorMessage = Self.localizedError(error) }
    }

    public static func localizedError(_ error: Error) -> String {
        switch error.localizedDescription {
        case "InvalidTicket": String(localized: "pairing.invalidTicket", bundle: .main)
        case "ExpiredTicket": String(localized: "pairing.expiredTicket", bundle: .main)
        case "InvalidDeviceName": String(localized: "pairing.invalidDeviceName", bundle: .main)
        case "SecureStoreUnavailable": String(localized: "connection.secureStorageFailure", bundle: .main)
        case "RequestUnavailable": String(localized: "request.unavailable", bundle: .main)
        case "QueueFull", "TooManySubscriptions": String(localized: "state.queueBusy", bundle: .main)
        case "NotConnected": String(localized: "connection.disconnected", bundle: .main)
        default: String(localized: "state.operationFailed", bundle: .main)
        }
    }
}

public enum RequestAction: Equatable { case approve, deny, alwaysAllow, answer, approvePlan, adjustPlan }
