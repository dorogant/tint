import Foundation
import Synchronization
import simd

/// What the analysis hands the live background and what the background reports
/// back, without either going through the main thread: the background draws on
/// a thread of its own, and a busy interface must not hold up a frame.
final class BackgroundFeed: Sendable {
    private struct Unread {
        var frame: SpectrumFrame?
        var count = 0
        var discontinuity = false
    }
    private let unread = Mutex(Unread())
    private let drawn = Atomic<UInt64>(0)

    /// From the analysis queue, 30 times a second. The newest frame carries the
    /// hits of the few before it that nobody drew, so a kick between two draws
    /// isn't lost; more than a few means nobody is drawing (the background is
    /// off), and old hits don't pile up.
    /// Returns true only when the consumer needs a wakeup.
    @discardableResult
    func post(_ frame: SpectrumFrame) -> Bool {
        unread.withLock { unread in
            unread.count += 1
            if unread.count <= 4, let earlier = unread.frame {
                unread.frame = frame.folding(onsetsOf: earlier)
            } else {
                unread.frame = frame
            }
            return unread.count == 1
        }
    }

    /// For the background's display link: each analysis frame once, or nil when
    /// nothing new has arrived since the last draw.
    func take() -> SpectrumFrame? { takeNext()?.frame }

    func deliver(to animator: inout BackgroundAnimator) {
        if let next = takeNext() {
            animator.receive(next.frame, discontinuity: next.discontinuity)
        }
    }

    private func takeNext() -> (frame: SpectrumFrame, discontinuity: Bool)? {
        unread.withLock { unread in
            guard let frame = unread.frame else { return nil }
            let discontinuity = unread.discontinuity
            unread = Unread()
            return (frame, discontinuity)
        }
    }

    // A seek can be followed by several empty display ticks or several
    // coalesced analysis frames. Keep the boundary until a frame is taken.
    func clear() { unread.withLock { $0 = Unread(discontinuity: true) } }

    /// Frames that reached the screen.
    var framesDrawn: UInt64 { drawn.load(ordering: .relaxed) }
    func countFrame() { drawn.add(1, ordering: .relaxed) }
}

/// Everything a live background takes from settings and the cover. Compared on
/// each SwiftUI update, so an unchanged configuration never redraws.
struct BackgroundConfiguration: Equatable {
    var kind = VisualSettings.BackgroundKind.fluid
    var colors = CoverColorExtractor.shades(of: .fallback)
    /// A black-and-white or grey cover: its palette is silver with at most a faint
    /// cast, so Beams play it as clean white stage light on darker, untinted haze.
    var neutral = false
    var reactivity: Float = 1
    var speed: Float = 1
    var glow: Float = 1
    /// How hard kicks move things: Beams' outer beams and Fluid's breath.
    var punch: Float = 1
    var vividness: Float = 1
    var beamCount = 6
    var strobe = false
    /// How soft the light is: 1 as designed, 0 the clearest, 2 a smooth wash.
    var blur: Float = 1
    /// Chladni's plate: how large its figures are, 1 as designed (`ChladniPlate.fundamental`).
    var figureSize: Float = 1
    var chladniMode = VisualSettings.ChladniMode.musical
    var offCenterDrive = false
}

typealias Palette = (SIMD4<Float>, SIMD4<Float>, SIMD4<Float>, SIMD4<Float>, SIMD4<Float>)
typealias Blobs = (SIMD4<Float>, SIMD4<Float>, SIMD4<Float>, SIMD4<Float>, SIMD4<Float>, SIMD4<Float>)
typealias Heads = (SIMD4<Float>, SIMD4<Float>, SIMD4<Float>, SIMD4<Float>,
                   SIMD4<Float>, SIMD4<Float>, SIMD4<Float>, SIMD4<Float>)
typealias FloorHeads = (SIMD4<Float>, SIMD4<Float>, SIMD4<Float>, SIMD4<Float>, SIMD4<Float>, SIMD4<Float>)
typealias Kicks = (SIMD4<Float>, SIMD4<Float>, SIMD4<Float>)
typealias Lamps = (SIMD4<Float>, SIMD4<Float>, SIMD4<Float>, SIMD4<Float>, SIMD4<Float>,
                   SIMD4<Float>, SIMD4<Float>, SIMD4<Float>, SIMD4<Float>, SIMD4<Float>)

/// Matches `FluidUniforms` in `ReactiveShader`.
struct FluidUniforms {
    var colors: Palette
    /// Flow clock, energy, glow, fine detail (the highs).
    var motion: SIMD4<Float>
    /// Drawable width and height, the bass breath, the ink's body (the mids).
    var size: SIMD4<Float>
    /// The blur setting, then spares.
    var look: SIMD4<Float>
    /// Per blob: centre x (aspect-scaled), centre y, inverse squared radius, spare.
    /// Precomputed on the CPU so the fragment shader skips 18 sines and 6 divides per pixel.
    var blobs: Blobs
}

/// Matches `BeamUniforms` in `ReactiveShader`.
struct BeamUniforms {
    var colors: Palette
    /// Haze clock, the haze fill (the mids), strobe flash, glow.
    var motion: SIMD4<Float>
    /// Drawable width and height, head count, floor head count.
    var size: SIMD4<Float>
    /// The haze's colour, then 1 for a neutral cover.
    var haze: SIMD4<Float>
    /// Average palette colour, then the blur setting.
    var average: SIMD4<Float>
    /// Per head: angle from straight down, intensity, spread, glint.
    var heads: Heads
    /// Per head: colour, then the sine of its angle.
    var tints: Heads
    /// Per head: source x (aspect-scaled), direction x, direction y, spare.
    var geometry: Heads
    /// Per floor head: source x (aspect-scaled), direction x, direction y, intensity.
    var floorHeads: FloorHeads
    /// Per floor head: colour, then spread.
    var floorTints: FloorHeads
}

