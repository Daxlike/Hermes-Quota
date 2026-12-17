import Foundation

/// Réglages persistés dans `~/Library/Application Support/HermesQuotaBar/config.json`.
/// Aucun secret ici : les jetons vont dans le trousseau macOS.
public struct Config: Codable, Equatable, Sendable {
    /// Adresse du tableau de bord Hermes, vide tant que rien n'est configuré.
    public var baseURL: String = ""
    /// Mode de connexion détecté à la configuration.
    public var authMode: Auth.Mode?
    /// Fournisseur d'identité Hermes (ex. `basic`) renvoyé à la connexion.
    public var loginProvider: String = ""
    public var refreshMinutes: Int = 5
    public var displayMode: Wording.DisplayMode = .restant
    /// Fournisseurs affichés ou masqués à la main (sinon : affichés s'ils ont un quota).
    public var shownProviders: [String] = []
    public var hiddenProviders: [String] = []
    /// Seuil de la pastille semaine : 50, 20 ou 0 (jamais).
    public var weeklyAlert: Int = 50

    public init() {}

    enum CodingKeys: String, CodingKey {
        case baseURL, authMode, loginProvider, refreshMinutes, displayMode, shownProviders, hiddenProviders, weeklyAlert
    }

    /// Lecture tolérante : un champ absent ou invalide garde sa valeur par défaut.
    public init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        baseURL = (try? c.decode(String.self, forKey: .baseURL)) ?? ""
        authMode = try? c.decode(Auth.Mode.self, forKey: .authMode)
        loginProvider = (try? c.decode(String.self, forKey: .loginProvider)) ?? ""
        refreshMinutes = (try? c.decode(Int.self, forKey: .refreshMinutes)) ?? 5
        displayMode = (try? c.decode(Wording.DisplayMode.self, forKey: .displayMode)) ?? .restant
        shownProviders = (try? c.decode([String].self, forKey: .shownProviders)) ?? []
        hiddenProviders = (try? c.decode([String].self, forKey: .hiddenProviders)) ?? []
        weeklyAlert = (try? c.decode(Int.self, forKey: .weeklyAlert)) ?? 50
        normalize()
    }

    public mutating func normalize() {
        refreshMinutes = min(120, max(1, refreshMinutes))
        if ![0, 20, 50].contains(weeklyAlert) { weeklyAlert = 50 }
        if case .ok(let url) = Auth.validateServerURL(baseURL) { baseURL = url } else { baseURL = "" }
    }

    public var isConfigured: Bool { !baseURL.isEmpty }

    public static func load(from url: URL) -> Config {
        guard let data = try? Data(contentsOf: url),
              let config = try? JSONDecoder().decode(Config.self, from: data) else { return Config() }
        return config
    }

    public func save(to url: URL) throws {
        try FileManager.default.createDirectory(at: url.deletingLastPathComponent(), withIntermediateDirectories: true)
        let encoder = JSONEncoder()
        encoder.outputFormatting = [.prettyPrinted, .sortedKeys]
        try encoder.encode(self).write(to: url, options: .atomic)
    }
}
