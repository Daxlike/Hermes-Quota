import Foundation

/// Point 2D indépendant de CoreGraphics (absent sous Linux).
public struct Point: Equatable, Sendable {
    public var x: Double
    public var y: Double
    public init(_ x: Double, _ y: Double) { self.x = x; self.y = y }
}

/// Commande de tracé en coordonnées absolues, prête pour CGPath ou SwiftUI Path.
public enum PathCommand: Equatable, Sendable {
    case move(Point)
    case line(Point)
    case cubic(Point, Point, Point)
    case close
}

/// Lecteur de l'attribut `d` d'un chemin SVG : M L H V C S Q T A Z, absolus et relatifs.
/// Les quadratiques et les arcs sont convertis en cubiques.
public enum SVGPath {
    public static func parse(_ d: String) -> [PathCommand] {
        var tokens = Tokenizer(Array(d.utf8))
        var out: [PathCommand] = []
        var current = Point(0, 0)
        var start = Point(0, 0)
        var lastControl: Point?      // dernier point de contrôle cubique (pour S)
        var lastQuad: Point?         // dernier point de contrôle quadratique (pour T)
        var command: UInt8 = 0

        while let next = tokens.nextCommandOrNumber() {
            if case .command(let c) = next { command = c } else { tokens.pushBack() }
            if command == 0 { break }
            let relative = command >= 97
            let op = relative ? command - 32 : command
            func pt(_ x: Double, _ y: Double) -> Point { relative ? Point(current.x + x, current.y + y) : Point(x, y) }

            switch op {
            case 77: // M
                guard let x = tokens.number(), let y = tokens.number() else { return out }
                current = pt(x, y); start = current
                out.append(.move(current))
                command = relative ? 108 : 76 // les paires suivantes sont des L
                lastControl = nil; lastQuad = nil
            case 76: // L
                guard let x = tokens.number(), let y = tokens.number() else { return out }
                current = pt(x, y); out.append(.line(current))
                lastControl = nil; lastQuad = nil
            case 72: // H
                guard let x = tokens.number() else { return out }
                current = Point(relative ? current.x + x : x, current.y); out.append(.line(current))
                lastControl = nil; lastQuad = nil
            case 86: // V
                guard let y = tokens.number() else { return out }
                current = Point(current.x, relative ? current.y + y : y); out.append(.line(current))
                lastControl = nil; lastQuad = nil
            case 67: // C
                guard let x1 = tokens.number(), let y1 = tokens.number(), let x2 = tokens.number(),
                      let y2 = tokens.number(), let x = tokens.number(), let y = tokens.number() else { return out }
                let c1 = pt(x1, y1), c2 = pt(x2, y2), end = pt(x, y)
                out.append(.cubic(c1, c2, end))
                lastControl = c2; lastQuad = nil; current = end
            case 83: // S
                guard let x2 = tokens.number(), let y2 = tokens.number(), let x = tokens.number(), let y = tokens.number() else { return out }
                let c1 = lastControl.map { Point(2 * current.x - $0.x, 2 * current.y - $0.y) } ?? current
                let c2 = pt(x2, y2), end = pt(x, y)
                out.append(.cubic(c1, c2, end))
                lastControl = c2; lastQuad = nil; current = end
            case 81: // Q
                guard let x1 = tokens.number(), let y1 = tokens.number(), let x = tokens.number(), let y = tokens.number() else { return out }
                let q = pt(x1, y1), end = pt(x, y)
                out.append(quadToCubic(current, q, end))
                lastQuad = q; lastControl = nil; current = end
            case 84: // T
                guard let x = tokens.number(), let y = tokens.number() else { return out }
                let q = lastQuad.map { Point(2 * current.x - $0.x, 2 * current.y - $0.y) } ?? current
                let end = pt(x, y)
                out.append(quadToCubic(current, q, end))
                lastQuad = q; lastControl = nil; current = end
            case 65: // A
                guard let rx = tokens.number(), let ry = tokens.number(), let rot = tokens.number(),
                      let large = tokens.flag(), let sweep = tokens.flag(),
                      let x = tokens.number(), let y = tokens.number() else { return out }
                let end = pt(x, y)
                out += arcToCubics(from: current, to: end, rx: rx, ry: ry, angle: rot, largeArc: large, sweep: sweep)
                current = end; lastControl = nil; lastQuad = nil
            case 90: // Z
                out.append(.close)
                current = start; lastControl = nil; lastQuad = nil
                command = 0
            default:
                return out
            }
        }
        return out
    }

    static func quadToCubic(_ p0: Point, _ q: Point, _ p: Point) -> PathCommand {
        .cubic(Point(p0.x + 2.0 / 3.0 * (q.x - p0.x), p0.y + 2.0 / 3.0 * (q.y - p0.y)),
               Point(p.x + 2.0 / 3.0 * (q.x - p.x), p.y + 2.0 / 3.0 * (q.y - p.y)), p)
    }

