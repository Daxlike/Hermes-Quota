#if os(macOS)
import AppKit
import Combine
import QuotaCore
import SwiftUI

/// Couleurs d'état sur la pilule sombre (couleurs système Apple, thème sombre).
enum PillColors {
    static func cg(_ band: Band) -> CGColor {
        switch band {
        case .green: return CGColor(srgbRed: 0x30 / 255.0, green: 0xD1 / 255.0, blue: 0x58 / 255.0, alpha: 1)
        case .orange: return CGColor(srgbRed: 1, green: 0x9F / 255.0, blue: 0x0A / 255.0, alpha: 1)
        case .red: return CGColor(srgbRed: 1, green: 0x45 / 255.0, blue: 0x3A / 255.0, alpha: 1)
        case .grey: return CGColor(gray: 1, alpha: 0.35)
        }
    }

    static func swiftUI(_ band: Band) -> Color {
        switch band {
        case .green: return Color(nsColor: .systemGreen)
        case .orange: return Color(nsColor: .systemOrange)
        case .red: return Color(nsColor: .systemRed)
        case .grey: return Color.secondary
        }
    }
}

/// Tracés des logos, lus une seule fois.
enum LogoPaths {
    private static var cache: [String: [PathCommand]] = [:]

    static func commands(_ logo: Logos.Logo) -> [PathCommand] {
        if let hit = cache[logo.key] { return hit }
        let parsed = SVGPath.parse(logo.path)
        cache[logo.key] = parsed
        return parsed
    }

    static func cgPath(_ commands: [PathCommand], scale: Double, dx: Double, dy: Double) -> CGPath {
        let path = CGMutablePath()
        for command in commands {
            switch command.transformed(scale: scale, dx: dx, dy: dy) {
            case .move(let p): path.move(to: CGPoint(x: p.x, y: p.y))
            case .line(let p): path.addLine(to: CGPoint(x: p.x, y: p.y))
            case .cubic(let a, let b, let c):
                path.addCurve(to: CGPoint(x: c.x, y: c.y), control1: CGPoint(x: a.x, y: a.y), control2: CGPoint(x: b.x, y: b.y))
            case .close: path.closeSubpath()
            }
        }
        return path
    }
}

/// Dessin vectoriel de la pilule (variante F) : capsule sombre, un anneau par fournisseur,
/// logo au centre, pastille semaine en haut à droite avec l'anneau découpé autour.
enum PillRenderer {
    typealias G = Pill.Geometry

    static func image(for model: Pill.Model, pillHeight: CGFloat) -> NSImage {
        let ringSize = Double(pillHeight) - 4
        let scale = ringSize / G.box
        let count: Int
        switch model {
        case .rings(let rings): count = rings.count
        case .placeholder: count = 1
        }
        let width = CGFloat(G.width(rings: count, ringSize: ringSize))
        let image = NSImage(size: NSSize(width: width, height: pillHeight), flipped: true) { rect in
            guard let ctx = NSGraphicsContext.current?.cgContext else { return false }
            let radius = (rect.height - 1) / 2
            let capsule = CGPath(roundedRect: rect.insetBy(dx: 0.5, dy: 0.5), cornerWidth: radius, cornerHeight: radius, transform: nil)
            ctx.addPath(capsule)
            ctx.setFillColor(CGColor(srgbRed: 18 / 255, green: 18 / 255, blue: 20 / 255, alpha: 0.92))
            ctx.fillPath()
            ctx.addPath(capsule)
            ctx.setStrokeColor(CGColor(gray: 1, alpha: 0.14))
            ctx.setLineWidth(0.5)
            ctx.strokePath()

            let top = (Double(rect.height) - ringSize) / 2
            switch model {
            case .rings(let rings):
                for (index, ring) in rings.enumerated() {
                    let left = (G.padding + Double(index) * (G.box + G.gap)) * scale
                    drawRing(ring, in: ctx, origin: CGPoint(x: left, y: top), scale: scale)
                }
            case .placeholder(let symbol):
                drawPlaceholder(symbol, in: ctx, origin: CGPoint(x: G.padding * scale, y: top), scale: scale)
            }
            return true
        }
        image.isTemplate = false
        return image
    }

