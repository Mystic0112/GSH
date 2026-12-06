import SwiftUI
import GshKit

struct HomeScreen: View {
    let model: GshViewModel
    let router: AppRouter
    @AppStorage("gsh.appearance") private var appearance = "dark"

    var body: some View {
        NavigationStack(path: Binding(get: { router.path }, set: { router.path = $0 })) {
            ScrollView {
                VStack(alignment: .leading, spacing: 18) {
                    HStack {
                        VStack(alignment: .leading, spacing: 4) {
                            Text("home.title").font(.custom("Montserrat-SemiBold", size: 24, relativeTo: .title)).foregroundStyle(GshColors.text)
                            Text(connectionLabel).font(.subheadline).foregroundStyle(GshColors.secondary)
                        }
                    }
                    if model.state.workspaces.isEmpty { EmptyState(title: "home.empty", icon: "square.stack.3d.up") }
                    ForEach(model.state.workspaces) { workspace in
                        VStack(alignment: .leading, spacing: 10) {
                            HStack { Text(workspace.name).font(.custom("Montserrat-SemiBold", size: 17, relativeTo: .headline)); Spacer(); if !workspace.path.isEmpty { Text(workspace.path).font(.caption).foregroundStyle(GshColors.secondary).lineLimit(1) } }
                            ForEach(workspace.agents) { agent in
                                Button { route(for: agent) } label: {
                                    HStack(spacing: 12) {
                                        Circle().fill(color(for: agent.status)).frame(width: 10, height: 10)
                                        Image(systemName: icon(for: agent.status)).foregroundStyle(color(for: agent.status)).frame(width: 22)
                                        VStack(alignment: .leading, spacing: 3) { Text(agent.name).foregroundStyle(GshColors.text); Text(agent.detail).font(.caption).foregroundStyle(GshColors.secondary) }
                                        Spacer()
                                        if agent.pendingCount > 0 { Text("\(agent.pendingCount)").font(.caption.bold()).foregroundStyle(.white).padding(.horizontal, 9).padding(.vertical, 5).background(GshColors.red, in: Capsule()).accessibilityLabel(Text(String.localizedStringWithFormat(String(localized: "home.pendingCount"), agent.pendingCount))) }
                                    }.contentShape(Rectangle()).frame(minHeight: 48)
                                }.buttonStyle(.plain)
                            }
                        }.padding(14).background(GshColors.panel, in: RoundedRectangle(cornerRadius: 14))
                    }
                    LazyVGrid(columns: [GridItem(.flexible()), GridItem(.flexible())], spacing: 10) {
                        routeButton("home.chat", icon: "bubble.left.and.bubble.right", route: .chat)
                        routeButton("home.browser", icon: "globe", route: .browser)
                        routeButton("home.pairing", icon: "qrcode.viewfinder", route: .pairing)
                        routeButton("home.notifications", icon: "bell", route: .notifications)
                        routeButton("home.settings", icon: "gearshape", route: .settings)
                    }
                    LoadingOrError(model: model)
                }.padding()
            }
            .background(GshColors.background.ignoresSafeArea())
            .navigationDestination(for: AppRoute.self) { route in destination(route) }
            .toolbar {
                ToolbarItem(placement: .topBarTrailing) {
                    Button { appearance = appearance == "dark" ? "light" : "dark" } label: {
                        Image(systemName: appearance == "dark" ? "sun.max" : "moon").frame(width: 44, height: 44).modifier(GshGlassSurface(radius: 22))
                    }.accessibilityLabel(Text("settings.appearance"))
                }
            }
            .modifier(GshNavigationBarSurface())
            .refreshable { await model.refresh() }
        }
    }

    private var connectionLabel: LocalizedStringKey {
        switch model.state.connection {
        case .connected: return "connection.connected"
        case .connecting: return "connection.connecting"
        case .failed: return "connection.failed"
        case .disconnected: return "connection.disconnected"
        }
    }
    private func color(for status: AgentStatus) -> Color { status == .working ? GshColors.green : status == .needsYou ? GshColors.amber : GshColors.secondary }
    private func icon(for status: AgentStatus) -> String { status == .working ? "bolt.fill" : status == .needsYou ? "hand.raised.fill" : "pause.fill" }
    private func route(for agent: Agent) {
        if let request = model.state.requests.first(where: { $0.agentID == agent.id }) {
            switch request.kind {
            case .permission: router.path.append(.permission(request.id))
            case .question: router.path.append(.question(request.id))
            case .plan: router.path.append(.plan(request.id))
            }
        } else { router.path.append(.chat) }
    }
    private func routeButton(_ key: LocalizedStringKey, icon: String, route: AppRoute) -> some View {
        NavigationLink(value: route) { Label(key, systemImage: icon).frame(maxWidth: .infinity, minHeight: 48).contentShape(Rectangle()) }
            .buttonStyle(.bordered).tint(GshColors.accent)
    }
    @ViewBuilder private func destination(_ route: AppRoute) -> some View {
        switch route {
        case .pairing: PairingScreen(model: model)
        case .permission(let id): RequestScreen(model: model, id: id, kind: .permission)
        case .question(let id): RequestScreen(model: model, id: id, kind: .question)
        case .plan(let id): RequestScreen(model: model, id: id, kind: .plan)
        case .chat: ChatScreen(model: model)
        case .browser: BrowserScreen(model: model)
        case .notifications: NotificationsScreen(model: model)
        case .settings: SettingsScreen(model: model)
        }
    }
}

struct GshNavigationBarSurface: ViewModifier {
    func body(content: Content) -> some View {
        if #available(iOS 26, *) { content.toolbarBackground(.hidden, for: .navigationBar) }
        else { content.toolbarBackground(.ultraThinMaterial, for: .navigationBar) }
    }
}

struct EmptyState: View {
    let title: LocalizedStringKey
    let icon: String
    var body: some View {
        ContentUnavailableView(title, systemImage: icon)
            .foregroundStyle(GshColors.secondary).accessibilityElement(children: .combine)
    }
}
