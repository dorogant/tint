import Foundation
import simd

/// A square metal plate with free edges, shaken at its centre: the plate of
/// Chladni's figures, as wide as the window and cut off above and below.
///
/// Such a plate has its own ways of ringing, each at its own pitch. `p` and `q`
/// whole waves across it one way and the other give the shape
///
///     cos(pπu)·cos(qπv) + cos(qπu)·cos(pπv)        u, v from −1 to 1
///
/// at a pitch that goes with p² + q² (a stiff plate's waves run faster the
/// shorter they are, so twice the lines take four times the pitch). Those are
/// the shapes a driver at the centre can reach: every other one stands still
/// there. A tone near one of these pitches sets its shape ringing; a tone
/// between two rings both, one pulling against the other, and the lines where
/// the plate stays still bend from the one figure to the next as the tone
/// climbs. Sand is thrown about wherever the plate moves and comes to rest on
/// those lines.
enum ChladniPlate {
    /// The pitch that goes with p² + q² = 1, for a plate whose figures are
    /// `size` times as large as designed. A plate rings lower the larger it is,
    /// by the square: the same note on a plate half as wide draws a figure with
    /// half the lines, twice the size. At 1 (50 Hz) a 1 kHz note draws 2 by 4
    /// and the figures run from a single ring near 250 Hz to twenty-four lines
    /// across the window near 7 kHz; at the finest (0.75, 28 Hz) the same note
    /// draws 3 by 5, at the coarsest (2, 200 Hz) 1 by 2. Rendered side by side
    /// under hip-hop loops (2026-12-02): at 30 Hz a full mix is a speckled cloud,
    /// at 50 its cells read as shapes, from 130 up most of the plate lies empty.
    static func fundamental(size: Float) -> Float { 50 * size * size }
    /// The most waves across the plate either way; the sand's shader keeps a
    /// cosine for each.
    static let finest = 15
    /// Below the first figure the plate moves as one piece with its driver.
    /// That is the kick's part (see `PlateMotion.hop`), and it has no figure.
    static let lowest: Float = 225
    static let highest: Float = 7200
    /// How sharply the plate rings: a tone a third of a percent off a figure's
    /// pitch moves it 0.7 as far, about what a metal plate with sand on it
    /// does. At 40 a tone right on one figure still moved its neighbours by 3%
    /// of it, enough to slide the sand along its lines into heaps.
    static let quality: Float = 150

    /// How the plate moves under one tone: the four figures that take most of
    /// it and how far each swings, the widest first. A figure pitched above
    /// the tone swings with the driver and one below against it, so two
    /// figures either side of a tone pull against each other. Only what
    /// swings in step with the widest is kept, which is one shape with
    /// lines where it is still; the rest, a quarter turn out of step, is the
    /// small motion that keeps a real plate's line from being quite at rest.
    struct Answer {
        var p = SIMD4<Float>.zero
        var q = SIMD4<Float>.zero
        /// Scaled so the whole motion has a mean square of 1 over the plate.
        var swing = SIMD4<Float>.zero
        /// 1 for a tone right on a figure's pitch, falling off between figures.
        var strength: Float = 0
        /// The mean square of the motion's slope, for the sand's step.
        var steepness: Float = 0
    }

