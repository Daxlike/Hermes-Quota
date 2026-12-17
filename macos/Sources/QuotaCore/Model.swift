import Foundation

/// Bande de couleur d'un quota, toujours calculée sur le RESTANT.
/// Vert au-dessus de 50 %, orange de 20 à 50 %, rouge en dessous, gris sans donnée.
public enum Band: String, Equatable, Sendable {
    case green, orange, red, grey

    public static func from(remaining: Double?) -> Band {
        guard let value = remaining else { return .grey }
        if value > 50 { return .green }
        if value >= 20 { return .orange }
        return .red
    }
}

/// Une fenêtre de quota (session 5 h, semaine, crédits du mois...).
public struct QuotaWindow: Equatable, Sendable {
    public var label: String
    public var labelFr: String
    public var scope: String
    public var usedPercent: Double?
    public var remainingPercent: Double?
    public var resetsAt: Date?
    public var accountLabel: String

    public init(label: String, scope: String = "account", usedPercent: Double?, resetsAt: Date?, accountLabel: String = "") {
        self.label = label
        self.labelFr = Wording.windowLabelFr(label)
        self.scope = scope.trimmingCharacters(in: .whitespaces).isEmpty ? "account" : scope
        self.usedPercent = usedPercent
        self.remainingPercent = usedPercent.map { min(100, max(0, 100 - $0)) }
        self.resetsAt = resetsAt
        self.accountLabel = accountLabel
    }

    /// Durée nominale en heures (5 pour une session, 168 pour une semaine...).
    public var durationHours: Double? { Wording.windowDurationHours(label) }
}

/// Un compte d'un fournisseur (forme `usage.accounts[]`).
public struct QuotaAccount: Equatable, Sendable {
    public var id: String
    public var label: String
    public var state: String
    public var windows: [QuotaWindow]
}

/// Un fournisseur normalisé à partir de `/api/model/options`.
public struct QuotaProvider: Equatable, Sendable {
    public var slug: String
    public var rawName: String
    public var displayName: String
    public var authenticated: Bool
    public var windows: [QuotaWindow]
    public var accounts: [QuotaAccount]
    /// `usage.on_demand` : le serveur ne lit ce quota que sur demande (`picker_usage=true`).
    public var onDemand: Bool

    public var hasUsage: Bool { !windows.isEmpty || !accounts.isEmpty }

    /// Fenêtres de portée « account » avec une valeur : seules elles disent si le
    /// compte est épuisé. Les fenêtres « model » sont ignorées.
    public var accountWindows: [QuotaWindow] {
        var out = windows.filter { $0.scope == "account" && $0.remainingPercent != nil }
        for account in accounts {
            out += account.windows.filter { $0.scope == "account" && $0.remainingPercent != nil }
        }
        return out
    }

    /// Fenêtre courte (≤ 24 h, la session 5 h) et fenêtre longue (> 24 h, la semaine).
    /// Libellés inconnus : les deux premières fenêtres dans l'ordre.
    public var sessionAndWeek: (session: QuotaWindow?, week: QuotaWindow?) {
        let all = accountWindows
        var session: QuotaWindow?
        var week: QuotaWindow?
        for window in all {
            guard let hours = window.durationHours else { continue }
            if hours <= 24, session == nil { session = window }
            else if hours > 24, week == nil { week = window }
        }
        if session == nil, week == nil {
            if all.count >= 1 { session = all[0] }
            if all.count >= 2 { week = all[1] }
        }
        return (session, week)
    }

    /// Restant le plus bas parmi les fenêtres du compte.
    public var minRemaining: Double? { accountWindows.compactMap(\.remainingPercent).min() }
}

// MARK: - Lecture du JSON

enum JSONValue {
    static func text(_ value: Any?) -> String {
        switch value {
        case let s as String: return s
        case let n as NSNumber:
            #if canImport(Darwin)
            if CFGetTypeID(n) == CFBooleanGetTypeID() { return n.boolValue ? "True" : "False" }
            #endif
            return n.stringValue
        case let b as Bool: return b ? "True" : "False"
        default: return ""
        }
    }

    static func number(_ value: Any?) -> Double? {
        switch value {
        case let n as NSNumber:
            // Un booléen JSON n'est pas un pourcentage.
            #if canImport(Darwin)
            if CFGetTypeID(n) == CFBooleanGetTypeID() { return nil }
            #endif
            return n.doubleValue
        case let s as String:
            let t = s.trimmingCharacters(in: .whitespaces)
            return t.isEmpty ? nil : Double(t)
        default: return nil
        }
    }

    static func bool(_ value: Any?) -> Bool {
        switch value {
        case let b as Bool: return b
        case let s as String:
            let t = s.trimmingCharacters(in: .whitespaces).lowercased()
            return t == "true" || t == "1"
        case let n as NSNumber: return n.doubleValue != 0
        default: return false
        }
    }
}

public enum Payload {
    /// Analyse le corps de `/api/model/options`. `nil` si ce n'est pas un objet JSON.
    public static func parse(_ data: Data) -> [QuotaProvider]? {
        guard let object = try? JSONSerialization.jsonObject(with: data) as? [String: Any] else { return nil }
        return providers(from: object)
    }