/// The wet pane shared by Rain and Highway; matches `RainPaneUniforms` in Metal.
struct RainPaneUniforms {
    /// The clock, the running drops' clock, how hard it rains, the pane's jolt.
    var motion: SIMD4<Float>
    /// Drawable width and height, the haze's level, a spare.
    var size: SIMD4<Float>
    /// The glint on the drops (the hats), the lightning, the blur setting, a spare.
    var light: SIMD4<Float>
    /// Per heavy drop landing: age, seed, strength, spare.
    var kicks: Kicks
}

/// Matches `RainUniforms` in `ReactiveShader`.
struct RainUniforms {
    var pane: RainPaneUniforms
    /// The cover's colours as linear light: the shader adds lamps up before it tone-maps.
    var colors: Palette
    /// The glints' colour.
    var pale: SIMD4<Float>
    /// Per lamp beyond the glass: x (aspect-scaled), y, half height, spare.
    /// Placed on the CPU so the fragment shader skips fifty hashes per pixel.
    var lamps: Lamps
    /// Per lamp: its light, already scaled by the music and the glow setting.
    var tints: Lamps
}

/// Matches `HighwayUniforms` in `ReactiveShader`: the street beyond the pane.
struct HighwayUniforms {
    /// Head lamps, tail lamps, the road's lamps, indicators, the hoarding's two colours, all as linear light.
    var colors: (SIMD4<Float>, SIMD4<Float>, SIMD4<Float>, SIMD4<Float>, SIMD4<Float>, SIMD4<Float>)
    /// The clock, the lamps' level, the tail lamps' flare (1 at rest), the beacons.
    var motion: SIMD4<Float>
    /// The picture's width and height, the glow setting, a spare.
    var size: SIMD4<Float>
    /// Per car: x (aspect-scaled), lane (0 nearest), kind (0 saloon, 1 estate, 2 van, 3 lorry), seed.
    var cars: Lamps
}

/// Matches `DefocusUniforms`: the disc's radius as a share of the height, the aspect, how many taps, which size of the picture to read (0 the full one).
struct DefocusUniforms {
    var spread: SIMD4<Float>
    /// 1 for a spread that fades out toward its rim, 0 for a lens's even disc; spares.
    var shape: SIMD4<Float>
}

/// The live background's state between frames, apart from Metal so tests can
/// step it frame by frame: the beat detector, the palette crossfade and each
/// kind's motion. Analysis frames arrive at 30 Hz through `receive`; `step`
/// moves the motion on at whatever rate the display draws. Its clock only
/// moves while it's stepped, so it stops on pause, once `coast` has brought
/// everything to rest.
struct BackgroundAnimator {
    private(set) var configuration = BackgroundConfiguration()
    private(set) var pulse = BeatDetector.Pulse()
    private var detector = BeatDetector()
    private var theme = MusicalTheme()
    private var destination = SIMD4<Float>.zero
    private(set) var motif = SIMD4<Float>.zero
    private var from = [SIMD3<Float>](repeating: .zero, count: CoverColorExtractor.paletteSize)
    private var to = [SIMD3<Float>](repeating: .zero, count: CoverColorExtractor.paletteSize)
    private var fade: Float = 1
    /// The palette as drawn now, eased between the old cover's colours and the new.
    /// Kept up to date as the crossfade moves, so drawing a frame allocates nothing.
    private(set) var colors = [SIMD3<Float>](repeating: .zero, count: CoverColorExtractor.paletteSize)
    private(set) var fluid = FluidMotion()
    private(set) var beams = BeamRig()
    private(set) var rain = RainMotion()
    private(set) var highway = HighwayMotion()
    private(set) var plate = PlateMotion()
    private(set) var physicalPlate = PhysicalPlate()
    private(set) var plateGeneration: UInt64 = 0
    /// Unscaled display time. Double keeps the street's 25 ms reuse window
    /// accurate after hours of playback.
    private(set) var elapsed: Double = 0
    /// The share of its pace everything that travels keeps (the ink's drift, the
    /// falling rain, the traffic, the rig's clock, the sand's hopping): 1 while
    /// a song plays, running out to 0 after a pause, and back within half a
    /// second of the song going on.
    private(set) var momentum: Float = 1
    /// Seconds into coasting to rest, and the momentum it began with.
    private var coasted: Float?
    private var carried: Float = 1
    static let crossfade: Float = 1.6
    /// How long what drifts takes to stop after a pause. Its pace falls as the
    /// square of the time left, so it covers a third of what it would have and
    /// arrives without a jolt.
    static let glide: Float = 1.4
    /// How long a pause is given before the clock stops: the glide, and then
    /// the slowest of what is still settling (the rig's heads swinging in on
    /// their springs, 0.8 s; the afterglow of a lightning strike, 1.5 s from its start).
    static let windDown: Float = 2.2
    /// The analysis rate, which is the detector's time step whatever the display does.
    static let analysisInterval: Float = 1 / 30

