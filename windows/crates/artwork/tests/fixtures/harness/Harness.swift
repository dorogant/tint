import CoreGraphics
import CoreText
import Foundation
import ImageIO

// Runs the Mac app's own cover-colour code (Sources/Floe/Images/CoverPalette.swift,
// compiled in by build.sh) over drawn covers and writes what it gave, for the
// Rust port in crates/artwork to be held to:
//
//   harness <covers folder> <fixtures folder>
//
// <covers folder> is what `cargo run -p tint-artwork --example covers` wrote.
// It opens no window, plays nothing, reads no real cover and never starts Tint.

struct ColorsOut: Encodable {
    var accent: [Double]
    var colors: [[Double]]
    var isNeutral: Bool
    var source: [Double]?
    /// `CoverColorExtractor.highlight(of: accent)`.
    var highlight: [Double]
}

struct CoverOut: Encodable {
    var name: String
    var width, height: Int
    /// FNV-1a of the RGBA bytes the cover was read from.
    var fnv: String
    /// The 32x32 RGBA Core Graphics drew for the extractor, as hex.
    var cg32: String
    var colors: ColorsOut
}

struct ShadeOut: Encodable {
    var of: [Double]
    var shades: [[Double]]
    var highlight: [Double]
    var luminance: Double
    var usesDarkText: Bool
    var hsv: [Double]
    /// OKLab of the colour, and the colour back from it.
    var oklab: [Double]
    var roundTrip: [Double]
}

struct SyntheticOut: Encodable {
    var name, file, expect: String
    var width, height: Int
    var fnv, cg32: String
    var colors: ColorsOut
}

struct DecodedOut: Encodable {
    /// The cover the file was encoded from, and the file.
    var name, file: String
    var maxPixels: Int
    /// The thumbnail ImageIO made with ArtworkCache's options.
    var width, height: Int
    var thumbnail: String?
    var cg32: String
    var colors: ColorsOut
}

struct SizeOut: Encodable {
    var width, height, maxPixels, thumbnailWidth, thumbnailHeight: Int
}

struct Out: Encodable {
    var covers: [CoverOut] = []
    var shades: [ShadeOut] = []
    var synthetic: [SyntheticOut] = []
    var decoded: [DecodedOut] = []
    var thumbnailSizes: [SizeOut] = []
}

func list(_ c: RGB) -> [Double] { [c.r, c.g, c.b] }

func fnv(_ bytes: [UInt8]) -> String {
    var hash: UInt64 = 0xcbf29ce484222325
    for b in bytes { hash = (hash ^ UInt64(b)) &* 0x100000001b3 }
    return String(format: "%016llx", hash)
}

func hex(_ bytes: [UInt8]) -> String {
    let digits = Array("0123456789abcdef".utf8)
    var out = [UInt8]()
    out.reserveCapacity(bytes.count * 2)
    for b in bytes { out.append(digits[Int(b >> 4)]); out.append(digits[Int(b & 15)]) }
    return String(decoding: out, as: UTF8.self)
}

let sRGB = CGColorSpace(name: CGColorSpace.sRGB)!

/// Premultiplied RGBA bytes as an sRGB image, nothing converted.
func image(_ bytes: [UInt8], _ width: Int, _ height: Int) -> CGImage {
    CGImage(width: width, height: height, bitsPerComponent: 8, bitsPerPixel: 32, bytesPerRow: width * 4,
            space: sRGB, bitmapInfo: CGBitmapInfo(rawValue: CGImageAlphaInfo.premultipliedLast.rawValue),
            provider: CGDataProvider(data: Data(bytes) as CFData)!, decode: nil, shouldInterpolate: true,
            intent: .defaultIntent)!
}

/// An image's pixels as premultiplied sRGB RGBA at its own size.
func rgba(_ image: CGImage) -> [UInt8] {
    var pixels = [UInt8](repeating: 0, count: image.width * image.height * 4)
    pixels.withUnsafeMutableBytes { bytes in
        let ctx = CGContext(data: bytes.baseAddress, width: image.width, height: image.height, bitsPerComponent: 8,
                            bytesPerRow: image.width * 4, space: sRGB,
                            bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue | CGBitmapInfo.byteOrder32Big.rawValue)!
        ctx.interpolationQuality = .none
        ctx.draw(image, in: CGRect(x: 0, y: 0, width: image.width, height: image.height))
    }
    return pixels
}