    private static func drawRing(_ ring: Pill.Ring, in ctx: CGContext, origin: CGPoint, scale: Double) {
        ctx.saveGState()
        ctx.translateBy(x: origin.x, y: origin.y)
        ctx.scaleBy(x: scale, y: scale)
        let center = CGPoint(x: G.box / 2, y: G.box / 2)

        // Anneau découpé autour de la pastille : il ne la touche jamais.
        ctx.saveGState()
        if ring.badge != nil {
            ctx.addRect(CGRect(x: -4, y: -4, width: G.box + 8, height: G.box + 8))
            ctx.addEllipse(in: CGRect(x: G.badgeCenter.x - G.badgeCutout, y: G.badgeCenter.y - G.badgeCutout,
                                      width: G.badgeCutout * 2, height: G.badgeCutout * 2))
            ctx.clip(using: .evenOdd)
        }
        ctx.setLineWidth(G.ringWidth)
        ctx.addArc(center: center, radius: G.ringRadius, startAngle: 0, endAngle: .pi * 2, clockwise: false)
        ctx.setStrokeColor(CGColor(gray: 1, alpha: 0.17))
        ctx.strokePath()
        if let value = ring.value, value > 0 {
            // Repère retourné (y vers le bas) : angles croissants = sens horaire à l'écran.
            let start = -Double.pi / 2
            ctx.addArc(center: center, radius: G.ringRadius, startAngle: start,
                       endAngle: start + 2 * .pi * min(100, value) / 100, clockwise: false)
            ctx.setLineCap(.round)
            ctx.setStrokeColor(PillColors.cg(ring.band))
            ctx.strokePath()
        }
        ctx.restoreGState()

        // Logo (ou initiale) au centre.
        let logoOrigin = (G.box - G.logoSize) / 2
        if let key = ring.logoKey, let logo = Logos.all.first(where: { $0.key == key }) {
            let path = LogoPaths.cgPath(LogoPaths.commands(logo), scale: G.logoSize / 24, dx: logoOrigin, dy: logoOrigin)
            ctx.addPath(path)
            if let c = logo.color {
                ctx.setFillColor(CGColor(srgbRed: c.r, green: c.g, blue: c.b, alpha: 1))
            } else {
                ctx.setFillColor(CGColor(gray: 1, alpha: 0.95))
            }
            ctx.fillPath(using: .winding)
        } else {
            drawText(ring.initial, center: center, size: 10.5, color: .white)
        }

        if let badge = ring.badge {
            ctx.addEllipse(in: CGRect(x: G.badgeCenter.x - G.badgeRadius, y: G.badgeCenter.y - G.badgeRadius,
                                      width: G.badgeRadius * 2, height: G.badgeRadius * 2))
            ctx.setFillColor(PillColors.cg(badge))
            ctx.fillPath()
        }
        ctx.restoreGState()
    }

    private static func drawPlaceholder(_ symbol: String, in ctx: CGContext, origin: CGPoint, scale: Double) {
        ctx.saveGState()
        ctx.translateBy(x: origin.x, y: origin.y)
        ctx.scaleBy(x: scale, y: scale)
        ctx.setLineWidth(G.ringWidth)
        ctx.addArc(center: CGPoint(x: G.box / 2, y: G.box / 2), radius: G.ringRadius, startAngle: 0, endAngle: .pi * 2, clockwise: false)
        ctx.setStrokeColor(CGColor(gray: 1, alpha: 0.3))
        ctx.strokePath()
        drawText(symbol, center: CGPoint(x: G.box / 2, y: G.box / 2), size: 11, color: NSColor(white: 1, alpha: 0.85))
        ctx.restoreGState()
    }

    private static func drawText(_ text: String, center: CGPoint, size: CGFloat, color: NSColor) {
        let attributes: [NSAttributedString.Key: Any] = [
            .font: NSFont.systemFont(ofSize: size, weight: .bold),
            .foregroundColor: color,
        ]
        let string = NSAttributedString(string: text, attributes: attributes)
        let bounds = string.size()
        string.draw(at: CGPoint(x: center.x - bounds.width / 2, y: center.y - bounds.height / 2))
    }
}

/// Élément de la barre des menus : la pilule, le panneau au clic gauche, le menu au clic droit.
@MainActor
final class StatusController: NSObject, NSPopoverDelegate {
    private let state: AppState
    private let item: NSStatusItem
    private let popover = NSPopover()
    private var observation: AnyCancellable?

    init(state: AppState) {
        self.state = state
        item = NSStatusBar.system.statusItem(withLength: NSStatusItem.variableLength)
        super.init()

        if let button = item.button {
            button.imageScaling = .scaleNone
            button.target = self
            button.action = #selector(clicked(_:))
            button.sendAction(on: [.leftMouseUp, .rightMouseUp])
            button.imagePosition = .imageOnly
            button.toolTip = "Hermes Quota Bar"
        }

        // Le contenu du panneau n'est créé qu'au clic et libéré à la fermeture (mémoire).
        popover.behavior = .transient
        popover.animates = true
        popover.delegate = self

        // Redessine la pilule à chaque changement d'état (après la mise à jour publiée).
        observation = state.objectWillChange.sink { [weak self] _ in
            DispatchQueue.main.async { self?.redraw() }
        }
        redraw()
        // La fenêtre de l'élément n'a sa vraie hauteur qu'après la première mise en page.
        DispatchQueue.main.async { [weak self] in self?.redraw() }
        NotificationCenter.default.addObserver(forName: NSApplication.didChangeScreenParametersNotification, object: nil, queue: .main) { [weak self] _ in
            Task { @MainActor in self?.redraw() }
        }
    }