    /// Running changes crossfade the palette; paused ones (and Reduce Motion) apply at once.
    mutating func configure(_ configuration: BackgroundConfiguration, animated: Bool) {
        if configuration.kind == .chladni {
            if self.configuration.kind != .chladni || self.configuration.chladniMode != configuration.chladniMode {
                resetPlate()
            } else if configuration.chladniMode == .physical,
                      self.configuration.figureSize != configuration.figureSize || self.configuration.offCenterDrive != configuration.offCenterDrive {
                resetPlate()
            }
        }
        self.configuration = configuration
        let target = Self.prepare(configuration.colors, vividness: configuration.vividness)
        guard target != to else { return }
        from = animated ? colors : target
        to = target
        fade = animated ? 0 : 1
        blend()
    }

    /// Finishes a crossfade at once; true if one was under way.
    mutating func settle() -> Bool {
        guard fade < 1 else { return false }
        fade = 1
        blend()
        return true
    }

    /// True once `coast` has run its course: nothing is moving and the clock can stop.
    var isAtRest: Bool { (coasted ?? 0) >= Self.windDown }

    private mutating func resetPlate() {
        plate = PlateMotion()
        physicalPlate = PhysicalPlate()
        plateGeneration &+= 1
    }

    /// One new analysis frame. Hits are read here, exactly once each.
    mutating func receive(_ frame: SpectrumFrame, discontinuity: Bool = false) {
        coasted = nil
        if discontinuity {
            // Keep the scene in place. A new song or seek must earn its
            // own contrast, rhythm and pitch history.
            detector = BeatDetector()
            motif = .zero
            if configuration.kind == .chladni { resetPlate() }
            if configuration.kind == .beams { beams.forgetPhrase() }
        }
        pulse = detector.update(frame, dt: Self.analysisInterval)
        if theme != frame.layers.theme {
            theme = frame.layers.theme
            let angle = Float(theme.motif - 1) * (.pi / 6)
            let strength: Float = theme.motif == 0 ? 0 : theme.lagBlocks > 0 ? 0.85 : 0.36
            let opening: Float = theme.section == .chorus ? 1 : theme.section == .verse ? -1 : 0
            destination = SIMD4(cosf(angle), sinf(angle), 1, opening) * strength
        }
        switch configuration.kind {
        case .fluid: fluid.receive(pulse, configuration: configuration)
        case .beams: beams.receive(pulse, configuration: configuration)
        case .rain: rain.receive(pulse, configuration: configuration)
        case .highway:
            // The same pane as Rain, with a road beyond it.
            rain.receive(pulse, configuration: configuration)
            highway.receive(pulse, configuration: configuration)
        case .chladni:
            switch configuration.chladniMode {
            case .musical: plate.receive(frame, pulse: pulse, configuration: configuration)
            case .physical: physicalPlate.receive(frame.partials, configuration: configuration)
            }
        }
    }

    /// Moves everything on by `dt` seconds of display time, with the song playing.
    mutating func step(by dt: Float) {
        let dt = min(max(dt, 0), 0.1)
        coasted = nil
        // After a pause the drift picks up at once and is at full pace in half a second.
        if momentum < 1 {
            momentum += (1 - momentum) * BeatDetector.rate(dt, 0.15)
            if momentum > 0.995 { momentum = 1 }
        }
        move(by: dt)
    }

    /// Moves everything on by `dt` seconds after the song was paused. Stopping
    /// the clock where it stood froze every kind in the middle of a movement.
    /// Now the picture keeps the light the song had given it and loses its pace
    /// with `momentum`: the ink, the rain and the traffic glide to a stop, the
    /// sand hops less and less and lies where it is, the beams' clock runs out
    /// and their heads swing in on their springs. What a hit had started (a
    /// flash, a kick's glow, the pane shaking) dies away in its own time, and
    /// no new one starts. `isAtRest` says when it is over.
    ///
    /// Taking the sound away as well, so that each kind did what it does in
    /// silence, was tried first: Beams went almost dark (mean luma 0.081 to
    /// 0.019) and so did the sand (0.072 to 0.016), so a paused window looked
    /// switched off.
    mutating func coast(by dt: Float) {
        let dt = min(max(dt, 0), 0.1)
        if coasted == nil {
            coasted = 0
            carried = momentum
        }
        coasted = min(Self.windDown, (coasted ?? 0) + dt)
        let left = max(0, 1 - (coasted ?? 0) / Self.glide)
        momentum = carried * left * left
        move(by: dt)
    }

    private mutating func move(by dt: Float) {
        elapsed += Double(dt)
        let target = destination * min(1, configuration.reactivity)
        motif += (target - motif) * BeatDetector.rate(dt * momentum, 0.85)
        if fade < 1 {
            fade = min(1, fade + dt / Self.crossfade)
            blend()
        }
        switch configuration.kind {
        case .fluid: fluid.step(by: dt, pulse: pulse, configuration: configuration, momentum: momentum)
        case .beams: beams.step(by: dt, configuration: configuration, momentum: momentum, motif: motif)
        case .rain: rain.step(by: dt, pulse: pulse, configuration: configuration, momentum: momentum)
        case .highway:
            rain.step(by: dt, pulse: pulse, configuration: configuration, momentum: momentum)
            highway.step(by: dt, pulse: pulse, configuration: configuration, clock: rain.clock, momentum: momentum)
        case .chladni:
            switch configuration.chladniMode {
            case .musical: plate.step(by: dt, pulse: pulse, configuration: configuration)
            case .physical: physicalPlate.step(by: dt * momentum)
            }
        }
    }