    /// Every figure in range is tried (p ≤ q, 135 of them at most): there is no
    /// table of them, since the plate's size is a setting.
    static func answer(to pitch: Float, fundamental: Float) -> Answer {
        var answer = Answer()
        guard pitch > 0, fundamental > 0 else { return answer }
        var size = SIMD4<Float>.zero
        var inStep = SIMD4<Float>.zero, behind = SIMD4<Float>.zero
        let thirdHarmonic = 0.4 * BeatDetector.smoothstep(80, 160, fundamental)
            * (1 - BeatDetector.smoothstep(800, 1600, pitch))
        for q in 1...finest {
            for p in 0...q {
                let own = fundamental * Float(p * p + q * q)
                guard own >= lowest, own <= highest else { continue }
                // What brings the shape to a mean square of 1 over the plate.
                let norm: Float = p == 0 || p == q ? 1 : 1.41421356
                // A driven resonator: 1 / (f₀² − f² + i·f·f₀/Q), in units of f².
                let x = own / pitch
                let real = x * x - 1, lag = x / quality
                // The driver is at the centre, where every shape here is at its largest: 2.
                let reach = 2 * norm / (real * real + lag * lag)
                var direct = reach * real, delayed = -reach * lag
                if thirdHarmonic > 0, x > 2, x < 4 {
                    let overtone = x * x / 9 - 1, overtoneLag = lag / 3
                    let coupling = thirdHarmonic * BeatDetector.smoothstep(0, 1, 1 - abs(x - 3))
                    let response = 2 * norm * coupling / (overtone * overtone + overtoneLag * overtoneLag)
                    direct += response * overtone
                    delayed -= response * overtoneLag
                }
                let magnitude = direct * direct + delayed * delayed
                guard magnitude > size[3] else { continue }
                var slot = 3
                while slot > 0, magnitude > size[slot - 1] {
                    size[slot] = size[slot - 1]
                    answer.p[slot] = answer.p[slot - 1]; answer.q[slot] = answer.q[slot - 1]
                    inStep[slot] = inStep[slot - 1]; behind[slot] = behind[slot - 1]
                    slot -= 1
                }
                size[slot] = magnitude
                answer.p[slot] = Float(p); answer.q[slot] = Float(q)
                inStep[slot] = direct; behind[slot] = delayed
                if slot == 0 { answer.strength = magnitude.squareRoot() / (2 * norm * quality) }
            }
        }
        guard size[0] > 0 else { return Answer() }
        answer.swing = (inStep * inStep[0] + behind * behind[0]) / size[0].squareRoot()
        answer.swing /= (answer.swing * answer.swing).sum().squareRoot()
        let waves = (answer.p * answer.p + answer.q * answer.q) * answer.swing * answer.swing
        answer.steepness = .pi * .pi * waves.sum()
        answer.strength = min(1, answer.strength)
        return answer
    }
}

/// A crescendo can loosen the sand, but only a returning impact with
/// enough contrast to change the passage should clear the whole bed.
private struct PlateDynamics {
    private var age: Float = 0
    private var silence: Float = 0
    private var recent: Float = 0
    private var baseline: Float = 0
    private var sinceKick: Float = 0
    private var impact: Float = 0
    private(set) var tension: Float = 0

    mutating func update(_ pulse: BeatDetector.Pulse, loudness: Float) -> Bool {
        let dt = BackgroundAnimator.analysisInterval
        let level = 0.55 * min(1, loudness) + 0.3 * pulse.energy + 0.15 * pulse.high
        if age == 0 { recent = level; baseline = level }
        if loudness > 0 {
            silence = 0
            age = min(3, age + dt)
        } else {
            // A short stop can be part of a build. A long rest starts
            // fresh, like the analyzer's beat clock after 75 quiet ticks.
            silence += dt
            if silence >= 2.5 { self = PlateDynamics(); return false }
        }
        recent += (level - recent) * BeatDetector.rate(dt, 0.18)
        baseline += (recent - baseline) * BeatDetector.rate(dt, age)
        let rise = recent - baseline
        let build = BeatDetector.smoothstep(0.04, 0.19, rise)
        tension += (build - tension) * BeatDetector.rate(dt, build > tension ? 0.65 : 0.85)

        // Allow the fast follower to catch up with the downbeat. Don't
        // repeat on the next kick of a steady groove or the first note.
        impact = max(0, impact - dt)
        sinceKick += dt
        if pulse.kick > 0.35 {
            if sinceKick > 0.95 || tension > 0.48 { impact = 0.2 }
            sinceKick = 0
        }
        guard age >= 1.5, impact > 0, loudness > 0.6, pulse.lift > 0.7,
              rise > 0.13 || (rise > 0.07 && tension > 0.48) else { return false }
        impact = 0
        tension = 0
        return true
    }
}

