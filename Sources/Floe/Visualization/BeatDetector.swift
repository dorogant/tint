import Foundation
import simd

/// Turns analysis frames into what the live backgrounds react to. Fed once per
/// analysis frame (30 Hz), never per drawn frame, so no hit counts twice.
struct BeatDetector {
    enum Change { case none, breakdown, drop, instrumentation }

    /// What the backgrounds react to, all 0…1 unless noted.
    struct Pulse: Equatable {
        /// A kick strong enough to count as a beat, at most three a second, so
        /// beat-synced flashes stay within WCAG 2.3.1; otherwise 0.
        var beat: Float = 0
        /// This frame's hits, 0 when none: in the bass, the mids and the highs.
        var kick: Float = 0
        var snare: Float = 0
        var hat: Float = 0
        /// Smoothed loudness.
        var energy: Float = 0
        /// Loudness against the last few seconds: low in a breakdown, high on a drop.
        var lift: Float = 0.5
        /// Each layer's envelope (see `MusicLayers`).
        var bass: Float = 0
        var lowMid: Float = 0
        var mid: Float = 0
        var high: Float = 0
        var lead: Float = 0
        var width: Float = 0
        var contour: Float = 0
        var harmony: Float = 0
        var texture: Float = 0
        var groove: Float = 0
        var build: Float = 0
        /// One analysis tick, not a persistent label for a verse or chorus.
        var change: Change = .none
        /// The song's beat clock (beats; the fraction is the phase), its tempo in
        /// BPM (0 until locked) and how steady the pulse is.
        var beats: Float = 0
        var tempo: Float = 0
        var confidence: Float = 0
    }
    /// At most three beats a second, so beat-synced flashes stay within WCAG 2.3.1.
    static let minimumInterval: Float = 0.34
    private(set) var pulse = Pulse()
    private var sinceBeat: Float = 1
    private var fast: Float = 0
    private var slow: Float = 0
    private var rhythm: Float = 0
    private var age: Float = 0
    private var phrasing = Phrasing()

    mutating func update(_ frame: SpectrumFrame, dt: Float) -> Pulse {
        let dt = min(max(dt, 0.001), 0.25)
        let layers = frame.layers
        sinceBeat += dt
        // A syncopated kick can move the picture without shifting the
        // beat clock or stealing the next on-grid flash.
        let offset = abs(layers.beats - layers.beats.rounded())
        let offbeat = layers.tempo > 0 ? layers.confidence * Self.smoothstep(0.12, 0.3, offset) : 0
        let gridKick = layers.kick * (1 - 0.85 * offbeat)
        let accent = Self.smoothstep(0.32, 0.8, layers.kick)
        pulse.kick = layers.kick * (1 - offbeat * (0.65 - 0.55 * accent))
        pulse.snare = layers.snare
        pulse.hat = layers.hat
        pulse.beat = 0
        if gridKick > 0.3, sinceBeat >= Self.minimumInterval {
            pulse.beat = gridKick
            sinceBeat = 0
        }

        // Preserve the difference between quiet and loud. Give sparse solos
        // and quieter masters a little motion even when few bands light up.
        let absolute = frame.bands.reduce(0, +) / Float(frame.bands.count)
        let loudness = max(absolute, 0.7 * layers.activity)
        fast += (loudness - fast) * Self.rate(dt, 0.25)
        pulse.energy = min(1, max(0, (fast - 0.12) * 1.9))

        // A drum return can lift a passage even at the same mastering level.
        // Learn the opening quickly so the start of every song isn't a drop.
        rhythm = max(rhythm * expf(-dt / 0.45), max(gridKick, 0.65 * layers.snare))
        age = min(4, age + dt)
        let drive = fast + 0.075 * rhythm
        slow += (drive - slow) * Self.rate(dt, age)
        pulse.lift = min(1, max(0, 0.5 + (drive - slow) * 3.5 * min(1, age / 2)))
        pulse.bass = layers.bass
        pulse.lowMid = layers.lowMid
        pulse.mid = layers.mid
        pulse.lead = layers.lead
        pulse.width = layers.width
        pulse.contour = layers.contour
        pulse.harmony = layers.harmony
        pulse.high = layers.high
        pulse.beats = layers.beats
        pulse.tempo = layers.tempo
        pulse.confidence = layers.confidence
        phrasing.update(&pulse, frame: frame, dt: dt)
        return pulse
    }

    /// The share of the way an exponential follower moves in `dt` with time constant `tau`.
    static func rate(_ dt: Float, _ tau: Float) -> Float { 1 - expf(-dt / tau) }

    static func smoothstep(_ a: Float, _ b: Float, _ x: Float) -> Float {
        let t = min(1, max(0, (x - a) / (b - a)))
        return t * t * (3 - 2 * t)
    }
}

