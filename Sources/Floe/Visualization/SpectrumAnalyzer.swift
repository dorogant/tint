import Accelerate
import simd
import Foundation

/// Both the renderer and the main thread may still hold the previous frame.
/// Inline storage avoids copying two heap buffers on every analysis tick.
struct SpectrumBands: RandomAccessCollection, MutableCollection, Equatable, Sendable {
    private var values = InlineArray<48, Float>(repeating: 0)
    var startIndex: Int { 0 }
    var endIndex: Int { values.count }
    subscript(index: Int) -> Float {
        get { values[index] }
        set { values[index] = newValue }
    }
    static func == (lhs: Self, rhs: Self) -> Bool { lhs.elementsEqual(rhs) }
}

struct SpectrumFrame: Equatable, Sendable {
    /// Absolute band energy, 0…1 across a 65 dB range.
    var bands: SpectrumBands
    /// What the visuals draw: each band relative to its own recent range, so a
    /// song's fixed tilt (bass always louder) doesn't decide the shape.
    var levels: SpectrumBands
    var rms: Float
    /// The same audio split into musical layers, for the live backgrounds.
    var layers = MusicLayers()
    /// The loudest single tones in it, for whatever resonates.
    var partials = Partials()
    static let quiet = SpectrumFrame(bands: SpectrumBands(), levels: SpectrumBands(), rms: 0)

    /// This frame, keeping the onsets of an earlier one nobody read, so a busy
    /// main thread can't drop a kick between two analysis frames.
    func folding(onsetsOf earlier: SpectrumFrame) -> SpectrumFrame {
        var frame = self
        frame.layers.kick = max(layers.kick, earlier.layers.kick)
        frame.layers.snare = max(layers.snare, earlier.layers.snare)
        frame.layers.hat = max(layers.hat, earlier.layers.hat)
        frame.layers.edge = max(layers.edge, earlier.layers.edge)
        return frame
    }
}

extension SpectrumFrame {
    init(bands: [Float], levels: [Float], rms: Float) {
        self = .quiet
        precondition(bands.count == self.bands.count && levels.count == self.levels.count)
        for i in bands.indices {
            self.bands[i] = bands[i]
            self.levels[i] = levels[i]
        }
        self.rms = rms
    }
}

/// The loudest tones sounding now, loudest first, with their pitch to a few
/// hertz: what a plate, a string or a glass would pick out of the music. The
/// bands can't say this; each is two semitones wide.
struct Partials: Equatable, Sendable {
    static let count = 6
    /// Tones are looked for from the low mids to where partials thin out.
    static let range: ClosedRange<Float> = 150...7000
    /// Hz; 0 where there was no tone to report.
    var frequency = SIMD8<Float>.zero
    /// Each tone's amplitude, 1 being full scale, tilted up 3 dB an octave
    /// about 1 kHz: music falls off about that much, and without the tilt the
    /// lowest note in the mix would be the loudest tone in every frame.
    var amplitude = SIMD8<Float>.zero
    /// Everything else in the range, tilted the same: noise, drums, a mix too
    /// dense to have single tones.
    var rest: Float = 0
}

/// The loudest FFT peak can be an overtone. Follow frequencies, not their
/// rank. An octave duet alone isn't enough to group two different pitches.
struct PitchHistory {
    static let glide: Float = 0.045
    private var previous = SIMD8<Float>.zero
    private var age = SIMD8<Float>.zero

    mutating func powers(_ tones: Partials, minimum: Float, ringing: Bool) -> SIMD8<Float> {
        var power = tones.amplitude * tones.amplitude
        var nextAge = SIMD8<Float>.zero
        for i in 0..<Partials.count where tones.frequency[i] > 0 {
            let pitch = tones.frequency[i]
            var nearest = -1, distance = Self.glide
            for j in 0..<Partials.count where previous[j] > 0 {
                let off = abs(previous[j] / pitch - 1)
                if off < distance { nearest = j; distance = off }
            }
            if nearest >= 0 {
                nextAge[i] = min(5, age[nearest] + 1)
                previous[nearest] = 0
            }
            if ringing {
                let trust = min(1, nextAge[i] / 3)
                power[i] *= 0.035 + 0.965 * trust * trust
            }
        }
        previous = tones.frequency
        age = nextAge

        // Lowest supported root first. Leave a little of each overtone
        // for the finer nodal lines of the plate.
        var used = 0
        for _ in 0..<Partials.count {
            var root = -1, lowest = Float.infinity
            for i in 0..<Partials.count where used & (1 << i) == 0 {
                let hz = tones.frequency[i]
                if hz >= minimum, hz < lowest {
                    root = i
                    lowest = hz
                }
            }
            guard root >= 0 else { break }
            used |= 1 << root
            var members = 0, orders = 0
            for j in 0..<Partials.count where used & (1 << j) == 0 {
                let ratio = tones.frequency[j] / lowest
                let order = ratio.rounded()
                guard order >= 2, order <= 6, abs(ratio - order) < 0.014 * order,
                      power[j] > 0.015 * power[root], power[root] > 0.08 * power[j] else { continue }
                members |= 1 << j
                orders |= 1 << Int(order)
            }
            guard orders.nonzeroBitCount >= 2 else { continue }
            used |= members
            for j in 0..<Partials.count where members & (1 << j) != 0 {
                power[root] += 0.9 * power[j]
                power[j] *= 0.1
            }
        }
        return power
    }
}

/// The music as the live backgrounds hear it: four layers of the spectrum,
/// the hits in them and the beat. Envelopes and onset strengths are 0…1.
struct MusicLayers: Equatable, Sendable {
    /// 40–157 Hz: the kick's body and the bassline.
    var bass: Float = 0
    /// 157–485 Hz: snare and tom bodies, warmth.
    var lowMid: Float = 0
    /// 485 Hz–4 kHz: vocals, leads, the snare's crack.
    var mid: Float = 0
    /// 4–16 kHz: hats, cymbals, air.
    var high: Float = 0
    /// Centred mids or a sustained, prominent pitched line in stereo.
    /// A solo, vocal or chord can produce it. No audio is reconstructed.
    var lead: Float = 0
    /// Signed pitch height of the prominent line and strength of the
    /// accompanying tones. Both go to zero without sustained pitches.
    var contour: Float = 0
    var harmony: Float = 0
    var theme = MusicalTheme()
    /// A brief high-frequency edge, independent of the long FFT.
    var edge: Float = 0
    /// Sustained side energy relative to total midrange power.
    var width: Float = 0
    /// Level-aware evidence of sound, including narrow and quiet passages
    /// which the mean over all 48 absolute bands can miss.
    var activity: Float = 0
    /// How hard a hit landed in the bass on this frame, otherwise 0.
    var kick: Float = 0
    /// A hit across the low-mids and mids (snares, claps, stabs), otherwise 0.
    var snare: Float = 0
    /// A hit in the highs (hats, shakers), otherwise 0.
    var hat: Float = 0
    /// Beats counted since the tempo locked; the fraction is the phase within the beat.
    var beats: Float = 0
    /// Beats per minute once locked, otherwise 0.
    var tempo: Float = 0
    /// How regular the hits are, 0 (no pulse) to 1 (a steady four-on-the-floor).
    var confidence: Float = 0

