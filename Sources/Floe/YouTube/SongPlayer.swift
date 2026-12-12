import AVFoundation
import CFloeCore
import Synchronization
import os

/// Plays downloaded songs through Tint's own output: the decoder fills the
/// ring, Core Audio's thread plays from it through the equalizer and hands the
/// same samples to the analysis, as the tap on Soloist does for Spotify.
@MainActor
final class SongPlayer {
    var onEvent: ((SongDecoder.Event) -> Void)?

    private let decoder: SongDecoder
    private let playing = PlayFlag()
    private let queue = DispatchQueue(label: "com.antonchurchyn.floe.song-decoder", qos: .userInitiated)
    private var timer: DispatchSourceTimer?
    private var engine: AVAudioEngine?
    private var unit: AVAudioUnitEQ?
    private var sampleRate: Double = 44_100
    private var wantsRunning = false
    private nonisolated(unsafe) var configObserver: NSObjectProtocol?
    private let log = Logger(subsystem: "com.antonchurchyn.floe", category: "youtube")

    /// Linear gain.
    var volume: Float = 1 {
        didSet { engine?.mainMixerNode.outputVolume = volume }
    }

    var equalizer = Equalizer() {
        didSet { if let unit, equalizer != oldValue { SongOutput.apply(equalizer, to: unit, sampleRate: sampleRate) } }
    }

    init() {
        let relay = Relay()
        decoder = SongDecoder(notify: Self.notifier(relay))
        relay.deliver = { [weak self] event in self?.onEvent?(event) }
    }

    deinit {
        if let configObserver { NotificationCenter.default.removeObserver(configObserver) }
    }

    var isPlaying: Bool { wantsRunning }
    var position: (token: Int, ms: Double, durationMs: Double)? { decoder.position }

    /// Starts a song from a file, in place of the one playing.
    func start(_ url: URL, token: Int, atMs: Double = 0, playing: Bool = true) throws {
        let rate = try decoder.start(url, token: token, atMs: atMs)
        if rate != sampleRate || engine == nil { rebuild(sampleRate: rate) }
        floe_reset_analysis()
        decoder.fill()
        if playing { play() } else { pause() }
    }

    func queueNext(_ url: URL, token: Int) { decoder.queueNext((url, token)) }
    func cancelNext() { decoder.queueNext(nil) }

    func play() {
        guard decoder.position != nil else { return }
        wantsRunning = true
        playing.value.store(true, ordering: .releasing)
        startEngine()
        runTimer(true)
        topUpSoon()
    }

    func pause() {
        wantsRunning = false
        playing.value.store(false, ordering: .releasing)
        engine?.pause()
        runTimer(false)
    }

    func seek(toMs ms: Double) {
        decoder.seek(toMs: ms)
        floe_reset_analysis()
        topUpSoon()
    }

    func stop() {
        pause()
        decoder.stop()
    }

    // MARK: - The decoder's clock

    /// Ten times a second while playing, and never otherwise.
    private func runTimer(_ on: Bool) {
        if on, timer == nil {
            let timer = Self.makeTimer(on: queue, filling: decoder)
            timer.resume()
            self.timer = timer
        } else if !on, let timer {
            timer.cancel()
            self.timer = nil
        }
    }

    /// Built here, outside the main actor: the timer's handler isn't declared
    /// `@Sendable`, so one written in a main-actor method would be taken for
    /// main-actor code and trap when the queue calls it.
    private nonisolated static func makeTimer(on queue: DispatchQueue, filling decoder: SongDecoder) -> DispatchSourceTimer {
        let timer = DispatchSource.makeTimerSource(queue: queue)
        timer.schedule(deadline: .now(), repeating: .milliseconds(100), leeway: .milliseconds(20))
        timer.setEventHandler { decoder.fill() }
        return timer
    }

    /// After a start or a seek the render thread first has to let go of the old
    /// sound; these turns fill the ring right behind it instead of a tick later.
    private func topUpSoon() {
        for delay in [0, 15, 40] {
            queue.asyncAfter(deadline: .now() + .milliseconds(delay)) { [decoder] in decoder.fill() }
        }
    }

    // MARK: - The output

    private func startEngine() {
        guard let engine, !engine.isRunning else { return }
        do {
            engine.prepare()
            try engine.start()
        } catch {
            log.error("Song output failed to start: \(error.localizedDescription, privacy: .public)")
        }
    }

    private func rebuild(sampleRate: Double) {
        if let configObserver { NotificationCenter.default.removeObserver(configObserver) }
        engine?.stop()
        let engine = AVAudioEngine()
        let unit = SongOutput.build(engine, ring: decoder.ring, playing: playing, sampleRate: sampleRate, analysis: floe_push_analysis)
        SongOutput.apply(equalizer, to: unit, sampleRate: sampleRate)
        engine.mainMixerNode.outputVolume = volume
        // New headphones stop the engine; go on if a song was playing.
        configObserver = NotificationCenter.default.addObserver(
            forName: .AVAudioEngineConfigurationChange, object: engine, queue: .main
        ) { [weak self] _ in
            MainActor.assumeIsolated {
                guard let self, self.wantsRunning else { return }
                self.startEngine()
            }
        }
        self.engine = engine
        self.unit = unit
        self.sampleRate = sampleRate
        // The analysis is told the rate of what it is handed, as the tap on Soloist tells it.
        AnalysisInput.shared.sampleRate.store(Int(sampleRate), ordering: .relaxed)
    }

    /// Carries the decoder's events from its queue to the main actor, in order.
    private final class Relay: @unchecked Sendable {
        @MainActor var deliver: ((SongDecoder.Event) -> Void)?
        nonisolated init() {}
    }

    private nonisolated static func notifier(_ relay: Relay) -> @Sendable (SongDecoder.Event) -> Void {
        { event in
            DispatchQueue.main.async {
                MainActor.assumeIsolated { relay.deliver?(event) }
            }
        }
    }
}
