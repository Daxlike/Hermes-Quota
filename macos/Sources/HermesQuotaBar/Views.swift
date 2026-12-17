#if os(macOS)
import AppKit
import QuotaCore
import SwiftUI

/// Logo vectoriel d'un fournisseur (ou pastille avec l'initiale).
struct ProviderLogo: View {
    let slug: String
    let initial: String
    var size: CGFloat = 16

    var body: some View {
        if let logo = Logos.logo(forSlug: slug) {
            LogoShape(commands: LogoPaths.commands(logo))
                .fill(logo.color.map { Color(.sRGB, red: $0.r, green: $0.g, blue: $0.b, opacity: 1) } ?? Color.primary,
                      style: FillStyle(eoFill: false))
                .frame(width: size, height: size)
        } else {
            ZStack {
                Circle().fill(Color.secondary.opacity(0.35))
                SwiftUI.Text(initial).font(.system(size: size * 0.55, weight: .bold)).foregroundColor(.white)
            }
            .frame(width: size, height: size)
        }
    }
}

struct LogoShape: Shape {
    let commands: [PathCommand]

    func path(in rect: CGRect) -> Path {
        let scale = Double(min(rect.width, rect.height)) / 24
        let cg = LogoPaths.cgPath(commands, scale: scale, dx: Double(rect.minX), dy: Double(rect.minY))
        return Path(cg)
    }
}

/// Panneau détaillé (clic gauche sur la pilule), validé sur la maquette.
struct PanelView: View {
    @EnvironmentObject var state: AppState
    @Environment(\.colorScheme) private var scheme

    var body: some View {
        VStack(alignment: .leading, spacing: 10) {
            header
            if !state.config.isConfigured {
                message("Aucun serveur Hermes configuré.", action: "Configurer...")
            } else if state.needsLogin, state.providers.isEmpty {
                message(state.errorMessage.isEmpty ? "Non connecté." : state.errorMessage, action: "Se connecter...")
            } else {
                sectionsView
            }
            if !state.errorMessage.isEmpty, state.config.isConfigured, !(state.needsLogin && state.providers.isEmpty) {
                SwiftUI.Text(state.errorMessage)
                    .font(.caption)
                    .foregroundColor(Color(nsColor: .systemOrange))
            }
            Divider()
            footer
        }
        .padding(14)
        .frame(width: 330)
    }

    private var header: some View {
        HStack(spacing: 9) {
            if let icon = HermesIcon.image(dark: scheme == .dark) {
                Image(nsImage: icon)
                    .resizable()
                    .frame(width: 28, height: 28)
                    .clipShape(RoundedRectangle(cornerRadius: 7, style: .continuous))
                    .overlay(RoundedRectangle(cornerRadius: 7, style: .continuous).stroke(Color.gray.opacity(0.35), lineWidth: 0.5))
            }
            SwiftUI.Text("Hermes Quota").font(.system(size: 14, weight: .semibold))
            Spacer()
            Picker("", selection: Binding(get: { state.config.displayMode }, set: { state.setDisplayMode($0) })) {
                SwiftUI.Text("Restant").tag(Wording.DisplayMode.restant)
                SwiftUI.Text("Consommé").tag(Wording.DisplayMode.consomme)
            }
            .pickerStyle(.segmented)
            .labelsHidden()
            .controlSize(.small)
            .frame(width: 150)
        }
    }

    @ViewBuilder
    private var sectionsView: some View {
        let sections = Panel.sections(state.visibleProviders, mode: state.config.displayMode, now: Date(), timeZone: .current)
        if sections.isEmpty {
            SwiftUI.Text(state.providers.isEmpty ? "Lecture des quotas..." : "Aucun fournisseur affiché (voir Réglages).")
                .font(.callout)
                .foregroundColor(.secondary)
        } else if sections.count > 3 {
            ScrollView { sectionList(sections) }.frame(height: 470)
        } else {
            sectionList(sections)
        }
    }