/// What `CoverColorExtractor.samples(of:)` reads: the same context, the same draw.
/// (That function is private, so its drawing is repeated here; `colors(of:)` below
/// is the app's own and reads the same pixels.)
func samples32(_ image: CGImage) -> [UInt8] {
    let side = 32
    var pixels = [UInt8](repeating: 0, count: side * side * 4)
    pixels.withUnsafeMutableBytes { bytes in
        let ctx = CGContext(data: bytes.baseAddress, width: side, height: side,
                            bitsPerComponent: 8, bytesPerRow: side * 4,
                            space: CGColorSpace(name: CGColorSpace.sRGB)!,
                            bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue
                                | CGBitmapInfo.byteOrder32Big.rawValue)!
        ctx.interpolationQuality = .medium
        ctx.draw(image, in: CGRect(x: 0, y: 0, width: side, height: side))
    }
    return pixels
}

func colors(_ image: CGImage) -> ColorsOut {
    let cover = CoverColorExtractor.colors(of: image)!
    precondition(CoverColorExtractor.extract(of: image) == cover.source)
    precondition(CoverColorExtractor.palette(of: image, accent: .fallback) == cover.colors)
    return ColorsOut(accent: list(cover.accent), colors: cover.colors.map(list), isNeutral: cover.isNeutral,
                     source: cover.source.map(list), highlight: list(CoverColorExtractor.highlight(of: cover.accent)))
}

func write(_ image: CGImage, type: String, to url: URL, properties: [CFString: Any] = [:]) {
    let destination = CGImageDestinationCreateWithURL(url as CFURL, type as CFString, 1, nil)!
    CGImageDestinationAddImage(destination, image, properties as CFDictionary)
    precondition(CGImageDestinationFinalize(destination), "could not write \(url.path)")
}

/// ArtworkCache.downsample, word for word.
func downsample(_ data: Data, maxPixels: Int) -> CGImage? {
    let sourceOptions = [kCGImageSourceShouldCache: false] as CFDictionary
    guard let source = CGImageSourceCreateWithData(data as CFData, sourceOptions) else { return nil }
    let options = [
        kCGImageSourceCreateThumbnailFromImageAlways: true,
        kCGImageSourceShouldCacheImmediately: true,
        kCGImageSourceCreateThumbnailWithTransform: true,
        kCGImageSourceThumbnailMaxPixelSize: maxPixels,
    ] as CFDictionary
    return CGImageSourceCreateThumbnailAtIndex(source, 0, options)
}

/// Without alpha, so a JPEG can be written from it.
func opaque(_ source: CGImage, space: CGColorSpace = sRGB) -> CGImage {
    let grey = space.model == .monochrome
    let ctx = CGContext(data: nil, width: source.width, height: source.height, bitsPerComponent: 8, bytesPerRow: 0,
                        space: space, bitmapInfo: grey ? CGImageAlphaInfo.none.rawValue : CGImageAlphaInfo.noneSkipLast.rawValue)!
    ctx.interpolationQuality = .none
    ctx.draw(source, in: CGRect(x: 0, y: 0, width: source.width, height: source.height))
    return ctx.makeImage()!
}

// MARK: - The covers of Tests/PaletteTests.swift
// `Synthetic` below is that file's, copied, because the file can't be compiled in
// (it has the test's own @main and draws with the visualizer). Its expectations
// are written as words for the Rust test to read.

