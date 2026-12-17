import Foundation
import XCTest
@testable import QuotaCore

final class ModelTests: XCTestCase {
    func fixture(_ name: String) throws -> Data {
        let url = try XCTUnwrap(Bundle.module.url(forResource: name, withExtension: "json", subdirectory: "Fixtures"))
        return try Data(contentsOf: url)
    }

    func testPayloadSample() throws {
        let providers = try XCTUnwrap(Payload.parse(try fixture("model-options-sample")))
        XCTAssertEqual(providers.map(\.slug), ["nous", "anthropic", "openai-codex", "ollama-cloud"], "moa ignoré")
        let claude = providers[1]
        XCTAssertEqual(claude.displayName, "Claude")
        XCTAssertEqual(claude.windows.count, 2)
        XCTAssertEqual(claude.windows[0].remainingPercent, 93)
        XCTAssertEqual(claude.windows[1].remainingPercent, 0)
        XCTAssertEqual(claude.windows[0].labelFr, "Session · 5 h")
        XCTAssertEqual(claude.windows[1].labelFr, "Semaine")
        XCTAssertEqual(claude.minRemaining, 0)
        let (session, week) = claude.sessionAndWeek
        XCTAssertEqual(session?.label, "Current session")
        XCTAssertEqual(week?.label, "Current week")
        XCTAssertEqual(providers[2].displayName, "ChatGPT / Codex")
        XCTAssertFalse(providers[0].hasUsage)
        XCTAssertNil(Payload.parse(Data("[1,2]".utf8)))
        XCTAssertEqual(Payload.parse(Data("{}".utf8)), [])
    }

    func testAccountsAndOnDemand() throws {
        let json = """
        {"providers":[
          {"slug":"openai-codex","name":"Codex","authenticated":true,"usage":{"accounts":[
            {"id":"a","label":"Perso","state":"ok","windows":[{"label":"Session","used_percent":"40","resets_at":"2026-12-16T22:00:00Z"}]},
            {"id":"b","label":"Pro","state":"limited","resets_at":"2026-12-17T08:00:00+01:00"},
            {"id":"c","label":"Off","state":"unavailable"}]}},
          {"slug":"claude-subscription","name":"Claude sub","authenticated":true,"usage":{"on_demand":true}}
        ]}
        """
        let providers = try XCTUnwrap(Payload.parse(Data(json.utf8)))
        XCTAssertEqual(providers[0].accounts.count, 2)
        XCTAssertEqual(providers[0].accounts[1].windows.first?.remainingPercent, 0, "compte limité = fenêtre synthétique à 0 %")
        XCTAssertEqual(providers[0].accountWindows.count, 2)
        XCTAssertEqual(providers[1].displayName, "Claude")
        XCTAssertTrue(Payload.needsOnDemandRead(providers))

        let extra = try XCTUnwrap(Payload.parse(Data("""
        {"providers":[{"slug":"claude-subscription","usage":{"on_demand":true,"windows":[{"label":"Current session","used_percent":12}]}}]}
        """.utf8)))
        let merged = Payload.merge(providers, onDemand: extra)
        XCTAssertEqual(merged[1].windows.first?.remainingPercent, 88)
        XCTAssertFalse(Payload.needsOnDemandRead(merged))
    }

    func testFollowUp() throws {
        let full = try XCTUnwrap(Payload.parse(try fixture("model-options-sample")))
        XCTAssertTrue(Payload.needsFollowUp(previous: nil, current: full), "première lecture, Nous sans quota")
        XCTAssertFalse(Payload.needsFollowUp(previous: full, current: full), "rien de perdu")
        var cold = full
        cold[1].windows = []
        XCTAssertTrue(Payload.needsFollowUp(previous: full, current: cold), "Claude a perdu son quota")
        let onlyWithUsage = full.filter(\.hasUsage)
        XCTAssertFalse(Payload.needsFollowUp(previous: nil, current: onlyWithUsage))
    }

    func testBands() {
        XCTAssertEqual(Band.from(remaining: 51), .green)
        XCTAssertEqual(Band.from(remaining: 50), .orange)
        XCTAssertEqual(Band.from(remaining: 20), .orange)
        XCTAssertEqual(Band.from(remaining: 19.9), .red)
        XCTAssertEqual(Band.from(remaining: nil), .grey)
    }