/// Chladni: sand on that plate, and the song is what shakes it.
///
/// | Music                                   | Plate and sand                                              |
/// |-----------------------------------------|-------------------------------------------------------------|
/// | Sustained tones and their harmonics     | which figures ring: a higher note is a finer figure, a glide or a vibrato bends the lines |
/// | Several tones at once                   | their figures laid over each other; sand rests where all of them are still |
/// | Noise, drums, a dense mix               | the whole plate shivers a little, lines and all, and the figure loses its edge |
/// | Loudness                                | how hard the plate shakes: louder, the sand travels faster and its lines draw in thinner; in silence nothing moves and the last figure stays |
/// | Bass and kick                           | low pressure flexes the field, a kick lifts the whole bed |
/// | Snare and cymbal-like noise              | a travelling ring of scatter, a lighter wash of fine grains |
/// | A build and the drums coming back       | the sand trembles, then breaks outward and gathers again |
/// | Hats                                    | single grains catch the light                               |
///
/// The sand itself lives on the GPU (`floeSandStep` in `ReactiveShader`); this
/// is what the plate is doing under it.
struct PlateMotion {
    /// Tones the plate follows at once. A fifth and a sixth were tried: the
    /// figures turn to dots, as they do on a real plate under a full chord.
    static let voices = 4
    /// The tones ringing now, in Hz, and how much of the plate's motion each has.
    private(set) var pitch = SIMD4<Float>.zero
    private(set) var power = SIMD4<Float>.zero
    private var notes = PitchHistory()
    private var focus = SIMD4<Float>.zero
    private var heard = SIMD4<Float>.zero
    /// The motion that belongs to no tone.
    private(set) var rest: Float = 0
    private var restHeard: Float = 0
    /// How hard the plate shakes: 0 in silence, about 1 in a loud passage.
    private(set) var drive: Float = 0
    /// The plate jumping whole: 1 on a full kick, more when the sand is thrown.
    private(set) var hop: Float = 0
    private(set) var pressure = Spring()
    private(set) var scatter: Float = 0
    private(set) var wash: Float = 0
    private var hiss: Float = 0
    private var dynamics = PlateDynamics()
    var tension: Float { dynamics.tension }
    private(set) var burst: Float = 0
    private(set) var melody: Float = 0
    private(set) var harmony: Float = 0
    /// The hats, on single grains.
    private(set) var glint: Float = 0
    private(set) var energy: Float = 0
    private var loudness: Float = 0
    /// Times the sand was thrown, and how long ago the last was.
    private(set) var throwsCount = 0
    private var sinceThrow: Float = 10
    /// Seconds between two throws at the least.
    static let throwInterval: Float = 6
    /// A tone within this share of a ringing one's pitch is the same tone, moved.
    static let glide = PitchHistory.glide

    /// What a tone does to the plate: its power, times how near it is to a
    /// figure's pitch. On a real plate that factor runs to the square of the
    /// plate's sharpness, 43 dB here, and the one tone nearest a figure owns
    /// the plate; a floor under it keeps the plate answering a tune whose
    /// notes fall between its figures.
    private static func weight(_ power: Float, at pitch: Float, fundamental: Float) -> Float {
        guard pitch >= ChladniPlate.lowest * 0.9, pitch <= ChladniPlate.highest else { return 0 }
        let strength = ChladniPlate.answer(to: pitch, fundamental: fundamental).strength
        return power * (0.1 + 0.9 * strength * strength)
    }