    static let bassBands = 0..<11
    static let lowMidBands = 11..<20
    static let midBands = 20..<37
    static let highBands = 37..<48
}

/// Brings sound at another rate to the 44.1 kHz the analysis is tuned to. Soloist's
/// sound arrives at the rate of the device it plays to, 48 kHz on a MacBook's
/// speakers and on AirPods. Read as 44.1 kHz, every pitch came out 8.1% low (a
/// 440 Hz tone as 404 Hz, so the plate drew the figure of another note) and every
/// band edge sat a semitone and a half too high.
///
/// A windowed-sinc filter, tabulated at 256 positions between two samples with a
/// straight line between neighbouring positions. Coming down from 48 kHz it is
/// flat to 17 kHz and shut by 25 kHz, so everything up to 16 kHz, where the
/// bands end, keeps its level and nothing folds down into them. Only the
/// analysis reads the result; it is the same filter as Tint for Windows uses
/// (windows/crates/audio/src/resample.rs).
///
/// Queue-confined like the analyzer. Everything is allocated in `init`.
final class AnalysisResampler {
    /// Filter positions tabulated between two input samples.
    private static let phases = 256
    let inputRate: Int
    /// 32 at rates up to 44.1 kHz; above, as many more as the rate is higher.
    private let taps: Int
    /// `phases + 1` rows of `taps` coefficients; row `p` places the output
    /// `p / phases` of a sample past the window's middle.
    private let table: [Float]
    /// The last `taps` samples of each channel, written twice over so they can
    /// always be read as one run.
    private var left: [Float]
    private var right: [Float]
    private var row: [Float]
    private var write = 0
    /// Where the next output falls after the newest input sample, in 44100ths
    /// of an input sample's share of the ratio.
    private var position = 0

    /// For input at `rate` Hz, between 8 kHz and 384 kHz.
    init?(from rate: Int) {
        guard (8_000...384_000).contains(rate) else { return nil }
        let to = Double(SpectrumAnalyzer.sampleRate), from = Double(rate)
        var taps = Int((32 * max(1, from / to)).rounded(.up))
        taps += taps % 2
        // Half the level at 0.475 of the lower rate: 20.9 kHz coming down from 48 kHz.
        let cutoff = 0.475 * min(from, to) / from
        let middle = Double(taps / 2 - 1), beta = 9.0
        var table = [Float](repeating: 0, count: (Self.phases + 1) * taps)
        var coefficients = [Double](repeating: 0, count: taps)
        for phase in 0...Self.phases {
            let fraction = Double(phase) / Double(Self.phases)
            var sum = 0.0
            for tap in 0..<taps {
                let x = Double(tap) - middle - fraction
                let edge = x / Double(taps / 2)
                // A Kaiser window with side lobes about 90 dB down.
                let window = abs(edge) < 1 ? Self.bessel(beta * (1 - edge * edge).squareRoot()) / Self.bessel(beta) : 0
                let angle = 2 * Double.pi * cutoff * x
                coefficients[tap] = 2 * cutoff * (abs(angle) < 1e-9 ? 1 : sin(angle) / angle) * window
                sum += coefficients[tap]
            }
            // Each row adds up to one, so a steady level comes through as it went
            // in wherever between two samples the output falls.
            for tap in 0..<taps { table[phase * taps + tap] = Float(coefficients[tap] / sum) }
        }
        inputRate = rate
        self.taps = taps
        self.table = table
        left = [Float](repeating: 0, count: taps * 2)
        right = [Float](repeating: 0, count: taps * 2)
        row = [Float](repeating: 0, count: taps)
    }

    /// Forgets the sound so far, as after a seek or a new song.
    func reset() {
        for i in left.indices { left[i] = 0; right[i] = 0 }
        write = 0
        position = 0
    }

    /// The first `count` samples of the input at 44.1 kHz, written from the
    /// start of the outputs. Returns how many came out; what would not fit is dropped.
    func process(left inputLeft: [Float], right inputRight: [Float], count: Int,
                 into outputLeft: inout [Float], _ outputRight: inout [Float]) -> Int {
        let to = Int(SpectrumAnalyzer.sampleRate), taps = taps, length = vDSP_Length(taps), from = inputRate
        let room = min(outputLeft.count, outputRight.count)
        let count = min(max(0, count), inputLeft.count, inputRight.count)
        var filled = 0, write = write, position = position
        // One set of pointers for the whole block: taken per output sample, the
        // bookkeeping cost four times the filter (88 µs a 30 Hz tick against 19).
        table.withUnsafeBufferPointer { table in
        left.withUnsafeMutableBufferPointer { left in
        right.withUnsafeMutableBufferPointer { right in
        row.withUnsafeMutableBufferPointer { row in
        outputLeft.withUnsafeMutableBufferPointer { outputLeft in
        outputRight.withUnsafeMutableBufferPointer { outputRight in
            for i in 0..<count {
                left[write] = inputLeft[i]; left[write + taps] = inputLeft[i]
                right[write] = inputRight[i]; right[write + taps] = inputRight[i]
                write = (write + 1) % taps
                while position < to, filled < room {
                    let place = Float(position) / Float(to) * Float(Self.phases)
                    let phase = min(Int(place), Self.phases - 1)
                    var blend = place - Float(phase)
                    vDSP_vintb(table.baseAddress! + phase * taps, 1, table.baseAddress! + (phase + 1) * taps, 1,
                               &blend, row.baseAddress!, 1, length)
                    // The last `taps` samples, oldest first, in one run.
                    vDSP_dotpr(left.baseAddress! + write, 1, row.baseAddress!, 1, outputLeft.baseAddress! + filled, length)
                    vDSP_dotpr(right.baseAddress! + write, 1, row.baseAddress!, 1, outputRight.baseAddress! + filled, length)
                    filled += 1
                    position += from
                }
                position -= min(position, to)
            }
        }}}}}}
        self.write = write
        self.position = position
        return filled
    }

