import Foundation

/// Connexion au tableau de bord Hermes : PKCE S256 (RFC 7636), flux natif RFC 8252
/// avec retour sur la boucle locale, validation de l'adresse et détection du mode.
public enum Auth {
    // MARK: PKCE

    public static func base64url(_ bytes: [UInt8]) -> String {
        Data(bytes).base64EncodedString()
            .replacingOccurrences(of: "+", with: "-")
            .replacingOccurrences(of: "/", with: "_")
            .replacingOccurrences(of: "=", with: "")
    }

    public static func randomBytes(_ count: Int) -> [UInt8] {
        var generator = SystemRandomNumberGenerator()
        return (0..<max(1, count)).map { _ in UInt8.random(in: 0...255, using: &generator) }
    }

    /// `base64url(SHA256(ASCII(verifier)))`, sans remplissage.
    public static func codeChallenge(_ verifier: String) -> String {
        verifier.isEmpty ? "" : base64url(SHA256.hash(Array(verifier.utf8)))
    }

    public struct PKCE: Equatable, Sendable {
        public let verifier: String
        public let challenge: String
        public let state: String
    }

    public static func makePKCE() -> PKCE {
        let verifier = base64url(randomBytes(32)) // 43 caractères
        return PKCE(verifier: verifier, challenge: codeChallenge(verifier), state: base64url(randomBytes(16)))
    }

    // MARK: Adresse du serveur

    public enum URLCheck: Equatable, Sendable {
        case ok(String)
        case invalid(String)
    }

    /// Valide l'adresse saisie. Sans schéma, `https://` est ajouté. `http://` n'est accepté
    /// que pour une adresse locale (ce Mac, réseau privé, `.local`, Tailscale) : ailleurs le
    /// jeton circulerait en clair. Ni requête, ni fragment, ni espace.
    public static func validateServerURL(_ input: String) -> URLCheck {
        var text = input.trimmingCharacters(in: .whitespacesAndNewlines)
        while text.hasSuffix("/") { text.removeLast() }
        if text.isEmpty { return .invalid("Indiquez l'adresse de votre Hermes") }
        if !text.contains("://") { text = "https://" + text }

        let scheme: String
        let rest: Substring
        if text.lowercased().hasPrefix("https://") { scheme = "https"; rest = text.dropFirst(8) }
        else if text.lowercased().hasPrefix("http://") { scheme = "http"; rest = text.dropFirst(7) }
        else { return .invalid("L'adresse doit commencer par https://") }

        let chars = Array(rest)
        var i = 0
        var host = ""
        if i < chars.count, chars[i] == "[" { // IPv6 littérale
            guard let close = chars.firstIndex(of: "]") else { return .invalid("Adresse IPv6 incomplète") }
            host = String(chars[0...close])
            i = close + 1
            guard host.dropFirst().dropLast().allSatisfy({ $0.isHexDigit || $0 == ":" }), host.count > 2 else {
                return .invalid("Adresse IPv6 invalide")
            }
        } else {
            while i < chars.count, chars[i].isASCII, chars[i].isLetter || chars[i].isNumber || chars[i] == "." || chars[i] == "-" {
                host.append(chars[i]); i += 1
            }
        }
        if host.isEmpty { return .invalid("Nom de serveur manquant") }
        if i < chars.count, chars[i] == ":" {
            i += 1
            var port = ""
            while i < chars.count, chars[i].isASCII, chars[i].isNumber { port.append(chars[i]); i += 1 }
            guard !port.isEmpty, port.count <= 5, let value = Int(port), value > 0, value <= 65535 else {
                return .invalid("Port invalide")
            }
        }
        if i < chars.count {
            guard chars[i] == "/" else { return .invalid("Caractère inattendu dans l'adresse") }
            for c in chars[i...] {
                guard c.isASCII, c.isLetter || c.isNumber || "._~-/".contains(c) else {
                    return .invalid("Pas de ?, # ni d'espace dans l'adresse")
                }
            }
        }
        if scheme == "http", !isLocalHost(host) {
            return .invalid("http:// n'est accepté que pour une adresse locale : utilisez https://")
        }
        return .ok(scheme + "://" + String(rest))
    }

    /// Ce Mac, réseau privé (RFC 1918), lien local, `.local` (Bonjour) ou Tailscale (100.64/10).
    public static func isLocalHost(_ rawHost: String) -> Bool {
        let host = rawHost.lowercased()
        if host == "localhost" || host.hasSuffix(".local") || host == "[::1]" { return true }
        let parts = host.split(separator: ".").compactMap { Int($0) }
        guard parts.count == 4, host.split(separator: ".").count == 4, parts.allSatisfy({ (0...255).contains($0) }) else { return false }
        switch (parts[0], parts[1]) {
        case (127, _), (10, _), (192, 168), (169, 254): return true
        case (172, 16...31): return true
        case (100, 64...127): return true
        default: return false
        }
    }

    // MARK: Mode de connexion

