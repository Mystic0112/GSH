import Foundation

/// Fallback stub for package-only clients. The iOS app target supplies the
/// real MobileClient adapter beside the generated UniFFI Swift source.
@MainActor public final class UniffiGshRepositoryStub: GshRepository {
    public private(set) var snapshot = RepositorySnapshot(connection: .disconnected)
    #if canImport(GshCoreFFI)
    // Generated MobileClient wrappers are compiled by the Xcode app target.
    #endif
    public init() {}
    public func observe(_ listener: @escaping @MainActor @Sendable (RepositorySnapshot) -> Void) { listener(snapshot) }
    public func refresh() async throws -> RepositorySnapshot { snapshot }
    public func approve(_ requestID: String) async throws { throw unavailable }
    public func deny(_ requestID: String) async throws { throw unavailable }
    public func alwaysAllow(_ requestID: String) async throws { throw unavailable }
    public func answer(_ requestID: String, text: String) async throws { throw unavailable }
    public func planDecision(_ requestID: String, decision: PlanDecision) async throws { throw unavailable }
    public func sendMessage(agentID: String, text: String, destination: MessageDestination) async throws { throw unavailable }
    public func subscribeFrames(agentID: String, fps: Int, quality: Double) async throws { throw unavailable }
    public func pair(code: String, deviceName: String) async throws { throw unavailable }
    public func unpair(deviceID: String) async throws { throw unavailable }
    private var unavailable: NSError { NSError(domain: "GshCoreFFI", code: 1, userInfo: [NSLocalizedDescriptionKey: String(localized: "mobileCore.unavailable", bundle: .main)]) }
}