    /// The modified Bessel function of the first kind and order zero, by its series.
    private static func bessel(_ x: Double) -> Double {
        let quarter = x * x / 4
        var sum = 1.0, term = 1.0
        for k in 1..<64 {
            term *= quarter / Double(k * k)
            sum += term
            if term < sum * 1e-17 { break }
        }
        return sum
    }
}

/// Queue-confined, reusable vDSP buffers. Stereo power avoids phase cancellation;
/// this never runs on Core Audio's render thread and never stores audio to disk.
final class SpectrumAnalyzer {
    static let size = 2048
    static let sampleRate: Float = 44_100
    static let bandCount = SpectrumBands().count
    private let setup: FFTSetup
    private let log2Size = vDSP_Length(11)
    private var window = [Float](repeating: 0, count: size)
    private var left = [Float](repeating: 0, count: size)
    private var right = [Float](repeating: 0, count: size)
    private var weighted = [Float](repeating: 0, count: size)
    private var real = [Float](repeating: 0, count: size / 2)
    private var imaginary = [Float](repeating: 0, count: size / 2)
    private var differencePower = [Float](repeating: 0, count: size / 2)
    private var centrePower = [Float](repeating: 0, count: size / 2)
    /// Transform the half sum and half difference once for both stereo cues and the spectrum.
    private var centre = [Float](repeating: 0, count: size)
    private var sides = [Float](repeating: 0, count: size)
    private var smoothed = SpectrumBands()
    private var average = [Float](repeating: 0, count: bandCount)
    private var spread = [Float](repeating: 0, count: bandCount)
    private var levels = SpectrumBands()
    private static let tailFrames = 90
    private var emptyFrames = SpectrumAnalyzer.tailFrames
    private var hasSamples = false
    private var adapted = 0
    private var level: Float = 0
    /// Track the loud end of the last phrase. A release of 2.5 dB/s keeps
    /// the gain steady between hits but recovers after a change of dynamics.
    private static let peakRelease: Float = 0.99045
    private var recentPeak: Float = 0
    private var lastTreble: Float = 0
    /// Each band's unsmoothed level this frame, for onsets.
    private var raw = [Float](repeating: 0, count: bandCount)
    /// The mids' power band by band, 1 being full scale: all of it, and the
    /// part the two channels share.
    private var midPower = [Float](repeating: 0, count: MusicLayers.midBands.count)
    private var sharedPower = [Float](repeating: 0, count: MusicLayers.midBands.count)
    /// Each band's level between its peaks, in the mids and highs (see `process`).
    private var rawFloor = [Float](repeating: 0, count: bandCount - MusicLayers.midBands.lowerBound)
    private var scratch = [Float](repeating: 0, count: size / 2)
    private var layerAnalyzer = LayerAnalyzer()
    private let ranges: [Range<Int>]

    init?() {
        guard let setup = vDSP_create_fftsetup(vDSP_Length(11), FFTRadix(kFFTRadix2)) else { return nil }
        self.setup = setup
        vDSP_hann_window(&window, vDSP_Length(Self.size), Int32(vDSP_HANN_NORM))
        ranges = (0..<Self.bandCount).map { i in
            let lo = 40 * powf(400, Float(i) / Float(Self.bandCount))
            let hi = 40 * powf(400, Float(i + 1) / Float(Self.bandCount))
            let start = max(1, Int(lo * Float(Self.size) / Self.sampleRate))
            let end = min(Self.size / 2, max(start + 1, Int(hi * Float(Self.size) / Self.sampleRate)))
            return start..<end
        }
    }

    deinit { vDSP_destroy_fftsetup(setup) }

    func reset(keepingThemes: Bool = false) {
        clearWindow()
        emptyFrames = Self.tailFrames
        smoothed = SpectrumBands()
        average = Array(repeating: 0, count: Self.bandCount)
        spread = Array(repeating: 0, count: Self.bandCount)
        levels = SpectrumBands()
        adapted = 0
        level = 0
        recentPeak = 0
        if keepingThemes { layerAnalyzer.interrupt() } else { layerAnalyzer = LayerAnalyzer() }
    }

    private func clearWindow() {
        lastTreble = 0
        guard hasSamples else { return }
        hasSamples = false
        vDSP_vclr(&left, 1, vDSP_Length(Self.size))
        vDSP_vclr(&right, 1, vDSP_Length(Self.size))
    }

    /// Missing input breaks the continuity of the FFT window. Fade the
    /// displayed envelopes, but never feed the old spectrum back as new sound.
    private func decay() -> SpectrumFrame {
        // Once the tails and the tempo lock have expired, further decay only
        // multiplies subnormal floats. Keep the queue cheap through long gaps.
        guard emptyFrames < Self.tailFrames else { return .quiet }
        emptyFrames += 1
        recentPeak = emptyFrames == Self.tailFrames ? 0 : recentPeak * Self.peakRelease
        for i in smoothed.indices { smoothed[i] *= 0.78; raw[i] = 0 }
        level *= 0.78
        adapt()
        for i in midPower.indices { midPower[i] = 0; sharedPower[i] = 0 }
        for i in rawFloor.indices { rawFloor[i] = 0 }
        return SpectrumFrame(bands: smoothed, levels: levels, rms: level,
                             layers: layerAnalyzer.update(raw, mids: midPower, shared: sharedPower, floor: rawFloor, rms: 0))
    }

