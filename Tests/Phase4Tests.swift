import Foundation
import Metal

@main
struct Phase4Tests {
    static func main() {
        percentileChecks()
        let silence = SpectrumAnalyzer()!
        let zero = [Float](repeating: 0, count: SpectrumAnalyzer.size)
        let quiet = silence.process(left: zero, right: zero, count: zero.count)
        precondition(quiet.rms == 0 && quiet.bands.allSatisfy { $0 == 0 } && quiet.levels.allSatisfy { $0 == 0 })

        for frequency: Float in [220, 1000, 8000] {
            let analyzer = SpectrumAnalyzer()!
            let input = tone(frequency)
            let frame = analyzer.process(left: input, right: input, count: input.count)
            let peak = frame.bands.indices.max { frame.bands[$0] < frame.bands[$1] }!
            let center = SpectrumAnalyzer.frequency(forBand: peak)
            precondition(abs(log2f(center / frequency)) < 0.35, "frequency band is wrong")
            precondition(frame.rms > 0.3 && frame.bands[peak] > 0.6)
            precondition(frame.bands.allSatisfy { $0.isFinite && (0...1).contains($0) })
        }

        let stereo = SpectrumAnalyzer()!
        let input = tone(1000)
        let inverted = input.map { -$0 }
        let antiPhase = stereo.process(left: input, right: inverted, count: input.count)
        precondition(antiPhase.rms > 0.3 && antiPhase.bands.max()! > 0.4, "stereo must not cancel")
        let rightOnly = SpectrumAnalyzer()!.process(left: zero, right: input, count: input.count)
        precondition(rightOnly.rms > 0.2 && rightOnly.bands.max()! > 0.4, "right channel must be analyzed")

        let rolling = SpectrumAnalyzer()!
        var frame = SpectrumFrame.quiet
        for block in 0..<8 {
            let part = Array(input[(block * 256)..<((block + 1) * 256)])
            frame = rolling.process(left: part, right: part, count: part.count)
        }
        precondition(frame.rms > 0.3 && frame.bands.max()! > 0.5)
        rolling.reset()
        // The first read after a seek is empty, while the tap discards the old generation.
        precondition(rolling.process(left: [], right: [], count: 0) == .quiet,
                     "the first empty tick after a reset must not replay old layers")
        let reset = rolling.process(left: zero, right: zero, count: zero.count)
        precondition(reset == SpectrumFrame.quiet, "reset must erase the previous track")

        // Fine-tuned per song, not scripted: a steady band settles below the top,
        // and a new sound elsewhere in the spectrum stands out above it.
        let adaptive = SpectrumAnalyzer()!
        let low = tone(220)
        var settled = SpectrumFrame.quiet
        for _ in 0..<150 { settled = adaptive.process(left: low, right: low, count: low.count) }
        let lowBand = settled.bands.indices.max { settled.bands[$0] < settled.bands[$1] }!
        precondition(settled.levels[lowBand] < 0.75, "a steady band must settle, not stay pinned")
        let mixed = zip(low, tone(4000)).map { $0 + $1 }
        let hit = adaptive.process(left: mixed, right: mixed, count: mixed.count)
        let highBand = (lowBand + 1..<SpectrumAnalyzer.bandCount).max { hit.bands[$0] < hit.bands[$1] }!
        precondition(hit.levels[highBand] > settled.levels[lowBand] + 0.1, "a new sound must stand out")
        precondition(hit.levels.allSatisfy { $0.isFinite && (0...1).contains($0) })

        let decay = SpectrumAnalyzer()!
        let loud = decay.process(left: input, right: input, count: input.count)
        var drained = loud
        for _ in 0..<30 { drained = decay.process(left: [], right: [], count: 0) }
        precondition(drained.rms < 0.001 && drained.bands.max()! < 0.001 && drained.levels.max()! < 0.001)
        let resumed = decay.process(left: zero, right: zero, count: 1024)
        precondition(resumed.rms <= drained.rms && resumed.partials == Partials(),
                     "a short first block after a gap must not include the previous note")
        for _ in 0..<90 { drained = decay.process(left: zero, right: zero, count: zero.count) }
        precondition(drained == .quiet, "a long silence should reach exact rest")
        decay.reset()
        for bad in [Float.nan, .infinity, -.infinity] {
            var broken = input
            broken[1000] = bad
            let rejected = decay.process(left: broken, right: input, count: input.count)
            precondition(rejected == .quiet, "invalid samples must not poison the FFT or its followers")
            let recovered = decay.process(left: input, right: input, count: input.count)
            precondition(recovered == loud, "the next valid window must recover")
            decay.reset()
        }
        if let device = MTLCreateSystemDefaultDevice() {
            let library = try! device.makeLibrary(source: ReactiveShader.source, options: nil)
            precondition(["floeBackgroundVertex", "floeFluidFragment", "floeBeamsFragment"].allSatisfy(library.functionNames.contains))
            print("PASS: Metal background shaders compile")
        } else { print("SKIP: Metal device unavailable") }
        print("PASS: FFT checks (silence, bands, stereo, rolling input, empty resets, adaptive levels, gaps, non-finite samples)")
        resamplerChecks()
    }

