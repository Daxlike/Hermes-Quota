// Point d'entrée. L'application n'existe que sous macOS ; ailleurs (Linux, où tournent
// les tests de QuotaCore) l'exécutable se contente d'un message.
#if os(macOS)
import AppKit

@main
enum HermesQuotaBarEntry {
    @MainActor
    static func main() {
        let app = NSApplication.shared
        let delegate = AppDelegate()
        app.delegate = delegate
        app.setActivationPolicy(.accessory)
        withExtendedLifetime(delegate) { app.run() }
    }
}
#else
@main
enum HermesQuotaBarEntry {
    static func main() {
        print("Hermes Quota Bar ne fonctionne que sous macOS.")
    }
}
#endif