    /// Append the newest block to a rolling 46 ms window; input buffers are reusable.
    func process(left inputLeft: [Float], right inputRight: [Float], count: Int) -> SpectrumFrame {
        let count = min(min(max(0, count), Self.size), min(inputLeft.count, inputRight.count))
        guard count > 0 else {
            clearWindow()
            return decay()
        }
        hasSamples = true
        append(inputLeft, count: count, to: &left)
        append(inputRight, count: count, to: &right)
        var leftMean: Float = 0, rightMean: Float = 0
        vDSP_measqv(left, 1, &leftMean, vDSP_Length(Self.size))
        vDSP_measqv(right, 1, &rightMean, vDSP_Length(Self.size))
        let rms = sqrtf((leftMean + rightMean) * 0.5)
        guard rms.isFinite, rms > 0 else {
            clearWindow()
            return decay()
        }
        recentPeak = max(rms, recentPeak * Self.peakRelease)
        let peakDB = 20 * log10f(max(0.00001, recentPeak))
        // Lift quiet recordings before the layer detector's −65 dB cutoff.
        // Taper back to zero near silence. Absolute bands, plate amplitudes
        // and visualizer levels keep their original scale.
        let gate = min(1, max(0, (peakDB + 64) / 14))
        let gain = min(30, max(0, (-19 - peakDB) * 1.45)) * gate
        let powerGain = powf(10, gain / 10)
        emptyFrames = 0
        level += (rms - level) * (rms > level ? 0.8 : 0.18)
        // The channels' half sum and half difference are transformed in place of
        // the channels: the two powers add up to the same total (L² + R² is
        // 2(M² + S²)), for the same two transforms, and their difference is the
        // power the channels share. A part mixed dead centre has all its power
        // there; one panned hard to a side, or spread wide, has none.
        var half: Float = 0.5
        vDSP_vasm(left, 1, right, 1, &half, &centre, 1, vDSP_Length(Self.size))
        vDSP_vsbsm(left, 1, right, 1, &half, &sides, 1, vDSP_Length(Self.size))
        transform(centre, into: &centrePower)
        transform(sides, into: &differencePower)
        let scale = powf(2 / Float(Self.size), 2)
        let firstMid = MusicLayers.midBands.lowerBound
        let sidePenalty: Float = 25
        var sidePower: Float = 0, total: Float = 0
        for (i, range) in ranges.enumerated() {
            var maximum: Float = 0
            for bin in range { maximum = max(maximum, centrePower[bin] + differencePower[bin]) }
            let db = 10 * log10f(max(maximum * scale, 1e-12))
            let target = min(1, max(0, (db + 65) / 65))
            raw[i] = min(1, max(0, (db + 65 + gain) / 65))
            smoothed[i] += (target - smoothed[i]) * (target > smoothed[i] ? 0.82 : 0.18)
            guard MusicLayers.midBands.contains(i) else { continue }
            // Soft centre mask for each bin. A side component 14 dB below
            // the centre halves its weight. A solo can still get through
            // when a different note in the very same band is spread wide.
            var energy: Float = 0, shared: Float = 0
            for bin in range {
                let m = centrePower[bin], s = differencePower[bin]
                energy += m + s
                sidePower += s
                shared += m * (m / (m + sidePenalty * s + 1e-16))
            }
            total += energy
            midPower[i - firstMid] = energy * scale * powerGain
            sharedPower[i - firstMid] = shared * scale * powerGain
        }
        // Each band's level between its peaks, from the mids up: the bin three
        // tenths of the way up the band's bins in order of power. A band's
        // level is its loudest bin, so a held note's partial decides it and a
        // drum's noise arriving in the twenty bins around that partial changes
        // nothing. Between the peaks it changes everything: this level jumps
        // with a hit and sits still through a note.
        var noiseFloor: Float = 0
        for i in firstMid..<Self.bandCount {
            let range = ranges[i]
            let count = range.count
            for k in 0..<count {
                let bin = range.lowerBound + k
                scratch[k] = centrePower[bin] + differencePower[bin]
            }
            let floor = Self.floorPower(&scratch, count: count) * scale
            if MusicLayers.midBands.contains(i) {
                var leadFloor = floor
                if count == 3 {
                    let middle = range.lowerBound + 1
                    let peakShare = centrePower[middle] / max(total + sidePenalty * sidePower, 1e-14)
                    leadFloor *= min(1, max(0, (0.55 - peakShare) / 0.15))
                }
                noiseFloor += Float(count) * leadFloor
            }
            let db = 10 * log10f(max(floor, 1e-12)) + gain
            rawFloor[i - firstMid] = min(1, max(0, (db + 65) / 65))
        }
        adapt()
        // A centred drum roll can last as long as a note. Where the power
        // between peaks accounts for much of the mids, attenuate the lead
        // evidence before taking its temporal median. Use all the mids here.
        // Subtracting noise per narrow band also erased a voice over chords.
        let midEnergy = total * scale
        let clarity = min(1, max(0, (0.38 - noiseFloor / max(midEnergy, 1e-14)) * 6))
        for i in sharedPower.indices { sharedPower[i] *= clarity }
        let width = min(1, 2 * sidePower / max(1e-12, total)) * min(1, midEnergy * powerGain * 2500)
        let partials = tones(scale: scale)
        var centreShare = SIMD8<Float>.zero
        for index in 0..<Partials.count where partials.frequency[index] > 0 {
            let bin = Int((partials.frequency[index] * Float(Self.size) / Self.sampleRate).rounded())
            let power = centrePower[bin]
            centreShare[index] = power / max(1e-14, power + sidePenalty * differencePower[bin])
        }
        let edge = shortAttack(count: count, gain: powerGain)
        let layers = layerAnalyzer.update(raw, mids: midPower, shared: sharedPower, floor: rawFloor,
                                          rms: rms * sqrtf(powerGain), stereo: width, tones: partials,
                                          common: 1 - sidePower / max(1e-12, total), edge: edge, centre: centreShare, gain: gain)
        return SpectrumFrame(bands: smoothed, levels: levels, rms: level, layers: layers, partials: partials)
    }

    /// A hat can start and decay inside the 46 ms bass window. Measure
    /// rises in the second difference (a high-pass) in ~11 ms slices of
    /// the new audio. Both stereo channels count, even in opposite phase.
    /// Reuse the FFT work buffers once pitch extraction has finished.
    private func shortAttack(count: Int, gain: Float) -> Float {
        guard count >= 32 else { return 0 }
        func treble(_ samples: [Float], start: Int, length: Int) -> Float {
            samples.withUnsafeBufferPointer { input in
                let x = input.baseAddress! + start
                vDSP_vsub(x, 1, x + 1, 1, &weighted, 1, vDSP_Length(length - 1))
                weighted.withUnsafeBufferPointer { delta in
                    let d = delta.baseAddress!
                    vDSP_vsub(d, 1, d + 1, 1, &scratch, 1, vDSP_Length(length - 2))
                }
                var mean: Float = 0
                vDSP_measqv(scratch, 1, &mean, vDSP_Length(length - 2))
                return mean
            }
        }
        let slices = max(1, (count + 245) / 490)
        var attack: Float = 0
        for i in 0..<slices {
            let offset = i * count / slices
            let start = Self.size - count + offset, length = (i + 1) * count / slices - offset
            let energy = (treble(left, start: start, length: length) + treble(right, start: start, length: length)) * 0.5
            let ratio = energy / max(1e-12, lastTreble + 1e-5 / gain)
            attack = max(attack, min(1, (ratio - 1.8) / 6))
            lastTreble = energy
        }
        return attack
    }

