import Testing
import GshKit

@Suite @MainActor struct GshViewModelTests {
    @Test func loadsRealisticFakeSnapshot() async {
        let fake = FakeGshRepository()
        let model = GshViewModel(repository: fake)
        await model.refresh()
        #expect(model.state.workspaces.count == 3)
        #expect(model.state.requests.count == 3)
        #expect(model.state.frames.count == 3)
    }

    @Test func permissionDecisionRemovesRequest() async {
        let model = GshViewModel(repository: FakeGshRepository())
        await model.perform(.approve, requestID: "permission-bash")
        #expect(model.state.requests.first { $0.id == "permission-bash" } == nil)
        #expect(model.errorMessage == nil)
    }

    @Test func blankMessageIsIgnoredAndTerminalMessageUsesTerminal() async {
        let fake = FakeGshRepository()
        let model = GshViewModel(repository: fake)
        await model.send("  \n", agentID: "claude", to: .chat)
        #expect(fake.lastMessageDestination == nil)
        await model.send("pwd", agentID: "codex", to: .terminal)
        #expect(fake.lastMessageDestination == .terminal)
        #expect(fake.lastMessageAgentID == "codex")
        #expect(model.state.messages.last?.markdown == "pwd")
    }

    @Test func pairAndRevokeUpdateDeviceSnapshot() async {
        let model = GshViewModel(repository: FakeGshRepository())
        await model.pair(code: "pairing-token", deviceName: "Test iPhone")
        let device = model.state.devices.last
        #expect(device != nil)
        if let device { await model.unpair(deviceID: device.id) }
        #expect(model.state.devices.contains { $0.name == "Test iPhone" } == false)
    }

    @Test func planAdjustmentsAreValidatedAndForwarded() async {
        let fake = FakeGshRepository()
        let model = GshViewModel(repository: fake)
        await model.perform(.adjustPlan, requestID: "plan-refactor")
        #expect(model.errorMessage != nil)
        #expect(fake.lastPlanDecision == nil)
        await model.perform(.adjustPlan, requestID: "plan-refactor", adjustment: "Keep the public API stable")
        #expect(fake.lastPlanDecision == .adjust("Keep the public API stable"))
    }
}