    mutating func receive(_ frame: SpectrumFrame, pulse: BeatDetector.Pulse, configuration: BackgroundConfiguration) {
        let react = configuration.reactivity
        let fundamental = ChladniPlate.fundamental(size: configuration.figureSize)
        let partials = frame.partials
        // From the level itself, not the bands' mean the other kinds go by: one held
        // note fills two bands of 48 and would count as silence. 0 below −48 dB, 1 at −12.
        loudness = min(1.25, max(0, (20 * log10f(max(frame.rms, 1e-6)) + 48) / 36))
        let weights = notes.powers(partials, minimum: ChladniPlate.lowest * 0.9, ringing: power.max() > 1e-8)
        var free = SIMD8<Float>(repeating: 1)
        heard = .zero
        // A ringing tone keeps to the partial nearest it, so a held note that
        // wavers is one figure bending, not two taking turns.
        for voice in 0..<Self.voices where pitch[voice] > 0 {
            var nearest = -1, distance = Self.glide
            for i in 0..<Partials.count where free[i] > 0 && partials.frequency[i] > 0 {
                let off = abs(partials.frequency[i] / pitch[voice] - 1)
                if off < distance { nearest = i; distance = off }
            }
            guard nearest >= 0 else { continue }
            free[nearest] = 0
            heard[voice] = Self.weight(weights[nearest], at: partials.frequency[nearest], fundamental: fundamental)
            pitch[voice] += (partials.frequency[nearest] - pitch[voice]) * 0.7
        }
        // Rank after grouping. A faint but continuous partial shouldn't
        // reserve a slot forever if a new note clearly overtakes it.
        var candidates = SIMD8<Float>.zero
        for i in 0..<Partials.count where free[i] > 0 && weights[i] > 0 {
            candidates[i] = Self.weight(weights[i], at: partials.frequency[i], fundamental: fundamental)
        }
        for _ in 0..<Self.voices {
            let weight = candidates.max()
            guard weight > 0 else { break }
            var i = 0
            while candidates[i] != weight { i += 1 }
            let hold = simd_max(power * 1.5, heard * 2) + focus * power.sum() * 0.2
            var faintest = 0
            for voice in 1..<Self.voices where hold[voice] < hold[faintest] { faintest = voice }
            guard weight > hold[faintest] else { break }
            candidates[i] = 0
            pitch[faintest] = partials.frequency[i]
            heard[faintest] = weight
            focus[faintest] = 0
            // What was left of the old tone goes on shaking the plate, without a figure.
            rest += power[faintest]
            power[faintest] = 0
        }
        // Noise reaches the plate only where it has a figure to ring: each takes a band
        // a hundred and fiftieth of its pitch wide, and on the finest plate they stand
        // some 75 Hz apart, so about an eighth of what isn't a tone gets in, to all the
        // figures alike. A coarser plate has fewer figures and would take less; it is
        // given the same, the share its looks were chosen with.
        restHeard = partials.rest * partials.rest * 0.12 + candidates.sum()

        // Freeze in a break, even while the analyzer's RMS is still fading.
        if frame.layers.activity == 0, partials.amplitude.max() == 0, partials.rest == 0 {
            loudness = 0
            drive = 0
            hop = 0
            scatter = 0
            glint = 0
            burst = 0
            wash = 0
            hiss = 0
            _ = dynamics.update(pulse, loudness: 0)
            return
        }
        if pulse.kick > 0 { hop = max(hop, min(1.2, pulse.kick * react) * configuration.punch) }
        if pulse.snare > 0 { scatter = max(scatter, min(1, pulse.snare * react * configuration.punch)) }
        if pulse.hat > 0 { glint = max(glint, min(1, pulse.hat * react)) }
        // A bright pitched note isn't a cymbal. Look for sustained highs
        // with much of the power outside the peaks, separately from a hat.
        let noise = partials.rest * partials.rest
        let diffuse = noise / max(1e-10, noise + (partials.amplitude * partials.amplitude).sum())
        hiss = BeatDetector.smoothstep(0.25, 0.85, pulse.high) * diffuse * min(1, react)
        if dynamics.update(pulse, loudness: loudness), react > 0, sinceThrow >= Self.throwInterval {
            sinceThrow = 0
            throwsCount += 1
            burst = min(1.5, react)
            hop = max(hop, 1.8 * burst)
        }
    }

    mutating func step(by dt: Float, pulse: BeatDetector.Pulse, configuration: BackgroundConfiguration) {
        let react = configuration.reactivity
        // A plate takes its sharpness in turns of the tone to ring up, and as many to
        // ring down: a sixth of a second at 300 Hz, a sixtieth at 3 kHz. So a low
        // note has to be held to draw its figure, and a click draws none.
        let replacing = heard.max() > 1e-8
        for voice in 0..<Self.voices {
            let ring = max(0.03, ChladniPlate.quality / (.pi * max(pitch[voice], 100)))
            // Let a note ring through a gap, but damp it when another
            // note takes over, even if the new one is off resonance.
            let release = heard[voice] == 0 && replacing ? 0.048 : max(0.12, ring)
            power[voice] += (heard[voice] - power[voice]) * BeatDetector.rate(dt, heard[voice] > power[voice] ? ring : release)
        }
        // A competing note must hold its ground to take over the figure.
        // Follow the balance continuously rather than snapping between
        // close contenders as two notes beat against one another.
        let balance = power / max(1e-10, power.sum())
        let supported = heard * (0.35 + focus)
        let sounding = supported / max(1e-10, supported.sum())
        focus += (sounding - focus) * BeatDetector.rate(dt, 0.22)
        rest += (restHeard - rest) * BeatDetector.rate(dt, 0.1)
        // When the grains freeze keep their colours too. The last resonances
        // can keep trading places below the threshold of audibility.
        if loudness > 0 {
            let tonal = power.sum() / max(1e-10, power.sum() + rest)
            let lead = max(pulse.lead, focus.max() * tonal)
            let chord = min(1, 2 * (balance.sum() - balance.max())) * tonal
            melody += (min(1, lead * react) - melody) * BeatDetector.rate(dt, 0.22)
            harmony += (min(1, chord * react) - harmony) * BeatDetector.rate(dt, 0.3)
        }
        energy += (min(1, loudness) - energy) * BeatDetector.rate(dt, 0.15)
        drive += (min(1.6, react * loudness) - drive) * BeatDetector.rate(dt, 0.12)
        // Nothing at all in silence: sand lies where it is until the plate moves again.
        if loudness == 0, drive < 0.01 { drive = 0 }
        // Only the *change* in flex displaces the grains. A held bass
        // note mustn't keep pushing them off the edges.
        let bass = loudness > 0 ? min(1, pulse.bass * react) * configuration.punch : 0
        pressure.step(toward: bass, frequency: 1.9, damping: 0.7, dt: dt)
        scatter *= expf(-dt / 0.16)
        burst *= expf(-dt / 0.09)
        wash += (hiss - wash) * BeatDetector.rate(dt, hiss > wash ? 0.11 : 0.32)
        hop *= expf(-dt / 0.07)
        glint *= expf(-dt / 0.06)
        sinceThrow += dt
    }

