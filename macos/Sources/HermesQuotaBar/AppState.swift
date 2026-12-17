#if os(macOS)
import AppKit
import Combine
import Foundation
import QuotaCore

/// État partagé : réglages, connexion, dernières données. Tout se passe sur le fil
/// principal ; les appels réseau sont asynchrones et ne le bloquent jamais.
@MainActor
final class AppState: ObservableObject {
    @Published private(set) var config: Config
    @Published private(set) var providers: [QuotaProvider] = []
    @Published private(set) var lastUpdate: Date?
    @Published private(set) var errorCode = ""
    @Published private(set) var needsLogin = false
    @Published private(set) var busy = false
    @Published private(set) var loginInProgress = false
    /// Relecture prévue quelques secondes après la connexion : le serveur prépare encore les quotas.
    @Published private(set) var warmingUp = false

    private let http = HermesHTTP()
    private var accessToken = ""
    private var expiresAt: Double = 0
    private var failures = 0
    private var timer: Timer?
    private var loopback: LoopbackServer?
    private var followUpDone = false
    private var nextDelayOverride: TimeInterval?

    init() {
        config = Config.load(from: AppInfo.configURL)
    }

    // MARK: Données dérivées

    var visibleProviders: [QuotaProvider] {
        Visibility.visible(providers, shown: config.shownProviders, hidden: config.hiddenProviders)
    }

    var pillModel: Pill.Model {
        if !config.isConfigured { return .placeholder(symbol: "?") }
        if needsLogin, providers.isEmpty { return .placeholder(symbol: "!") }
        return Pill.model(visible: visibleProviders, needsLogin: false, weeklyThreshold: config.weeklyAlert)
    }

    var errorMessage: String { Wording.friendlyError(errorCode) }

    var isSignedIn: Bool {
        guard config.isConfigured else { return false }
        switch config.authMode {
        case .none?: return true
        case .token?: return Keychain.read(Keychain.tokenAccount(config.baseURL)) != nil
        case .browser?: return !accessToken.isEmpty || Keychain.read(Keychain.refreshAccount(config.baseURL)) != nil
        case nil: return false
        }
    }

    var connectionSummary: String {
        guard config.isConfigured else { return "Aucun serveur configuré" }
        if loginInProgress { return "Connexion en cours dans le navigateur..." }
        if needsLogin { return "Non connecté" }
        switch config.authMode {
        case .none?: return "Connecté (sans authentification)"
        case .token?: return isSignedIn ? "Connecté par jeton de session" : "Jeton de session manquant"
        case .browser?: return isSignedIn ? "Connecté" + (config.loginProvider.isEmpty ? "" : " (\(config.loginProvider))") : "Non connecté"
        case nil: return "Mode de connexion à vérifier"
        }
    }

    // MARK: Cycle de vie

    func start() {
        Log.write("demarrage v\(AppInfo.version)")
        if config.isConfigured {
            Task { await refresh() }
        } else {
            SettingsWindow.shared.show(state: self)
        }
    }

    /// Réveil de veille ou retour du réseau : petite pause puis lecture.
    func refreshSoon(after seconds: TimeInterval = 5) {
        schedule(in: seconds)
    }

    private func schedule(in seconds: TimeInterval) {
        timer?.invalidate()
        timer = Timer.scheduledTimer(withTimeInterval: max(1, seconds), repeats: false) { [weak self] _ in
            Task { @MainActor in await self?.refresh() }
        }
    }

    private func scheduleNext() {
        if let override = nextDelayOverride {
            nextDelayOverride = nil
            schedule(in: override)
            return
        }
        schedule(in: TimeInterval(Auth.nextDelaySeconds(failures: failures, normal: config.refreshMinutes * 60)))
    }

    // MARK: Réglages

    private func save() {
        do { try config.save(to: AppInfo.configURL) } catch { Log.write("configuration : ecriture impossible") }
    }

    func setDisplayMode(_ mode: Wording.DisplayMode) { config.displayMode = mode; save() }
    func setWeeklyAlert(_ value: Int) { config.weeklyAlert = value; config.normalize(); save() }
    func setRefreshMinutes(_ value: Int) { config.refreshMinutes = value; config.normalize(); save(); scheduleNext() }

    func isShown(_ provider: QuotaProvider) -> Bool {
        Visibility.isShown(provider, shown: config.shownProviders, hidden: config.hiddenProviders)
    }

    func setShown(_ provider: QuotaProvider, _ show: Bool) {
        let lists = Visibility.toggle(provider, show: show, shown: config.shownProviders, hidden: config.hiddenProviders)
        config.shownProviders = lists.shown
        config.hiddenProviders = lists.hidden
        save()
    }