enum Synthetic {
    static let all: [(String, CGImage, String)] = [
        ("Black, white type", cover { ctx, s in
            fill(ctx, 0.02, 0.02, 0.02)
            text(ctx, "NOCTURNE", at: CGPoint(x: s * 0.14, y: s * 0.46), size: s * 0.13, color: (0.96, 0.96, 0.96))
            text(ctx, "the night sessions", at: CGPoint(x: s * 0.14, y: s * 0.38), size: s * 0.05, color: (0.7, 0.7, 0.7))
        }, "neutral"),
        ("Black, deep red detail", cover { ctx, s in
            fill(ctx, 0.03, 0.02, 0.02)
            ctx.setFillColor(CGColor(srgbRed: 0.42, green: 0.03, blue: 0.05, alpha: 1))
            ctx.fillEllipse(in: CGRect(x: s * 0.38, y: s * 0.4, width: s * 0.26, height: s * 0.26))
            text(ctx, "VELVET", at: CGPoint(x: s * 0.1, y: s * 0.1), size: s * 0.07, color: (0.9, 0.9, 0.9))
        }, "hue 0 45"),
        ("Black, tiny deep red", cover { ctx, s in
            fill(ctx, 0.02, 0.02, 0.02)
            ctx.setFillColor(CGColor(srgbRed: 0.5, green: 0.04, blue: 0.06, alpha: 1))
            ctx.fill(CGRect(x: s * 0.44, y: s * 0.44, width: s * 0.16, height: s * 0.16))
        }, "hue 0 45"),
        ("Grey photo, cool", cover { ctx, s in photo(ctx, s, cast: (-0.01, -0.012, 0.02), seed: 3) }, "neutral"),
        ("B&W photo, warm", cover { ctx, s in photo(ctx, s, cast: (0.025, 0.012, -0.015), seed: 7) }, "neutral"),
        ("White, black type", cover { ctx, s in
            fill(ctx, 0.95, 0.95, 0.94)
            text(ctx, "Minimal", at: CGPoint(x: s * 0.12, y: s * 0.12), size: s * 0.12, color: (0.05, 0.05, 0.05))
        }, "neutral"),
        ("Dark navy", cover { ctx, s in
            gradient(ctx, s, top: (0.08, 0.12, 0.36), bottom: (0.01, 0.02, 0.07))
            text(ctx, "Deep Water", at: CGPoint(x: s * 0.1, y: s * 0.8), size: s * 0.07, color: (0.85, 0.87, 0.9))
        }, "hue 235 285"),
        // Its glow sits at the bottom of the usable range, where shades run out downward.
        ("Navy bands", cover { ctx, s in
            fill(ctx, 0.02, 0.03, 0.08)
            ctx.setFillColor(CGColor(srgbRed: 0.05, green: 0.1, blue: 0.35, alpha: 1))
            ctx.fill(CGRect(x: 0, y: s / 4, width: s, height: s * 3 / 4))
        }, "hue 235 285"),
        ("Pastel", cover { ctx, s in
            fill(ctx, 0.98, 0.84, 0.88)
            ctx.setFillColor(CGColor(srgbRed: 0.78, green: 0.87, blue: 0.99, alpha: 1))
            ctx.fillEllipse(in: CGRect(x: s * 0.4, y: s * 0.3, width: s * 0.7, height: s * 0.7))
            ctx.setFillColor(CGColor(srgbRed: 0.99, green: 0.94, blue: 0.8, alpha: 1))
            ctx.fillEllipse(in: CGRect(x: -s * 0.1, y: -s * 0.1, width: s * 0.5, height: s * 0.5))
        }, "pastel"),
        ("Vivid", cover { ctx, s in
            fill(ctx, 0.98, 0.45, 0.12)
            ctx.setFillColor(CGColor(srgbRed: 0.1, green: 0.35, blue: 0.95, alpha: 1))
            ctx.fill(CGRect(x: 0, y: 0, width: s, height: s * 0.4))
            ctx.setFillColor(CGColor(srgbRed: 0.95, green: 0.15, blue: 0.55, alpha: 1))
            ctx.fillEllipse(in: CGRect(x: s * 0.25, y: s * 0.25, width: s * 0.5, height: s * 0.5))
            ctx.setFillColor(CGColor(srgbRed: 0.98, green: 0.88, blue: 0.1, alpha: 1))
            ctx.fillEllipse(in: CGRect(x: s * 0.62, y: s * 0.62, width: s * 0.3, height: s * 0.3))
        }, "varied 3"),
        ("Sepia", cover { ctx, s in photo(ctx, s, cast: (0.09, 0.03, -0.07), seed: 11) }, "hue 25 100"),
        // As faint as real sepia prints and hazy covers: tinted, not neutral.
        ("Faint sepia", cover { ctx, s in photo(ctx, s, cast: (0.065, 0.016, -0.055), seed: 5) }, "hue 40 100"),
        ("Violet haze", cover { ctx, s in photo(ctx, s, cast: (0.025, -0.03, 0.06), seed: 9) }, "hue 275 330"),
        ("Black, neon green mark", cover { ctx, s in
            fill(ctx, 0.02, 0.02, 0.02)
            ctx.setFillColor(CGColor(srgbRed: 0.25, green: 1, blue: 0.35, alpha: 1))
            ctx.fillEllipse(in: CGRect(x: s * 0.42, y: s * 0.42, width: s * 0.2, height: s * 0.2))
            text(ctx, "ACID", at: CGPoint(x: s * 0.08, y: s * 0.08), size: s * 0.08, color: (0.92, 0.92, 0.92))
        }, "hue 125 160"),
        ("Black, neon green speck", cover { ctx, s in
            fill(ctx, 0.02, 0.02, 0.02)
            ctx.setFillColor(CGColor(srgbRed: 0.25, green: 1, blue: 0.35, alpha: 1))
            ctx.fillEllipse(in: CGRect(x: s * 0.86, y: s * 0.86, width: s * 0.05, height: s * 0.05))
            text(ctx, "ACID", at: CGPoint(x: s * 0.08, y: s * 0.08), size: s * 0.08, color: (0.92, 0.92, 0.92))
        }, "neutral"),
        ("Dark forest", cover { ctx, s in
            gradient(ctx, s, top: (0.06, 0.22, 0.12), bottom: (0.01, 0.03, 0.02))
        }, "hue 125 175"),
        ("Black, brown", cover { ctx, s in
            fill(ctx, 0.02, 0.02, 0.02)
            ctx.setFillColor(CGColor(srgbRed: 0.33, green: 0.2, blue: 0.11, alpha: 1))
            ctx.fill(CGRect(x: 0, y: 0, width: s, height: s * 0.35))
        }, "hue 35 85"),
    ]

