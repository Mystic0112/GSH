import SwiftUI
import Observation
import UIKit
import UserNotifications
import GshKit

@main
struct GshMobileApp: App {
    @State private var model: GshViewModel
    @State private var router = AppRouter()
    @AppStorage("gsh.appearance") private var appearance = "dark"
    @AppStorage("gsh.language") private var language = "en"
    @UIApplicationDelegateAdaptor(GshAppDelegate.self) private var appDelegate

    @MainActor init() {
        #if canImport(GshCoreFFI)
        do { _model = State(initialValue: GshViewModel(repository: UniffiGshRepository())) }
        catch { _model = State(initialValue: GshViewModel(repository: FakeGshRepository(), initialError: GshViewModel.localizedError(error))) }
        #else
        _model = State(initialValue: GshViewModel(repository: FakeGshRepository()))
        #endif
    }

    var body: some Scene {
        WindowGroup {
            HomeScreen(model: model, router: router)
                .preferredColorScheme(appearance == "light" ? .light : .dark)
                .environment(\.locale, Locale(identifier: language))
                .font(.custom("HankenGrotesk-Regular", size: 16, relativeTo: .body))
                .tint(GshColors.accent)
                .onOpenURL { router.open($0) }
                .onReceive(NotificationCenter.default.publisher(for: GshAppDelegate.notificationAction)) { notification in
                    guard let info = notification.userInfo,
                          let id = info["requestID"] as? String,
                          let kind = info["kind"] as? String else { return }
                    if let action = info["action"] as? String {
                        if kind == "plan" && action == "APPROVE" {
                            Task { await model.perform(.approvePlan, requestID: id) }
                        } else if kind == "permission" {
                            let requestAction: RequestAction = action == "APPROVE" ? .approve : .deny
                            Task { await model.perform(requestAction, requestID: id) }
                        } else {
                            router.open(URL(string: "gsh://\(kind)/\(id)") ?? URL(fileURLWithPath: "/"))
                        }
                    } else {
                        router.open(URL(string: "gsh://\(kind)/\(id)") ?? URL(fileURLWithPath: "/"))
                    }
                }
                .task { await model.refresh() }
        }
    }
}

@MainActor final class GshAppDelegate: NSObject, UIApplicationDelegate, UNUserNotificationCenterDelegate {
    static let notificationAction = Notification.Name("GshNotificationAction")
    func application(_ application: UIApplication, didRegisterForRemoteNotificationsWithDeviceToken deviceToken: Data) {
        let token = deviceToken.map { String(format: "%02.2hhx", $0) }.joined()
        NotificationCenter.default.post(name: .init("GshAPNsTokenReceived"), object: token)
    }
    func application(_ application: UIApplication, didFailToRegisterForRemoteNotificationsWithError error: Error) {
        NotificationCenter.default.post(name: .init("GshAPNsRegistrationFailed"), object: error)
    }
    func application(_ application: UIApplication, didFinishLaunchingWithOptions options: [UIApplication.LaunchOptionsKey: Any]? = nil) -> Bool {
        UNUserNotificationCenter.current().delegate = self
        return true
    }
    func userNotificationCenter(_ center: UNUserNotificationCenter, didReceive response: UNNotificationResponse) async {
        let info = response.notification.request.content.userInfo
        guard let id = info["requestID"] as? String, let kind = info["kind"] as? String else { return }
        var values: [String: String] = ["requestID": id, "kind": kind]
        if response.actionIdentifier == "APPROVE" || response.actionIdentifier == "DENY" {
            values["action"] = response.actionIdentifier
        }
        NotificationCenter.default.post(name: Self.notificationAction, object: nil, userInfo: values)
    }
}

@Observable @MainActor
final class AppRouter {
    var path: [AppRoute] = []
    func open(_ url: URL) {
        guard let route = AppRoute(deepLink: url) else { return }
        path = [route]
    }
}

enum AppRoute: Hashable, Identifiable {
    case pairing, permission(String), question(String), plan(String), chat, browser, notifications, settings
    var id: String { String(describing: self) }
    init?(deepLink: URL) {
        let parts = deepLink.pathComponents.filter { $0 != "/" }
        let route = deepLink.host ?? parts.first
        let requestID = deepLink.host == nil ? parts.dropFirst().first : parts.first
        guard deepLink.scheme == "gsh", let route else { return nil }
        switch route {
        case "pair": self = .pairing
        case "permission": self = .permission(requestID ?? "permission-bash")
        case "question": self = .question(requestID ?? "question-db")
        case "plan": self = .plan(requestID ?? "plan-refactor")
        case "chat": self = .chat
        case "browser": self = .browser
        case "notifications": self = .notifications
        case "settings": self = .settings
        default: return nil
        }
    }
}

enum GshColors {
    static let background = Color(light: 0xE3E7E8, dark: 0x161819)
    static let panel = Color(light: 0xEDF0F1, dark: 0x1E2122)
    static let raised = Color(light: 0xF8FAFA, dark: 0x262A2B)
    static let border = Color(light: 0xD3D8DA, dark: 0x2A2E2F)
    static let text = Color(light: 0x1A1A1A, dark: 0xF1F5F9)
    static let secondary = Color(light: 0x4A5456, dark: 0xA3ACAE)
    static let accent = Color(light: 0x434B4D, dark: 0xC9D3D6)
    static let green = Color(light: 0x2E9E54, dark: 0x3FB868)
    static let red = Color(light: 0xD32F2F, dark: 0xE5484D)
    static let amber = Color(light: 0xB7791F, dark: 0xE0A33A)
}

extension Color {
    init(light: UInt32, dark: UInt32) {
        self.init(uiColor: UIColor { traits in
            let value = traits.userInterfaceStyle == .light ? light : dark
            return UIColor(red: CGFloat((value >> 16) & 255) / 255, green: CGFloat((value >> 8) & 255) / 255, blue: CGFloat(value & 255) / 255, alpha: 1)
        })
    }
}

struct GshCard<Content: View>: View {
    @ViewBuilder var content: Content
    var body: some View {
        content.padding(16).modifier(GshGlassSurface(radius: 14))
    }
}

struct GshGlassSurface: ViewModifier {
    let radius: CGFloat
    func body(content: Content) -> some View {
        if #available(iOS 26, *) {
            content.glassEffect(.regular, in: .rect(cornerRadius: radius))
        } else {
            content.background(.ultraThinMaterial, in: RoundedRectangle(cornerRadius: radius))
                .overlay(RoundedRectangle(cornerRadius: radius).stroke(GshColors.border, lineWidth: 1))
        }
    }
}

struct LoadingOrError: View {
    let model: GshViewModel
    var body: some View {
        if model.isLoading { ProgressView().accessibilityLabel(Text("state.loading")) }
        if let error = model.errorMessage { Text(error).foregroundStyle(GshColors.red).accessibilityLabel(Text("state.error")) }
    }
}