    func testVisibility() {
        let withQuota = QuotaProvider(slug: "a", rawName: "A", displayName: "A", authenticated: true,
                                      windows: [QuotaWindow(label: "Session", usedPercent: 10, resetsAt: nil)], accounts: [], onDemand: false)
        let without = QuotaProvider(slug: "n", rawName: "N", displayName: "N", authenticated: true, windows: [], accounts: [], onDemand: false)
        XCTAssertTrue(Visibility.isShown(withQuota, shown: [], hidden: []))
        XCTAssertFalse(Visibility.isShown(without, shown: [], hidden: []))
        XCTAssertTrue(Visibility.isShown(without, shown: ["n"], hidden: []))
        XCTAssertFalse(Visibility.isShown(withQuota, shown: ["a"], hidden: ["a"]), "masquer prime")

        var lists = Visibility.toggle(withQuota, show: false, shown: [], hidden: [])
        XCTAssertEqual(lists.hidden, ["a"])
        lists = Visibility.toggle(withQuota, show: true, shown: lists.shown, hidden: lists.hidden)
        XCTAssertEqual(lists.hidden, [], "retour à la règle par défaut : rien d'écrit")
        lists = Visibility.toggle(without, show: true, shown: [], hidden: [])
        XCTAssertEqual(lists.shown, ["n"])
    }
}

final class WordingTests: XCTestCase {
    let paris = TimeZone(identifier: "Europe/Paris")!

    func testLabelsAndDurations() {
        XCTAssertEqual(Wording.windowLabelFr("Weekly"), "Semaine")
        XCTAssertEqual(Wording.windowLabelFr("  "), "Fenêtre")
        XCTAssertEqual(Wording.windowLabelFr("Bizarre"), "Bizarre")
        XCTAssertEqual(Wording.windowDurationHours("Current session"), 5)
        XCTAssertEqual(Wording.windowDurationHours("Monthly credits"), 720)
        XCTAssertNil(Wording.windowDurationHours("Quota clé"))

        XCTAssertEqual(Wording.countdown(seconds: 45 * 60), "45 min")
        XCTAssertEqual(Wording.countdown(seconds: 2 * 3600 + 13 * 60), "2 h 13")
        XCTAssertEqual(Wording.countdown(seconds: 4 * 3600 + 2 * 60), "4 h 02")
        XCTAssertEqual(Wording.countdown(seconds: 3 * 3600), "3 h")
        XCTAssertEqual(Wording.countdown(seconds: 10), "1 min")

        XCTAssertEqual(Wording.approxDuration(hours: 0.63), "38 min")
        XCTAssertEqual(Wording.approxDuration(hours: 3.4), "3 h 25")
        XCTAssertEqual(Wording.approxDuration(hours: 13.2), "13 h")
        XCTAssertEqual(Wording.approxDuration(hours: 30), "1 j 6 h")
        XCTAssertEqual(Wording.approxDuration(hours: 48), "2 j")
    }

    func testPercentLabels() {
        XCTAssertEqual(Wording.percentLabel(72, mode: .restant), "72\u{202F}% restant")
        XCTAssertEqual(Wording.percentLabel(72, mode: .consomme), "28\u{202F}% consommé")
        XCTAssertEqual(Wording.percentLabel(nil, mode: .restant), "n/d")
        XCTAssertEqual(Wording.displayPercent(33.5, mode: .restant), 34)
    }

    func testResetLabel() {
        let now = ISO8601.parse("2026-12-16T22:41:00Z")!
        XCTAssertEqual(Wording.resetLabel(ISO8601.parse("2026-12-17T00:54:00Z"), now: now, timeZone: paris), "réinitialisé dans 2 h 13")
        XCTAssertEqual(Wording.resetLabel(ISO8601.parse("2026-12-18T15:37:00Z"), now: now, timeZone: paris), "réinitialisé ven. 18/12 à 16:37")
        XCTAssertEqual(Wording.resetLabel(nil, now: now, timeZone: paris), "réinitialisation inconnue")
        XCTAssertEqual(Wording.resetLabel(ISO8601.parse("2026-12-16T22:00:00Z"), now: now, timeZone: paris), "réinitialisation imminente")
    }

