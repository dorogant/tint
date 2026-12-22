import Foundation

/// Plays the song of tests/common to the Mac app's own analyzer and live backgrounds, and writes down every
/// number they come to: for each block its frame, the beat found in it, and what each background's shader is given.
@main
struct Reference {
    static let covers = [
        [RGB(r: 0.93, g: 0.42, b: 0.21), RGB(r: 0.72, g: 0.18, b: 0.34), RGB(r: 0.98, g: 0.79, b: 0.38), RGB(r: 0.36, g: 0.12, b: 0.41), RGB(r: 0.85, g: 0.61, b: 0.55)],
        [RGB(r: 0.12, g: 0.44, b: 0.62), RGB(r: 0.31, g: 0.72, b: 0.66), RGB(r: 0.08, g: 0.2, b: 0.45), RGB(r: 0.77, g: 0.88, b: 0.9), RGB(r: 0.2, g: 0.55, b: 0.81)],
    ]
    nonisolated(unsafe) static var out: [Float] = []

    static func configurations(_ cover: Int) -> [BackgroundConfiguration] {
        [VisualSettings.BackgroundKind.fluid, .beams, .rain, .highway].flatMap { kind in
            [BackgroundConfiguration(kind: kind, colors: covers[cover]),
             BackgroundConfiguration(kind: kind, colors: covers[1 - cover], neutral: true, reactivity: 1.4, speed: 1.3, glow: 1.5, punch: 1.6,
                                     vividness: 1.2, beamCount: 7, strobe: true, blur: 0.4)]
        }
    }

    static func write<Value>(_ value: Value) {
        withUnsafeBytes(of: value) { out.append(contentsOf: $0.bindMemory(to: Float.self)) }
    }

    static func write(_ frame: SpectrumFrame) {
        out += frame.bands
        out += frame.levels
        let l = frame.layers, section: Float = l.theme.section == .chorus ? 2 : l.theme.section == .verse ? 1 : 0
        out += [frame.rms, l.bass, l.lowMid, l.mid, l.high, l.lead, l.contour, l.harmony, l.edge, l.width, l.activity,
                l.kick, l.snare, l.hat, l.beats, l.tempo, l.confidence, Float(l.theme.motif), Float(l.theme.lagBlocks), section]
        write(frame.partials.frequency)
        write(frame.partials.amplitude)
        out.append(frame.partials.rest)
    }

    static func write(_ p: BeatDetector.Pulse) {
        let change: Float = switch p.change { case .none: 0; case .breakdown: 1; case .drop: 2; case .instrumentation: 3 }
        out += [p.beat, p.kick, p.snare, p.hat, p.energy, p.lift, p.bass, p.lowMid, p.mid, p.high, p.lead, p.width, p.contour,
                p.harmony, p.texture, p.groove, p.build, change, p.beats, p.tempo, p.confidence]
    }

    static func write(_ animator: BackgroundAnimator) {
        write(animator.motif)
        let width: Float = 973, height: Float = 616
        switch animator.configuration.kind {
        case .fluid: write(animator.fluidUniforms(width: width, height: height))
        case .beams: write(animator.beamUniforms(width: width, height: height))
        case .rain: write(animator.rainUniforms(width: width, height: height))
        default:
            write(animator.rainPaneUniforms(width: width, height: height))
            write(animator.highwayUniforms(width: width, height: height))
        }
    }

    static func main() throws {
        let arguments = CommandLine.arguments
        let sound = try Data(contentsOf: URL(fileURLWithPath: arguments[1])).withUnsafeBytes { Array($0.bindMemory(to: Float.self)) }
        let steps = try String(contentsOfFile: arguments[2], encoding: .utf8).split(separator: "\n")
        let analyzer = SpectrumAnalyzer()!
        var animators = configurations(0).map { configuration in
            var animator = BackgroundAnimator()
            animator.configure(configuration, animated: false)
            return animator
        }
        var at = 0, cut = true
        for step in steps {
            guard let count = Int(step) else {
                switch step {
                case "Cover":
                    for (i, configuration) in configurations(1).enumerated() { animators[i].configure(configuration, animated: true) }
                case "Pause", "Jump":
                    if step == "Pause" {
                        for tick in 0..<140 {
                            for i in animators.indices { animators[i].coast(by: 1 / 60) }
                            if tick % 20 == 19 { animators.forEach(write) }
                        }
                    }
                    analyzer.reset(keepingThemes: step == "Pause")
                    cut = true
                default: fatalError("no such step: \(step)")
                }
                continue
            }
            let samples = stride(from: at, to: at + count, by: 1)
            let frame = analyzer.process(left: samples.map { sound[2 * $0] }, right: samples.map { sound[2 * $0 + 1] }, count: count)
            at += count
            write(frame)
            for i in animators.indices {
                animators[i].receive(frame, discontinuity: cut)
                if i == 0 { write(animators[i].pulse) }
                animators[i].step(by: 1 / 60)
                animators[i].step(by: 1 / 60)
                write(animators[i])
            }
            cut = false
        }
        try out.withUnsafeBytes { Data($0) }.write(to: URL(fileURLWithPath: arguments[3]))
    }
}
