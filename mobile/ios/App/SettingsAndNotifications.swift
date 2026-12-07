import SwiftUI
import Observation
import UserNotifications
import UIKit

@MainActor @Observable
final class PushRegistration {
    var stateKey: LocalizedStringKey = "notifications.notRegistered"
    var apnsToken: String?
    func register() async {
        let center = UNUserNotificationCenter.current()
        let approve = UNNotificationAction(identifier: "APPROVE", title: String(localized: "request.approve"), options: [.authenticationRequired])
        let deny = UNNotificationAction(identifier: "DENY", title: String(localized: "request.deny"), options: [.destructive, .authenticationRequired])
        center.setNotificationCategories([UNNotificationCategory(identifier: "GSH_REQUEST", actions: [approve, deny], intentIdentifiers: [])])
        do {
            let allowed = try await center.requestAuthorization(options: [.alert, .badge, .sound])
            guard allowed else { stateKey = "notifications.denied"; return }
            UIApplication.shared.registerForRemoteNotifications()
            stateKey = "notifications.requested"
        } catch { stateKey = "notifications.failed" }
    }
}

struct NotificationsScreen: View {
    let model: GshViewModel
    @State private var registration = PushRegistration()
    var body: some View {
        Form {
            Section { Text(registration.stateKey); Button("notifications.register") { Task { await registration.register() } }.frame(minHeight: 44); LoadingOrError(model: model) }
            Section("notifications.actions") { Label("request.approve", systemImage: "checkmark"); Label("request.deny", systemImage: "xmark") }
        }.scrollContentBackground(.hidden).background(GshColors.background).navigationTitle("notifications.title")
            .onReceive(NotificationCenter.default.publisher(for: .init("GshAPNsTokenReceived"))) { event in registration.apnsToken = event.object as? String }
            .onReceive(NotificationCenter.default.publisher(for: .init("GshAPNsRegistrationFailed"))) { _ in registration.stateKey = "notifications.failed" }
    }
}

struct SettingsScreen: View {
    let model: GshViewModel
    @AppStorage("gsh.appearance") private var appearance = "dark"
    @AppStorage("gsh.refreshRate") private var refreshRate = 8.0
    @AppStorage("gsh.language") private var language = "en"
    var body: some View {
        Form {
            Section("settings.devices") {
                if model.state.devices.isEmpty { Text("settings.noDevices").foregroundStyle(GshColors.secondary) }
                ForEach(model.state.devices) { device in HStack { VStack(alignment: .leading) { Text(device.name); Text(device.lastSeen, style: .relative).font(.caption).foregroundStyle(GshColors.secondary) }; Spacer(); Button(role: .destructive) { Task { await model.unpair(deviceID: device.id) } } label: { Image(systemName: "trash").frame(minWidth: 44, minHeight: 44) }.accessibilityLabel(Text("settings.revoke")) } }
            }
            Section("settings.general") {
                Picker("settings.appearance", selection: $appearance) { Text("settings.dark").tag("dark"); Text("settings.light").tag("light") }
                LabeledContent("settings.refreshRate", value: String.localizedStringWithFormat(String(localized: "settings.fpsValue"), Int(refreshRate)))
                Slider(value: $refreshRate, in: 1...30, step: 1).accessibilityLabel(Text("settings.refreshRate"))
                    .onChange(of: refreshRate) { _, rate in
                        guard let agentID = model.state.workspaces.first?.agents.first?.id else { return }
                        Task { await model.subscribeFrames(agentID: agentID, fps: Int(rate), quality: 0.7) }
                    }
                NavigationLink("settings.notificationOptions", value: AppRoute.notifications)
                Picker("settings.language", selection: $language) { Text("language.english").tag("en"); Text("language.portuguese").tag("pt-BR"); Text("language.spanish").tag("es") }
            }
            Section { LoadingOrError(model: model) }
        }.scrollContentBackground(.hidden).background(GshColors.background).navigationTitle("settings.title")
    }
}

#Preview("Home") { HomeScreen(model: GshViewModel(repository: FakeGshRepository()), router: AppRouter()) }
