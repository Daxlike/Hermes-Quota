#if os(macOS)
import AppKit
import Darwin
import Foundation
import Security
import ServiceManagement

/// Version et chemins de l'application.
enum AppInfo {
    static var version: String {
        Bundle.main.object(forInfoDictionaryKey: "CFBundleShortVersionString") as? String ?? "1.0.0"
    }

    static var supportDirectory: URL {
        let base = FileManager.default.urls(for: .applicationSupportDirectory, in: .userDomainMask)[0]
        return base.appendingPathComponent("HermesQuotaBar", isDirectory: true)
    }

    static var configURL: URL { supportDirectory.appendingPathComponent("config.json") }

    static var logURL: URL {
        FileManager.default.urls(for: .libraryDirectory, in: .userDomainMask)[0]
            .appendingPathComponent("Logs/HermesQuotaBar.log")
    }
}

/// Journal texte, sans jeton ni corps de réponse : seulement des états et des codes.
/// Remis à zéro au-delà de 200 Ko.
enum Log {
    private static let queue = DispatchQueue(label: "fr.relbisa.HermesQuotaBar.log")

    static func write(_ message: String) {
        let stamp = ISO8601DateFormatter().string(from: Date())
        let line = Data("\(stamp) \(message)\n".utf8)
        queue.async {
            let url = AppInfo.logURL
            let fm = FileManager.default
            try? fm.createDirectory(at: url.deletingLastPathComponent(), withIntermediateDirectories: true)
            if let size = (try? fm.attributesOfItem(atPath: url.path))?[.size] as? Int, size > 200_000 {
                try? fm.removeItem(at: url)
            }
            if let handle = try? FileHandle(forWritingTo: url) {
                handle.seekToEndOfFile()
                handle.write(line)
                try? handle.close()
            } else {
                try? line.write(to: url)
            }
        }
    }
}

/// Trousseau macOS (mot de passe générique) : jeton de renouvellement ou jeton de session.
/// Un élément par serveur : changer d'adresse ne réutilise jamais le jeton d'un autre Hermes.
enum Keychain {
    static let service = "fr.relbisa.HermesQuotaBar"

    static func refreshAccount(_ baseURL: String) -> String { "refresh|" + baseURL }
    static func tokenAccount(_ baseURL: String) -> String { "token|" + baseURL }

    private static func query(_ account: String) -> [String: Any] {
        [kSecClass as String: kSecClassGenericPassword,
         kSecAttrService as String: service,
         kSecAttrAccount as String: account]
    }

    /// Copie en mémoire : chaque lecture du trousseau peut faire demander le mot de passe
    /// macOS (app signée ad hoc), on ne le lit donc qu'une fois par compte et par lancement.
    @MainActor private static var cache: [String: String?] = [:]

    @MainActor
    static func read(_ account: String) -> String? {
        if let hit = cache[account] { return hit }
        let value = readFromKeychain(account)
        cache[account] = .some(value)
        return value
    }

    private static func readFromKeychain(_ account: String) -> String? {
        var q = query(account)
        q[kSecReturnData as String] = true
        q[kSecMatchLimit as String] = kSecMatchLimitOne
        var item: CFTypeRef?
        guard SecItemCopyMatching(q as CFDictionary, &item) == errSecSuccess, let data = item as? Data else { return nil }
        let value = String(decoding: data, as: UTF8.self)
        return value.isEmpty ? nil : value
    }

    @MainActor
    @discardableResult
    static func write(_ value: String, account: String) -> Bool {
        cache[account] = .some(value)
        let data = Data(value.utf8)
        let status = SecItemUpdate(query(account) as CFDictionary, [kSecValueData as String: data] as CFDictionary)
        if status == errSecItemNotFound {
            var add = query(account)
            add[kSecValueData as String] = data
            add[kSecAttrAccessible as String] = kSecAttrAccessibleAfterFirstUnlock
            add[kSecAttrLabel as String] = "Hermes Quota Bar"
            return SecItemAdd(add as CFDictionary, nil) == errSecSuccess
        }
        return status == errSecSuccess
    }

    @MainActor
    static func delete(_ account: String) {
        cache[account] = .some(nil)
        SecItemDelete(query(account) as CFDictionary)
    }
}

/// Lancement à l'ouverture de session (macOS 13 et plus).
enum LaunchAtLogin {
    static var isEnabled: Bool { SMAppService.mainApp.status == .enabled }

    static func set(_ enabled: Bool) {
        do {
            if enabled { try SMAppService.mainApp.register() } else { try SMAppService.mainApp.unregister() }
        } catch {
            Log.write("ouverture de session : echec (\(error.localizedDescription))")
        }
    }
}

/// Rend au système les pages mémoire libérées mais encore réservées par l'allocateur
/// (la mesure vmmap montrait ~9 Mo de trous entre les objets).
enum Memory {
    static func relieve() {
        _ = malloc_zone_pressure_relief(nil, 0)
    }
}

/// Icône Hermes du panneau (variantes claire et sombre copiées dans Resources par build.sh).
enum HermesIcon {
    static func image(dark: Bool) -> NSImage? {
        Bundle.main.image(forResource: dark ? "hermes-dark" : "hermes-light")
    }
}
#endif