    /// Lit `/api/status` d'une adresse pour en déduire le mode de connexion.
    func probe(_ baseURL: String) async -> Result<Auth.ServerStatus, ProbeError> {
        switch await http.get(baseURL + "/api/status") {
        case .ok(let data):
            guard let status = Auth.serverStatus(from: data) else { return .failure(.notHermes) }
            return .success(status)
        case .status(let code): return .failure(.http(code))
        case .network: return .failure(.unreachable)
        }
    }

    enum ProbeError: Error {
        case notHermes, unreachable, http(Int)
        var message: String {
            switch self {
            case .notHermes: return "Cette adresse ne répond pas comme un Hermes (/api/status)"
            case .unreachable: return "Serveur injoignable"
            case .http(let code): return "Le serveur répond HTTP \(code)"
            }
        }
    }

    /// Enregistre le serveur et son mode. Changer d'adresse repart d'une session vide.
    func configure(baseURL: String, mode: Auth.Mode, sessionToken: String?) {
        if baseURL != config.baseURL {
            providers = []
            lastUpdate = nil
            accessToken = ""
            expiresAt = 0
            config.loginProvider = ""
            followUpDone = false
        }
        config.baseURL = baseURL
        config.authMode = mode
        if mode == .token, let token = sessionToken?.trimmingCharacters(in: .whitespacesAndNewlines), !token.isEmpty {
            Keychain.write(token, account: Keychain.tokenAccount(baseURL))
        }
        save()
        Log.write("serveur configure, mode \(mode.rawValue)")
    }

    func signOut() {
        guard config.isConfigured else { return }
        cancelLogin()
        Keychain.delete(Keychain.refreshAccount(config.baseURL))
        Keychain.delete(Keychain.tokenAccount(config.baseURL))
        accessToken = ""
        expiresAt = 0
        providers = []
        lastUpdate = nil
        needsLogin = config.authMode != Auth.Mode.none
        errorCode = needsLogin ? "not-signed-in" : ""
        Log.write("deconnexion")
    }

    // MARK: Connexion par le navigateur

    /// Ouvre le navigateur sur la page de connexion Hermes et attend le retour (5 min).
    func browserLogin() async {
        guard config.isConfigured, !loginInProgress else { return }
        loginInProgress = true
        defer { loginInProgress = false; loopback = nil }
        let base = config.baseURL

        var loginProvider: String?
        if case .ok(let data) = await http.get(base + "/api/auth/providers") {
            loginProvider = Auth.singleLoginProvider(from: data)
        }
        let pkce = Auth.makePKCE()
        let server = LoopbackServer()
        loopback = server
        let port: UInt16
        do { port = try await server.start(expectedState: pkce.state) } catch {
            errorCode = "login-error"
            Log.write("connexion : ecoute locale impossible")
            return
        }
        let redirect = "http://127.0.0.1:\(port)/callback"
        let address = Auth.authorizeURL(base: base, challenge: pkce.challenge, state: pkce.state, redirectURI: redirect, provider: loginProvider)
        guard let url = URL(string: address), NSWorkspace.shared.open(url) else {
            server.stop()
            errorCode = "login-error"
            return
        }
        Log.write("connexion : navigateur ouvert")
        let outcome = await server.waitForOutcome(timeout: 300)
        server.stop()

        switch outcome {
        case .accepted(let code)?:
            switch await http.postJSON(base + "/auth/native/token", body: ["code": code, "code_verifier": pkce.verifier]) {
            case .ok(let data):
                guard let tokens = Auth.tokenSet(from: data) else { errorCode = "login-token"; return }
                store(tokens, base: base)
                followUpDone = false
                needsLogin = false
                errorCode = ""
                Log.write("connexion navigateur reussie")
                NSApp.activate(ignoringOtherApps: true)
                await refresh()
            case .status(let status):
                errorCode = "login-token"
                Log.write("connexion : echange du code refuse (HTTP \(status))")
            case .network:
                errorCode = "network"
            }
        case .refused?:
            errorCode = "login-refused"
        case .invalidState?, .missingCode?, nil:
            errorCode = "login-timeout"
        }
    }

    func cancelLogin() {
        loopback?.stop()
    }

    private func store(_ tokens: Auth.TokenSet, base: String) {
        accessToken = tokens.accessToken
        expiresAt = tokens.expiresAt
        if !tokens.refreshToken.isEmpty { Keychain.write(tokens.refreshToken, account: Keychain.refreshAccount(base)) }
        if !tokens.provider.isEmpty, tokens.provider != config.loginProvider {
            config.loginProvider = tokens.provider
            save()
        }
    }