    private func sectionList(_ sections: [Panel.Section]) -> some View {
        VStack(alignment: .leading, spacing: 8) {
            ForEach(sections, id: \.slug) { section in
                card(section)
            }
        }
    }

    private func card(_ section: Panel.Section) -> some View {
        let provider = state.providers.first { $0.slug == section.slug }
        return VStack(alignment: .leading, spacing: 8) {
            HStack(spacing: 7) {
                ProviderLogo(slug: section.slug, initial: provider.map(Logos.initial(for:)) ?? "?", size: 14)
                SwiftUI.Text(section.title).font(.system(size: 13, weight: .semibold))
            }
            if !section.note.isEmpty {
                SwiftUI.Text(state.warmingUp && section.rows.isEmpty ? "lecture du quota en cours..." : section.note)
                    .font(.caption).foregroundColor(.secondary)
            }
            ForEach(section.rows.indices, id: \.self) { index in
                let row = section.rows[index]
                VStack(alignment: .leading, spacing: 4) {
                    HStack(alignment: .firstTextBaseline) {
                        SwiftUI.Text(row.label).font(.system(size: 12)).opacity(0.8)
                        Spacer()
                        SwiftUI.Text(row.valueText).font(.system(size: 12, weight: .semibold)).monospacedDigit()
                    }
                    GeometryReader { geometry in
                        ZStack(alignment: .leading) {
                            Capsule().fill(Color.primary.opacity(0.1))
                            Capsule().fill(PillColors.swiftUI(row.band))
                                .frame(width: geometry.size.width * CGFloat(row.fill / 100))
                        }
                    }
                    .frame(height: 6)
                    SwiftUI.Text(row.resetText).font(.system(size: 11)).foregroundColor(.secondary)
                    if !row.paceText.isEmpty {
                        SwiftUI.Text(row.paceText)
                            .font(.system(size: 11))
                            .foregroundColor(row.paceWarning ? Color(nsColor: .systemOrange) : .secondary)
                    }
                }
            }
        }
        .padding(10)
        .frame(maxWidth: .infinity, alignment: .leading)
        .background(RoundedRectangle(cornerRadius: 10, style: .continuous).fill(Color.primary.opacity(scheme == .dark ? 0.05 : 0.04)))
    }

    private func message(_ text: String, action: String) -> some View {
        VStack(alignment: .leading, spacing: 8) {
            SwiftUI.Text(text).font(.callout)
            Button(action) {
                if state.config.isConfigured, state.config.authMode == .browser {
                    Task { await state.browserLogin() }
                } else {
                    SettingsWindow.shared.show(state: state)
                }
            }
        }
        .padding(.vertical, 6)
    }

    private var footer: some View {
        HStack(spacing: 12) {
            SwiftUI.Text(Panel.footer(updatedAt: state.lastUpdate, version: AppInfo.version, timeZone: .current))
                .font(.system(size: 11))
                .foregroundColor(.secondary)
            Spacer()
            Button("Ouvrir Hermes") {
                if let url = URL(string: state.config.baseURL), state.config.isConfigured { NSWorkspace.shared.open(url) }
            }
            .buttonStyle(.link)
            .font(.system(size: 11))
            .disabled(!state.config.isConfigured)
            Button { Task { await state.refresh() } } label: {
                Image(systemName: "arrow.clockwise")
            }
            .buttonStyle(.borderless)
            .disabled(state.busy)
            .help("Actualiser")
            Button { SettingsWindow.shared.show(state: state) } label: {
                Image(systemName: "gearshape")
            }
            .buttonStyle(.borderless)
            .help("Réglages")
        }
    }
}

/// Fenêtre de réglages : serveur, connexion, fournisseurs, affichage.
@MainActor
final class SettingsWindow: NSObject, NSWindowDelegate {
    static let shared = SettingsWindow()
    private var window: NSWindow?
    private let form = SettingsForm()

