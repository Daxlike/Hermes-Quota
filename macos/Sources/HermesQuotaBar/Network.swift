#if os(macOS)
import Foundation
import Network
import QuotaCore

/// Résultat d'un appel HTTP, sans jamais exposer le corps dans le journal.
enum HTTPResult {
    case ok(Data)
    case status(Int)
    case network
}

/// Client HTTP éphémère : ni cookie, ni cache, ni redirection suivie
/// (un jeton n'est jamais renvoyé vers une autre adresse que celle demandée).
final class HermesHTTP: NSObject, URLSessionTaskDelegate {
    private lazy var session: URLSession = {
        let config = URLSessionConfiguration.ephemeral
        config.timeoutIntervalForRequest = 20
        config.timeoutIntervalForResource = 40
        config.httpShouldSetCookies = false
        config.httpCookieAcceptPolicy = .never
        config.urlCache = nil
        config.requestCachePolicy = .reloadIgnoringLocalCacheData
        return URLSession(configuration: config, delegate: self, delegateQueue: nil)
    }()

    func urlSession(_ session: URLSession, task: URLSessionTask, willPerformHTTPRedirection response: HTTPURLResponse,
                    newRequest request: URLRequest, completionHandler: @escaping (URLRequest?) -> Void) {
        completionHandler(nil)
    }

    func get(_ address: String, bearer: String? = nil) async -> HTTPResult {
        guard let url = URL(string: address) else { return .network }
        var request = URLRequest(url: url)
        request.setValue("application/json", forHTTPHeaderField: "Accept")
        if let bearer, !bearer.isEmpty { request.setValue("Bearer " + bearer, forHTTPHeaderField: "Authorization") }
        return await send(request)
    }

    func postJSON(_ address: String, body: [String: String]) async -> HTTPResult {
        guard let url = URL(string: address), let data = try? JSONSerialization.data(withJSONObject: body) else { return .network }
        var request = URLRequest(url: url)
        request.httpMethod = "POST"
        request.setValue("application/json", forHTTPHeaderField: "Content-Type")
        request.setValue("application/json", forHTTPHeaderField: "Accept")
        request.httpBody = data
        return await send(request)
    }

    private func send(_ request: URLRequest) async -> HTTPResult {
        do {
            let (data, response) = try await session.data(for: request)
            guard let http = response as? HTTPURLResponse else { return .network }
            return (200..<300).contains(http.statusCode) ? .ok(data) : .status(http.statusCode)
        } catch {
            return .network
        }
    }
}

/// Drapeau « une seule fois », sûr entre fils d'exécution.
final class OnceFlag: @unchecked Sendable {
    private let lock = NSLock()
    private var done = false

    /// Vrai au premier appel seulement.
    func claim() -> Bool {
        lock.lock(); defer { lock.unlock() }
        if done { return false }
        done = true
        return true
    }
}

/// Petit serveur sur 127.0.0.1 (port choisi par le système) qui reçoit le retour du
/// navigateur après la connexion (RFC 8252). Il n'écoute que pendant la connexion.
final class LoopbackServer: @unchecked Sendable {
    private let queue = DispatchQueue(label: "fr.relbisa.HermesQuotaBar.loopback")
    private var listener: NWListener?
    private var expectedState = ""
    private let lock = NSLock()
    private var waiter: CheckedContinuation<Auth.CallbackOutcome?, Never>?
    private var pending: Auth.CallbackOutcome?
    private var finished = false

    /// Démarre l'écoute et renvoie le port.
    func start(expectedState: String) async throws -> UInt16 {
        self.expectedState = expectedState
        let parameters = NWParameters.tcp
        parameters.requiredLocalEndpoint = NWEndpoint.hostPort(host: .ipv4(.loopback), port: .any)
        let listener = try NWListener(using: parameters)
        self.listener = listener
        listener.newConnectionHandler = { [weak self] connection in self?.handle(connection) }
        return try await withCheckedThrowingContinuation { (continuation: CheckedContinuation<UInt16, Error>) in
            let once = OnceFlag()
            listener.stateUpdateHandler = { [weak listener] state in
                switch state {
                case .ready:
                    if once.claim() { continuation.resume(returning: listener?.port?.rawValue ?? 0) }
                case .failed(let error):
                    if once.claim() { continuation.resume(throwing: error) }
                case .cancelled:
                    if once.claim() { continuation.resume(throwing: CancellationError()) }
                default:
                    break
                }
            }
            listener.start(queue: queue)
        }
    }

    /// Attend le code (ou un refus) ; `nil` après `timeout` secondes ou sur annulation.
    func waitForOutcome(timeout: TimeInterval) async -> Auth.CallbackOutcome? {
        await withCheckedContinuation { (continuation: CheckedContinuation<Auth.CallbackOutcome?, Never>) in
            lock.lock()
            if finished {
                let value = pending
                lock.unlock()
                continuation.resume(returning: value)
                return
            }
            waiter = continuation
            lock.unlock()
            queue.asyncAfter(deadline: .now() + timeout) { [weak self] in self?.finish(nil) }
        }
    }

    func stop() {
        finish(nil)
        listener?.cancel()
        listener = nil
    }

    private func finish(_ outcome: Auth.CallbackOutcome?) {
        lock.lock()
        if finished { lock.unlock(); return }
        finished = true
        pending = outcome
        let continuation = waiter
        waiter = nil
        lock.unlock()
        continuation?.resume(returning: outcome)
    }

    private func handle(_ connection: NWConnection) {
        connection.start(queue: queue)
        connection.receive(minimumIncompleteLength: 1, maximumLength: 16_384) { [weak self] data, _, _, _ in
            guard let self, let data, let request = Auth.parseRequest(data) else {
                connection.cancel()
                return
            }
            let outcome = Auth.evaluate(request, expectedState: self.expectedState)
            let response = Data(Auth.callbackResponse(outcome).utf8)
            connection.send(content: response, completion: .contentProcessed { _ in connection.cancel() })
            switch outcome {
            case .accepted, .refused: self.finish(outcome)
            case .invalidState, .missingCode: break // favicon, rechargement : on continue d'attendre
            }
        }
    }
}
#endif
