import Foundation

/// Textes français, durées, rythme, noms de fournisseurs, messages d'erreur.
/// Pur : l'heure courante et le fuseau sont toujours passés par l'appelant.
public enum Wording {
    /// Espace fine insécable avant « % ».
    public static let percentSpace = "\u{202F}"

    public static func roundHalfAway(_ value: Double) -> Int {
        value >= 0 ? Int((value + 0.5).rounded(.down)) : Int((value - 0.5).rounded(.up))
    }

    /// Libellé français d'une fenêtre. Le séparateur est le point médian, jamais un tiret.
    public static func windowLabelFr(_ label: String) -> String {
        let key = label.trimmingCharacters(in: .whitespaces).lowercased()
        if key.isEmpty { return "Fenêtre" }
        switch key {
        case "current session", "session", "5h session", "5 h session": return "Session · 5 h"
        case "current week", "weekly", "week": return "Semaine"
        case "current week (opus)": return "Semaine Opus"
        case "current week (sonnet)": return "Semaine Sonnet"
        case "api key quota": return "Quota clé API"
        case "monthly credits": return "Crédits du mois"
        case "monthly": return "Mois"
        case "limite atteinte": return "Limite atteinte"
        default: return label
        }
    }

    /// Durée nominale d'une fenêtre en heures, `nil` si inconnue.
    public static func windowDurationHours(_ label: String) -> Double? {
        let key = label.trimmingCharacters(in: .whitespaces).lowercased()
        if key.isEmpty { return nil }
        if key.contains("session") { return 5 }
        if key.contains("week") || key.contains("semaine") || key.contains("hebdo") { return 168 }
        if key.contains("month") || key.contains("mois") || key.contains("mensuel") { return 720 }
        if key.contains("day") || key.contains("jour") || key.contains("quotidien") || key.contains("daily") { return 24 }
        return nil
    }

    // MARK: Pourcentages

    public enum DisplayMode: String, Codable, Sendable { case restant, consomme }

    /// Pourcentage à afficher selon le mode (la couleur reste calculée sur le restant).
    public static func displayPercent(_ remaining: Double?, mode: DisplayMode) -> Int? {
        guard let remaining else { return nil }
        return roundHalfAway(mode == .consomme ? 100 - remaining : remaining)
    }

    /// « 72 % restant » ou « 28 % consommé ».
    public static func percentLabel(_ remaining: Double?, mode: DisplayMode) -> String {
        guard let value = displayPercent(remaining, mode: mode) else { return "n/d" }
        return "\(value)\(percentSpace)% " + (mode == .consomme ? "consommé" : "restant")
    }

    // MARK: Durées

    /// Compte à rebours exact : « 45 min », « 2 h 13 », « 4 h 02 ».
    public static func countdown(seconds: Double) -> String {
        let minutes = max(1, Int((seconds / 60).rounded(.up)))
        if minutes < 60 { return "\(minutes) min" }
        let h = minutes / 60, m = minutes % 60
        return m == 0 ? "\(h) h" : "\(h) h " + String(format: "%02d", m)
    }

    /// Durée approximative : « 38 min », « 3 h 25 », « 13 h », « 1 j 6 h ».
    public static func approxDuration(hours: Double) -> String {
        let h = max(0, hours)
        if h < 1 { return "\(max(1, roundHalfAway(h * 60))) min" }
        if h < 10 {
            let total = roundHalfAway(h * 12) * 5 // minutes arrondies à 5
            let hh = total / 60, mm = total % 60
            return mm == 0 ? "\(hh) h" : "\(hh) h " + String(format: "%02d", mm)
        }
        let rounded = roundHalfAway(h)
        if rounded < 24 { return "\(rounded) h" }
        let days = rounded / 24, rest = rounded % 24
        return rest == 0 ? "\(days) j" : "\(days) j \(rest) h"
    }

    // MARK: Réinitialisation

    /// « réinitialisé dans 2 h 13 » sous 24 h, sinon « réinitialisé ven. 18/12 à 16:37 ».
    public static func resetLabel(_ resetsAt: Date?, now: Date, timeZone: TimeZone) -> String {
        guard let resetsAt else { return "réinitialisation inconnue" }
        let seconds = resetsAt.timeIntervalSince(now)
        if seconds <= 0 { return "réinitialisation imminente" }
        if seconds < 24 * 3600 { return "réinitialisé dans " + countdown(seconds: seconds) }
        return "réinitialisé " + absoluteDate(resetsAt, timeZone: timeZone)
    }