/// Compare the last beat or so with several seconds of context. Rhythm
/// disappearing and returning is a different event from a change of tone
/// colour at the same loudness. No assumption about metre or bar one.
private struct Phrasing {
    private var recent = SIMD8<Float>.zero
    private var reference = SIMD8<Float>.zero
    private var age: Float = 0
    private var silent: Float = 0
    private var sinceHit: Float = 0
    private var sinceChange: Float = 0
    private var sinceDrop: Float = 4
    private var different: Float = 0
    private var established = false
    private var resting = false

    mutating func update(_ pulse: inout BeatDetector.Pulse, frame: SpectrumFrame, dt: Float) {
        pulse.change = .none
        let audible = frame.layers.activity > 0.015 || frame.rms > 0.003
        silent = audible ? 0 : silent + dt
        if silent > 2.5 {
            self = Phrasing()
            pulse.build = 0
            pulse.texture = 0
            pulse.groove = 0
            return
        }
        let beat = pulse.confidence > 0.4 && pulse.tempo > 0 ? 60 / pulse.tempo : 0.5
        let hit = max(pulse.kick, 0.7 * pulse.snare)
        let density = hit + 0.22 * pulse.hat
        pulse.groove *= expf(-dt / (beat * 1.8))
        pulse.groove = min(1, pulse.groove + density * 0.34)
        let grain = min(1, 0.55 * pulse.high + 0.45 * frame.layers.edge + 0.25 * pulse.hat)
        pulse.texture += (grain - pulse.texture) * BeatDetector.rate(dt, 0.26)
        sinceChange += dt
        sinceDrop += dt
        sinceHit += dt
        guard audible else {
            pulse.build *= expf(-dt / 0.4)
            return
        }

        // Normalize spectral shape separately from level. A sustained
        // piano-to-strings change needn't get louder to earn a new look.
        var shape = SIMD4<Float>.zero
        for i in frame.bands.indices { shape[i / 12] += frame.bands[i] }
        shape /= max(0.001, shape.sum())
        let now = SIMD8(shape.x, shape.y, shape.z, shape.w, pulse.width, pulse.harmony, pulse.energy, pulse.texture)
        if age == 0 { recent = now; reference = now }
        age = min(5, age + dt)
        recent += (now - recent) * BeatDetector.rate(dt, max(0.33, beat))
        reference += (recent - reference) * BeatDetector.rate(dt, age)
        let delta = recent - reference
        let rise = delta[6] + 0.4 * delta[7]
        let building = BeatDetector.smoothstep(0.055, 0.26, rise)
        pulse.build += (building - pulse.build) * BeatDetector.rate(dt, 0.65)
        let novelty = abs(delta.lowHalf).sum() + 0.5 * abs(delta[4]) + 0.4 * abs(delta[5])
        different = novelty > 0.32 ? different + dt : max(0, different - 2 * dt)

        if hit > 0.3 {
            let entry = sinceHit > 2 * beat && pulse.lift > 0.78
            let surge = pulse.beat > 0 && pulse.lift > 0.85 && rise > 0.065
            if age > 2, sinceDrop > 4, resting || entry || surge {
                pulse.change = .drop
                sinceDrop = 0
            }
            resting = false
            sinceHit = 0
        }
        if pulse.groove > 0.48 { established = true }
        if established, sinceHit > max(1.25, 2.5 * beat), pulse.groove < 0.25 {
            established = false
            resting = true
            pulse.change = .breakdown
        } else if pulse.change == .none, different > beat, age > 2, sinceChange > 4 {
            pulse.change = .instrumentation
        }
        if pulse.change != .none {
            sinceChange = 0
            different = 0
            reference = recent
        }
    }
}

/// A damped spring: chases its target with inertia, so whatever rides on it
/// swings, overshoots a little if underdamped, and never jumps.
struct Spring: Equatable {
    var position: Float = 0
    var velocity: Float = 0

    /// `frequency` in Hz; `damping` 1 settles without overshoot, lower wobbles.
    /// Sub-stepped, so a long frame after a stall can't blow it up.
    mutating func step(toward target: Float, frequency: Float, damping: Float, dt: Float, maximumSpeed: Float = .infinity) {
        let omega = 2 * Float.pi * frequency
        var remaining = min(max(dt, 0), 0.25)
        while remaining > 0 {
            let h = min(remaining, 1 / 240)
            velocity += (omega * omega * (target - position) - 2 * damping * omega * velocity) * h
            velocity = min(maximumSpeed, max(-maximumSpeed, velocity))
            position += velocity * h
            remaining -= h
        }
    }
}
