import Foundation
import simd

struct MusicalTheme: Equatable, Sendable {
    enum Section: Sendable { case unknown, verse, chorus }

    var motif = 0
    var lagBlocks = 0
    var section = Section.unknown
}

struct SongMemory {
    private typealias Chroma = SIMD16<Float>
    private struct Block {
        var notes = Chroma.zero
        var profile = Chroma.zero
        var energy: Float = 0
        var support: Float = 0
        var mean: Float = 0
        var strongest = -1
        var motif = 0
        var steps = SIMD4<UInt64>.zero

        func distance(from original: Block, also recent: Block) -> Float {
            let difference = 1 - max((recent.profile * profile).sum(), (original.profile * profile).sum())
            let novel = steps & ~(recent.steps | original.steps)
            let order = min(3, novel[0].nonzeroBitCount + novel[1].nonzeroBitCount + novel[2].nonzeroBitCount)
            return max(difference, Float(order) * 0.09)
        }
    }

    private static let capacity = 2048
    private static let phrase = 12
    private var history = [Block](repeating: Block(), count: capacity)
    private var end = 0
    private var uninterrupted = 0
    private var ticks = 0
    private var silence = 0
    private var pending = Block()
    private var candidate = 0
    private var proposed = MusicalTheme.Section.unknown
    private var anchor = Block()
    private var age = 0
    private(set) var theme = MusicalTheme()

    mutating func interrupt() {
        ticks = 0
        uninterrupted = 0
        silence = 0
        pending = Block()
        candidate = 0
        proposed = .unknown
        theme = MusicalTheme()
    }

    mutating func listen(_ tones: Partials, powers: SIMD8<Float>, centre: SIMD8<Float>, level: Float, energy: Float) {
        silence = level == 0 ? silence + 1 : 0
        if silence == 30 { interrupt(); return }
        pending.energy += energy / 10
        let total = (tones.amplitude * tones.amplitude).sum() + tones.rest * tones.rest
        if level > 0.04, total > 1e-10 {
            for index in 0..<Partials.count {
                let pitch = tones.frequency[index]
                let share = powers[index] / total
                guard (220...3000).contains(pitch), share > 0.025 else { continue }
                let support = share * min(1, (pitch - 200) / 200)
                pending.support += support
                let weight = support * (0.22 + 0.78 * centre[index])
                let semitones = 12 * log2f(pitch / 110)
                let lower = Int(semitones)
                let fraction = semitones - Float(lower)
                pending.notes[lower % 12] += weight * (1 - fraction)
                pending.notes[(lower + 1) % 12] += weight * fraction
            }
        }
        ticks += 1
        guard ticks == 10 else { return }
        ticks = 0
        finishBlock()
        pending = Block()
    }

    private func block(_ offset: Int) -> Block {
        history[(end - 1 - offset) & (Self.capacity - 1)]
    }

    private mutating func finishBlock() {
        let norm = sqrtf((pending.notes * pending.notes).sum())
        if pending.support >= 0.55, norm > 0.13 {
            pending.notes /= norm
            var best = 0
            for note in 1..<12 where pending.notes[note] > pending.notes[best] { best = note }
            pending.strongest = best
        } else {
            pending.notes = .zero
        }
        let slot = end & (Self.capacity - 1)
        history[slot] = pending
        end += 1
        uninterrupted += 1
        guard uninterrupted >= Self.phrase else { return }

        var profile = Chroma.zero
        var mean: Float = 0, changes = 0, voiced = 0, classes = 0
        var last = Chroma.zero, previous = -1
        var steps = SIMD4<UInt64>.zero
        for offset in 0..<Self.phrase {
            let sample = block(offset)
            mean += sample.energy
            guard sample.strongest >= 0 else { continue }
            if voiced > 0, (sample.notes * last).sum() < 0.6 {
                changes += 1
                let step = sample.strongest * 12 + previous
                steps[step / 64] |= 1 << (step % 64)
            }
            previous = sample.strongest
            last = sample.notes
            profile += last
            classes |= 1 << sample.strongest
            voiced += 1
        }
        history[slot].mean = mean / Float(Self.phrase)
        history[slot].steps = steps
        history[slot].profile = profile / max(0.001, sqrtf((profile * profile).sum()))
        guard voiced >= 9, changes >= 3, classes.nonzeroBitCount >= 3, silence < 10 else {
            candidate = 0
            proposed = .unknown
            theme = MusicalTheme()
            return
        }

        let match = bestLag()
        let current = block(0)
        if match > 0, abs(match - candidate) <= 1, let section = contrast(at: match) {
            if theme.lagBlocks != match { theme.section = .unknown }
            if proposed == section { theme.section = section }
            proposed = section
            theme.motif = block(match).motif
            theme.lagBlocks = match
            anchor = current
            age = 0
        } else {
            proposed = .unknown
            theme.section = .unknown
            theme.lagBlocks = 0
            if theme.motif == 0 || (age >= 15 && current.distance(from: anchor, also: anchor) > 0.24) {
                theme.motif = theme.motif == 0 ? 1 + previous : 1 + (theme.motif + 4) % 12
                anchor = current
                age = 0
            }
        }
        candidate = match
        age += 1
        history[slot].motif = theme.motif
    }

    private func bestLag() -> Int {
        let oldest = min(Self.capacity, end) - Self.phrase
        guard oldest >= 2 * Self.phrase else { return 0 }
        var best = 0
        var error: Float = 2.85
        for lag in (2 * Self.phrase)...oldest where block(lag).motif != 0 {
            var cost: Float = 0
            for offset in 0..<Self.phrase {
                let now = block(offset), then = block(lag + offset)
                cost += now.strongest < 0 && then.strongest < 0 ? 0.4 : 1 - (now.notes * then.notes).sum()
                if cost > 3.2 { break }
            }
            if lag == theme.lagBlocks, cost < 3.2 { return lag }
            if cost < error { best = lag; error = cost }
        }
        return best
    }

    private func contrast(at lag: Int) -> MusicalTheme.Section? {
        let recent = block(0), original = block(lag)
        var best: Float = 0.24
        var section: MusicalTheme.Section?
        for offset in stride(from: Self.phrase, through: lag - Self.phrase, by: 3) {
            let other = block(offset)
            guard other.mean > 0.08 else { continue }
            let difference = other.distance(from: original, also: recent)
            guard difference > 0.12 else { continue }
            let low = min(original.mean, recent.mean) - other.mean
            let high = max(original.mean, recent.mean) - other.mean
            let contrast = difference + max(0, low, -high)
            guard contrast > best else { continue }
            best = contrast
            section = low > 0.033 ? .chorus : high < -0.033 ? .verse : .unknown
        }
        return section
    }
}