    /// Select only the 30th percentile. A full sort cost about 10 µs more
    /// per analysis frame on M3 with 14 families of Apple Loops. Bands have
    /// at most 88 bins, and equal values must make progress even in silence.
    static func floorPower(_ powers: inout [Float], count: Int) -> Float {
        let rank = (count - 1) * 3 / 10
        return powers.withUnsafeMutableBufferPointer { bins in
            var lo = 0, hi = count - 1
            while lo < hi {
                let pivot = bins[(lo + hi) / 2]
                var left = lo, right = hi
                while left <= right {
                    while bins[left] < pivot { left += 1 }
                    while bins[right] > pivot { right -= 1 }
                    if left <= right {
                        bins.swapAt(left, right)
                        left += 1
                        right -= 1
                    }
                }
                if rank <= right { hi = right }
                else if rank >= left { lo = left }
                else { break }
            }
            return bins[rank]
        }
    }

    /// The loudest peaks of the spectrum just transformed. A peak's bin is
    /// 21.5 Hz wide; a parabola through it and its two neighbours, in decibels,
    /// places a steady tone within a hertz or two (a 440 Hz sine reads 440.2).
    private func tones(scale: Float) -> Partials {
        let binWidth = Self.sampleRate / Float(Self.size)
        let first = max(2, Int(Partials.range.lowerBound / binWidth))
        let last = min(Self.size / 2 - 2, Int(Partials.range.upperBound / binWidth))
        var found = Partials()
        var total: Float = 0, taken: Float = 0
        var below = centrePower[first - 1] + differencePower[first - 1], here = centrePower[first] + differencePower[first]
        for bin in first...last {
            let above = centrePower[bin + 1] + differencePower[bin + 1]
            defer { below = here; here = above }
            let tilt = Float(bin) * binWidth / 1000
            total += here * tilt
            guard here > below, here >= above, here * scale > 1e-9 else { continue }
            // A Hann window spreads a tone over three bins; their sum is its power.
            let weight = (below + here + above) * tilt
            var slot = Partials.count - 1
            guard weight > found.amplitude[slot] else { continue }
            while slot > 0, weight > found.amplitude[slot - 1] {
                found.amplitude[slot] = found.amplitude[slot - 1]
                found.frequency[slot] = found.frequency[slot - 1]
                slot -= 1
            }
            let a = log10f(max(below, 1e-20)), b = log10f(here), c = log10f(max(above, 1e-20))
            let curve = a - 2 * b + c
            let offset = curve < 0 ? min(0.5, max(-0.5, 0.5 * (a - c) / curve)) : 0
            found.amplitude[slot] = weight
            found.frequency[slot] = (Float(bin) + offset) * binWidth
        }
        // Powers until here, for the sorting; amplitudes from here on.
        for i in 0..<Partials.count {
            taken += found.amplitude[i]
            found.amplitude[i] = sqrtf(found.amplitude[i] * scale)
        }
        found.rest = sqrtf(max(0, total - taken) * scale)
        return found
    }

    /// Shows each band against its own last couple of seconds: hits stand out
    /// wherever they land in the spectrum, and a band that's simply always loud
    /// settles mid-way. A share of absolute energy keeps quiet bands low, and
    /// silence stays flat.
    private func adapt() {
        adapted += 1
        let rate = max(0.02, 1 / Float(adapted)) // learn quickly after a reset
        for i in 0..<Self.bandCount {
            let value = smoothed[i]
            average[i] += (value - average[i]) * rate
            spread[i] += (abs(value - average[i]) - spread[i]) * rate
            let relative = 0.5 + (value - average[i]) / max(spread[i], 0.03) * 0.22
            let presence = min(1, max(0, (value - 0.12) / 0.3))
            levels[i] = min(1, max(0, 0.75 * relative + 0.25 * value)) * presence
        }
    }

    /// A band center in Hz, useful for deterministic frequency-response tests.
    static func frequency(forBand index: Int) -> Float {
        40 * powf(400, (Float(index) + 0.5) / Float(bandCount))
    }

    private func append(_ input: [Float], count: Int, to buffer: inout [Float]) {
        buffer.withUnsafeMutableBufferPointer { dest in
            if count < Self.size {
                memmove(dest.baseAddress!, dest.baseAddress!.advanced(by: count), (Self.size - count) * MemoryLayout<Float>.size)
            }
            input.withUnsafeBufferPointer { source in
                _ = memcpy(dest.baseAddress!.advanced(by: Self.size - count), source.baseAddress!, count * MemoryLayout<Float>.size)
            }
        }
    }

    private func transform(_ samples: [Float], into power: inout [Float]) {
        vDSP_vmul(samples, 1, window, 1, &weighted, 1, vDSP_Length(Self.size))
        real.withUnsafeMutableBufferPointer { re in
            imaginary.withUnsafeMutableBufferPointer { im in
                var split = DSPSplitComplex(realp: re.baseAddress!, imagp: im.baseAddress!)
                weighted.withUnsafeBytes { bytes in
                    vDSP_ctoz(bytes.bindMemory(to: DSPComplex.self).baseAddress!, 2, &split, 1, vDSP_Length(Self.size / 2))
                }
                vDSP_fft_zrip(setup, &split, 1, log2Size, FFTDirection(FFT_FORWARD))
                // Packed real FFT puts Nyquist in imag[0]; it isn't a complex DC bin.
                split.imagp[0] = 0
                vDSP_zvmags(&split, 1, &power, 1, vDSP_Length(Self.size / 2))
            }
        }
    }
}

/// Panning can hide a solo from the centre mask. Give a single held line
/// a second way through without letting a whole stereo pad fill the haze.
private struct MelodicLine {
    private var history = PitchHistory()
    private var pitch: Float = 0
    private(set) var prominence: Float = 0
    private(set) var contour: Float = 0
    private(set) var harmony: Float = 0

    mutating func update(_ tones: Partials, common: Float, centre: SIMD8<Float>) -> SIMD8<Float> {
        let powers = history.powers(tones, minimum: 220, ringing: true)
        var best: Float = 0, strongest: Float = 0, note: Float = 0, sum: Float = 0
        var harmonic = false
        for i in 0..<Partials.count {
            let hz = tones.frequency[i]
            guard (220...3000).contains(hz) else { continue }
            // Lower partials of a bass line mustn't automatically win.
            let weight = powers[i] * min(1, (hz - 200) / 200)
            sum += weight
            let matches = pitch > 0 && abs(hz / pitch - 1) < PitchHistory.glide
            let score = weight * (matches ? 1.35 : 1) * (1 + 0.5 * centre[i])
            if score > best {
                best = score
                strongest = weight
                note = hz
                harmonic = powers[i] > 1.25 * tones.amplitude[i] * tones.amplitude[i]
            }
        }
        pitch = note
        let all = (tones.amplitude * tones.amplitude).sum() + tones.rest * tones.rest
        let held = min(1, sum / max(1e-10, all) * 2)
        let dominance = strongest / max(1e-10, sum)
        let solo = min(1, max(0, (dominance - 0.4) / 0.4)) * held
        // Keep the centre detector in charge of mono material. A hard
        // pan has equal mid and side power, a phase inversion has no mid.
        let pan = min(1, max(0, min(common, 1 - common) * 3.2))
        // A lower solo can still carry much of its energy above the
        // low mids. Count it when two overtones support the same root.
        let register = harmonic ? 1 : min(1, max(0, (note - 350) / 350))
        let exposed = register * solo * pan
        prominence += (exposed - prominence) * (exposed > prominence ? 0.45 : 0.22)
        let height = note > 0 ? min(1, max(-1, log2f(note / 660) * 0.65)) : 0
        contour += (height * solo - contour) * 0.24
        harmony += (held * min(1, (1 - dominance) * 2) - harmony) * 0.18
        return powers
    }
}

