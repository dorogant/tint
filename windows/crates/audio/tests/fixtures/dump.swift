// Plays the sounds exported by tint-audio's `swift_parity` test to the Mac app's
// SpectrumAnalyzer and writes every frame as JSON.
//   dump <directory with .f32 and .steps> <output directory> <every> [precise]
// `every` thins the bands and levels to every so-manyth frame; `precise` writes
// each number in full instead of to six figures.
import Foundation

let arguments = CommandLine.arguments
guard arguments.count >= 4, let every = Int(arguments[3]), every > 0 else {
    print("usage: dump <signals> <output> <every> [precise]")
    exit(2)
}
let input = URL(fileURLWithPath: arguments[1]), output = URL(fileURLWithPath: arguments[2])
let precise = arguments.count > 4 && arguments[4] == "precise"
try FileManager.default.createDirectory(at: output, withIntermediateDirectories: true)

func text(_ value: Float) -> String {
    precondition(value.isFinite, "the analyzer produced a value that is not a number")
    if value == 0 { return "0" }
    return precise ? "\(value)" : String(format: "%.6g", value)
}

func list(_ values: [Float]) -> String {
    "[" + values.map(text).joined(separator: ",") + "]"
}

let names = try FileManager.default.contentsOfDirectory(atPath: input.path)
    .filter { $0.hasSuffix(".steps") }.map { String($0.dropLast(6)) }.sorted()
for name in names {
    let data = try Data(contentsOf: input.appendingPathComponent(name + ".f32"))
    let samples = data.withUnsafeBytes { Array($0.bindMemory(to: Float.self)) }
    let steps = try String(contentsOf: input.appendingPathComponent(name + ".steps"), encoding: .utf8)
        .split(separator: "\n").map(String.init)
    let analyzer = SpectrumAnalyzer()!
    var rms: [Float] = [], layers: [Float] = [], frequency: [Float] = [], amplitude: [Float] = [], rest: [Float] = []
    var bands: [Float] = [], levels: [Float] = []
    var at = 0, frames = 0
    for step in steps {
        if step == "reset" {
            analyzer.reset()
            continue
        }
        let count = Int(step)!
        var left = [Float](repeating: 0, count: count), right = left
        for i in 0..<count {
            left[i] = samples[(at + i) * 2]
            right[i] = samples[(at + i) * 2 + 1]
        }
        at += count
        let frame = analyzer.process(left: left, right: right, count: count)
        rms.append(frame.rms)
        let l = frame.layers
        layers += [l.bass, l.lowMid, l.mid, l.high, l.lead, l.kick, l.snare, l.hat, l.beats, l.tempo, l.confidence]
        for i in 0..<Partials.count {
            frequency.append(frame.partials.frequency[i])
            amplitude.append(frame.partials.amplitude[i])
        }
        rest.append(frame.partials.rest)
        if frames % every == 0 {
            bands += frame.bands
            levels += frame.levels
        }
        frames += 1
    }
    let json = """
        {"frames":\(frames),"every":\(every),
        "rms":\(list(rms)),
        "layers":\(list(layers)),
        "frequency":\(list(frequency)),
        "amplitude":\(list(amplitude)),
        "rest":\(list(rest)),
        "bands":\(list(bands)),
        "levels":\(list(levels))}

        """
    try json.write(to: output.appendingPathComponent(name + ".json"), atomically: true, encoding: .utf8)
    print("\(name): \(frames) frames, \(json.utf8.count / 1024) KB")
}