    /// Each voice's share of the plate's motion, and the share that has no figure.
    ///
    /// The tone the plate answers most takes the figure, and the others go to
    /// the shiver: each voice's part of the tones' share is its power squared.
    /// Laid over each other as they are, three tones of a chord are all still
    /// only at a few points, and a held chord heaped the sand on those within
    /// two seconds and kept it there. That is what a plate does under a chord,
    /// and why nobody demonstrates one with chords. Two tones that answer alike
    /// still share the figure.
    var shares: (voices: SIMD4<Float>, rest: Float) {
        let tones = power.sum(), total = tones + rest
        guard tones > 1e-12 else { return (.zero, total > 1e-12 ? 1 : 0) }
        // Let the recent pitch distribution carry a note through a missing
        // peak. The instantaneous power still puts an edge on a piano attack.
        let stable = power * 0.12 + focus * (0.88 * tones)
        let leading = stable * stable
        let concentration = leading.sum().squareRoot() / stable.sum()
        let figure = leading / leading.sum() * concentration * (tones / total)
        return (figure, max(0, 1 - figure.sum()))
    }
}

typealias SandModes = (SIMD4<Float>, SIMD4<Float>, SIMD4<Float>, SIMD4<Float>, SIMD4<Float>, SIMD4<Float>, SIMD4<Float>, SIMD4<Float>,
                       SIMD4<Float>, SIMD4<Float>, SIMD4<Float>, SIMD4<Float>, SIMD4<Float>, SIMD4<Float>, SIMD4<Float>, SIMD4<Float>)

/// Matches `SandUniforms` in `ReactiveShader`: one step of the sand.
struct SandUniforms {
    /// Four figures to each tone: p, q, how far the figure swings (the tone's
    /// share already in it), a spare.
    var modes: SandModes
    /// The window's width over its height, the plate's half side in half heights,
    /// the share of the motion with no figure, how hard the plate shakes.
    var plate: SIMD4<Float>
    /// The share of its way to rest a grain covers in a step, how far from a
    /// still line the laziest grain stops, the plate's jump, the step in sixtieths of a second.
    var motion: SIMD4<Float>
    /// How many grains, then the figure's mean square slope. A grain's step is
    /// its height above rest over the slope under it, held down by this where
    /// the slope is slight: across a line that is most of the way in one step
    /// of six, along it (down the slope of a fainter tone's figure) a crawl.
    /// With a twentieth of it the sand ran along every line to the few points
    /// where all the tones are still, within a quarter second, and no chord
    /// ever showed a line; a real plate's sand takes seconds over that. Then the
    /// share of its pace the sand keeps, and the tension in a build.
    var state: SIMD4<Float>
    /// Bass displacement, snare scatter, diffuse highs and outward release.
    var accents: SIMD4<Float>
}

/// Matches `SandLook` in `ReactiveShader`: drawing the grains, and the light they give.
struct SandLook {
    /// Three sands and the pale one a moving grain turns, as light.
    var colors: (SIMD4<Float>, SIMD4<Float>, SIMD4<Float>, SIMD4<Float>)
    /// A grain's size in pixels, the share of its light it leaves this frame,
    /// the song's loudness, the hats.
    var grain: SIMD4<Float>
    /// Width, height, a count of frames for the glints, the window's width over its height.
    var frame: SIMD4<Float>
    /// The glow setting, the blur setting, lead and supporting tones.
    var light: SIMD4<Float>
}

extension BackgroundAnimator {
    /// How many grains a view of this many points holds: about one to every 26
    /// square points, which leaves a settled line grainy. Three times as many
    /// (the sketch's count for its size) drew every line as a solid white rule.
    static func grains(width: Float, height: Float, scale: Float) -> Int {
        let points = width * height / max(scale * scale, 0.01)
        return min(SandGrains.capacity, max(4000, Int(points / 16)))
    }