    func testPace() {
        let now = ISO8601.parse("2026-12-16T12:00:00Z")!
        // Semaine ouverte depuis 3 jours, 66 % consommés : épuisée dans ~1,5 jour, reset dans 4 jours.
        let reset = now.addingTimeInterval(4 * 86400)
        let pace = Wording.pace(label: "Weekly", usedPercent: 66, resetsAt: reset, now: now)
        XCTAssertTrue(pace.isWarning)
        XCTAssertEqual(pace.text, "au rythme actuel : épuisé dans ~1 j 13 h")
        XCTAssertEqual(Wording.pace(label: "Weekly", usedPercent: 10, resetsAt: reset, now: now), .holds)
        XCTAssertEqual(Wording.pace(label: "Weekly", usedPercent: 0, resetsAt: reset, now: now), .none)
        XCTAssertEqual(Wording.pace(label: "Weekly", usedPercent: 100, resetsAt: reset, now: now), .none)
        XCTAssertEqual(Wording.pace(label: "Inconnu", usedPercent: 50, resetsAt: reset, now: now), .none)
        // Session ouverte il y a 5 min : trop tôt.
        XCTAssertEqual(Wording.pace(label: "Session", usedPercent: 30, resetsAt: now.addingTimeInterval(5 * 3600 - 300), now: now), .none)
    }

    func testErrors() {
        XCTAssertEqual(Wording.friendlyError("http-502"), "Erreur Hermes (HTTP 502)")
        XCTAssertEqual(Wording.friendlyError(""), "")
        XCTAssertFalse(Wording.friendlyError("network").isEmpty)
    }
}

final class ISO8601Tests: XCTestCase {
    func testParse() {
        XCTAssertEqual(ISO8601.parse("1970-01-01T00:00:00Z")?.timeIntervalSince1970, 0)
        XCTAssertEqual(ISO8601.parse("2026-11-17T22:10:00.309447+00:00")!.timeIntervalSince1970, 1_794_953_400.309447, accuracy: 0.0001)
        XCTAssertEqual(ISO8601.parse("2026-11-17T23:10:00+01:00")?.timeIntervalSince1970, 1_794_953_400)
        XCTAssertEqual(ISO8601.parse("2026-11-17T23:10:00+0100")?.timeIntervalSince1970, 1_794_953_400)
        XCTAssertEqual(ISO8601.parse("2026-11-17T22:10:00")?.timeIntervalSince1970, 1_794_953_400, "sans décalage : UTC")
        XCTAssertEqual(ISO8601.parse("2026-11-17")?.timeIntervalSince1970, 1_794_873_600)
        XCTAssertNil(ISO8601.parse(""))
        XCTAssertNil(ISO8601.parse("2026-13-01T00:00:00Z"))
        XCTAssertNil(ISO8601.parse("demain"))
        XCTAssertNil(ISO8601.parse("2026-11-17T22:10:00Zjunk"))
    }
}

final class AuthTests: XCTestCase {
    func testSHA256AndPKCE() {
        func hex(_ b: [UInt8]) -> String { b.map { String(format: "%02x", $0) }.joined() }
        XCTAssertEqual(hex(SHA256.hash([])), "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855")
        XCTAssertEqual(hex(SHA256.hash(Array("abc".utf8))), "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad")
        let long = Array(String(repeating: "a", count: 1000).utf8)
        XCTAssertEqual(hex(SHA256.hash(long)), "41edece42d63e8d9bf515a9ba6932e1c20cbc9f5a5d134645adb5db1b9737ea3")
        // Vecteur de la RFC 7636, annexe B.
        XCTAssertEqual(Auth.codeChallenge("dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk"), "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM")
        let pkce = Auth.makePKCE()
        XCTAssertEqual(pkce.verifier.count, 43)
        XCTAssertEqual(pkce.challenge, Auth.codeChallenge(pkce.verifier))
        XCTAssertGreaterThanOrEqual(pkce.state.count, 16)
        XCTAssertNotEqual(pkce.verifier, Auth.makePKCE().verifier)
        XCTAssertTrue(pkce.verifier.allSatisfy { $0.isLetter || $0.isNumber || $0 == "-" || $0 == "_" })
    }