    public static func providers(from payload: [String: Any]) -> [QuotaProvider] {
        guard let items = payload["providers"] as? [Any] else { return [] }
        var out: [QuotaProvider] = []
        for case let entry as [String: Any] in items {
            let slug = JSONValue.text(entry["slug"])
            // `moa` (Mixture of Agents) n'est pas un fournisseur.
            if slug.trimmingCharacters(in: .whitespaces).isEmpty || slug == "moa" { continue }
            let name = JSONValue.text(entry["name"])
            let usage = entry["usage"] as? [String: Any] ?? [:]
            let windows = parseWindows(usage["windows"], accountLabel: "")
            var accounts: [QuotaAccount] = []
            for case let account as [String: Any] in (usage["accounts"] as? [Any] ?? []) {
                let state = JSONValue.text(account["state"])
                if state == "unavailable" { continue }
                let label = JSONValue.text(account["label"])
                var accountWindows = parseWindows(account["windows"], accountLabel: label)
                if state == "limited", accountWindows.isEmpty {
                    accountWindows.append(QuotaWindow(label: "Limite atteinte", usedPercent: 100,
                                                      resetsAt: ISO8601.parse(JSONValue.text(account["resets_at"])),
                                                      accountLabel: label))
                }
                accounts.append(QuotaAccount(id: JSONValue.text(account["id"]), label: label, state: state, windows: accountWindows))
            }
            out.append(QuotaProvider(slug: slug, rawName: name,
                                     displayName: Wording.providerDisplayName(slug: slug, name: name),
                                     authenticated: JSONValue.bool(entry["authenticated"]),
                                     windows: windows, accounts: accounts,
                                     onDemand: JSONValue.bool(usage["on_demand"])))
        }
        return out
    }

    static func parseWindows(_ raw: Any?, accountLabel: String) -> [QuotaWindow] {
        guard let items = raw as? [Any] else { return [] }
        var out: [QuotaWindow] = []
        for case let item as [String: Any] in items {
            out.append(QuotaWindow(label: JSONValue.text(item["label"]),
                                   scope: JSONValue.text(item["scope"]),
                                   usedPercent: JSONValue.number(item["used_percent"]),
                                   resetsAt: ISO8601.parse(JSONValue.text(item["resets_at"])),
                                   accountLabel: accountLabel))
        }
        return out
    }

    /// Complète les fournisseurs « à la demande » avec la réponse de `picker_usage=true`.
    public static func merge(_ base: [QuotaProvider], onDemand extra: [QuotaProvider]) -> [QuotaProvider] {
        base.map { provider in
            guard provider.onDemand, !provider.hasUsage,
                  let filled = extra.first(where: { $0.slug == provider.slug }), filled.hasUsage else { return provider }
            var copy = provider
            copy.windows = filled.windows
            copy.accounts = filled.accounts
            return copy
        }
    }

    /// Le serveur Hermes relance la lecture des quotas en tâche de fond à chaque appel :
    /// juste après la connexion (ou quand son cache a expiré), des fournisseurs reviennent
    /// sans quota. Vrai s'il faut relire bientôt : première lecture avec un fournisseur
    /// connecté sans quota, ou un fournisseur qui avait un quota et n'en a plus.
    public static func needsFollowUp(previous: [QuotaProvider]?, current: [QuotaProvider]) -> Bool {
        let missing = current.filter { $0.authenticated && !$0.hasUsage }
        if missing.isEmpty { return false }
        guard let previous else { return true }
        let hadUsage = Set(previous.filter(\.hasUsage).map(\.slug))
        return missing.contains { hadUsage.contains($0.slug) }
    }

    /// Vrai si au moins un fournisseur attend une lecture à la demande.
    public static func needsOnDemandRead(_ providers: [QuotaProvider]) -> Bool {
        providers.contains { $0.onDemand && !$0.hasUsage }
    }
}

// MARK: - Choix des fournisseurs affichés

public enum Visibility {
    /// Les listes explicites priment ; sinon seuls les fournisseurs avec un quota s'affichent.
    public static func isShown(_ provider: QuotaProvider, shown: [String], hidden: [String]) -> Bool {
        if hidden.contains(provider.slug) { return false }
        if shown.contains(provider.slug) { return true }
        return provider.hasUsage
    }

    public static func visible(_ providers: [QuotaProvider], shown: [String], hidden: [String]) -> [QuotaProvider] {
        providers.filter { isShown($0, shown: shown, hidden: hidden) }
    }

    /// Nouvelles listes après un clic sur l'interrupteur d'un fournisseur.
    public static func toggle(_ provider: QuotaProvider, show: Bool, shown: [String], hidden: [String]) -> (shown: [String], hidden: [String]) {
        var shown = shown.filter { $0 != provider.slug }
        var hidden = hidden.filter { $0 != provider.slug }
        // On n'écrit une préférence que si elle diffère de la règle par défaut.
        if show != provider.hasUsage {
            if show { shown.append(provider.slug) } else { hidden.append(provider.slug) }
        }
        return (shown, hidden)
    }
}