/// Follows each layer's loudness, finds the hits in it and tracks the tempo
/// from them. Runs once per analysis frame on the analysis queue, so every
/// frame is seen exactly once, however the renderer happens to be timed.
struct LayerAnalyzer {
    private static let ranges = [MusicLayers.bassBands, MusicLayers.lowMidBands, MusicLayers.midBands, MusicLayers.highBands]
    /// Each envelope's attack and release per frame: the bass and highs jump and
    /// let go quickly so kicks and hats stay distinct; the mids swell over a
    /// few frames, so they follow voices and leads rather than a kick's click.
    private static let attack = SIMD4<Float>(1, 0.6, 0.35, 1)
    private static let release = SIMD4<Float>(0.24, 0.28, 0.16, 0.34)
    private var previous = [Float](repeating: 0, count: SpectrumAnalyzer.bandCount)
    /// The bass bands two frames back.
    private var older = [Float](repeating: 0, count: MusicLayers.bassBands.count)
    private var envelope = SIMD4<Float>.zero
    private var average = SIMD4<Float>.zero
    private var spread = SIMD4<Float>.zero
    // Seed the followers with a short rest so the first note has an attack
    // even when the tap opened in silence and the FFT was idle.
    private var frames: Float = 10
    private var loudness = SIMD2<Float>.zero
    /// The mids' power over the last frames, all of it and the shared part,
    /// band by band with the newest frame at `leadWrite - 1`.
    private var midHistory = [Float](repeating: 0, count: MusicLayers.midBands.count * LayerAnalyzer.held)
    private var sharedHistory = [Float](repeating: 0, count: MusicLayers.midBands.count * LayerAnalyzer.held)
    private var leadWrite = 0
    private var leadPeak: Float = -65
    private var width: Float = 0
    private var leadEnvelope: Float = 0
    private var line = MelodicLine()
    private var memory: SongMemory
    private var previousEdge: Float = 0
    /// Frames a sound has to last, more than half of these, to count as held:
    /// seven frames are 233 ms, so a snare's crack and its ring (three frames,
    /// four at most) fall out and a sung note is in after 133 ms.
    private static let held = 7
    private var previousFloor = [Float](repeating: 0, count: SpectrumAnalyzer.bandCount - MusicLayers.midBands.lowerBound)
    private var kick = OnsetFollower(refractory: 4)
    private var snare = OnsetFollower(refractory: 3)
    private var hat = OnsetFollower(refractory: 2)
    private var tempo = TempoTracker()

    init(memory: SongMemory = SongMemory()) {
        self.memory = memory
    }

    mutating func interrupt() {
        memory.interrupt()
        self = LayerAnalyzer(memory: memory)
    }