    func testServerURL() {
        XCTAssertEqual(Auth.validateServerURL("https://hermes.example.com/"), .ok("https://hermes.example.com"))
        XCTAssertEqual(Auth.validateServerURL("  hermes.exemple.fr  "), .ok("https://hermes.exemple.fr"))
        XCTAssertEqual(Auth.validateServerURL("https://h.fr:8443/dash"), .ok("https://h.fr:8443/dash"))
        XCTAssertEqual(Auth.validateServerURL("http://localhost:9119"), .ok("http://localhost:9119"))
        XCTAssertEqual(Auth.validateServerURL("http://192.168.1.20:9119"), .ok("http://192.168.1.20:9119"))
        XCTAssertEqual(Auth.validateServerURL("http://[::1]:9119"), .ok("http://[::1]:9119"))
        XCTAssertEqual(Auth.validateServerURL("http://mac-mini.local:9119"), .ok("http://mac-mini.local:9119"))
        XCTAssertEqual(Auth.validateServerURL("http://100.101.2.3:9119"), .ok("http://100.101.2.3:9119"))
        for bad in ["", "http://hermes.example.com", "http://8.8.8.8", "https://", "https://h.fr:99999",
                    "https://h.fr/?a=1", "https://h.fr/#x", "https://her mes.fr", "ftp://h.fr", "https://h.fr/café"] {
            if case .ok = Auth.validateServerURL(bad) { XCTFail("devrait être refusée : \(bad)") }
        }
        XCTAssertTrue(Auth.isLocalHost("172.20.0.1"))
        XCTAssertFalse(Auth.isLocalHost("172.32.0.1"))
        XCTAssertFalse(Auth.isLocalHost("10.0.0"))
    }

