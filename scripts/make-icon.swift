// Tint's icon: Aurora, three folds of light over a dark ground, blue behind, violet, and
// pink in front, each with a bright edge drawn as a slow wave.
//
// Every size is drawn by itself and none is a smaller copy of another: an edge that is right
// at 1024 pixels is a tenth of a pixel at 32 and gone, so an edge is never drawn thinner than
// `thinnest`, and the smallest sizes show two folds.
//
// Usage: swift scripts/make-icon.swift out.png [pixels]     one picture, 1024 pixels unless told
//        swift scripts/make-icon.swift --iconset folder     what iconutil makes AppIcon.icns from
//        swift scripts/make-icon.swift --ico file.ico       Windows' (rune/host/assets/tint.ico)
import AppKit

typealias RGB = SIMD3<Double>

func smooth(_ t: Double) -> Double { let x = max(0, min(1, t)); return x * x * (3 - 2 * x) }
func mix(_ a: RGB, _ b: RGB, _ t: Double) -> RGB { a + (b - a) * t }
/// A colour as it is written in CSS, in linear light: that is where light adds up as it does in the eye.
func light(_ hex: Int) -> RGB {
    func part(_ shift: Int) -> Double {
        let v = Double(hex >> shift & 255) / 255
        return v <= 0.04045 ? v / 12.92 : pow((v + 0.055) / 1.055, 2.4)
    }
    return RGB(part(16), part(8), part(0))
}
func encoded(_ v: Double) -> Double {
    let x = max(0, min(1, v))
    return x <= 0.0031308 ? x * 12.92 : 1.055 * pow(x, 1 / 2.4) - 0.055
}

// MARK: The picture, on a square from -1 to 1

struct Fold: Sendable {
    let height, phase: Double
    let edge, body: RGB
}
let folds = [
    Fold(height: 0.20, phase: 2.6, edge: light(0x3A7BFF), body: light(0x1A4AFF)),
    Fold(height: -0.10, phase: 1.2, edge: light(0xA04BFF), body: light(0x5A4BFF)),
    Fold(height: -0.42, phase: -0.3, edge: light(0xFF4A7A), body: light(0xC03DFF)),
]
/// For 16 and 20 pixels: three folds in 14 rows run into one another, two are still two waves.
let few = [Fold(height: 0.14, phase: 1.9, edge: folds[0].edge, body: folds[0].body), folds[2]]
let floor = light(0x06050C), sky = light(0x110E22), night = light(0x0A0818)

/// Linear light at a point; `thinnest` is the least width of an edge, in the square's units.
func aurora(_ x: Double, _ y: Double, of folds: [Fold], thinnest: Double) -> RGB {
    var c = mix(floor, sky, y / 2 + 0.5)
    let width = max(0.007, thinnest)
    for f in folds {
        let above = y - f.height - 0.2 * sin(x * 2.5 + f.phase)
        let t = above / 0.75
        let veil = t < 0.5 ? mix(f.edge, f.body, max(0, t) * 2) : mix(f.body, night, min(1, t * 2 - 1))
        c = mix(c, veil * 0.95, smooth(above / 0.008 + 0.5) * exp(-max(above, 0) / 0.42))
        c += (f.edge * 0.6 + 0.4) * 0.55 * exp(-abs(above - 0.004) / width)
        // Each fold throws a shadow on the one behind it, which is what tells them apart.
        if above < 0 { c *= 1 - 0.55 * exp(above / 0.10) }
    }
    return c
}

// MARK: The body and its frame

/// The icon with premultiplied RGBA bytes, rows from the top. On a Mac the body leaves the margin
/// and has the shadow Apple's template gives it; Windows draws neither, so there it is larger.
func draw(_ side: Int, windows: Bool = false) -> [UInt8] {
    let s = Double(side), unit = s / 1024
    var half = windows ? s * 0.48 : 412 * unit
    // On whole pixels, or a small body has blurred sides.
    if windows && side <= 64 { half = half.rounded(.up) }
    let radius = half * 185 / 412, samples = side <= 64 ? 4 : side <= 256 ? 2 : 1
    let shown = side <= 20 ? few : folds
    func body(_ x: Double, _ y: Double) -> Double {
        let qx = abs(x - s / 2) - half + radius, qy = abs(y - s / 2) - half + radius
        return (max(qx, 0) * max(qx, 0) + max(qy, 0) * max(qy, 0)).squareRoot() + min(max(qx, qy), 0) - radius
    }
    var bytes = [UInt8](repeating: 0, count: side * side * 4)
    bytes.withUnsafeMutableBufferPointer { buffer in
        nonisolated(unsafe) let out = buffer.baseAddress!
        DispatchQueue.concurrentPerform(iterations: side) { row in
            var random = UInt64(row + 1) &* 0x9E37_79B9_7F4A_7C15
            for column in 0..<side {
                let x = Double(column) + 0.5, y = s - Double(row) - 0.5
                let d = body(x, y), inside = max(0, min(1, 0.5 - d))
                var c = RGB.zero
                if inside > 0 {
                    for i in 0..<samples * samples {
                        let dx = (Double(i % samples) + 0.5) / Double(samples) - 0.5
                        let dy = (Double(i / samples) + 0.5) / Double(samples) - 0.5
                        c += aurora((x + dx - s / 2) / half, (y + dy - s / 2) / half, of: shown, thinnest: 0.42 / half)
                    }
                    c /= Double(samples * samples)
                    c = RGB(encoded(c.x), encoded(c.y), encoded(c.z))
                    // The lit rim, brightest along the top: a dark icon has no outline on a dark Dock without it.
                    let t = (y - s / 2) / half / 2 + 0.5
                    let rim = (0.05 + 0.13 * smooth(t * 1.6 - 0.6)) * smooth(1 + d / max(1, 3 * unit))
                    c = mix(c, RGB(repeating: 1), rim)
                }
                let shadow = windows ? 0 : 0.3 * (1 - smooth((body(x, y + 12 * unit) + 14 * unit) / (44 * unit)))
                let o = (row * side + column) * 4
                for (k, v) in [c.x * inside, c.y * inside, c.z * inside].enumerated() {
                    // Half a step of noise, or the dark slopes show their steps.
                    random ^= random << 13; random ^= random >> 7; random ^= random << 17
                    let noise = inside == 1 ? Double(random >> 40) / Double(1 << 24) - 0.5 : 0
                    out[o + k] = UInt8(max(0, min(255, (v * 255 + noise).rounded())))
                }
                out[o + 3] = UInt8(((inside + (1 - inside) * shadow) * 255).rounded())
            }
        }
    }
    return bytes
}

