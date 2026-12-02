import Foundation
import ImageIO
import Metal
import simd
import UniformTypeIdentifiers

// Scratch harness for the Windows port: the Mac's own animator and Metal
// renderer, with their state written out for the Rust crate to be held to.
// Offscreen only: no window, no audio, no login.
@main
@MainActor
struct Harness {
    static let neutral = [RGB(r: 0.86, g: 0.87, b: 0.9), RGB(r: 0.62, g: 0.63, b: 0.66), RGB(r: 0.95, g: 0.93, b: 0.88),
                          RGB(r: 0.5, g: 0.52, b: 0.56), RGB(r: 0.78, g: 0.78, b: 0.8)]
    static var out = URL(fileURLWithPath: ".")

    static func f(_ value: Float) -> String { String(format: "%.9g", value) }
    static func floats(_ values: [Float]) -> String { values.map(f).joined(separator: " ") }
    static func vector(_ v: SIMD4<Float>) -> [Float] { [v.x, v.y, v.z, v.w] }

    static func flat(_ u: FluidUniforms) -> [Float] {
        var all: [Float] = []
        for c in [u.colors.0, u.colors.1, u.colors.2, u.colors.3, u.colors.4] { all += vector(c) }
        all += vector(u.motion) + vector(u.size) + vector(u.look)
        for b in [u.blobs.0, u.blobs.1, u.blobs.2, u.blobs.3, u.blobs.4, u.blobs.5] { all += vector(b) }
        precondition(all.count * 4 == MemoryLayout<FluidUniforms>.stride, "FluidUniforms is 56 floats with no padding")
        return all
    }

    static func write(_ text: String, _ name: String) {
        try! text.write(to: out.appendingPathComponent(name), atomically: true, encoding: .utf8)
    }

    static func fnv(_ bytes: [UInt8]) -> UInt64 {
        var hash: UInt64 = 0xcbf2_9ce4_8422_2325
        for byte in bytes { hash = (hash ^ UInt64(byte)) &* 0x0000_0100_0000_01b3 }
        return hash
    }

    /// The texture's bytes as they are, in a PNG: red, green, blue and alpha
    /// declared unassociated so that ImageIO stores them without dividing by alpha.
    static func savePNG(_ frame: RenderedFrame, _ name: String) {
        var rgba = [UInt8](repeating: 0, count: frame.bytes.count)
        for i in stride(from: 0, to: frame.bytes.count, by: 4) {
            rgba[i] = frame.bytes[i + 2]; rgba[i + 1] = frame.bytes[i + 1]; rgba[i + 2] = frame.bytes[i]; rgba[i + 3] = frame.bytes[i + 3]
        }
        let provider = CGDataProvider(data: Data(rgba) as CFData)!
        let image = CGImage(width: frame.width, height: frame.height, bitsPerComponent: 8, bitsPerPixel: 32, bytesPerRow: frame.width * 4,
                            space: CGColorSpace(name: CGColorSpace.sRGB)!,
                            bitmapInfo: CGBitmapInfo(rawValue: CGImageAlphaInfo.last.rawValue),
                            provider: provider, decode: nil, shouldInterpolate: false, intent: .defaultIntent)!
        let url = out.appendingPathComponent(name)
        let destination = CGImageDestinationCreateWithURL(url as CFURL, UTType.png.identifier as CFString, 1, nil)!
        CGImageDestinationAddImage(destination, image, nil)
        precondition(CGImageDestinationFinalize(destination), "could not write \(name)")
    }

    static func frameLine(_ frame: SpectrumFrame) -> String {
        precondition(frame.bands.count == 48)
        let l = frame.layers
        return floats(frame.bands + [l.bass, l.lowMid, l.mid, l.high, l.lead, l.kick, l.snare, l.hat, l.beats, l.tempo, l.confidence])
    }