    /// Exercise the exact rank used between spectral peaks. A partial selection
    /// must handle repeated values and ignore the previous, wider band's tail.
    private static func percentileChecks() {
        var seed: UInt64 = 123
        for count in 1...96 {
            let values = (0..<count).map { _ -> Float in
                seed = seed &* 6364136223846793005 &+ 1
                return Float((seed >> 32) % 17)
            }
            for input in [values, values.sorted(), values.sorted(by: >), Array(repeating: 0, count: count)] {
                var scratch = input + [-1, -2]
                let expected = input.sorted()[(count - 1) * 3 / 10]
                precondition(SpectrumAnalyzer.floorPower(&scratch, count: count) == expected)
                precondition(scratch.suffix(2) == [-1, -2])
            }
        }
        print("PASS: spectral floor matches the sorted reference for 384 bands")
    }

    /// Soloist's sound arrives at its output device's rate; the analysis must read
    /// it as it reads 44.1 kHz.
    private static func resamplerChecks() {
        // A tone delivered at 48 kHz in the blocks a 30 Hz analysis reads it in.
        func heard(_ frequency: Float, at rate: Int, resampled: Bool, overtone: Double = 0) -> SpectrumFrame {
            let analyzer = SpectrumAnalyzer()!
            let resampler = AnalysisResampler(from: rate)!
            var left = [Float](repeating: 0, count: SpectrumAnalyzer.size), right = left
            var frame = SpectrumFrame.quiet
            var sample = 0
            for _ in 0..<45 {
                let block = (0..<(rate / 30)).map { index in
                    let phase = 2 * Double.pi * Double(frequency) * Double(sample + index) / Double(rate)
                    return Float(0.3 * (sin(phase) + overtone * (sin(2 * phase) + 0.5 * sin(3 * phase))))
                }
                sample += block.count
                if resampled {
                    let count = resampler.process(left: block, right: block, count: block.count, into: &left, &right)
                    frame = analyzer.process(left: left, right: right, count: count)
                } else {
                    frame = analyzer.process(left: block, right: block, count: block.count)
                }
            }
            return frame
        }
        for frequency: Float in [220, 440, 1000, 3000] {
            let true44 = heard(frequency, at: 44_100, resampled: false).partials.frequency[0]
            let raw = heard(frequency, at: 48_000, resampled: false).partials.frequency[0]
            let fixed = heard(frequency, at: 48_000, resampled: true).partials.frequency[0]
            precondition(abs(raw / true44 - 44.1 / 48) < 0.005, "48 kHz read as 44.1 kHz should be 8.1% low: this check is stale")
            precondition(abs(fixed - true44) < 1, "a \(frequency) Hz tone at 48 kHz reads as \(fixed) Hz, not \(true44)")
        }

        for rate in [44_100, 48_000] {
            for overtone in [0.0, 0.35] {
                for frequency: Float in [466.16, 490, 493.88, 496, 500, 523.25] {
                    let layers = heard(frequency, at: rate, resampled: rate != 44_100, overtone: overtone).layers
                    precondition(layers.mid > 0.4 && layers.lead > 0.9 * layers.mid,
                                 "a sustained centred \(frequency) Hz note at \(rate) Hz lost its lead: \(layers.lead) of \(layers.mid)")
                }
            }
        }

        // Levels: a steady tone comes out as loud as it went in, up to where the bands end.
        func level(_ frequency: Float, from rate: Int) -> Float {
            let resampler = AnalysisResampler(from: rate)!
            // The phase in double precision: in single, a quarter second of 30 kHz carries
            // noise only 64 dB under the tone, which would pass for a leak.
            let input = (0..<rate / 4).map { Float(0.5 * sin(2 * Double.pi * Double(frequency) * Double($0) / Double(rate))) }
            var left = [Float](repeating: 0, count: 44_100 / 4 + 2), right = left
            let count = resampler.process(left: input, right: input, count: input.count, into: &left, &right)
            precondition(abs(count - 44_100 / 4) <= 1, "a quarter second in should be a quarter second out, not \(count) samples")
            let settled = left[512..<count]
            let rms = (settled.reduce(0) { $0 + $1 * $1 } / Float(settled.count)).squareRoot()
            return 20 * log10f(max(rms, 1e-9) / (0.5 / Float(2).squareRoot()))
        }
        for rate in [48_000, 96_000, 24_000] {
            for frequency: Float in [100, 1000, 8000, 16_000] where frequency < Float(rate) * 0.45 {
                let change = level(frequency, from: rate)
                precondition(abs(change) < 0.1, "\(frequency) Hz from \(rate) Hz changes level by \(change) dB")
            }
        }
        // Nothing above half of 44.1 kHz folds down: 30 kHz would land at 14.1 kHz, inside the bands.
        let leak = level(30_000, from: 96_000)
        precondition(leak < -80, "30 kHz from 96 kHz leaks through at \(leak) dB")
        if CommandLine.arguments.contains("--numbers") {
            print("leak of 30 kHz from 96 kHz: \(leak) dB; 16 kHz from 48 kHz: \(level(16_000, from: 48_000)) dB; 440 Hz at 48 kHz reads \(heard(440, at: 48_000, resampled: true).partials.frequency[0]) Hz")
        }

        // The same sound in uneven blocks gives the same samples: no seam between blocks.
        let input = (0..<4800).map { 0.5 * sinf(Float($0) * 0.31) + 0.2 * sinf(Float($0) * 1.7) }
        let whole = AnalysisResampler(from: 48_000)!, pieces = AnalysisResampler(from: 48_000)!
        var a = [Float](repeating: 0, count: 4800), b = a, scratch = a, part = a, partRight = a
        let all = whole.process(left: input, right: input, count: input.count, into: &a, &scratch)
        var done = 0, out = 0
        for size in [1, 479, 1600, 7, 2000, 713] {
            let block = Array(input[done..<done + size])
            let count = pieces.process(left: block, right: block, count: size, into: &part, &partRight)
            b.replaceSubrange(out..<out + count, with: part[0..<count])
            done += size
            out += count
        }
        precondition(done == input.count && out == all && a[0..<all] == b[0..<all], "blocks leave a seam")

        // After a reset nothing of the old song is left.
        whole.reset()
        let silent = [Float](repeating: 0, count: 256)
        let count = whole.process(left: silent, right: silent, count: 256, into: &a, &scratch)
        precondition(a[0..<count].allSatisfy { $0 == 0 }, "reset must forget the sound so far")
        print("PASS: sound at 48, 96 and 24 kHz is read as at 44.1 kHz (pitch within 1 Hz, level within 0.1 dB, no folding, no seams)")
    }

    private static func tone(_ frequency: Float) -> [Float] {
        (0..<SpectrumAnalyzer.size).map { 0.7 * sinf(2 * .pi * frequency * Float($0) / SpectrumAnalyzer.sampleRate) }
    }
}