    /// Renouvelle le jeton d'accès. Renvoie le statut : -1 aucun jeton, 0 réseau, sinon HTTP.
    private func renewAccessToken() async -> Int {
        let base = config.baseURL
        guard let refresh = Keychain.read(Keychain.refreshAccount(base)) else { return -1 }
        switch await http.postJSON(base + "/auth/native/refresh", body: ["refresh_token": refresh, "provider": config.loginProvider]) {
        case .ok(let data):
            guard let tokens = Auth.tokenSet(from: data) else { return 500 }
            store(tokens, base: base)
            return 200
        case .status(let status):
            if status == 401 { Keychain.delete(Keychain.refreshAccount(base)) }
            return status
        case .network:
            return 0
        }
    }

    // MARK: Lecture des quotas

    /// Jeton à présenter selon le mode, ou un code d'erreur.
    private func credential(forceRenew: Bool) async -> (token: String?, error: String) {
        switch config.authMode {
        case .none?:
            return ("", "")
        case .token?:
            guard let token = Keychain.read(Keychain.tokenAccount(config.baseURL)) else { return (nil, "token-missing") }
            return (token, "")
        case .browser?, nil:
            let now = Date().timeIntervalSince1970
            if !forceRenew, !accessToken.isEmpty, !Auth.needsRefresh(expiresAt: expiresAt, now: now) { return (accessToken, "") }
            let status = await renewAccessToken()
            if status == 200 { return (accessToken, "") }
            accessToken = ""
            if Auth.refreshFailureNeedsLogin(status) { return (nil, status == -1 ? "not-signed-in" : "session-expired") }
            return (nil, status == 0 ? "network" : "http-\(status)")
        }
    }

    func refresh() async {
        guard config.isConfigured else {
            errorCode = "not-configured"
            return
        }
        if busy { return }
        busy = true
        defer { busy = false; scheduleNext() }
        let base = config.baseURL

        var (token, error) = await credential(forceRenew: false)
        guard var bearer = token else {
            fail(error)
            return
        }
        let optionsURL = base + "/api/model/options"
        var result = await http.get(optionsURL, bearer: bearer)
        if case .status(401) = result, config.authMode == .browser || config.authMode == nil {
            (token, error) = await credential(forceRenew: true)
            guard let renewed = token else { fail(error); return }
            bearer = renewed
            result = await http.get(optionsURL, bearer: bearer)
        }

        switch result {
        case .ok(let data):
            guard var parsed = Payload.parse(data) else { fail("bad-payload"); return }
            if Payload.needsOnDemandRead(parsed), case .ok(let extra) = await http.get(optionsURL + "?picker_usage=true", bearer: bearer),
               let more = Payload.parse(extra) {
                parsed = Payload.merge(parsed, onDemand: more)
            }
            // Juste après la connexion, Hermes renvoie parfois des fournisseurs sans quota
            // (lecture en tâche de fond) : une seule relecture rapprochée, 15 s plus tard.
            let previous = lastUpdate == nil ? nil : providers
            if !followUpDone, Payload.needsFollowUp(previous: previous, current: parsed) {
                followUpDone = true
                warmingUp = true
                nextDelayOverride = 15
                // On garde l'ancien quota d'un fournisseur qui l'a perdu entre deux lectures.
                if let previous {
                    parsed = parsed.map { p in
                        guard !p.hasUsage, let old = previous.first(where: { $0.slug == p.slug }), old.hasUsage else { return p }
                        return old
                    }
                }
            } else {
                followUpDone = false
                warmingUp = false
            }
            providers = parsed
            lastUpdate = Date()
            errorCode = ""
            needsLogin = false
            failures = 0
            DispatchQueue.main.asyncAfter(deadline: .now() + 2) { Memory.relieve() }
            Log.write("quotas lus : \(parsed.filter(\.hasUsage).count) fournisseur(s) avec quota sur \(parsed.count)")
        case .status(401):
            fail(config.authMode == .token ? "token-refused" : "session-expired")
        case .status(let code):
            fail("http-\(code)")
        case .network:
            fail("network")
        }
    }

    private func fail(_ code: String) {
        errorCode = code
        let sessionProblem = ["not-signed-in", "session-expired", "token-refused", "token-missing"].contains(code)
        needsLogin = sessionProblem
        // Pannes réseau ou serveur : tentatives rapprochées. Session : rythme normal, l'utilisateur agit.
        failures = sessionProblem ? 0 : failures + 1
        Log.write("lecture : \(code)")
    }
}
#endif
