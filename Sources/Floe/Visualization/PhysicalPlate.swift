import Foundation
import simd

struct PhysicalPlate {
    static let thickness: Float = 0.0008
    static let density: Float = 2700
    static let youngModulus: Float = 69e9
    static let poissonRatio: Float = 0.33
    static let quality: Float = 60
    static let gravity: Float = 9.81
    static let fullScaleForce: Float = 12
    static let gridSide = 192

    static func side(size: Float) -> Float { 0.40 / size }

    static func frequencyUnit(size: Float) -> Float {
        let length = side(size: size)
        let rigidity = youngModulus * thickness * thickness * thickness / (12 * (1 - poissonRatio * poissonRatio))
        return .pi / (2 * length * length) * sqrtf(rigidity / (density * thickness))
    }

    struct Mode {
        var shape = SIMD4<Float>.zero
        var response = SIMD4<Float>.zero
    }

    struct Wave {
        var modes = InlineArray<3, Mode>(repeating: Mode())
        var drive = SIMD4<Float>.zero
    }

    struct Uniforms {
        var waves: InlineArray<6, Wave>
        var plate: SIMD4<Float>
        var state: SIMD4<Float>
        var contacts: SIMD4<Float>
    }

    private(set) var waves = InlineArray<6, Wave>(repeating: Wave())
    private var target = SIMD8<Float>.zero
    private var amplitude = SIMD8<Float>.zero
    private var phase = SIMD8<Float>.zero
    private(set) var energy: Float = 0

    private static func coupling(offCenter: Bool) -> InlineArray<35, SIMD2<Float>> {
        var shapes = InlineArray<35, SIMD2<Float>>(repeating: .zero)
        for index in 1..<shapes.count {
            if offCenter {
                let angle = Float(index) * .pi
                shapes[index] = SIMD2(sinf(0.37 * angle), sinf(0.43 * angle))
            } else if !index.isMultiple(of: 2) {
                shapes[index] = SIMD2(repeating: index % 4 == 1 ? 1 : -1)
            }
        }
        return shapes
    }

    private static func response(to pitch: Float, unit: Float, coupling: borrowing InlineArray<35, SIMD2<Float>>) -> Wave {
        var wave = Wave()
        wave.drive = SIMD4(0, 0, 1 / (2 * .pi * pitch), pitch)
        let last = min(coupling.count - 1, Int(sqrtf(pitch / unit)) + 4)
        for upper in 1...last {
            let first = coupling[upper]
            if first == .zero { continue }
            for lower in 1...upper {
                let second = coupling[lower]
                if second == .zero { continue }
                let natural = unit * Float(lower * lower + upper * upper)
                let ratio = natural / pitch
                let stiffness = ratio * ratio - 1, loss = ratio / quality
                let inverse = 1 / (stiffness * stiffness + loss * loss)
                let direct = second.x * first.y
                let swapped: Float = lower == upper ? 0 : first.x * second.y
                let power = (direct * direct + swapped * swapped) * inverse
                var slot = wave.modes.count - 1
                guard power > wave.modes[slot].response.z else { continue }
                while slot > 0, power > wave.modes[slot - 1].response.z {
                    wave.modes[slot] = wave.modes[slot - 1]
                    slot -= 1
                }
                wave.modes[slot] = Mode(shape: SIMD4(Float(lower), Float(upper), direct, swapped),
                                        response: SIMD4(stiffness * inverse, -loss * inverse, power, natural))
            }
        }
        return wave
    }

    mutating func receive(_ partials: Partials, configuration: BackgroundConfiguration) {
        let length = Self.side(size: configuration.figureSize)
        let modalMass = Self.density * Self.thickness * length * length / 4
        let unit = Self.frequencyUnit(size: configuration.figureSize)
        let coupling = Self.coupling(offCenter: configuration.offCenterDrive)
        var matches = SIMD8<Int32>(repeating: -1)
        var used = 0
        target = .zero
        for index in 0..<Partials.count {
            let pitch = partials.frequency[index]
            guard Partials.range.contains(pitch), partials.amplitude[index] > 0 else { continue }
            var nearest = -1, distance = max(4, pitch * 0.015)
            for slot in 0..<waves.count where used & (1 << slot) == 0 {
                let delta = abs(waves[slot].drive.w - pitch)
                if delta < distance { nearest = slot; distance = delta }
            }
            if nearest >= 0 {
                matches[index] = Int32(nearest)
                used |= 1 << nearest
            }
        }
        for index in 0..<Partials.count {
            let pitch = partials.frequency[index]
            guard Partials.range.contains(pitch), partials.amplitude[index] > 0 else { continue }
            var slot = Int(matches[index])
            if slot < 0 {
                for candidate in 0..<waves.count where used & (1 << candidate) == 0 {
                    if slot < 0 || amplitude[candidate] < amplitude[slot] { slot = candidate }
                }
                used |= 1 << slot
                amplitude[slot] = 0
                phase[slot] = 0
            }
            let level = min(1, partials.amplitude[index] * sqrtf(1000 / pitch))
            target[slot] = level * Self.fullScaleForce / modalMass
            waves[slot] = Self.response(to: pitch, unit: unit, coupling: coupling)
        }
    }

    mutating func step(by dt: Float) {
        var power: Float = 0
        for slot in 0..<waves.count {
            let pitch = waves[slot].drive.w
            guard pitch > 0 else { continue }
            let strongest = waves[slot].modes[0].response
            let decay = expf(-Float.pi * strongest.w * dt / Self.quality)
            amplitude[slot] = target[slot] + (amplitude[slot] - target[slot]) * decay
            if target[slot] == 0, amplitude[slot] < 0.0001 {
                waves[slot] = Wave()
                amplitude[slot] = 0
                continue
            }
            phase[slot] = (phase[slot] + pitch * dt).truncatingRemainder(dividingBy: 1)
            let angle = 2 * Float.pi * phase[slot]
            waves[slot].drive.x = amplitude[slot] * cosf(angle)
            waves[slot].drive.y = amplitude[slot] * sinf(angle)
            power += amplitude[slot] * amplitude[slot] * strongest.z
        }
        let strength = sqrtf(power) / Self.gravity
        energy += (strength / (strength + 8) - energy) * BeatDetector.rate(dt, 0.15)
    }
}

extension BackgroundAnimator {
    func physicalUniforms(width: Float, height: Float, dt: Float, grains: Int, continuing: Int) -> PhysicalPlate.Uniforms {
        let length = PhysicalPlate.side(size: configuration.figureSize)
        let span = SIMD2(width, height) / max(width, height) * 0.94
        let grid = Float(PhysicalPlate.gridSide)
        let densityScale = grid * grid * span.x * span.y / (2 * 256 * Float(grains))
        let rotation = Float(elapsed.truncatingRemainder(dividingBy: 1024)) * 58.25
        return PhysicalPlate.Uniforms(waves: physicalPlate.waves,
                                      plate: SIMD4(span.x, span.y, length, PhysicalPlate.gravity),
                                      state: SIMD4(Float(grains), min(0.05, dt * configuration.speed) * momentum,
                                                   configuration.reactivity, Float(continuing)),
                                      contacts: SIMD4(grid, densityScale, cosf(rotation), sinf(rotation)))
    }
}