    /// One step of `dt` seconds for `grains` grains. `settling` is the plate
    /// before any music: one figure ringing steadily, for the sand a new
    /// window starts with.
    func sandUniforms(width: Float, height: Float, dt: Float, grains: Int, settling: Bool = false) -> SandUniforms {
        let aspect = width / max(height, 1)
        var modes: SandModes = (.zero, .zero, .zero, .zero, .zero, .zero, .zero, .zero,
                                .zero, .zero, .zero, .zero, .zero, .zero, .zero, .zero)
        var steepness: Float = 0
        let shares = settling ? (voices: SIMD4<Float>(1, 0, 0, 0), rest: Float(0)) : plate.shares
        let pitches = settling ? SIMD4<Float>(1020, 0, 0, 0) : plate.pitch
        let fundamental = ChladniPlate.fundamental(size: configuration.figureSize)
        withUnsafeMutableBytes(of: &modes) { raw in
            let slots = raw.bindMemory(to: SIMD4<Float>.self)
            for voice in 0..<PlateMotion.voices where shares.voices[voice] > 0 {
                let answer = ChladniPlate.answer(to: pitches[voice], fundamental: fundamental)
                let share = shares.voices[voice].squareRoot()
                for i in 0..<4 {
                    // The shader's shapes aren't scaled to a mean square of 1; the scale goes in here.
                    let scale = share * (answer.p[i] == 0 || answer.p[i] == answer.q[i] ? 1 : Float(2).squareRoot())
                    slots[voice * 4 + i] = SIMD4(answer.p[i], answer.q[i], answer.swing[i] * scale, 0)
                }
                steepness += shares.voices[voice] * answer.steepness
            }
        }
        let side = max(aspect, 1)
        let drive = settling ? 1 : plate.drive
        // Louder, the plate is above what lifts a grain nearer to its still lines, so the
        // sand draws in thinner; the blur setting widens or narrows the same band.
        let tension = settling ? 0 : plate.tension * min(1, drive)
        let lane = min(0.4, 0.1 / max(drive, 0.05)) * (0.35 + 0.65 * configuration.blur) * (1 - 0.35 * tension)
        let pace = 0.14 * (settling ? 1 : configuration.speed) * min(1, drive * 1.4)
        return SandUniforms(modes: modes,
                            plate: SIMD4(aspect, side, shares.rest, drive * max(1, configuration.figureSize)),
                            motion: SIMD4(pace, lane, settling ? 0 : 0.02 * plate.hop, min(3, max(0, dt * 60))),
                            state: SIMD4(Float(grains), max(0.5, steepness / (side * side)), settling ? 1 : momentum, tension),
                            accents: settling || drive == 0 ? .zero :
                                SIMD4(plate.pressure.velocity * 0.00038, plate.scatter, plate.wash, plate.burst))
    }

    func sandLook(width: Float, height: Float, scale: Float, deposit: Float, frame: Float) -> SandLook {
        /// Sand is lit, not painted: a cover's colour as light, the darker ones kept from going out.
        func light(_ c: SIMD3<Float>) -> SIMD4<Float> {
            let lifted = simd_max(c, SIMD3(repeating: 0.06))
            return SIMD4(powf(lifted.x, 1.6), powf(lifted.y, 1.6), powf(lifted.z, 1.6), 1)
        }
        let average = colors.reduce(SIMD3<Float>.zero, +) / Float(colors.count)
        let pale = average * 0.3 + SIMD3<Float>(repeating: 0.7)
        let physical = configuration.chladniMode == .physical
        let level = physical ? 0.65 + 0.35 * min(1, physicalPlate.energy * configuration.reactivity) : plate.energy
        let accent = physical ? colors[0] : themeTint(colors[0])
        let backing = physical ? colors[2] : themeTint(colors[2])
        return SandLook(colors: (light(accent), light(colors[1]), light(pale), light(backing)),
                        grain: SIMD4(1.7 * scale * (0.85 + 0.15 * configuration.blur), deposit, level, plate.glint),
                        frame: SIMD4(width, height, frame, width / max(height, 1)),
                        light: SIMD4(configuration.glow, configuration.blur, plate.melody, plate.harmony))
    }
}

/// How many grains there can be: a full-screen window's worth.
enum SandGrains {
    static let capacity = 180_000
}