    /// One analysis frame and `dt` of motion, as tests and a 30 Hz display see it.
    mutating func advance(by dt: Float, frame: SpectrumFrame) {
        receive(frame)
        step(by: dt)
    }

    /// Updates `colors` for the crossfade's progress. Each slot turns at its own
    /// moment, so the ink changes colour blob by blob instead of every colour
    /// passing through grey together.
    private mutating func blend() {
        let fade = fade
        func share(_ i: Int) -> Float {
            let x = min(1, max(0, (fade - Float(i) * 0.12) / 0.52))
            return x * x * (3 - 2 * x)
        }
        for i in colors.indices { colors[i] = from[i] + (to[i] - from[i]) * share(i) }
    }

    func themeTint(_ color: SIMD3<Float>) -> SIMD3<Float> {
        let first = (motif.z + motif.x) / 3
        let second = (motif.z - 0.5 * motif.x + 0.8660254 * motif.y) / 3
        let third = motif.z - first - second
        let tint = first * colors[0] + second * colors[1] + third * colors[2]
        return color + (tint - color * motif.z) * (0.72 + 0.2 * motif.w)
    }

    func fluidUniforms(width: Float, height: Float) -> FluidUniforms {
        let t = fluid.flow
        let aspect = width / max(height, 1)
        func blob(_ i: Int) -> SIMD4<Float> {
            let fi = Float(i)
            let cx = (0.5 + (0.4 + 0.055 * fluid.width) * sinf(t * (0.21 + 0.037 * fi) + fi * 2.39)) * aspect
            // Opposing currents follow a rising and falling line. A chord
            // opens the pools into one another without speeding up time.
            let bend = i.isMultiple(of: 2) ? fluid.contour : -fluid.contour
            let cy = 0.5 + 0.38 * sinf(t * (0.17 + 0.045 * fi) + fi * 1.31 + 1.6 + 0.45 * bend)
            let radius = 0.2 + 0.05 * sinf(t * 0.4 + fi * 1.9) + 0.04 * fluid.harmony + 0.026 * motif.w
            let axis = SIMD2(cosf(fi * 2.39), sinf(fi * 2.39))
            let turn = SIMD2(motif.x * axis.x - motif.y * axis.y, motif.y * axis.x + motif.x * axis.y)
            let anchor = (0.5 * motif.z + turn * (0.32 + 0.06 * motif.w)) * SIMD2(aspect, 1)
            let point = SIMD2(cx, cy) * (1 - 0.63 * motif.z) + 0.63 * anchor
            return SIMD4(point.x, point.y, 1 / (radius * radius), 0)
        }
        return FluidUniforms(colors: Self.palette(colors),
                             motion: SIMD4(t, min(1, pulse.energy * configuration.reactivity), fluid.glow, fluid.detail),
                             size: SIMD4(width, height, fluid.breath.position, fluid.body),
                             look: SIMD4(configuration.blur, 0, 0, 0),
                             blobs: (blob(0), blob(1), blob(2), blob(3), blob(4), blob(5)))
    }

    func beamUniforms(width: Float, height: Float) -> BeamUniforms {
        let count = min(BeamRig.maximumHeads, max(1, configuration.beamCount))
        let palette = colors
        // Paired from the palette being faded to, so a crossfade can't swap a pair midway.
        let pair = beams.colorPair(to)
        let rig = beams.heads(count: count, palette: palette, pair: pair)
        let average = palette.reduce(SIMD3<Float>.zero, +) / Float(palette.count)
        // The vocal colour: the cover's accent, softened toward the whole palette;
        // nearly grey for a neutral cover, so silver light isn't muddied.
        var haze = palette[0] * 0.6 + average * 0.4
        if configuration.neutral { haze = haze * 0.3 + SIMD3(repeating: (haze * SIMD3(0.2126, 0.7152, 0.0722)).sum()) * 0.7 }
        let fill = min(1.2, beams.hazeFill * configuration.reactivity) * (configuration.neutral ? 0.7 : 1)
        let aspect = width / max(height, 1)
        let invCount = aspect / Float(count)
        func geom(_ i: Int, _ tint: SIMD4<Float>) -> SIMD4<Float> {
            let s = tint.w
            return SIMD4((Float(i) + 0.5) * invCount, s, -sqrtf(max(0, 1 - s * s)), 0)
        }
        let geometry: Heads = (
            geom(0, rig.tints.0), geom(1, rig.tints.1), geom(2, rig.tints.2), geom(3, rig.tints.3),
            geom(4, rig.tints.4), geom(5, rig.tints.5), geom(6, rig.tints.6), geom(7, rig.tints.7)
        )
        let floor = beams.floorHeads(count: count, palette: palette, pair: pair, aspect: aspect)
        return BeamUniforms(colors: Self.palette(palette),
                            motion: SIMD4(beams.haze, fill, configuration.strobe ? beams.flash : 0, configuration.glow),
                            size: SIMD4(width, height, Float(count), Float(2 * BeamRig.floorPairs(heads: count))),
                            haze: SIMD4(haze, configuration.neutral ? 1 : 0),
                            average: SIMD4(average, configuration.blur),
                            heads: rig.heads, tints: rig.tints, geometry: geometry,
                            floorHeads: floor.heads, floorTints: floor.tints)
    }