    func show(state: AppState) {
        if window == nil {
            let root = SettingsView().environmentObject(state).environmentObject(form)
            let hosting = NSHostingController(rootView: root)
            let window = NSWindow(contentViewController: hosting)
            window.title = "Réglages de Hermes Quota Bar"
            window.styleMask = [.titled, .closable]
            window.isReleasedWhenClosed = false
            window.delegate = self
            window.center()
            self.window = window
        }
        form.reset(from: state)
        NSApp.activate(ignoringOtherApps: true)
        window?.makeKeyAndOrderFront(nil)
    }

    /// Fenêtre fermée : on la détruit avec ses vues, elle sera recréée à la prochaine ouverture.
    func windowWillClose(_ notification: Notification) {
        DispatchQueue.main.async { [weak self] in
            self?.window?.contentViewController = nil
            self?.window = nil
            DispatchQueue.main.asyncAfter(deadline: .now() + 1) { Memory.relieve() }
        }
    }
}

/// État de saisie de la fenêtre de réglages. Volontairement un ObservableObject (Combine)
/// et pas des `@State` : avec les seuls outils en ligne de commande d'Apple (sans Xcode),
/// le SDK fait de `@State` une macro dont le greffon SwiftUIMacros n'est pas fourni.
@MainActor
final class SettingsForm: ObservableObject {
    @Published var address = ""
    @Published var sessionToken = ""
    @Published var detected: Auth.ServerStatus?
    @Published var probeMessage = ""
    @Published var probing = false
    @Published var launchAtLogin = false

    func reset(from state: AppState) {
        address = state.config.baseURL
        sessionToken = ""
        detected = nil
        probeMessage = ""
        launchAtLogin = LaunchAtLogin.isEnabled
    }

    func effectiveMode(_ state: AppState) -> Auth.Mode? { detected?.mode ?? state.config.authMode }

    /// Vérifie l'adresse et détecte le mode de connexion du serveur.
    @discardableResult
    func probe(_ state: AppState) async -> (String, Auth.ServerStatus)? {
        switch Auth.validateServerURL(address) {
        case .invalid(let reason):
            probeMessage = reason
            detected = nil
            return nil
        case .ok(let url):
            address = url
            probing = true
            defer { probing = false }
            switch await state.probe(url) {
            case .success(let status):
                detected = status
                let version = status.version.isEmpty ? "Hermes" : "Hermes \(status.version)"
                probeMessage = "\(version) · \(status.mode.description)"
                return (url, status)
            case .failure(let error):
                detected = nil
                probeMessage = error.message
                return nil
            }
        }
    }

    func connect(_ state: AppState) async {
        guard let checked = await probe(state) else { return }
        let (url, status) = checked
        let token = sessionToken.trimmingCharacters(in: .whitespacesAndNewlines)
        if status.mode == .token, token.isEmpty, Keychain.read(Keychain.tokenAccount(url)) == nil {
            probeMessage = "Collez d'abord le jeton de session"
            return
        }
        state.configure(baseURL: url, mode: status.mode, sessionToken: token.isEmpty ? nil : token)
        sessionToken = ""
        switch status.mode {
        case .browser:
            if Keychain.read(Keychain.refreshAccount(url)) != nil {
                await state.refresh()
                if state.needsLogin { await state.browserLogin() }
            } else {
                await state.browserLogin()
            }
        case .token, .none:
            await state.refresh()
        }
    }

    func setLaunchAtLogin(_ value: Bool) {
        LaunchAtLogin.set(value)
        launchAtLogin = LaunchAtLogin.isEnabled
    }
}

struct SettingsView: View {
    @EnvironmentObject var state: AppState
    @EnvironmentObject var form: SettingsForm

    private var addressEmpty: Bool { form.address.trimmingCharacters(in: .whitespaces).isEmpty }