    public enum Mode: String, Codable, Equatable, Sendable {
        /// Navigateur + PKCE + boucle locale (`native_pkce`).
        case browser
        /// Jeton de session collé à la main (déploiement sans connexion interactive).
        case token
        /// Aucune authentification (Hermes local non protégé).
        case none

        public var description: String {
            switch self {
            case .browser: return "Connexion par le navigateur"
            case .token: return "Jeton de session"
            case .none: return "Aucune authentification"
            }
        }
    }

    public struct ServerStatus: Equatable, Sendable {
        public var authRequired: Bool
        public var authFlows: [String]
        public var version: String

        public var mode: Mode {
            if !authRequired { return .none }
            return authFlows.contains("native_pkce") ? .browser : .token
        }
    }

    /// Lit `GET /api/status` (public). `nil` si ce n'est pas une réponse Hermes.
    public static func serverStatus(from data: Data) -> ServerStatus? {
        guard let object = try? JSONSerialization.jsonObject(with: data) as? [String: Any],
              object["auth_required"] != nil || object["version"] != nil else { return nil }
        let flows = (object["auth_flows"] as? [Any] ?? []).compactMap { $0 as? String }
        return ServerStatus(authRequired: JSONValue.bool(object["auth_required"]),
                            authFlows: flows,
                            version: JSONValue.text(object["version"]))
    }

    /// `GET /api/auth/providers` : un seul fournisseur d'identité → on le nomme dans l'URL,
    /// plusieurs → le serveur affiche son propre choix (`nil`).
    public static func singleLoginProvider(from data: Data) -> String? {
        guard let object = try? JSONSerialization.jsonObject(with: data) as? [String: Any],
              let providers = object["providers"] as? [Any] else { return nil }
        let names = providers.compactMap { ($0 as? [String: Any])?["name"] as? String }
            .filter { !$0.trimmingCharacters(in: .whitespaces).isEmpty }
        return names.count == 1 ? names[0] : nil
    }

    // MARK: URL d'autorisation

    /// Encodage pourcent : tout sauf les caractères non réservés.
    public static func escape(_ text: String) -> String {
        var out = ""
        for byte in text.utf8 {
            let c = Character(UnicodeScalar(byte))
            if c.isASCII, c.isLetter || c.isNumber || "-_.~".contains(c) { out.append(c) }
            else { out += String(format: "%%%02X", byte) }
        }
        return out
    }

    public static func authorizeURL(base: String, challenge: String, state: String, redirectURI: String, provider: String?) -> String {
        var url = "\(base)/auth/native/authorize?code_challenge=\(challenge)&code_challenge_method=S256"
            + "&redirect_uri=\(escape(redirectURI))&state=\(state)"
        if let provider, !provider.isEmpty { url += "&provider=" + escape(provider) }
        return url
    }

    // MARK: Retour sur la boucle locale

    public struct HTTPRequest: Equatable, Sendable {
        public var method: String
        public var target: String
        public var query: [(String, String)]

        public func value(_ name: String) -> String? { query.first { $0.0 == name }?.1 }

        public static func == (a: HTTPRequest, b: HTTPRequest) -> Bool {
            a.method == b.method && a.target == b.target && a.query.map { $0.0 + "=" + $0.1 } == b.query.map { $0.0 + "=" + $0.1 }
        }
    }

    public static func percentDecode(_ text: String) -> String {
        let bytes = Array(text.utf8)
        var out: [UInt8] = []
        var i = 0
        while i < bytes.count {
            if bytes[i] == 37, i + 2 < bytes.count,
               let value = UInt8(String(decoding: bytes[(i + 1)...(i + 2)], as: UTF8.self), radix: 16) {
                out.append(value); i += 3; continue
            }
            out.append(bytes[i] == 43 ? 32 : bytes[i])
            i += 1
        }
        return String(decoding: out, as: UTF8.self)
    }

    /// Analyse la première ligne d'une requête (`GET /callback?code=...&state=... HTTP/1.1`).
    public static func parseRequest(_ data: Data) -> HTTPRequest? {
        guard !data.isEmpty else { return nil }
        let text = String(decoding: data, as: UTF8.self)
        let firstLine = text.components(separatedBy: "\r\n").first ?? ""
        let parts = firstLine.split(separator: " ", omittingEmptySubsequences: false)
        guard parts.count >= 2, !parts[0].isEmpty, !parts[1].isEmpty else { return nil }
        let target = String(parts[1])
        var query: [(String, String)] = []
        if let mark = target.firstIndex(of: "?") {
            for pair in target[target.index(after: mark)...].split(separator: "&") where !pair.isEmpty {
                let kv = pair.split(separator: "=", maxSplits: 1, omittingEmptySubsequences: false)
                query.append((percentDecode(String(kv[0])), kv.count > 1 ? percentDecode(String(kv[1])) : ""))
            }
        }
        return HTTPRequest(method: String(parts[0]), target: target, query: query)
    }