    static func cover(_ draw: (CGContext, CGFloat) -> Void) -> CGImage {
        let side = 192
        let ctx = CGContext(data: nil, width: side, height: side, bitsPerComponent: 8, bytesPerRow: 0,
                            space: CGColorSpace(name: CGColorSpace.sRGB)!,
                            bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue)!
        draw(ctx, CGFloat(side))
        return ctx.makeImage()!
    }

    static func fill(_ ctx: CGContext, _ r: Double, _ g: Double, _ b: Double) {
        ctx.setFillColor(CGColor(srgbRed: r, green: g, blue: b, alpha: 1))
        ctx.fill(CGRect(x: 0, y: 0, width: ctx.width, height: ctx.height))
    }

    static func gradient(_ ctx: CGContext, _ s: CGFloat, top: (Double, Double, Double), bottom: (Double, Double, Double)) {
        let colors = [CGColor(srgbRed: top.0, green: top.1, blue: top.2, alpha: 1),
                      CGColor(srgbRed: bottom.0, green: bottom.1, blue: bottom.2, alpha: 1)] as CFArray
        let gradient = CGGradient(colorsSpace: CGColorSpace(name: CGColorSpace.sRGB), colors: colors, locations: nil)!
        ctx.drawLinearGradient(gradient, start: CGPoint(x: 0, y: s), end: .zero, options: [])
    }

    /// A soft photo-like field of greys, tinted by `cast` (added to every channel's grey).
    static func photo(_ ctx: CGContext, _ s: CGFloat, cast: (Double, Double, Double), seed: UInt64) {
        var state = seed
        func random() -> Double {
            state = state &* 6364136223846793005 &+ 1442695040888963407
            return Double(state >> 33) / Double(1 << 31)
        }
        func grey(_ v: Double) -> CGColor {
            CGColor(srgbRed: min(1, max(0, v + cast.0 * v * 2)), green: min(1, max(0, v + cast.1 * v * 2)),
                    blue: min(1, max(0, v + cast.2 * v * 2)), alpha: 1)
        }
        ctx.setFillColor(grey(0.22)); ctx.fill(CGRect(x: 0, y: 0, width: s, height: s))
        for _ in 0..<40 {
            let r = s * (0.08 + random() * 0.3)
            ctx.setFillColor(grey(0.1 + random() * 0.75))
            ctx.fillEllipse(in: CGRect(x: random() * s - r / 2, y: random() * s - r / 2, width: r, height: r))
        }
    }

    static func text(_ ctx: CGContext, _ string: String, at point: CGPoint, size: CGFloat, color: (Double, Double, Double)) {
        let font = CTFontCreateWithName("Helvetica-Bold" as CFString, size, nil)
        let attributes = [kCTFontAttributeName: font,
                          kCTForegroundColorAttributeName: CGColor(srgbRed: color.0, green: color.1, blue: color.2, alpha: 1)] as CFDictionary
        let line = CTLineCreateWithAttributedString(CFAttributedStringCreate(nil, string as CFString, attributes))
        ctx.textPosition = point
        CTLineDraw(line, ctx)
    }
}