    var body: some View {
        Form {
            Section {
                TextField("Adresse", text: $form.address, prompt: SwiftUI.Text("https://hermes.exemple.fr"))
                    .textFieldStyle(.roundedBorder)
                    .onSubmit { Task { await form.probe(state) } }
                HStack(spacing: 8) {
                    Button("Vérifier") { Task { await form.probe(state) } }
                        .disabled(form.probing || addressEmpty)
                    if form.probing { ProgressView().controlSize(.small) }
                    SwiftUI.Text(form.probeMessage).font(.caption).foregroundColor(.secondary)
                }
                if form.effectiveMode(state) == .token {
                    SecureField("Jeton de session", text: $form.sessionToken)
                        .textFieldStyle(.roundedBorder)
                    SwiftUI.Text("Ce serveur n'a pas de connexion par navigateur : collez le jeton de session fourni par son administrateur.")
                        .font(.caption).foregroundColor(.secondary)
                }
                HStack {
                    SwiftUI.Text(state.connectionSummary).font(.callout)
                    Spacer()
                    if state.loginInProgress {
                        Button("Annuler") { state.cancelLogin() }
                    }
                    Button("Se connecter") { Task { await form.connect(state) } }
                        .keyboardShortcut(.defaultAction)
                        .disabled(form.probing || state.loginInProgress || addressEmpty)
                    Button("Se déconnecter") { state.signOut() }
                        .disabled(!state.isSignedIn || state.config.authMode == Auth.Mode.none)
                }
                if !state.errorMessage.isEmpty {
                    SwiftUI.Text(state.errorMessage).font(.caption).foregroundColor(Color(nsColor: .systemOrange))
                }
            } header: {
                SwiftUI.Text("Serveur Hermes")
            }

            Section {
                if state.providers.isEmpty {
                    SwiftUI.Text("La liste apparaît après la première lecture des quotas.")
                        .font(.callout).foregroundColor(.secondary)
                }
                ForEach(state.providers, id: \.slug) { provider in
                    Toggle(isOn: Binding(get: { state.isShown(provider) }, set: { state.setShown(provider, $0) })) {
                        HStack(spacing: 8) {
                            ProviderLogo(slug: provider.slug, initial: Logos.initial(for: provider), size: 16)
                            VStack(alignment: .leading, spacing: 1) {
                                SwiftUI.Text(provider.displayName)
                                SwiftUI.Text(provider.hasUsage ? "quota disponible" : (state.warmingUp ? "lecture du quota en cours..." : "pas de quota exposé par Hermes"))
                                    .font(.caption).foregroundColor(.secondary)
                            }
                        }
                    }
                }
            } header: {
                SwiftUI.Text("Fournisseurs affichés")
            }

            Section {
                Picker("Pourcentages", selection: Binding(get: { state.config.displayMode }, set: { state.setDisplayMode($0) })) {
                    SwiftUI.Text("Restant").tag(Wording.DisplayMode.restant)
                    SwiftUI.Text("Consommé").tag(Wording.DisplayMode.consomme)
                }
                Picker("Pastille semaine", selection: Binding(get: { state.config.weeklyAlert }, set: { state.setWeeklyAlert($0) })) {
                    SwiftUI.Text("sous 50 % (orange puis rouge)").tag(50)
                    SwiftUI.Text("sous 20 % (rouge seulement)").tag(20)
                    SwiftUI.Text("jamais").tag(0)
                }
            } header: {
                SwiftUI.Text("Affichage")
            }

            Section {
                Stepper(value: Binding(get: { state.config.refreshMinutes }, set: { state.setRefreshMinutes($0) }), in: 1...120) {
                    SwiftUI.Text("Actualisation toutes les \(state.config.refreshMinutes) min")
                }
                Toggle("Lancer à l'ouverture de session", isOn: Binding(get: { form.launchAtLogin }, set: { form.setLaunchAtLogin($0) }))
                HStack {
                    SwiftUI.Text("Version \(AppInfo.version)").foregroundColor(.secondary)
                    Spacer()
                    Button("Ouvrir le journal") { NSWorkspace.shared.open(AppInfo.logURL) }
                }
            } header: {
                SwiftUI.Text("Général")
            }
        }
        .formStyle(.grouped)
        .frame(width: 470, height: 600)
    }
}
#endif