    /// Hauteur réelle de la barre des menus. `NSStatusBar.thickness` répond toujours 22,
    /// même sur un MacBook à encoche dont la barre fait environ 37 pt : on mesure la
    /// fenêtre de l'élément, sinon l'écran.
    private var menuBarHeight: CGFloat {
        if let height = item.button?.window?.frame.height, height >= 20 { return height }
        if let screen = NSScreen.main {
            let height = screen.frame.maxY - screen.visibleFrame.maxY
            if height >= 20 { return height }
        }
        return NSStatusBar.system.thickness
    }

    /// Même gabarit que la pilule de Spotify, mesuré au pixel sur une capture (Spotify 48 px,
    /// Hermes 44 px avec l'ancienne marge de 10 pt) : la barre moins 7,5 pt
    /// (environ 29,5 pt sur une barre à encoche de 37 pt).
    private var pillHeight: CGFloat {
        min(31, max(18, menuBarHeight - 7.5))
    }

    func redraw() {
        item.button?.image = PillRenderer.image(for: state.pillModel, pillHeight: pillHeight)
        item.button?.toolTip = tooltip()
    }

    private func tooltip() -> String {
        if !state.errorMessage.isEmpty { return "Hermes Quota Bar : " + state.errorMessage }
        let parts = state.visibleProviders.compactMap { provider -> String? in
            guard let session = provider.sessionAndWeek.session ?? provider.sessionAndWeek.week,
                  let value = Wording.displayPercent(session.remainingPercent, mode: state.config.displayMode) else { return nil }
            return "\(provider.displayName) \(value)\(Wording.percentSpace)%"
        }
        return parts.isEmpty ? "Hermes Quota Bar" : parts.joined(separator: " · ")
    }

    @objc private func clicked(_ sender: NSStatusBarButton) {
        let event = NSApp.currentEvent
        if event?.type == .rightMouseUp || event?.modifierFlags.contains(.control) == true {
            showMenu()
        } else {
            togglePopover()
        }
    }

    func togglePopover() {
        if popover.isShown {
            popover.performClose(nil)
            return
        }
        guard let button = item.button else { return }
        if popover.contentViewController == nil {
            let hosting = NSHostingController(rootView: PanelView().environmentObject(state))
            hosting.sizingOptions = .preferredContentSize
            popover.contentViewController = hosting
        }
        popover.show(relativeTo: button.bounds, of: button, preferredEdge: .minY)
        NSApp.activate(ignoringOtherApps: true)
        popover.contentViewController?.view.window?.makeKey()
        // Données de plus d'une minute : on relit en arrière-plan.
        if let last = state.lastUpdate, Date().timeIntervalSince(last) < 60 { return }
        Task { await state.refresh() }
    }

    private func showMenu() {
        let menu = NSMenu()
        let title = NSMenuItem(title: "Hermes Quota Bar", action: nil, keyEquivalent: "")
        title.isEnabled = false
        menu.addItem(title)
        menu.addItem(.separator())
        menu.addItem(entry("Actualiser", #selector(refreshNow), "r"))
        menu.addItem(entry("Ouvrir Hermes", #selector(openHermes), ""))
        menu.addItem(entry(state.needsLogin ? "Se connecter" : "Se reconnecter", #selector(reconnect), ""))
        menu.addItem(entry("Réglages...", #selector(openSettings), ","))
        menu.addItem(.separator())
        menu.addItem(entry("Quitter", #selector(quit), "q"))
        item.menu = menu
        item.button?.performClick(nil)
        item.menu = nil
    }

    private func entry(_ title: String, _ action: Selector, _ key: String) -> NSMenuItem {
        let menuItem = NSMenuItem(title: title, action: action, keyEquivalent: key)
        menuItem.target = self
        return menuItem
    }

    /// Panneau fermé : on détruit ses vues SwiftUI et on rend la mémoire libre au système.
    func popoverDidClose(_ notification: Notification) {
        popover.contentViewController = nil
        DispatchQueue.main.asyncAfter(deadline: .now() + 1) { Memory.relieve() }
    }

    @objc private func refreshNow() { Task { await state.refresh() } }

    @objc private func openHermes() {
        if let url = URL(string: state.config.baseURL), state.config.isConfigured { NSWorkspace.shared.open(url) }
    }

    @objc private func reconnect() {
        switch state.config.authMode {
        case .browser?: Task { await state.browserLogin() }
        default: SettingsWindow.shared.show(state: state)
        }
    }

    @objc func openSettings() {
        popover.performClose(nil)
        SettingsWindow.shared.show(state: state)
    }

    @objc private func quit() { NSApp.terminate(nil) }
}
#endif