    /// `raw` is each band's unsmoothed level, 0…1 across 65 dB; `mids` and
    /// `shared` the mid bands' power and the part of it both channels have;
    /// `floor` the level between the peaks from the mids up; `rms` the window's.
    mutating func update(_ raw: [Float], mids: [Float], shared: [Float], floor: [Float], rms: Float,
                         stereo: Float = 0, tones: Partials = Partials(), common: Float = 0, edge: Float = 0,
                         centre: SIMD8<Float> = .zero, gain: Float = 0) -> MusicLayers {
        width += (stereo - width) * (stereo > width ? 0.17 : 0.095)
        frames += 1
        // A kick is the loudest thing in most mixes, so a jump in overall
        // loudness confirms one even over a bassline that's already loud.
        let level = min(1, max(0, (20 * log10f(max(rms, 1e-6)) + 65) / 65))
        let jump = max(0, level - loudness.max())
        loudness = SIMD2(level, loudness.x)
        var value = SIMD4<Float>.zero, flux = SIMD4<Float>.zero, loudest = SIMD4<Float>.zero
        var bandSum: Float = 0
        let count = min(raw.count, previous.count)
        for (j, range) in Self.ranges.enumerated() {
            var sum: Float = 0, rise: Float = 0
            for i in range where i < count {
                sum += raw[i]
                loudest[j] = max(loudest[j], raw[i])
                // Rises against the neighbours' last level too, so a vocal's
                // vibrato sliding between bands doesn't read as a hit.
                var before = max(previous[i], previous[max(0, i - 1)], previous[min(count - 1, i + 1)])
                // The bass must also beat its level two frames back: a kick tail
                // beating against the bassline dips and recovers, a kick doesn't.
                if j == 0 { before = max(before, older[i]) }
                rise += max(0, raw[i] - before)
            }
            // Half the loudest band: a voice or a lead fills only a few bands of
            // its layer, and shouldn't read as quiet for it.
            bandSum += sum
            value[j] = 0.5 * sum / Float(range.count) + 0.5 * loudest[j]
            flux[j] = rise / Float(range.count)
        }
        for i in MusicLayers.bassBands where i < count { older[i] = previous[i] }
        for i in 0..<count { previous[i] = raw[i] }
        // A hit under a chord changes the floor more reliably than the
        // loudest bin. Weight that rise three times as much, while keeping
        // some peak evidence for quieter recordings.
        let firstMid = MusicLayers.midBands.lowerBound
        if floor.count == previousFloor.count {
            var percussive = SIMD4<Float>.zero
            for i in floor.indices {
                percussive[i + firstMid < MusicLayers.highBands.lowerBound ? 2 : 3] += max(0, floor[i] - previousFloor[i])
                previousFloor[i] = floor[i]
            }
            flux[2] = 0.5 * flux[2] + 1.5 * percussive[2] / Float(MusicLayers.midBands.count)
            flux[3] = 0.5 * flux[3] + 1.5 * percussive[3] / Float(MusicLayers.highBands.count)
        }
        // Like `levels`: each layer against its own last few seconds, so a mix's
        // tilt doesn't decide which layer leads, gated by its absolute level.
        let learn = max(1 / Float(90), 1 / frames)
        average += (value - average) * learn
        spread += (abs(value - average) - spread) * learn
        let relative = 0.5 + (value - average) / simd_max(spread, SIMD4(repeating: 0.03)) * 0.25
        let presence = simd_clamp((value - 0.12) / 0.25, .zero, .one)
        let target = simd_clamp(0.7 * relative + 0.3 * value, .zero, .one) * presence
        envelope.replace(with: envelope + (target - envelope) * Self.release, where: target .<= envelope)
        envelope.replace(with: envelope + (target - envelope) * Self.attack, where: target .> envelope)

        // A hit counts in a layer only if that layer is really sounding, not just
        // catching what leaks from a louder one: its loudest band within about
        // 13 dB of the frame's loudest for the bass, 29 dB for the mids and 33 dB
        // for the highs (more with a sharp edge). A hit at the edge of the
        // window smears across the whole spectrum, so a kick also has to stand
        // well clear of the highs (a snare's smear doesn't), and a snare has to
        // crack in the highs too (a kick's click doesn't). The loudness jump only
        // confirms a rise in the bass, since a snare jumps too.
        let top = loudest.max()
        // Narrow bass notes need corroboration above the bass. Conversely,
        // a hiss with little energy below the hats lacks a snare's body.
        let impact = loudest[0] - value[0] < 0.075 || flux[3] > 0.08 || flux[2] > 0.15
        let kickPresent = loudest[0] > max(0.12, top - 0.2) && loudest[0] > loudest[3] + 0.15 && flux[0] > 0.03
        let body = loudest[2] > loudest[3] - 0.12 || (flux[1] > 0.02 && loudest[1] > loudest[3] - 0.12)
        let k = kick.update(flux: flux[0] + min(jump, flux[0]), present: kickPresent && impact)
        let s = snare.update(flux: flux[2], present: body && loudest[2] > max(0.1, top - 0.45) && flux[3] > 0.04)
        // The Hann window may not show a late edge until the next tick.
        // Relax presence only; lowering the flux threshold doubled extras.
        let allowance = body ? 0.14 * max(edge, 0.5 * previousEdge) : 0.3 * max(edge, previousEdge)
        let h = hat.update(flux: flux[3], present: loudest[3] > max(0.1, top - 0.5 - allowance))
        previousEdge = edge
        // Kicks carry the pulse; snares and hats sharpen it.
        tempo.update(k.novelty + 0.5 * s.novelty + 0.25 * h.novelty)
        let powers = line.update(tones, common: common, centre: centre)
        memory.listen(tones, powers: powers, centre: centre, level: level,
                      energy: level - gain / 65 + 0.4 * bandSum / Float(previous.count))
        let led = envelope[2] * max(centred(shared, of: mids), 0.24 + 0.42 * line.prominence)
        // Temper a coincident snare when the only evidence above a kick is a weak click.
        let crack = k.onset > 0 ? min(1, 3 * max(flux[2], flux[3])) : 1
        let activity = max(0.8 * bandSum / Float(previous.count), 0.40 * max(0, level - 0.24))
        return MusicLayers(bass: envelope[0], lowMid: envelope[1], mid: envelope[2], high: envelope[3],
                           lead: led, contour: line.contour * envelope[2], harmony: line.harmony * envelope[2],
                           theme: memory.theme, edge: edge, width: width, activity: activity,
                           kick: k.onset, snare: s.onset * crack, hat: h.onset,
                           beats: tempo.beats, tempo: tempo.tempo, confidence: tempo.confidence)
    }
}

extension LayerAnalyzer {
    /// How much of what holds in the mids is in the centre, 0…1. Each band's
    /// median over the last `held` frames keeps what holds and drops what only
    /// flashes by; of that, the shared power against all of it. A voice alone
    /// is all shared, and with a band spread around it it's still within a few
    /// dB of the whole; what a chord spread wide leaves in the centre is 10 dB
    /// or more down, and counts for nothing.
    ///
    /// This favours a lead mixed to the centre. Wide leads can fall into the
    /// backing, while a sustained mono instrument can still pass as the lead.
    private mutating func centred(_ shared: [Float], of mids: [Float]) -> Float {
        let bands = MusicLayers.midBands.count
        guard shared.count == bands, mids.count == bands else { return 0 }
        for i in 0..<bands {
            midHistory[leadWrite * bands + i] = mids[i]
            sharedHistory[leadWrite * bands + i] = shared[i]
        }
        leadWrite = (leadWrite + 1) % Self.held
        var all: Float = 0, centre: Float = 0
        for i in 0..<bands {
            all += Self.median(of: midHistory, band: i, bands: bands)
            centre += Self.median(of: sharedHistory, band: i, bands: bands)
        }
        // It also has to be about as loud as the mids have lately been at
        // their loudest: what drums and a bass leave held in the centre of the
        // mids (a ring, an overtone) is all shared too, but 20 dB under a
        // singer. The mark it's held to falls 1 dB a second, so a quiet verse
        // after a loud chorus finds its own level.
        let centreLevel = 10 * log10f(max(centre, 1e-12)), allLevel = 10 * log10f(max(all, 1e-12))
        leadPeak = max(leadPeak - 1.0 / 30, allLevel, -65)
        let presence = min(1, max(0, (centreLevel - leadPeak + 22) / 12)) * (centreLevel > -57 ? 1 : 0)
        // From 10 dB under the whole (nothing) to 3 dB under (all of it).
        let near = min(1, max(0, (centreLevel - allLevel + 10) / 7))
        let target = near * near * (3 - 2 * near) * presence
        leadEnvelope += (target - leadEnvelope) * (target > leadEnvelope ? 0.55 : 0.22)
        return leadEnvelope
    }

    /// One band's median over the `held` frames kept in `history`.
    private static func median(of history: [Float], band i: Int, bands: Int) -> Float {
        // Seven values: an insertion sort in registers is all a median takes.
        var v = (history[i], history[bands + i], history[2 * bands + i], history[3 * bands + i],
                 history[4 * bands + i], history[5 * bands + i], history[6 * bands + i])
        withUnsafeMutableBytes(of: &v) { bytes in
            let values = bytes.bindMemory(to: Float.self)
            for a in 1..<held {
                let x = values[a]
                var b = a - 1
                while b >= 0, values[b] > x { values[b + 1] = values[b]; b -= 1 }
                values[b + 1] = x
            }
        }
        return v.3
    }
}