    /// « ven. 18/12 à 16:37 » dans le fuseau donné.
    public static func absoluteDate(_ date: Date, timeZone: TimeZone) -> String {
        let formatter = DateFormatter()
        formatter.locale = Locale(identifier: "fr_FR")
        formatter.timeZone = timeZone
        formatter.dateFormat = "EEE dd/MM 'à' HH:mm"
        return formatter.string(from: date)
    }

    /// « 23:41 » dans le fuseau donné.
    public static func hhmm(_ date: Date, timeZone: TimeZone) -> String {
        let formatter = DateFormatter()
        formatter.locale = Locale(identifier: "fr_FR")
        formatter.timeZone = timeZone
        formatter.dateFormat = "HH:mm"
        return formatter.string(from: date)
    }

    // MARK: Rythme

    public enum Pace: Equatable, Sendable {
        /// Pas assez d'éléments pour estimer.
        case none
        /// Le quota tient jusqu'à la réinitialisation au rythme actuel.
        case holds
        /// Épuisé avant la réinitialisation, dans `hours`.
        case runsOut(hours: Double)

        public var text: String {
            switch self {
            case .none: return ""
            case .holds: return "tient jusqu'au reset"
            case .runsOut(let hours): return "au rythme actuel : épuisé dans ~" + approxDuration(hours: hours)
            }
        }

        public var isWarning: Bool { if case .runsOut = self { return true } else { return false } }
    }

    /// Estimation de rythme : consommation moyenne depuis l'ouverture de la fenêtre.
    /// Rien si la fenêtre est ouverte depuis moins de 10 min, si rien n'est consommé ou
    /// tout est déjà consommé, si le reset est passé ou si la durée nominale est inconnue.
    public static func pace(label: String, usedPercent: Double?, resetsAt: Date?, now: Date) -> Pace {
        guard let used = usedPercent, let resetsAt, let duration = windowDurationHours(label) else { return .none }
        if used <= 0 || used >= 100 { return .none }
        let start = resetsAt.addingTimeInterval(-duration * 3600)
        let elapsed = now.timeIntervalSince(start) / 3600
        if elapsed < 10.0 / 60.0 { return .none }
        let toReset = resetsAt.timeIntervalSince(now) / 3600
        if toReset <= 0 { return .none }
        let rate = used / elapsed
        if rate <= 0 { return .none }
        let hoursLeft = (100 - used) / rate
        return hoursLeft < toReset ? .runsOut(hours: hoursLeft) : .holds
    }

    // MARK: Fournisseurs

    public static func providerDisplayName(slug: String, name: String) -> String {
        let key = slug.lowercased()
        if key == "anthropic" || key.contains("claude") { return "Claude" }
        if key == "openai-codex" { return "ChatGPT / Codex" }
        let trimmed = name.trimmingCharacters(in: .whitespaces)
        if !trimmed.isEmpty { return trimmed }
        if !slug.isEmpty { return slug }
        return "Fournisseur"
    }

    // MARK: Erreurs

    public static func friendlyError(_ code: String) -> String {
        switch code {
        case "": return ""
        case "not-configured": return "Aucun serveur Hermes configuré"
        case "network": return "Hermes injoignable (réseau)"
        case "session-expired": return "Session expirée : reconnectez-vous"
        case "not-signed-in": return "Non connecté"
        case "token-refused": return "Jeton de session refusé"
        case "token-missing": return "Jeton de session manquant"
        case "login-unavailable": return "Ce serveur n'accepte pas la connexion par navigateur"
        case "login-timeout": return "Connexion abandonnée (5 min sans réponse)"
        case "login-refused": return "Connexion refusée dans le navigateur"
        case "login-token": return "Échec de l'échange du code de connexion"
        case "login-error": return "Impossible de démarrer la connexion"
        case "bad-payload": return "Réponse Hermes illisible"
        case "http-404": return "Adresse Hermes introuvable (404)"
        case "http-503": return "Hermes indisponible (503)"
        default:
            if code.hasPrefix("http-") { return "Erreur Hermes (HTTP \(code.dropFirst(5)))" }
            return code
        }
    }
}
