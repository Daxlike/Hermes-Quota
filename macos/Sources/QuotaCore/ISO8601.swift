import Foundation

/// Analyse ISO 8601 / RFC 3339 tolérante, sans formateur système :
/// fractions de secondes de longueur quelconque (Python en écrit 6),
/// décalage `Z`, `±HH:MM` ou `±HHMM`, et UTC si aucun décalage n'est donné.
public enum ISO8601 {
    public static func parse(_ text: String) -> Date? {
        let raw = Array(text.trimmingCharacters(in: .whitespaces).utf8)
        if raw.isEmpty { return nil }
        var i = 0

        func digits(_ count: Int) -> Int? {
            guard i + count <= raw.count else { return nil }
            var value = 0
            for _ in 0..<count {
                let c = raw[i]
                guard c >= 48, c <= 57 else { return nil }
                value = value * 10 + Int(c - 48)
                i += 1
            }
            return value
        }
        func take(_ chars: [UInt8]) -> Bool {
            if i < raw.count, chars.contains(raw[i]) { i += 1; return true }
            return false
        }

        guard let year = digits(4), take([45, 47]), let month = digits(2), take([45, 47]), let day = digits(2) else { return nil }
        guard (1...12).contains(month), (1...31).contains(day) else { return nil }

        var hour = 0, minute = 0, second = 0
        var fraction = 0.0
        var offset = 0
        if take([84, 116, 32]) { // T, t, espace
            guard let h = digits(2), take([58]), let m = digits(2) else { return nil }
            hour = h; minute = m
            if take([58]) {
                guard let s = digits(2) else { return nil }
                second = s
                if take([46, 44]) { // . ou ,
                    let start = i
                    while i < raw.count, raw[i] >= 48, raw[i] <= 57 { i += 1 }
                    if i > start, let f = Double("0." + String(decoding: raw[start..<i], as: UTF8.self)) { fraction = f }
                }
            }
            guard hour <= 23, minute <= 59, second <= 60 else { return nil }
            if take([90, 122]) { // Z
                offset = 0
            } else if i < raw.count, raw[i] == 43 || raw[i] == 45 {
                let sign = raw[i] == 45 ? -1 : 1
                i += 1
                guard let oh = digits(2) else { return nil }
                _ = take([58])
                let om = digits(2) ?? 0
                offset = sign * (oh * 3600 + om * 60)
            }
        }
        guard i == raw.count else { return nil }

        let days = daysFromCivil(year: year, month: month, day: day)
        let seconds = Double(days * 86400 + hour * 3600 + minute * 60 + second - offset) + fraction
        return Date(timeIntervalSince1970: seconds)
    }

    /// Jours depuis l'époque Unix pour une date civile (algorithme de Howard Hinnant).
    static func daysFromCivil(year: Int, month: Int, day: Int) -> Int {
        let y = month <= 2 ? year - 1 : year
        let era = (y >= 0 ? y : y - 399) / 400
        let yoe = y - era * 400
        let mp = (month + 9) % 12
        let doy = (153 * mp + 2) / 5 + day - 1
        let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy
        return era * 146097 + doe - 719468
    }
}