    static func main() {
        out = URL(fileURLWithPath: CommandLine.arguments[1])
        try! FileManager.default.createDirectory(at: out, withIntermediateDirectories: true)
        guard let device = MTLCreateSystemDefaultDevice() else { fatalError("no Metal device") }
        print("Metal device: \(device.name)")

        // MARK: Palettes
        let palettes: [(String, [RGB])] = [("sunset", Covers.palette(Covers.sunset)), ("ocean", Covers.palette(Covers.ocean)),
                                          ("navy", Covers.palette(Covers.navy)), ("neutral", neutral),
                                          ("fallback", CoverColorExtractor.shades(of: .fallback))]
        var text = "# The palettes Tests/BackgroundTests.swift plays Fluid with, as CoverColorExtractor gave them on the Mac.\n"
        text += "# name, then five colours as r g b (doubles, as BackgroundConfiguration.colors holds them).\n"
        for (name, colors) in palettes {
            precondition(colors.count == 5)
            text += name + " " + colors.map { String(format: "%.17g %.17g %.17g", $0.r, $0.g, $0.b) }.joined(separator: " ") + "\n"
        }
        write(text, "palettes.txt")
        func palette(_ name: String) -> [RGB] { palettes.first { $0.0 == name }!.1 }

        // MARK: Analysis frames
        let quietTrack = SyntheticTrack(pad: 0.05)
        let groove = SyntheticTrack(kicksPerSecond: 2, kick: 0.9, bass: 0.2, pad: 0.15, hats: 0.08, snare: 0.25, vocal: 0.1)
        let quietFrames = SyntheticTrack.frames([(quietTrack, 3)])
        let hitFrames = SyntheticTrack.frames([(quietTrack, 3), (SyntheticTrack(kicksPerSecond: 0.25, kick: 1, pad: 0.05, kickOffset: 3.0), 1.5)])
        let loudFrames = SyntheticTrack.frames([(groove, 6)])
        let coastFrames = SyntheticTrack.frames([(SyntheticTrack(kick: 0.95, bass: 0.5, pad: 0.3, hats: 0.3, snare: 0.4, vocal: 0.4), 4)])
        precondition(Array(hitFrames.prefix(quietFrames.count)) == quietFrames, "the hit track begins with the quiet one")
        let tracks: [(String, String, [SpectrumFrame])] = [
            ("hit", "fluidChecks: SyntheticTrack(pad: 0.05) for 3 s (its first 90 frames are the test's quietFrames), then one kick at 3.0 s, 1.5 s", hitFrames),
            ("loud", "fluidChecks: the groove, 2 kicks a second with bass, pad, hats, snare and vocal, 6 s", loudFrames),
            ("coast", "coastChecks: SyntheticTrack(kick: 0.95, bass: 0.5, pad: 0.3, hats: 0.3, snare: 0.4, vocal: 0.4), 4 s", coastFrames),
        ]
        for (name, what, frames) in tracks {
            var text = "# \(what).\n# Real analyzer output on the Mac (SyntheticTrack.frames in Tests/BackgroundTestSupport.swift), one 30 Hz frame a line:\n"
            text += "# 48 bands, then the layers: bass lowMid mid high lead kick snare hat beats tempo confidence.\n"
            for frame in frames { text += frameLine(frame) + "\n" }
            write(text, "frames-\(name).txt")
        }

        // MARK: Reference pictures
        let width = 973, height = 616
        let renderer = try! OffscreenRenderer(device: device, width: width, height: height)
        func play(_ animator: inout BackgroundAnimator, _ frames: ArraySlice<SpectrumFrame>) {
            for frame in frames {
                animator.receive(frame)
                animator.step(by: 1 / 60)
                animator.step(by: 1 / 60)
            }
        }
        var states: [(String, String, BackgroundAnimator)] = []
        do {
            var animator = BackgroundAnimator()
            animator.configure(BackgroundConfiguration(kind: .fluid, colors: palette("ocean")), animated: false)
            play(&animator, quietFrames[...])
            states.append(("1-quiet-ocean", "ocean palette, default settings, 3 s of a soft pad", animator))
        }
        do {
            var animator = BackgroundAnimator()
            animator.configure(BackgroundConfiguration(kind: .fluid, colors: palette("sunset")), animated: false)
            // Stopped three display frames after a kick, with the glow and the breath up.
            var last = 0
            for (i, frame) in loudFrames.enumerated() where frame.layers.kick > 0.3 && i < 170 { last = i }
            play(&animator, loudFrames[...last])
            animator.step(by: 1 / 60)
            states.append(("2-loud-sunset", "sunset palette, default settings, \(last + 1) frames of the groove, just after a kick", animator))
        }
        do {
            var animator = BackgroundAnimator()
            animator.configure(BackgroundConfiguration(kind: .fluid, colors: neutral, neutral: true, reactivity: 1.5, speed: 2, glow: 2,
                                                       punch: 2, vividness: 1.3, blur: 0), animated: false)
            play(&animator, loudFrames[...])
            play(&animator, coastFrames[...])
            states.append(("3-clear-neutral", "neutral palette, blur 0 (fully clear), reactivity 1.5, speed 2, glow 2, punch 2, vividness 1.3, 10 s of loud music", animator))
        }
        do {
            var animator = BackgroundAnimator()
            animator.configure(BackgroundConfiguration(kind: .fluid, colors: palette("navy"), blur: 2), animated: false)
            play(&animator, coastFrames[...])
            // Palette crossfade and wind-down both under way.
            animator.configure(BackgroundConfiguration(kind: .fluid, colors: palette("sunset"), blur: 2), animated: true)
            for _ in 0..<42 { animator.coast(by: 1 / 60) }
            precondition(animator.momentum > 0.05 && animator.momentum < 0.5 && !animator.isAtRest)
            states.append(("4-winddown-navy", "blur 2 (fully soft), 4 s of music, then 0.7 s into the wind-down after a pause (momentum \(f(animator.momentum))) and 0.7 s into a crossfade from the navy palette to sunset", animator))
        }
        for (name, what, animator) in states {
            let uniforms = animator.fluidUniforms(width: Float(width), height: Float(height))
            let frame = renderer.render(animator)
            let again = renderer.render(animator)
            precondition(frame.bytes == again.bytes, "Metal must draw the same uniforms the same way twice")
            let alphas = Set(stride(from: 3, to: frame.bytes.count, by: 4).map { frame.bytes[$0] })
            savePNG(frame, "state-\(name).png")
            let v = flat(uniforms)
            var text = "# \(what).\n"
            text += "# FluidUniforms as BackgroundAnimator.fluidUniforms(width: 973, height: 616) gave them, and the FNV-1a hash of the\n"
            text += "# picture Metal drew from them (\(device.name), bgra8Unorm, rows top down, bytes B G R A; the PNG holds the same bytes as R G B A).\n"
            text += "colors \(floats(Array(v[0..<20])))\n"
            text += "motion \(floats(Array(v[20..<24])))\n"
            text += "size \(floats(Array(v[24..<28])))\n"
            text += "look \(floats(Array(v[28..<32])))\n"
            text += "blobs \(floats(Array(v[32..<56])))\n"
            text += "fnv1a64 \(String(format: "%016llx", fnv(frame.bytes)))\n"
            write(text, "state-\(name).txt")
            print(String(format: "%@: mean luma %.4f, peak %.4f, alpha bytes %@, flow %.4f, energy %.3f, glow %.3f, breath %.3f, momentum %.3f",
                         name, frame.meanLuma, frame.maxLuma, "\(alphas.sorted())", uniforms.motion.x, uniforms.motion.y, uniforms.motion.z,
                         uniforms.size.z, animator.momentum))
        }
        for (name, _, animator) in states {
            print(String(format: "Metal GPU time, %@ at %dx%d: %.3f ms a frame", name, width, height, renderer.gpuMilliseconds(animator)))
        }

        // MARK: The animator over a scripted sequence
        var script = "# The Mac's BackgroundAnimator over a scripted sequence, for the Rust port to follow op by op.\n"
        script += "# configure <animated 0|1> <neutral 0|1> <reactivity> <speed> <glow> <punch> <vividness> <blur> <palette name>\n"
        script += "# receive <track> <frame index>   (frames-<track>.txt)\n"
        script += "# step <dt> | coast <dt> | settle <the value it must return, 0|1>\n"
        script += "# expect <the 56 floats of fluidUniforms(width: 973, height: 616)> <momentum> <elapsed> <isAtRest 0|1>\n"
        var animator = BackgroundAnimator()
        func expect() {
            let u = animator.fluidUniforms(width: 973, height: 616)
            script += "expect \(floats(flat(u))) \(f(animator.momentum)) \(String(format: "%.17g", animator.elapsed)) \(animator.isAtRest ? 1 : 0)\n"
        }
        func configure(_ name: String, animated: Bool, neutral: Bool = false, reactivity: Float = 1, speed: Float = 1, glow: Float = 1,
                       punch: Float = 1, vividness: Float = 1, blur: Float = 1) {
            animator.configure(BackgroundConfiguration(kind: .fluid, colors: palette(name), neutral: neutral, reactivity: reactivity, speed: speed,
                                                       glow: glow, punch: punch, vividness: vividness, blur: blur), animated: animated)
            script += "configure \(animated ? 1 : 0) \(neutral ? 1 : 0) \(floats([reactivity, speed, glow, punch, vividness, blur])) \(name)\n"
            expect()
        }
        func receive(_ track: String, _ index: Int) {
            animator.receive(tracks.first { $0.0 == track }!.2[index])
            script += "receive \(track) \(index)\n"
        }
        func step(_ dt: Float) { animator.step(by: dt); script += "step \(f(dt))\n"; expect() }
        func coast(_ dt: Float) { animator.coast(by: dt); script += "coast \(f(dt))\n"; expect() }
        func settle() { script += "settle \(animator.settle() ? 1 : 0)\n"; expect() }

        expect()
        configure("sunset", animated: false)
        // Two seconds of the groove as a 60 Hz display sees it.
        for i in 0..<60 { receive("loud", i); step(1 / 60); step(1 / 60) }
        // A new cover while it plays: the palette crossfades over 1.6 s.
        configure("ocean", animated: true)
        for i in 60..<114 { receive("loud", i); step(1 / 60); step(1 / 60) }
        // Paused: the whole wind-down, and a little past it.
        let steps = Int((BackgroundAnimator.windDown * 60).rounded(.up)) + 3
        for _ in 0..<steps { coast(1 / 60) }
        // The song goes on, on a 30 Hz display.
        for i in 0..<30 { receive("coast", i); step(1 / 30) }
        // Paused again before the drift is back, and on again.
        coast(1); step(0.05); coast(1 / 60)
        // Every setting off its default, a colour change cut short, and time steps that are clamped.
        configure("neutral", animated: true, neutral: true, reactivity: 1.6, speed: 1.5, glow: 1.7, punch: 2, vividness: 1.3, blur: 0.3)
        for i in 30..<60 { receive("coast", i); step(1 / 30) }
        settle()
        settle()
        step(0.25); step(-1); coast(0.25)
        configure("navy", animated: false, vividness: 0.5, blur: 2)
        // The single kick after silence, at the display's 120 Hz.
        for i in 80..<110 { receive("hit", i); for _ in 0..<4 { step(1 / 120) } }
        write(script, "sequence.txt")
        print("Wrote \(script.split(separator: "\n").count) lines of sequence")
    }
}