    public enum CallbackOutcome: Equatable, Sendable {
        case accepted(code: String)
        case invalidState
        case refused(error: String)
        case missingCode
    }

    public static let maxCallbackError = 100

    /// Le `state` est vérifié avant tout le reste.
    public static func evaluate(_ request: HTTPRequest, expectedState: String) -> CallbackOutcome {
        guard request.value("state") == expectedState, !expectedState.isEmpty else { return .invalidState }
        let error = String((request.value("error") ?? "").prefix(maxCallbackError))
        if !error.isEmpty { return .refused(error: error) }
        let code = request.value("code") ?? ""
        return code.isEmpty ? .missingCode : .accepted(code: code)
    }

    public static func htmlEncode(_ text: String) -> String {
        var out = ""
        for c in text {
            switch c {
            case "&": out += "&amp;"
            case "<": out += "&lt;"
            case ">": out += "&gt;"
            case "\"": out += "&quot;"
            case "'": out += "&#39;"
            default: out.append(c)
            }
        }
        return out
    }

    /// Réponse HTTP complète de la page de retour, texte encodé et en-têtes défensifs.
    public static func callbackResponse(_ outcome: CallbackOutcome) -> String {
        let status: Int, title: String, message: String
        switch outcome {
        case .accepted:
            (status, title, message) = (200, "Connexion réussie", "Vous pouvez fermer cet onglet et revenir à Hermes Quota Bar.")
        case .refused(let error):
            (status, title, message) = (400, "Connexion refusée", "Erreur : \(error)")
        case .invalidState:
            (status, title, message) = (400, "Requête invalide", "Paramètre state incorrect. Recommencez la connexion.")
        case .missingCode:
            (status, title, message) = (400, "Requête invalide", "Code manquant. Recommencez la connexion.")
        }
        let t = htmlEncode(title), m = htmlEncode(message)
        let body = "<!doctype html><html lang=\"fr\"><head><meta charset=\"utf-8\"><title>\(t)</title></head>"
            + "<body style=\"margin:0;height:100vh;display:flex;align-items:center;justify-content:center;"
            + "background:#161618;color:#f2f2f2;font-family:-apple-system,BlinkMacSystemFont,Helvetica,sans-serif\">"
            + "<div style=\"text-align:center;padding:32px\"><h1 style=\"font-size:22px;font-weight:600;margin:0 0 12px 0\">\(t)</h1>"
            + "<p style=\"margin:0;color:#b9b9bd\">\(m)</p></div></body></html>"
        return "HTTP/1.1 \(status) \(status == 200 ? "OK" : "Bad Request")\r\n"
            + "Content-Type: text/html; charset=utf-8\r\n"
            + "Content-Length: \(body.utf8.count)\r\n"
            + "Connection: close\r\nCache-Control: no-store\r\n"
            + "Content-Security-Policy: default-src 'none'; style-src 'unsafe-inline'\r\n"
            + "X-Content-Type-Options: nosniff\r\n\r\n" + body
    }

    // MARK: Jetons

    public struct TokenSet: Equatable, Sendable {
        public var accessToken: String
        public var refreshToken: String
        public var expiresAt: Double
        public var provider: String
    }

    /// Corps de `/auth/native/token` ou `/auth/native/refresh`. `nil` sans jeton d'accès.
    public static func tokenSet(from data: Data) -> TokenSet? {
        guard let object = try? JSONSerialization.jsonObject(with: data) as? [String: Any] else { return nil }
        let access = JSONValue.text(object["access_token"])
        if access.isEmpty { return nil }
        return TokenSet(accessToken: access,
                        refreshToken: JSONValue.text(object["refresh_token"]),
                        expiresAt: JSONValue.number(object["expires_at"]) ?? 0,
                        provider: JSONValue.text(object["provider"]))
    }

    /// Renouveler 60 s avant l'expiration, ou tout de suite si elle est inconnue.
    public static func needsRefresh(expiresAt: Double, now: Double) -> Bool {
        expiresAt <= 0 || now >= expiresAt - 60
    }

    /// Statut du renouvellement : -1 aucun jeton enregistré, 0 réseau, sinon HTTP.
    /// Navigateur seulement si le serveur a refusé le jeton (4xx) ou s'il n'y en a pas :
    /// jamais pour une panne réseau ou serveur, la session est peut-être encore valable.
    public static func refreshFailureNeedsLogin(_ status: Int) -> Bool {
        status == -1 || (400..<500).contains(status)
    }

    /// Tentatives rapprochées après une erreur réseau ou serveur, puis rythme normal.
    public static let quickRetrySeconds: [Int] = [10, 20, 40, 60]

    public static func nextDelaySeconds(failures: Int, normal: Int) -> Int {
        if failures <= 0 { return normal }
        let index = failures - 1
        return index < quickRetrySeconds.count ? min(quickRetrySeconds[index], max(1, normal)) : normal
    }
}