    func rainPaneUniforms(width: Float, height: Float) -> RainPaneUniforms {
        RainPaneUniforms(motion: SIMD4(rain.clock, rain.running, rain.amount, rain.jolt.position),
                         size: SIMD4(width, height, configuration.glow * (0.035 + 0.05 * rain.lead + 0.03 * rain.thump), 0),
                         light: SIMD4(rain.glint, configuration.strobe ? rain.flash : 0, configuration.blur, 0),
                         kicks: rain.kicks)
    }

    func rainUniforms(width: Float, height: Float) -> RainUniforms {
        let aspect = width / max(height, 1)
        // Pale covers keep their hue but not their lightness, or ten lamps of them wash the pane out
        // (a sea-blue cover averaged 0.23 in luma, over the 0.2 that keeps text readable).
        func linear(_ c: SIMD3<Float>) -> SIMD3<Float> {
            let l = SIMD3(powf(c.x, 2.2), powf(c.y, 2.2), powf(c.z, 2.2))
            return l * min(1, 0.25 / max((l * SIMD3(0.2126, 0.7152, 0.0722)).sum(), 0.01))
        }
        let light = (linear(themeTint(colors[0])), linear(colors[1]), linear(themeTint(colors[2])),
                     linear(colors[3]), linear(themeTint(colors[4])))
        let average = (light.0 + light.1 + light.2 + light.3 + light.4) / 5
        let glow = configuration.glow
        func lamp(_ i: Int) -> SIMD4<Float> {
            let l = RainMotion.lamps[i]
            // A few of them are cars: they cross the street and come round again.
            let span = aspect * 1.2
            var x = (l.x * span + rain.clock * l.drive).truncatingRemainder(dividingBy: span)
            if x < 0 { x += span }
            return SIMD4(x - 0.1 * aspect, l.y, l.tall, 0)
        }
        func tint(_ i: Int) -> SIMD4<Float> {
            let l = RainMotion.lamps[i]
            let color = i % 5 == 0 ? light.0 : i % 5 == 1 ? light.1 : i % 5 == 2 ? light.2 : i % 5 == 3 ? light.3 : light.4
            // Let the distant lamps follow stereo backing while the nearer
            // ones answer the kick. One in five still follows the lead.
            let pitch = i < 5 ? -rain.contour : rain.contour
            let level = 0.5 + rain.lead * (i % 5 == 2 ? 0.8 : 0.35) + 0.22 * pitch
                + (i < 5 ? 0.7 * rain.thump : 0.14 * rain.width)
                + 0.2 * sinf(rain.clock * l.rate + Float(i))
            return SIMD4(color * (level * l.level * glow), 0)
        }
        return RainUniforms(pane: rainPaneUniforms(width: width, height: height),
                            colors: (SIMD4(light.0, 1), SIMD4(light.1, 1), SIMD4(light.2, 1), SIMD4(light.3, 1), SIMD4(light.4, 1)),
                            pale: SIMD4(average * 0.5 + SIMD3(repeating: 0.5), 0),
                            lamps: (lamp(0), lamp(1), lamp(2), lamp(3), lamp(4), lamp(5), lamp(6), lamp(7), lamp(8), lamp(9)),
                            tints: (tint(0), tint(1), tint(2), tint(3), tint(4), tint(5), tint(6), tint(7), tint(8), tint(9)))
    }

    func highwayUniforms(width: Float, height: Float) -> HighwayUniforms {
        /// As linear light, and no brighter than `cap`: a pale cover keeps its hue, not its lightness.
        func light(_ c: SIMD3<Float>, cap: Float) -> SIMD4<Float> {
            let l = SIMD3(powf(c.x, 2.2), powf(c.y, 2.2), powf(c.z, 2.2))
            return SIMD4(l * min(1, cap / max((l * SIMD3(0.2126, 0.7152, 0.0722)).sum(), 0.01)), 1)
        }
        func blend(_ a: SIMD3<Float>, _ b: SIMD3<Float>, _ share: Float) -> SIMD3<Float> { a + (b - a) * share }
        /// A poster's ink: the colour pushed well away from its own grey, so a pale cover's hoarding isn't a grey box.
        func vivid(_ c: SIMD3<Float>) -> SIMD3<Float> {
            let grey = SIMD3<Float>(repeating: (c * SIMD3(0.2126, 0.7152, 0.0722)).sum())
            return simd_clamp(grey + (c - grey) * 2.4, .zero, .one)
        }
        let accent = themeTint(colors[0])
        let average = colors.reduce(SIMD3<Float>.zero, +) / Float(colors.count)
        // Head lamps stay white and tail lamps red, or it stops being a road. The
        // road's own lamps are sodium, a third turned to the cover's colour, and the
        // sky takes its glow from them; the hoarding is the cover's colours alone.
        let c = highway.cars
        return HighwayUniforms(colors: (light(blend(SIMD3(1, 0.97, 0.9), average, 0.12), cap: 1),
                                        light(blend(SIMD3(1, 0.1, 0.05), accent, 0.15), cap: 1),
                                        light(blend(SIMD3(1, 0.68, 0.36), accent, 0.35), cap: 0.8),
                                        light(SIMD3(1, 0.6, 0.1), cap: 1),
                                        light(vivid(accent), cap: 0.4), light(vivid(colors[1]), cap: 0.4)),
                               motion: SIMD4(rain.clock, highway.level, highway.brake, highway.beacon),
                               // The root of the glow setting: taken whole, 200% put so much light in the lamps that
                               // what the wet glass spread of it lay over the whole frame as a brown haze.
                               size: SIMD4(width, height, sqrtf(configuration.glow), 0),
                               cars: (c[0], c[1], c[2], c[3], c[4], c[5], c[6], c[7], c[8], c[9]))
    }