// MARK: - Main

let arguments = CommandLine.arguments
guard arguments.count == 3 else { print("usage: harness <covers folder> <fixtures folder>"); exit(2) }
let coversFolder = URL(fileURLWithPath: arguments[1], isDirectory: true)
let fixtures = URL(fileURLWithPath: arguments[2], isDirectory: true)
for folder in ["synthetic", "encoded", "imageio"] {
    try FileManager.default.createDirectory(at: fixtures.appendingPathComponent(folder), withIntermediateDirectories: true)
}
var out = Out()
var images: [String: CGImage] = [:]

// The drawn covers, read from the bytes the Rust generator wrote.
for line in try String(contentsOf: coversFolder.appendingPathComponent("covers.txt"), encoding: .utf8).split(separator: "\n") {
    let parts = line.split(separator: " ")
    let name = String(parts[0]), width = Int(parts[1])!, height = Int(parts[2])!
    let bytes = [UInt8](try Data(contentsOf: coversFolder.appendingPathComponent("\(name).rgba")))
    precondition(bytes.count == width * height * 4)
    let cover = image(bytes, width, height)
    precondition(rgba(cover) == bytes, "\(name): the image must hold the bytes it was made from")
    let read = samples32(cover)
    if width == 32, height == 32 {
        precondition(read == bytes, "\(name): a 32x32 cover must reach the extractor untouched")
    }
    images[name] = cover
    out.covers.append(CoverOut(name: name, width: width, height: height, fnv: fnv(bytes), cg32: hex(read), colors: colors(cover)))
}

// Shades, highlights and the colour maths for fixed colours.
let bases: [RGB] = [
    RGB(r: 0.12, g: 0.84, b: 0.38), .fallback, RGB(r: 0.73, g: 0.5, b: 1), RGB(r: 1, g: 0.7, b: 0.3),
    RGB(r: 0.8, g: 0.8, b: 0.8), RGB(r: 0, g: 0, b: 0), RGB(r: 1, g: 1, b: 1), RGB(r: 0.5, g: 0.5, b: 0.5),
    RGB(r: 0.42, g: 0.03, b: 0.05), RGB(r: 0.05, g: 0.1, b: 0.35), RGB(r: 0.98, g: 0.88, b: 0.1),
    RGB(r: 1, g: 0, b: 0), RGB(r: 0, g: 1, b: 0), RGB(r: 0, g: 0, b: 1), RGB(r: 0, g: 1, b: 1),
    RGB(r: 1, g: 0, b: 1), RGB(r: 1, g: 1, b: 0), RGB(r: 0.2, g: 0.02, b: 0.3), RGB(r: 0.33, g: 0.2, b: 0.11),
    RGB(r: 0.045, g: 0.05, b: 0.06), RGB(r: 0.98, g: 0.84, b: 0.88), RGB(r: 0.003, g: 0.04, b: 0.0405),
]
for base in bases {
    let lab = OKLab(base), hsv = CoverColorExtractor.hsv(base)
    out.shades.append(ShadeOut(of: list(base), shades: CoverColorExtractor.shades(of: base).map(list),
                               highlight: list(CoverColorExtractor.highlight(of: base)), luminance: base.luminance,
                               usesDarkText: base.usesDarkText, hsv: [hsv.0, hsv.1, hsv.2],
                               oklab: [lab.l, lab.a, lab.b], roundTrip: list(lab.rgb)))
}

// The covers the Mac's own palette test draws, as pictures and as answers.
for (name, cover, expect) in Synthetic.all {
    let slug = name.lowercased().map { $0.isLetter || $0.isNumber ? String($0) : "-" }.joined()
        .replacingOccurrences(of: "--", with: "-").replacingOccurrences(of: "--", with: "-")
    let file = "synthetic/\(slug).png"
    write(cover, type: "public.png", to: fixtures.appendingPathComponent(file))
    out.synthetic.append(SyntheticOut(name: name, file: file, expect: expect, width: cover.width, height: cover.height,
                                      fnv: fnv(rgba(cover)), cg32: hex(samples32(cover)), colors: colors(cover)))
}