func png(_ side: Int, windows: Bool = false) -> Data {
    let rep = NSBitmapImageRep(bitmapDataPlanes: nil, pixelsWide: side, pixelsHigh: side, bitsPerSample: 8,
                               samplesPerPixel: 4, hasAlpha: true, isPlanar: false,
                               colorSpaceName: .deviceRGB, bytesPerRow: side * 4, bitsPerPixel: 32)!
    draw(side, windows: windows).withUnsafeBufferPointer { rep.bitmapData!.update(from: $0.baseAddress!, count: $0.count) }
    guard let data = rep.retagging(with: .sRGB)?.representation(using: .png, properties: [:])
    else { fatalError("could not write the icon") }
    return data
}

/// Up to 128 pixels the images are bitmaps, which Windows shows without starting its picture decoder.
func ico() -> Data {
    func number(_ v: Int, _ count: Int) -> [UInt8] { (0..<count).map { UInt8(v >> ($0 * 8) & 255) } }
    func bitmap(_ side: Int) -> Data {
        let pixels = draw(side, windows: true), mask = (side + 31) / 32 * 4 * side
        var data = Data(number(40, 4) + number(side, 4) + number(side * 2, 4) + number(1, 2) + number(32, 2)
            + number(0, 4) + number(side * side * 4 + mask, 4) + number(0, 16))
        // From the bottom row up, blue first, and not premultiplied. Its old one-bit mask stays empty.
        for row in stride(from: side - 1, through: 0, by: -1) {
            for column in 0..<side {
                let o = (row * side + column) * 4, a = Int(pixels[o + 3])
                func plain(_ k: Int) -> UInt8 { a == 0 ? 0 : UInt8(min(255, (Int(pixels[o + k]) * 255 + a / 2) / a)) }
                data.append(contentsOf: [plain(2), plain(1), plain(0), UInt8(a)])
            }
        }
        data.append(Data(count: mask))
        return data
    }
    let sides = [16, 20, 24, 32, 40, 48, 64, 128, 256]
    let images = sides.map { $0 < 256 ? bitmap($0) : png($0, windows: true) }
    var head = Data(number(0, 2) + number(1, 2) + number(sides.count, 2)), start = 6 + 16 * sides.count
    for (side, image) in zip(sides, images) {
        head.append(contentsOf: number(side & 255, 1) + number(side & 255, 1) + number(0, 2) + number(1, 2)
            + number(32, 2) + number(image.count, 4) + number(start, 4))
        start += image.count
    }
    return images.reduce(head, +)
}

let words = Array(CommandLine.arguments.dropFirst())
switch words.first {
case "--iconset" where words.count == 2:
    let folder = URL(fileURLWithPath: words[1])
    try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
    // Nothing under 64 pixels: macOS 26 puts a picture of 16 or 32 into a grey frame, whatever its
    // shape (nine tried), and makes those sizes from the 64 without one when they are missing.
    for side in [32, 128, 256, 512] {
        if side > 32 { try png(side).write(to: folder.appendingPathComponent("icon_\(side)x\(side).png")) }
        try png(side * 2).write(to: folder.appendingPathComponent("icon_\(side)x\(side)@2x.png"))
    }
case "--ico" where words.count == 2:
    try ico().write(to: URL(fileURLWithPath: words[1]))
case let path? where !path.hasPrefix("--"):
    try png(words.count > 1 ? Int(words[1]) ?? 1024 : 1024).write(to: URL(fileURLWithPath: path))
default:
    print("usage: make-icon.swift out.png [pixels] | --iconset folder | --ico file.ico")
    exit(2)
}