    /// How far out of focus the street is drawn, as a share of the picture's
    /// height: the blur setting, where 1 is a car that is still a car.
    /// Never quite sharp: with the pane clear a lamp still wants a little body, or it is a dot.
    var defocus: Float { 0.0045 + 0.0065 * powf(configuration.blur, 1.4) }

    /// Vividness pushes each colour away from (or toward) its own grey.
    private static func prepare(_ colors: [RGB], vividness: Float) -> [SIMD3<Float>] {
        let source = colors.isEmpty ? CoverColorExtractor.shades(of: .fallback) : colors
        return (0..<CoverColorExtractor.paletteSize).map { i in
            let c = source[i % source.count]
            let rgb = SIMD3<Float>(Float(c.r), Float(c.g), Float(c.b))
            let grey = SIMD3<Float>(repeating: (rgb * SIMD3(0.2126, 0.7152, 0.0722)).sum())
            return simd_clamp(grey + (rgb - grey) * vividness, .zero, .one)
        }
    }

    private static func palette(_ c: [SIMD3<Float>]) -> Palette {
        (SIMD4(c[0], 1), SIMD4(c[1], 1), SIMD4(c[2], 1), SIMD4(c[3], 1), SIMD4(c[4], 1))
    }
}

/// Fluid: ink in water that moves only as the music does. The current's pace
/// follows the song's loudness over a couple of seconds, so it never lurches;
/// the bass breathes the whole field in from the centre and out again (kicks
/// make it swell, never jolt); kicks and energy brighten the glow on the
/// brightest ink; vocals fill the ink out and the highs bring up fine strands.
struct FluidMotion {
    private(set) var flow: Float = 0
    private(set) var glow: Float = 0
    /// The bass breath: 0 at rest, about 1 on a full kick.
    private(set) var breath = Spring()
    /// The voice or lead, filling the ink.
    private(set) var body: Float = 0
    private(set) var contour: Float = 0
    private(set) var harmony: Float = 0
    /// Stereo spread moves the pools apart without changing the flow clock.
    private(set) var width: Float = 0
    /// The highs, sharpening the strands.
    private(set) var detail: Float = 0
    private var pace: Float = 0
    private var swell: Float = 0

    mutating func receive(_ pulse: BeatDetector.Pulse, configuration: BackgroundConfiguration) {
        if pulse.kick > 0 { swell = max(swell, min(1.2, pulse.kick * configuration.reactivity)) }
    }

    mutating func step(by dt: Float, pulse: BeatDetector.Pulse, configuration: BackgroundConfiguration, momentum: Float = 1) {
        let react = configuration.reactivity
        pace += (pulse.energy - pace) * BeatDetector.rate(dt, 1.5)
        flow += dt * momentum * configuration.speed * (0.35 + 0.65 * min(1, pace * react))
        swell *= expf(-dt / 0.3)
        // Critically damped: the field swells and settles without wobbling.
        let depth = configuration.punch * react * (0.45 * pulse.bass + 0.7 * swell)
        breath.step(toward: min(1.5, depth), frequency: 1.3, damping: 1, dt: dt)
        let target = configuration.glow * min(1.4, react * (0.3 * pulse.energy + 0.45 * swell + 0.15 * pulse.bass))
        glow += (target - glow) * BeatDetector.rate(dt, target > glow ? 0.08 : 0.4)
        body += (min(1, pulse.lead * react) - body) * BeatDetector.rate(dt, 0.2)
        contour += (pulse.contour * min(1, react) - contour) * BeatDetector.rate(dt * momentum, 0.08)
        harmony += (min(1, pulse.harmony * react) - harmony) * BeatDetector.rate(dt * momentum, 0.42)
        width += (min(1, pulse.width * react) - width) * BeatDetector.rate(dt, 0.45)
        detail += (min(1, pulse.high * react) - detail) * BeatDetector.rate(dt, 0.3)
    }
}

/// Rain on a window: how hard it rains follows the song's loudness over a
/// second or so, and the drops run faster with it. A kick lands a few heavy
/// drops and shakes the pane, the voice swells the lamps beyond the glass, and
/// the hats glint on the drops. Nothing here flashes unless the strobe setting
/// is on, which for rain means lightning: a long way off, at once where the
/// song steps up, and otherwise every ten seconds or so, on a hit if the
/// music offers one.
struct RainMotion {
    /// Seconds of rain so far, at the speed setting: the sitting drops' lives,
    /// the lamps' drift and the haze's.
    private(set) var clock: Float = 0
    /// The running drops' clock, in cells fallen.
    private(set) var running: Float = 0
    /// 0.38 in silence: a quiet song is what this is for, and it should still
    /// be raining on it. 1 is a downpour.
    private(set) var amount: Float = 0.4
    /// The pane, as a share of its height: a kick knocks it and it rings out.
    private(set) var jolt = Spring()
    private(set) var lead: Float = 0
    private(set) var contour: Float = 0
    private(set) var width: Float = 0
    /// The kick, on the lamps and the haze. It swells in over a few frames:
    /// taken at once it stepped the whole frame's light by 0.022 on a kick.
    private(set) var thump: Float = 0
    private var struck: Float = 0
    /// The hats, on the drops.
    private(set) var glint: Float = 0
    /// Lightning as drawn now: two strokes a tenth of a second apart, then an
    /// afterglow. Two flashes a strike, so strikes five seconds apart stay far
    /// inside three flashes a second (WCAG 2.3.1).
    private(set) var flash: Float = 0
    /// Strikes so far.
    private(set) var strikes = 0
    private var sinceStrike: Float = 0
    private var strength: Float = 0
    /// How long the storm waits for its next strike: about 14 s through a
    /// quiet passage, about 8 through a loud one, never the same twice.
    private var wanted: Float = 8
    private var state: UInt32 = 0x2545_F491
    /// Seconds between strikes at the least.
    static let strikeInterval: Float = 5
    /// How long a strike that is due waits for a hit in the music to land on.
    static let patience: Float = 3
    /// The last three heavy drops' landings: age, seed, strength, spare.
    private(set) var kicks: Kicks = (.zero, .zero, .zero)
    private var pace: Float = 0
    private var landed = 0