    /// Arc elliptique SVG (paramétrage par extrémités, SVG 1.1 annexe F.6) en cubiques.
    static func arcToCubics(from p1: Point, to p2: Point, rx rxIn: Double, ry ryIn: Double,
                            angle: Double, largeArc: Bool, sweep: Bool) -> [PathCommand] {
        if p1 == p2 { return [] }
        var rx = abs(rxIn), ry = abs(ryIn)
        if rx == 0 || ry == 0 { return [.line(p2)] }
        let phi = angle * .pi / 180, cosPhi = cos(phi), sinPhi = sin(phi)
        let dx = (p1.x - p2.x) / 2, dy = (p1.y - p2.y) / 2
        let x1p = cosPhi * dx + sinPhi * dy
        let y1p = -sinPhi * dx + cosPhi * dy
        let lambda = (x1p * x1p) / (rx * rx) + (y1p * y1p) / (ry * ry)
        if lambda > 1 { rx *= lambda.squareRoot(); ry *= lambda.squareRoot() }
        let num = rx * rx * ry * ry - rx * rx * y1p * y1p - ry * ry * x1p * x1p
        let den = rx * rx * y1p * y1p + ry * ry * x1p * x1p
        var coef = den == 0 ? 0 : (max(0, num) / den).squareRoot()
        if largeArc == sweep { coef = -coef }
        let cxp = coef * rx * y1p / ry
        let cyp = -coef * ry * x1p / rx
        let cx = cosPhi * cxp - sinPhi * cyp + (p1.x + p2.x) / 2
        let cy = sinPhi * cxp + cosPhi * cyp + (p1.y + p2.y) / 2

        func angleBetween(_ ux: Double, _ uy: Double, _ vx: Double, _ vy: Double) -> Double {
            let a = atan2(ux * vy - uy * vx, ux * vx + uy * vy)
            return a
        }
        let theta1 = angleBetween(1, 0, (x1p - cxp) / rx, (y1p - cyp) / ry)
        var delta = angleBetween((x1p - cxp) / rx, (y1p - cyp) / ry, (-x1p - cxp) / rx, (-y1p - cyp) / ry)
        if !sweep, delta > 0 { delta -= 2 * .pi }
        if sweep, delta < 0 { delta += 2 * .pi }

        let segments = max(1, Int((abs(delta) / (.pi / 2)).rounded(.up)))
        let step = delta / Double(segments)
        let t = 4.0 / 3.0 * tan(step / 4)
        var out: [PathCommand] = []
        var a1 = theta1
        func map(_ x: Double, _ y: Double) -> Point {
            Point(cx + rx * x * cosPhi - ry * y * sinPhi, cy + rx * x * sinPhi + ry * y * cosPhi)
        }
        for _ in 0..<segments {
            let a2 = a1 + step
            let (c1, s1, c2, s2) = (cos(a1), sin(a1), cos(a2), sin(a2))
            let cp1 = map(c1 - t * s1, s1 + t * c1)
            let cp2 = map(c2 + t * s2, s2 - t * c2)
            let end = map(c2, s2)
            out.append(.cubic(cp1, cp2, end))
            a1 = a2
        }
        // Extrémité exacte, sans erreur d'arrondi cumulée.
        if case .cubic(let a, let b, _) = out[out.count - 1] { out[out.count - 1] = .cubic(a, b, p2) }
        return out
    }

    // MARK: Découpage des jetons

    struct Tokenizer {
        enum Token { case command(UInt8), number(Double) }
        let bytes: [UInt8]
        var index = 0
        var previous = 0

        init(_ bytes: [UInt8]) { self.bytes = bytes }

        mutating func skipSeparators() {
            while index < bytes.count, [32, 9, 10, 13, 44].contains(bytes[index]) { index += 1 }
        }

        mutating func pushBack() { index = previous }

        mutating func nextCommandOrNumber() -> Token? {
            skipSeparators()
            previous = index
            guard index < bytes.count else { return nil }
            let c = bytes[index]
            if (65...90).contains(c) || (97...122).contains(c), c != 101, c != 69 {
                index += 1
                return .command(c)
            }
            return number().map { .number($0) }
        }

        /// Un drapeau d'arc : un seul chiffre 0 ou 1, éventuellement collé au suivant.
        mutating func flag() -> Bool? {
            skipSeparators()
            guard index < bytes.count, bytes[index] == 48 || bytes[index] == 49 else { return nil }
            defer { index += 1 }
            return bytes[index] == 49
        }

        mutating func number() -> Double? {
            skipSeparators()
            let begin = index
            if index < bytes.count, bytes[index] == 43 || bytes[index] == 45 { index += 1 }
            var sawDigit = false, sawDot = false
            while index < bytes.count {
                let c = bytes[index]
                if c >= 48, c <= 57 { sawDigit = true; index += 1 }
                else if c == 46, !sawDot { sawDot = true; index += 1 }
                else { break }
            }
            if index < bytes.count, bytes[index] == 101 || bytes[index] == 69 {
                var j = index + 1
                if j < bytes.count, bytes[j] == 43 || bytes[j] == 45 { j += 1 }
                if j < bytes.count, bytes[j] >= 48, bytes[j] <= 57 {
                    index = j
                    while index < bytes.count, bytes[index] >= 48, bytes[index] <= 57 { index += 1 }
                }
            }
            guard sawDigit else { index = begin; return nil }
            return Double(String(decoding: bytes[begin..<index], as: UTF8.self))
        }
    }
}

extension PathCommand {
    /// Applique une mise à l'échelle et une translation (repère du logo vers l'image).
    public func transformed(scale: Double, dx: Double, dy: Double) -> PathCommand {
        func t(_ p: Point) -> Point { Point(p.x * scale + dx, p.y * scale + dy) }
        switch self {
        case .move(let p): return .move(t(p))
        case .line(let p): return .line(t(p))
        case .cubic(let a, let b, let c): return .cubic(t(a), t(b), t(c))
        case .close: return .close
        }
    }
}