// Encoded covers, read back the way ArtworkCache reads them: ImageIO's thumbnail
// at 96 pixels, which is what CoverAppearance takes the colours from.
let grey = CGColorSpaceCreateDeviceGray()
let encodings: [(name: String, file: String, type: String, space: CGColorSpace, properties: [CFString: Any], keep: Bool)] = [
    ("blobs-640", "encoded/blobs-640.jpg", "public.jpeg", sRGB, [kCGImageDestinationLossyCompressionQuality: 0.8], true),
    ("vivid-192", "encoded/vivid-192-progressive.jpg", "public.jpeg", sRGB,
     [kCGImageDestinationLossyCompressionQuality: 0.85,
      kCGImagePropertyJFIFDictionary: [kCGImagePropertyJFIFIsProgressive: true]], false),
    ("grey-photo-192", "encoded/grey-photo-192-grey.jpg", "public.jpeg", grey, [kCGImageDestinationLossyCompressionQuality: 0.85], false),
    ("vivid-100", "encoded/vivid-100.png", "public.png", sRGB, [:], false),
    ("vivid-100", "encoded/vivid-100-interlaced.png", "public.png", sRGB,
     [kCGImagePropertyPNGDictionary: [kCGImagePropertyPNGInterlaceType: 1]], false),
    ("alpha-fade", "encoded/alpha-fade.png", "public.png", sRGB, [:], false),
]
for encoding in encodings {
    let source = images[encoding.name]!
    let keepsAlpha = encoding.name == "alpha-fade"
    write(keepsAlpha ? source : opaque(source, space: encoding.space), type: encoding.type,
          to: fixtures.appendingPathComponent(encoding.file), properties: encoding.properties)
    let data = try Data(contentsOf: fixtures.appendingPathComponent(encoding.file))
    let thumbnail = downsample(data, maxPixels: 96)!
    var kept: String?
    if encoding.keep {
        kept = "imageio/\(encoding.name).96.png"
        write(thumbnail, type: "public.png", to: fixtures.appendingPathComponent(kept!))
    }
    out.decoded.append(DecodedOut(name: encoding.name, file: encoding.file, maxPixels: 96, width: thumbnail.width,
                                  height: thumbnail.height, thumbnail: kept, cg32: hex(samples32(thumbnail)),
                                  colors: colors(thumbnail)))
}

// How large ImageIO makes a thumbnail: the longer side, and whether it enlarges.
for (width, height, maxPixels) in [(1024, 1024, 720), (1024, 1024, 96), (640, 640, 300), (64, 64, 96), (120, 80, 96),
                                   (100, 33, 96), (300, 200, 80), (97, 31, 50), (31, 97, 50), (640, 427, 96),
                                   (500, 333, 64), (96, 96, 96), (3, 1000, 100), (640, 640, 720), (333, 500, 100)] {
    let ctx = CGContext(data: nil, width: width, height: height, bitsPerComponent: 8, bytesPerRow: 0, space: sRGB,
                        bitmapInfo: CGImageAlphaInfo.noneSkipLast.rawValue)!
    ctx.setFillColor(CGColor(srgbRed: 0.2, green: 0.7, blue: 0.4, alpha: 1))
    ctx.fill(CGRect(x: 0, y: 0, width: width, height: height))
    let data = NSMutableData()
    let destination = CGImageDestinationCreateWithData(data, "public.png" as CFString, 1, nil)!
    CGImageDestinationAddImage(destination, ctx.makeImage()!, nil)
    precondition(CGImageDestinationFinalize(destination))
    let thumbnail = downsample(data as Data, maxPixels: maxPixels)!
    out.thumbnailSizes.append(SizeOut(width: width, height: height, maxPixels: maxPixels,
                                      thumbnailWidth: thumbnail.width, thumbnailHeight: thumbnail.height))
}

let encoder = JSONEncoder()
encoder.outputFormatting = [.prettyPrinted, .sortedKeys, .withoutEscapingSlashes]
try encoder.encode(out).write(to: fixtures.appendingPathComponent("palette.json"))
print("Wrote \(out.covers.count) covers, \(out.shades.count) colours, \(out.synthetic.count) synthetic covers, "
    + "\(out.decoded.count) encoded covers and \(out.thumbnailSizes.count) thumbnail sizes to \(fixtures.path)")