    func testStatusAndProviders() {
        let gated = Auth.serverStatus(from: Data(#"{"auth_required":true,"auth_providers":["basic"],"auth_flows":["cookie","native_pkce"],"version":"1.0.4"}"#.utf8))
        XCTAssertEqual(gated?.mode, .browser)
        XCTAssertEqual(gated?.version, "1.0.4")
        XCTAssertEqual(Auth.serverStatus(from: Data(#"{"auth_required":true,"auth_flows":["cookie"]}"#.utf8))?.mode, .token)
        XCTAssertEqual(Auth.serverStatus(from: Data(#"{"auth_required":false,"version":"1"}"#.utf8))?.mode, Auth.Mode.none)
        XCTAssertNil(Auth.serverStatus(from: Data("<html>".utf8)))
        XCTAssertNil(Auth.serverStatus(from: Data(#"{"autre":1}"#.utf8)))

        XCTAssertEqual(Auth.singleLoginProvider(from: Data(#"{"providers":[{"name":"basic"}]}"#.utf8)), "basic")
        XCTAssertNil(Auth.singleLoginProvider(from: Data(#"{"providers":[{"name":"basic"},{"name":"oidc"}]}"#.utf8)))
        XCTAssertNil(Auth.singleLoginProvider(from: Data(#"{"providers":[]}"#.utf8)))
    }

    func testAuthorizeURL() {
        XCTAssertEqual(Auth.authorizeURL(base: "https://hermes.example.com", challenge: "cha", state: "st",
                                         redirectURI: "http://127.0.0.1:1234/callback", provider: "basic"),
                       "https://hermes.example.com/auth/native/authorize?code_challenge=cha&code_challenge_method=S256&redirect_uri=http%3A%2F%2F127.0.0.1%3A1234%2Fcallback&state=st&provider=basic")
        XCTAssertFalse(Auth.authorizeURL(base: "https://x.fr", challenge: "c", state: "s", redirectURI: "r", provider: nil).contains("provider="))
    }

    func testCallback() throws {
        func request(_ target: String) -> Auth.HTTPRequest {
            Auth.parseRequest(Data("GET \(target) HTTP/1.1\r\nHost: 127.0.0.1\r\n\r\n".utf8))!
        }
        XCTAssertEqual(request("/callback?code=a%20b&state=s%2Bt").value("code"), "a b")
        XCTAssertEqual(request("/callback?code=a=b&state=s").value("code"), "a=b")
        XCTAssertNil(Auth.parseRequest(Data()))
        XCTAssertNil(Auth.parseRequest(Data("\r\n".utf8)))

        XCTAssertEqual(Auth.evaluate(request("/callback?code=abc&state=xyz"), expectedState: "xyz"), .accepted(code: "abc"))
        XCTAssertEqual(Auth.evaluate(request("/callback?code=abc&state=zzz"), expectedState: "xyz"), .invalidState)
        XCTAssertEqual(Auth.evaluate(request("/callback?error=x&state=bad"), expectedState: "xyz"), .invalidState, "state d'abord")
        XCTAssertEqual(Auth.evaluate(request("/callback?error=access_denied&state=xyz"), expectedState: "xyz"), .refused(error: "access_denied"))
        XCTAssertEqual(Auth.evaluate(request("/callback?state=xyz"), expectedState: "xyz"), .missingCode)
        XCTAssertEqual(Auth.evaluate(request("/favicon.ico"), expectedState: "xyz"), .invalidState)
        if case .refused(let error) = Auth.evaluate(request("/callback?error=\(String(repeating: "x", count: 300))&state=xyz"), expectedState: "xyz") {
            XCTAssertEqual(error.count, Auth.maxCallbackError)
        } else { XCTFail() }

        let response = Auth.callbackResponse(.refused(error: "<b>x</b>"))
        XCTAssertTrue(response.hasPrefix("HTTP/1.1 400 Bad Request\r\n"))
        XCTAssertTrue(response.contains("Content-Security-Policy: default-src 'none'; style-src 'unsafe-inline'"))
        XCTAssertTrue(response.contains("X-Content-Type-Options: nosniff"))
        XCTAssertFalse(response.contains("<b>x</b>"))
        XCTAssertTrue(response.contains("&lt;b&gt;x&lt;/b&gt;"))
        let ok = Auth.callbackResponse(.accepted(code: "c"))
        let body = try XCTUnwrap(ok.components(separatedBy: "\r\n\r\n").last)
        XCTAssertTrue(ok.contains("Content-Length: \(body.utf8.count)\r\n"))
    }

    func testTokensAndRetry() {
        let set = Auth.tokenSet(from: Data(#"{"access_token":"A","refresh_token":"R","expires_at":1700000000,"provider":"basic"}"#.utf8))
        XCTAssertEqual(set, Auth.TokenSet(accessToken: "A", refreshToken: "R", expiresAt: 1_700_000_000, provider: "basic"))
        XCTAssertNil(Auth.tokenSet(from: Data(#"{"refresh_token":"R"}"#.utf8)))
        XCTAssertTrue(Auth.needsRefresh(expiresAt: 0, now: 10))
        XCTAssertTrue(Auth.needsRefresh(expiresAt: 100, now: 50))
        XCTAssertFalse(Auth.needsRefresh(expiresAt: 1000, now: 50))

        XCTAssertTrue(Auth.refreshFailureNeedsLogin(-1))
        XCTAssertTrue(Auth.refreshFailureNeedsLogin(401))
        XCTAssertFalse(Auth.refreshFailureNeedsLogin(0))
        XCTAssertFalse(Auth.refreshFailureNeedsLogin(503))

        XCTAssertEqual(Auth.nextDelaySeconds(failures: 0, normal: 300), 300)
        XCTAssertEqual(Auth.nextDelaySeconds(failures: 1, normal: 300), 10)
        XCTAssertEqual(Auth.nextDelaySeconds(failures: 4, normal: 300), 60)
        XCTAssertEqual(Auth.nextDelaySeconds(failures: 5, normal: 300), 300)
        XCTAssertEqual(Auth.nextDelaySeconds(failures: 4, normal: 30), 30)
    }
}

final class PresentationTests: XCTestCase {
    func provider(_ slug: String, session: Double?, week: Double?) -> QuotaProvider {
        var windows: [QuotaWindow] = []
        if let session { windows.append(QuotaWindow(label: "Current session", usedPercent: 100 - session, resetsAt: nil)) }
        if let week { windows.append(QuotaWindow(label: "Current week", usedPercent: 100 - week, resetsAt: nil)) }
        return QuotaProvider(slug: slug, rawName: slug, displayName: Wording.providerDisplayName(slug: slug, name: slug),
                             authenticated: true, windows: windows, accounts: [], onDemand: false)
    }

    func testPillRings() {
        let claude = Pill.ring(for: provider("anthropic", session: 72, week: 88), weeklyThreshold: 50)
        XCTAssertEqual(claude.value, 72)
        XCTAssertEqual(claude.band, .green)
        XCTAssertNil(claude.badge)
        XCTAssertEqual(claude.logoKey, "claude")

        let codex = Pill.ring(for: provider("openai-codex", session: 95, week: 34), weeklyThreshold: 50)
        XCTAssertEqual(codex.badge, .orange)
        XCTAssertEqual(codex.logoKey, "openai")
        XCTAssertNil(Pill.ring(for: provider("openai-codex", session: 95, week: 34), weeklyThreshold: 20).badge)
        XCTAssertEqual(Pill.ring(for: provider("openai-codex", session: 95, week: 12), weeklyThreshold: 20).badge, .red)
        XCTAssertNil(Pill.ring(for: provider("openai-codex", session: 95, week: 1), weeklyThreshold: 0).badge, "jamais")

        let weekOnly = Pill.ring(for: provider("x", session: nil, week: 30), weeklyThreshold: 50)
        XCTAssertEqual(weekOnly.value, 30, "sans session, l'anneau montre la semaine")
        XCTAssertNil(weekOnly.badge, "pas de pastille en double")
        XCTAssertNil(weekOnly.logoKey)
        XCTAssertEqual(weekOnly.initial, "X")

        XCTAssertEqual(Pill.model(visible: [], needsLogin: false, weeklyThreshold: 50), .placeholder(symbol: "?"))
        XCTAssertEqual(Pill.model(visible: [provider("a", session: 1, week: 1)], needsLogin: true, weeklyThreshold: 50), .placeholder(symbol: "!"))
        XCTAssertEqual(Pill.Geometry.width(rings: 2, ringSize: 22), 58)
    }

    func testPanel() {
        let tz = TimeZone(identifier: "Europe/Paris")!
        let now = ISO8601.parse("2026-12-16T22:41:00Z")!
        var p = provider("openai-codex", session: 95, week: 34)
        p.windows[0].resetsAt = ISO8601.parse("2026-12-17T02:43:00Z")
        let sections = Panel.sections([p], mode: .restant, now: now, timeZone: tz)
        XCTAssertEqual(sections.count, 1)
        XCTAssertEqual(sections[0].title, "ChatGPT / Codex")
        XCTAssertEqual(sections[0].rows[0].label, "Session · 5 h")
        XCTAssertEqual(sections[0].rows[0].valueText, "95\u{202F}% restant")
        XCTAssertEqual(sections[0].rows[0].resetText, "réinitialisé dans 4 h 02")
        XCTAssertEqual(sections[0].rows[1].band, .orange)
        let consumed = Panel.sections([p], mode: .consomme, now: now, timeZone: tz)
        XCTAssertEqual(consumed[0].rows[1].fill, 66)
        XCTAssertEqual(consumed[0].rows[1].band, .orange, "couleur toujours sur le restant")

        let empty = QuotaProvider(slug: "nous", rawName: "Nous Portal", displayName: "Nous Portal", authenticated: true, windows: [], accounts: [], onDemand: false)
        XCTAssertEqual(Panel.sections([empty], mode: .restant, now: now, timeZone: tz)[0].note, "quota non exposé par Hermes")
        XCTAssertEqual(Panel.footer(updatedAt: now, version: "1.0.0", timeZone: tz), "Mis à jour à 23:41 · v1.0.0")
    }

    func testConfig() throws {
        let decoded = try JSONDecoder().decode(Config.self, from: Data(#"{"baseURL":"hermes.example.com/","refreshMinutes":500,"weeklyAlert":7,"displayMode":"consomme","authMode":"browser"}"#.utf8))
        XCTAssertEqual(decoded.baseURL, "https://hermes.example.com")
        XCTAssertEqual(decoded.refreshMinutes, 120)
        XCTAssertEqual(decoded.weeklyAlert, 50)
        XCTAssertEqual(decoded.displayMode, .consomme)
        XCTAssertEqual(decoded.authMode, .browser)
        let broken = try JSONDecoder().decode(Config.self, from: Data(#"{"baseURL":"http://8.8.8.8","displayMode":"zzz"}"#.utf8))
        XCTAssertEqual(broken.baseURL, "")
        XCTAssertEqual(broken.displayMode, .restant)
        XCTAssertFalse(broken.isConfigured)

        let url = FileManager.default.temporaryDirectory.appendingPathComponent("hqb-\(UUID().uuidString)/config.json")
        var config = Config()
        config.baseURL = "https://h.fr"
        config.hiddenProviders = ["nous"]
        try config.save(to: url)
        XCTAssertEqual(Config.load(from: url), config)
        XCTAssertEqual(Config.load(from: url.appendingPathExtension("absent")), Config())
        try? FileManager.default.removeItem(at: url.deletingLastPathComponent())
    }
}

final class SVGPathTests: XCTestCase {
    func testBasicCommands() {
        XCTAssertEqual(SVGPath.parse("M0 0L10 0 10 10Z"),
                       [.move(Point(0, 0)), .line(Point(10, 0)), .line(Point(10, 10)), .close])
        XCTAssertEqual(SVGPath.parse("m1 1 2 0h3v4H0V0z"),
                       [.move(Point(1, 1)), .line(Point(3, 1)), .line(Point(6, 1)), .line(Point(6, 5)), .line(Point(0, 5)), .line(Point(0, 0)), .close])
        let quad = SVGPath.parse("M0,0 Q 10,0 10,10")
        XCTAssertEqual(quad.count, 2)
        if case .cubic(let a, let b, let c) = quad[1] {
            XCTAssertEqual(a.x, 20.0 / 3, accuracy: 1e-9); XCTAssertEqual(a.y, 0, accuracy: 1e-9)
            XCTAssertEqual(b.x, 10, accuracy: 1e-9); XCTAssertEqual(b.y, 10.0 / 3, accuracy: 1e-9)
            XCTAssertEqual(c, Point(10, 10))
        } else { XCTFail("quadratique non convertie") }
        XCTAssertEqual(SVGPath.parse("M.5-.5l.25.25"), [.move(Point(0.5, -0.5)), .line(Point(0.75, -0.25))])
        XCTAssertEqual(SVGPath.parse("M1e1 2E-1"), [.move(Point(10, 0.2))])
    }

    func testArcEndsExactly() {
        let commands = SVGPath.parse("M0 0a5 5 0 0 1 10 0")
        XCTAssertEqual(commands.count, 3, "demi-cercle = 2 cubiques")
        guard case .cubic(_, _, let end) = commands.last! else { return XCTFail() }
        XCTAssertEqual(end, Point(10, 0))
        // Drapeaux collés : « a.07.07 0 0 1 .038.052 ».
        XCTAssertGreaterThan(SVGPath.parse("M0 0a.071.071 0 0 1 .038.052").count, 1)
    }

    func testLogosStayInTheirBox() {
        for logo in Logos.all {
            let commands = SVGPath.parse(logo.path)
            XCTAssertGreaterThan(commands.count, 10, logo.key)
            var minX = Double.infinity, maxX = -Double.infinity, minY = Double.infinity, maxY = -Double.infinity
            for command in commands {
                let points: [Point]
                switch command {
                case .move(let p), .line(let p): points = [p]
                case .cubic(_, _, let p): points = [p]
                case .close: points = []
                }
                for p in points { minX = min(minX, p.x); maxX = max(maxX, p.x); minY = min(minY, p.y); maxY = max(maxY, p.y) }
            }
            XCTAssertGreaterThan(minX, -0.6, logo.key); XCTAssertLessThan(maxX, 24.6, logo.key)
            XCTAssertGreaterThan(minY, -0.6, logo.key); XCTAssertLessThan(maxY, 24.6, logo.key)
            XCTAssertGreaterThan(maxX - minX, 15, "\(logo.key) : le tracé doit couvrir la boîte")
        }
        XCTAssertEqual(Logos.logo(forSlug: "claude-subscription-directsdk")?.key, "claude")
        XCTAssertNil(Logos.logo(forSlug: "nous"))
    }
}