    /// Where each lamp stands (as a share of the street, and of the height), its
    /// half height, how fast it drives, how bright it is and how fast it wavers.
    static let lamps: [(x: Float, y: Float, tall: Float, drive: Float, level: Float, rate: Float)] = (0..<10).map { i in
        func hash(_ n: Float) -> Float { let x = sinf(n * 127.1) * 43758.5453; return x - x.rounded(.down) }
        let fi = Float(i)
        return (hash(fi * 1.3 + 0.7), 0.2 + 0.45 * hash(fi * 2.9 + 4), 0.1 + 0.09 * hash(fi * 4.4),
                hash(fi * 8.7) > 0.55 ? (hash(fi * 5.1) - 0.5) * 0.06 : 0, 0.5 + 0.8 * hash(fi * 6.1), 0.6 + 2 * hash(fi))
    }

    mutating func receive(_ pulse: BeatDetector.Pulse, configuration: BackgroundConfiguration) {
        let react = configuration.reactivity
        if pulse.kick > 0 {
            let strength = min(1.2, pulse.kick * react)
            struck = max(struck, strength)
            // 0.09 of the height a second is a pane that shivers by a point or two, not one that moves.
            jolt.velocity -= 0.09 * strength * configuration.punch
            if strength * configuration.punch > 0.35 {
                landed += 1
                kicks = (SIMD4(0, Float(landed % 97), min(1.2, strength * configuration.punch), 0), kicks.0, kicks.1)
            }
        }
        if pulse.hat > 0 { glint = max(glint, min(1, pulse.hat * react)) }
        // The storm keeps its own time, and the music says when within it: at once where the
        // song steps up (a chorus coming in, a drop), otherwise on the next hit once a strike is
        // due, and without one after a few seconds more. It used to need a strong kick and a loud
        // song every time, and the owner sat through whole songs without a single strike; a song
        // with no drums, which is what Rain is for, could never have had one.
        // Patience can place lightning over a drumless phrase, never in silence.
        guard configuration.strobe, pulse.energy > 0.005 || pulse.mid > 0.03 || pulse.bass > 0.03 else { return }
        let steppedUp = pulse.lift > 0.68 && sinceStrike >= Self.strikeInterval
        let hit = pulse.beat > 0 || pulse.kick > 0.2 || pulse.snare > 0.3
        if steppedUp || (sinceStrike >= wanted && (hit || sinceStrike >= wanted + Self.patience)) {
            sinceStrike = 0
            strikes += 1
            strength = 0.7 + 0.3 * BeatDetector.smoothstep(0.5, 0.9, pulse.lift)
            state ^= state << 13; state ^= state >> 17; state ^= state << 5
            let chance = Float(state & 0xFFFF) / 65536
            wanted = max(Self.strikeInterval + 0.5, (14 - 6 * min(1, pace * react)) * (0.7 + 0.6 * chance))
        }
    }

    mutating func step(by dt: Float, pulse: BeatDetector.Pulse, configuration: BackgroundConfiguration, momentum: Float = 1) {
        let react = configuration.reactivity
        pace += (pulse.energy - pace) * BeatDetector.rate(dt, 1.5)
        let loud = min(1, pace * react)
        let rain = min(1, 0.88 * loud + 0.26 * min(1, pulse.texture * react))
        amount += (0.38 + 0.62 * rain - amount) * BeatDetector.rate(dt, 0.8)
        clock += dt * momentum * configuration.speed
        running += dt * momentum * configuration.speed * (0.1 + 0.5 * loud)
        jolt.step(toward: 0, frequency: 4.8, damping: 0.57, dt: dt)
        struck *= expf(-dt / 0.15)
        thump += (struck - thump) * BeatDetector.rate(dt, struck > thump ? 0.05 : 0.12)
        glint *= expf(-dt / 0.06)
        lead += (min(1, pulse.lead * react) - lead) * BeatDetector.rate(dt, 0.25)
        contour += (pulse.contour * min(1, react) - contour) * BeatDetector.rate(dt, 0.32)
        width += (min(1, pulse.width * react) - width) * BeatDetector.rate(dt, 0.35)
        sinceStrike += dt
        flash = sinceStrike < 1.5 ? strength * expf(-sinceStrike / 0.28) * (sinceStrike > 0.09 && sinceStrike < 0.16 ? 0.25 : 1) : 0
        kicks.0.x += dt
        kicks.1.x += dt
        kicks.2.x += dt
    }
}