/// Finds hits in one layer's spectral flux, measured against that layer's own
/// recent floor and peaks: quiet songs still register hits, dense hats don't
/// raise the bar so far that they vanish, and loud masters don't fire on
/// everything.
struct OnsetFollower {
    /// Frames before another hit can land.
    let refractory: Int
    private var floor: Float = 0
    private var peak: Float = 0.05
    private var last: Float = 0
    private var since = 99

    /// Written out because Swift before 6.4 makes the synthesized initializer private
    /// when any stored property is.
    init(refractory: Int) {
        self.refractory = refractory
    }

    /// The hit's strength (0 when none) and how far the flux stands above the
    /// floor, which feeds the tempo whether or not it counts as a hit.
    mutating func update(flux: Float, present: Bool) -> (onset: Float, novelty: Float) {
        since += 1
        floor += (flux - floor) * (flux < floor ? 0.3 : 0.03)
        // The peak can at most double per hit, so a song starting out of silence
        // doesn't set a bar the next few seconds of hits can't reach.
        peak = max(peak * 0.975, min(flux, peak * 2 + 0.05))
        let range = max(peak - floor, 0.02)
        let novelty = min(1.5, max(0, flux - floor) / range)
        // A hit is sudden: a level that swells over several frames (a bass
        // pumping back after a sidechained kick, two tones beating) isn't one.
        let sudden = flux > last * 1.4
        last = flux
        guard present, sudden, flux > floor + 0.3 * range + 0.015, since >= refractory else { return (0, novelty) }
        since = 0
        return (min(1, max(0.25, (flux - floor) / range)), novelty)
    }
}

/// Estimates the tempo from the autocorrelation of the last 8.5 s of hits and
/// keeps a beat clock in phase with them. One estimate every eight frames.
struct TempoTracker {
    private static let history = 256
    private static let maximumLag = 106
    private static let frameRate: Float = 30
    private var novelty = [Float](repeating: 0, count: history)
    private var ordered = [Float](repeating: 0, count: history)
    private var correlation = [Float](repeating: 0, count: maximumLag + 2)
    private var write = 0
    private var filled = 0
    private var countdown = 8
    private var quietFrames = 0
    private var challenger: Float = 0
    private var votes = 0
    private(set) var tempo: Float = 0
    private(set) var confidence: Float = 0
    private(set) var beats: Float = 0

    mutating func update(_ value: Float) {
        // A breakdown can outlast the lock. Stop extrapolating the previous
        // groove and let the next phrase earn its own tempo and downbeat.
        quietFrames = value < 0.01 ? quietFrames + 1 : 0
        if quietFrames >= 75 {
            tempo = 0
            confidence = 0
            beats = 0
            challenger = 0
            votes = 0
            filled = 0
            countdown = 8
            return
        }
        novelty[write] = value
        write = (write + 1) % Self.history
        filled = min(Self.history, filled + 1)
        if tempo > 0 { beats += tempo / 60 / Self.frameRate }
        countdown -= 1
        if countdown <= 0, filled >= 120 {
            countdown = 8
            estimate()
        }
    }

    private mutating func estimate() {
        let n = filled
        var mean: Float = 0
        for i in 0..<n {
            ordered[i] = novelty[(write - n + i + Self.history) % Self.history]
            mean += ordered[i]
        }
        mean /= Float(n)
        // Hits in the last two seconds, against the whole window: when the drums
        // stop, the pulse fades with them instead of living on in the history.
        var recent: Float = 0
        for i in (n - 60)..<n { recent += ordered[i] }
        let activity = min(1, recent / 60 / max(0.35 * mean, 0.001))
        var energy: Float = 0
        for i in 0..<n {
            ordered[i] -= mean
            energy += ordered[i] * ordered[i]
        }
        // No pulse to follow (a pad, a breakdown, silence): let confidence fade.
        guard energy > 0.002 * Float(n) else { confidence *= 0.7; return }
        for lag in 0...Self.maximumLag {
            var sum: Float = 0
            for i in lag..<n { sum += ordered[i] * ordered[i - lag] }
            correlation[lag] = sum / Float(n - lag) / (energy / Float(n))
        }
        // A comb over each candidate's first four multiples, leaning toward ~120 BPM
        // so a steady kick doesn't read as half or double time.
        var best: Float = 0, bestScore = -Float.infinity
        var bpm: Float = 70
        while bpm <= 175 {
            let lag = 60 * Self.frameRate / bpm
            let octave = log2f(bpm / 120)
            let score = correlation(at: lag) + 0.6 * correlation(at: 2 * lag) + 0.4 * correlation(at: 3 * lag)
                + 0.25 * correlation(at: 4 * lag) + 0.3 * expf(-octave * octave / 0.5)
            if score > bestScore { bestScore = score; best = bpm }
            bpm += 0.5
        }
        let periodicity = correlation(at: 60 * Self.frameRate / best)
        let target = min(1, max(0, (periodicity - 0.12) / 0.4)) * activity
        confidence += (target - confidence) * 0.35
        if tempo == 0 {
            guard target > 0.25 else { return }
            tempo = best
        } else if abs(best - tempo) / tempo < 0.04 {
            tempo += (best - tempo) * 0.25
            votes = 0
        } else if challenger > 0, abs(best - challenger) / challenger < 0.04 {
            votes += 1
            // A new tempo has to win for about a second before the clock follows it.
            if votes >= 4 { tempo = best; votes = 0 }
        } else {
            challenger = best
            votes = 1
        }
        // The phase that lines a beat grid up with the most recent hits.
        let period = 60 * Self.frameRate / tempo
        var phase: Float = 0, phaseScore = -Float.infinity
        var offset: Float = 0
        while offset < period {
            var score: Float = 0, weight: Float = 1
            for k in 0..<8 {
                let position = Float(n - 1) - offset - Float(k) * period
                if position < 0 { break }
                score += weight * sample(position)
                weight *= 0.85
            }
            if score > phaseScore { phaseScore = score; phase = offset / period }
            offset += 0.5
        }
        if beats == 0 {
            beats = phase
        } else {
            var error = phase - (beats - beats.rounded(.down))
            error -= error.rounded()
            beats += error * 0.35
        }
    }

    private func correlation(at lag: Float) -> Float {
        let i = min(Int(lag), Self.maximumLag)
        let t = min(1, lag - Float(i))
        return correlation[i] + (correlation[min(i + 1, Self.maximumLag)] - correlation[i]) * t
    }

    private func sample(_ position: Float) -> Float {
        let i = Int(position)
        let t = position - Float(i)
        return ordered[i] + (ordered[min(i + 1, filled - 1)] - ordered[i]) * t
    }
}
