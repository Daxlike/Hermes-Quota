import Foundation

/// Ce que la pilule de la barre des menus doit dessiner :
/// un anneau par fournisseur avec son logo, l'anneau = la fenêtre courte (session 5 h),
/// une pastille en haut à droite quand la semaine passe sous le seuil d'alerte.
public enum Pill {
    public struct Ring: Equatable, Sendable {
        public var slug: String
        public var logoKey: String?
        public var initial: String
        /// Restant affiché par l'anneau (0 à 100), `nil` = anneau gris vide.
        public var value: Double?
        public var band: Band
        /// Couleur de la pastille semaine, `nil` = pas de pastille.
        public var badge: Band?
    }

    public enum Model: Equatable, Sendable {
        case rings([Ring])
        /// Pas de donnée : un anneau gris avec un symbole (« ? » sans donnée, « ! » à reconnecter).
        case placeholder(symbol: String)
    }

    /// Seuils de la pastille semaine : 50 (orange sous 50 %, défaut), 20 (rouge seulement), 0 (jamais).
    public static func badge(weekRemaining: Double?, threshold: Int) -> Band? {
        guard let remaining = weekRemaining, threshold > 0, remaining < Double(threshold) else { return nil }
        let band = Band.from(remaining: remaining)
        return band == .green ? nil : band
    }

    public static func ring(for provider: QuotaProvider, weeklyThreshold: Int) -> Ring {
        let (session, week) = provider.sessionAndWeek
        // L'anneau suit la session ; sans session, la seule fenêtre connue.
        let main = session ?? week
        let value = main?.remainingPercent
        // Pastille seulement quand l'anneau montre AUTRE CHOSE que la semaine.
        let badgeBand = (session != nil && week != nil) ? badge(weekRemaining: week?.remainingPercent, threshold: weeklyThreshold) : nil
        return Ring(slug: provider.slug,
                    logoKey: Logos.logo(forSlug: provider.slug)?.key,
                    initial: Logos.initial(for: provider),
                    value: value,
                    band: Band.from(remaining: value),
                    badge: badgeBand)
    }

    public static func model(visible: [QuotaProvider], needsLogin: Bool, weeklyThreshold: Int) -> Model {
        if needsLogin { return .placeholder(symbol: "!") }
        let rings = visible.map { ring(for: $0, weeklyThreshold: weeklyThreshold) }
        return rings.isEmpty ? .placeholder(symbol: "?") : .rings(rings)
    }

    /// Géométrie, en unités d'une boîte d'anneau de 22 (mise à l'échelle au dessin).
    public enum Geometry {
        public static let box = 22.0
        public static let ringRadius = 9.4
        public static let ringWidth = 2.0
        public static let logoSize = 11.0
        public static let badgeCenter = Point(18.6, 3.4)
        public static let badgeRadius = 3.3
        /// Rayon de la découpe de l'anneau autour de la pastille (l'anneau ne la touche jamais).
        public static let badgeCutout = 4.9
        public static let gap = 6.0
        public static let padding = 4.0

        /// Largeur de la pilule en points pour une hauteur d'anneau donnée.
        public static func width(rings: Int, ringSize: Double) -> Double {
            let scale = ringSize / box
            let n = Double(max(1, rings))
            return (padding * 2 + n * box + (n - 1) * gap) * scale
        }
    }
}

/// Contenu du panneau détaillé (clic sur la pilule).
public enum Panel {
    public struct Row: Equatable, Sendable {
        public var label: String
        public var valueText: String
        /// Remplissage de la barre (0 à 100), dans le sens du mode d'affichage.
        public var fill: Double
        public var band: Band
        public var resetText: String
        public var paceText: String
        public var paceWarning: Bool
    }

    public struct Section: Equatable, Sendable {
        public var slug: String
        public var title: String
        public var subtitle: String
        public var rows: [Row]
        /// Message à la place des barres (« quota non exposé par Hermes »).
        public var note: String
    }

    public static func row(_ window: QuotaWindow, mode: Wording.DisplayMode, now: Date, timeZone: TimeZone) -> Row {
        let remaining = window.remainingPercent
        let shown = Double(Wording.displayPercent(remaining, mode: mode) ?? 0)
        let pace = Wording.pace(label: window.label, usedPercent: window.usedPercent, resetsAt: window.resetsAt, now: now)
        var label = window.labelFr
        if !window.accountLabel.isEmpty { label = window.accountLabel + " · " + label }
        return Row(label: label,
                   valueText: Wording.percentLabel(remaining, mode: mode),
                   fill: min(100, max(0, shown)),
                   band: Band.from(remaining: remaining),
                   resetText: Wording.resetLabel(window.resetsAt, now: now, timeZone: timeZone),
                   paceText: pace.text,
                   paceWarning: pace.isWarning)
    }

    public static func sections(_ visible: [QuotaProvider], mode: Wording.DisplayMode, now: Date, timeZone: TimeZone) -> [Section] {
        visible.map { provider in
            let windows = provider.accountWindows
            var note = ""
            if !provider.authenticated { note = "non connecté côté Hermes" }
            else if windows.isEmpty { note = "quota non exposé par Hermes" }
            return Section(slug: provider.slug,
                           title: provider.displayName,
                           subtitle: "",
                           rows: windows.map { row($0, mode: mode, now: now, timeZone: timeZone) },
                           note: note)
        }
    }

    /// Pied du panneau : « Mis à jour à 23:41 · v1.0.0 ».
    public static func footer(updatedAt: Date?, version: String, timeZone: TimeZone) -> String {
        guard let updatedAt else { return "Pas encore de données · v\(version)" }
        return "Mis à jour à \(Wording.hhmm(updatedAt, timeZone: timeZone)) · v\(version)"
    }
}