/// Highway: the road beyond Rain's pane. Four lanes of traffic that thickens
/// and speeds up with the song's loudness; every tail lamp flares on a kick,
/// as a queue brakes together; the road's lamps rise a little with the voice;
/// and the red lamps on the masts behind keep the beat. The pane itself is
/// `RainMotion`, unchanged.
struct HighwayMotion {
    /// Per car: x along the road in picture heights (0 is the window's left
    /// edge), lane (0 nearest), kind (0 saloon, 1 estate, 2 van, 3 lorry), seed.
    /// Far lanes first, which is the order they are drawn in.
    private(set) var cars: [SIMD4<Float>]
    /// 1 at rest, up to 2.2 on a full kick with the punch setting at 1.
    private(set) var brake: Float = 1
    private(set) var level: Float = 0.8
    private(set) var beacon: Float = 0
    private var struck: Float = 0
    private var flare: Float = 0
    private var pace: Float = 0
    private var state: UInt32 = 0x9E37_79B9
    /// The stretch the cars travel before they come round again: wider than any window.
    static let span: Float = 2.6
    static let margin: Float = 0.5
    /// Lanes 0 and 1 run right, 2 and 3 left. The far ones look slower because
    /// they are smaller; the two by the median are the fast lanes. One pace to
    /// a lane, so nobody drives through the car in front.
    static let lanePace: [Float] = [0.9, 1.2 * 0.92, 1.15 * 0.8, 0.9 * 0.74]
    /// The least room between two cars in a lane, nose to nose.
    static let headway: Float = 0.45

    init() {
        let lanes: [Float] = [3, 3, 2, 2, 2, 1, 1, 1, 0, 0]
        var placed: [SIMD4<Float>] = []
        var inLane: [Float: Float] = [:]
        var state: UInt32 = 0x1234_5678
        func random() -> Float {
            state ^= state << 13; state ^= state >> 17; state ^= state << 5
            return Float(state & 0xFFFF) / 65536
        }
        for (i, lane) in lanes.enumerated() {
            // Spread along the road, a headway and more apart; a lorry in each slow lane.
            let x = (inLane[lane] ?? -Self.margin + random()) + Self.headway + random() * 0.9
            inLane[lane] = x
            placed.append(SIMD4(x, lane, i == 1 || i == 8 ? 3 : Float(Int(random() * 3)), random()))
        }
        cars = placed
    }

    private mutating func random() -> Float {
        state ^= state << 13; state ^= state >> 17; state ^= state << 5
        return Float(state & 0xFFFF) / 65536
    }

    mutating func receive(_ pulse: BeatDetector.Pulse, configuration: BackgroundConfiguration) {
        if pulse.kick > 0 { struck = max(struck, min(1.2, pulse.kick * configuration.reactivity) * configuration.punch) }
    }

    mutating func step(by dt: Float, pulse: BeatDetector.Pulse, configuration: BackgroundConfiguration, clock: Float,
                       momentum: Float = 1) {
        let react = configuration.reactivity
        // A busy groove carries traffic even between kicks. All cars in
        // each lane still travel at one pace, so spacing stays intact.
        let rhythm = pulse.groove * min(1, pulse.energy * 2.5)
        pace += (min(1, pulse.energy * 0.92 + 0.23 * rhythm) - pace) * BeatDetector.rate(dt, 1.5)
        let loud = min(1, pace * react)
        let speed = momentum * configuration.speed * (0.1 + 0.22 * loud)
        for i in cars.indices {
            let lane = Int(cars[i].y), ahead: Float = lane < 2 ? 1 : -1
            cars[i].x += ahead * speed * Self.lanePace[lane] * dt
            // Off the far end: round again, behind whoever is already waiting to come on in
            // that lane, and further back the quieter the song is, so a quiet road is an empty one.
            guard ahead > 0 ? cars[i].x > Self.span + Self.margin : cars[i].x < -Self.margin else { continue }
            var entry: Float = ahead > 0 ? -Self.margin : Self.span + Self.margin
            for j in cars.indices where j != i && Int(cars[j].y) == lane {
                entry = ahead > 0 ? min(entry, cars[j].x - Self.headway) : max(entry, cars[j].x + Self.headway)
            }
            cars[i].x = entry - ahead * random() * (0.2 + 1.4 * (1 - loud))
            cars[i].w = random()
            if cars[i].z < 2.5 { cars[i].z = Float(Int(random() * 3)) }
        }
        // The flare swells in over a few frames, as Rain's lamps do, so a kick never steps the frame's light.
        struck *= expf(-dt / 0.15)
        flare += (struck - flare) * BeatDetector.rate(dt, struck > flare ? 0.05 : 0.12)
        brake = 1 + flare
        let lights = min(1, (pulse.lead + 0.42 * pulse.harmony) * react)
        level += (0.8 + 0.3 * lights - level) * BeatDetector.rate(dt, 0.25)
        // A beacon is lit for a quarter of every other beat; with no tempo found, about once in two seconds.
        let turn = pulse.tempo > 0 ? pulse.beats / 2 : clock * 0.55
        let phase = turn - turn.rounded(.down)
        beacon = BeatDetector.smoothstep(0, 0.04, phase) * (1 - BeatDetector.smoothstep(0.2, 0.28, phase))
    }
}
