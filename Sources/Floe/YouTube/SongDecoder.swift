import AVFoundation
import Synchronization
import os

/// Sound decoded ahead of Core Audio's thread. One thread writes, the render
/// thread reads, and neither waits for the other or allocates.
///
/// Positions are frames counted since the ring was made and only grow, so the
/// frames played say where in a song the listener is.
final class PlaybackRing: @unchecked Sendable {
    /// 1.5 s at 44.1 kHz: enough that the decoder needs to top it up only ten times a second.
    static let capacity = 1 << 16
    private static let mask = capacity - 1
    private let left = UnsafeMutablePointer<Float>.allocate(capacity: capacity)
    private let right = UnsafeMutablePointer<Float>.allocate(capacity: capacity)
    private let written = Atomic<Int>(0)
    private let consumed = Atomic<Int>(0)
    /// Frames before this are no longer wanted (a seek, another song).
    private let skipTo = Atomic<Int>(0)

    deinit {
        left.deallocate()
        right.deallocate()
    }

    var framesWritten: Int { written.load(ordering: .acquiring) }
    /// Where the listener is: the frames played, or the start of what comes
    /// after a seek the reader hasn't taken up yet.
    var framesPlayed: Int { max(consumed.load(ordering: .acquiring), skipTo.load(ordering: .acquiring)) }
    /// Room for the writer. Counted from what the reader has really taken, so a
    /// seek can't write over frames the render thread is still copying.
    var free: Int { Self.capacity - (written.load(ordering: .relaxed) - consumed.load(ordering: .acquiring)) }

    /// Drops what is waiting. Only while the writer is idle.
    func discard() {
        skipTo.store(written.load(ordering: .relaxed), ordering: .releasing)
    }

    /// The writer's side; `frames` must fit in `free`.
    func write(left newLeft: UnsafePointer<Float>, right newRight: UnsafePointer<Float>, frames: Int) {
        let start = written.load(ordering: .relaxed)
        let offset = start & Self.mask
        let first = min(frames, Self.capacity - offset)
        (left + offset).update(from: newLeft, count: first)
        (right + offset).update(from: newRight, count: first)
        if first < frames {
            left.update(from: newLeft + first, count: frames - first)
            right.update(from: newRight + first, count: frames - first)
        }
        written.store(start + frames, ordering: .releasing)
    }

    /// The reader's side: copies what there is, up to `frames`, and says how much.
    func read(left outLeft: UnsafeMutablePointer<Float>, right outRight: UnsafeMutablePointer<Float>, frames: Int) -> Int {
        var position = consumed.load(ordering: .relaxed)
        let skip = skipTo.load(ordering: .acquiring)
        if position < skip { position = skip }
        let count = min(frames, written.load(ordering: .acquiring) - position)
        if count > 0 {
            let offset = position & Self.mask
            let first = min(count, Self.capacity - offset)
            outLeft.update(from: left + offset, count: first)
            outRight.update(from: right + offset, count: first)
            if first < count {
                (outLeft + first).update(from: left, count: count - first)
                (outRight + first).update(from: right, count: count - first)
            }
        }
        consumed.store(position + max(count, 0), ordering: .releasing)
        return max(count, 0)
    }
}

/// Reads songs from files into the ring: the song playing and, as it ends, the
/// one after it, so two songs of an album join without a gap.
///
/// Its own lock guards everything: a queue calls `fill` ten times a second
/// while playing, and the main actor calls the rest.
final class SongDecoder: @unchecked Sendable {
    enum Event: Sendable { case advanced(token: Int), finished }

    /// Where a song starts in the ring's count of frames.
    private struct Segment {
        var start: Int
        var token: Int
        var url: URL
        /// The frame of the file that `start` holds.
        var fileFrame: Int
        var length: Int
        var sampleRate: Double
    }

    let ring = PlaybackRing()
    private let lock = NSLock()
    private var file: AVAudioFile?
    private var fileToken = 0
    private var buffer: AVAudioPCMBuffer?
    private var segments: [Segment] = []
    private var upNext: (url: URL, token: Int)?
    /// The ring frame at which the sound runs out, once the last file has been read to its end.
    private var ended: Int?
    private var reportedEnd = false
    private var reportedToken = 0
    private let notify: @Sendable (Event) -> Void
    private static let chunk: AVAudioFrameCount = 4096

    init(notify: @escaping @Sendable (Event) -> Void) {
        self.notify = notify
    }

    /// Starts `url` at `frame`, in place of whatever was playing. Returns its sample rate.
    func start(_ url: URL, token: Int, atMs: Double) throws -> Double {
        let opened = try AVAudioFile(forReading: url)
        lock.lock()
        defer { lock.unlock() }
        let rate = opened.processingFormat.sampleRate
        let frame = min(max(Int(atMs / 1000 * rate), 0), Int(opened.length))
        opened.framePosition = AVAudioFramePosition(frame)
        file = opened
        fileToken = token
        ring.discard()
        segments = [Segment(start: ring.framesWritten, token: token, url: url, fileFrame: frame,
                            length: Int(opened.length), sampleRate: rate)]
        upNext = nil
        ended = nil
        reportedEnd = false
        reportedToken = token
        return rate
    }

    /// The song to run into when this one's file ends; a later call replaces it.
    func queueNext(_ next: (url: URL, token: Int)?) {
        lock.withLock {
            // Already running into it: the sound is in the ring.
            if let next, segments.contains(where: { $0.token == next.token }) { return }
            upNext = next
        }
    }

    func stop() {
        lock.withLock {
            file = nil
            ring.discard()
            segments = []
            upNext = nil
            ended = nil
            reportedEnd = true
        }
    }

    /// The song being heard: which, how far in, and how long it is.
    var position: (token: Int, ms: Double, durationMs: Double)? {
        lock.withLock {
            guard let segment = audible else { return nil }
            let frame = min(segment.fileFrame + ring.framesPlayed - segment.start, segment.length)
            return (segment.token, Double(frame) / segment.sampleRate * 1000, Double(segment.length) / segment.sampleRate * 1000)
        }
    }

    private var audible: Segment? {
        let played = ring.framesPlayed
        return segments.last { $0.start <= played } ?? segments.first
    }

    /// Seeks in the song being heard, even when the next one is already being read behind it.
    func seek(toMs ms: Double) {
        lock.lock()
        defer { lock.unlock() }
        guard var segment = audible else { return }
        if fileToken != segment.token {
            guard let reopened = try? AVAudioFile(forReading: segment.url) else { return }
            if let later = segments.last, later.token != segment.token { upNext = (later.url, later.token) }
            file = reopened
            fileToken = segment.token
        }
        guard let file else { return }
        let frame = min(max(Int(ms / 1000 * segment.sampleRate), 0), segment.length)
        file.framePosition = AVAudioFramePosition(frame)
        ring.discard()
        segment.start = ring.framesWritten
        segment.fileFrame = frame
        segments = [segment]
        ended = nil
        reportedEnd = false
    }

    /// Tops the ring up and reports a song that began or the sound running out.
    func fill() {
        var events: [Event] = []
        lock.lock()
        while let file, ring.free >= Int(Self.chunk) {
            if file.framePosition >= file.length {
                guard let next = upNext, let opened = try? AVAudioFile(forReading: next.url),
                      opened.processingFormat.sampleRate == file.processingFormat.sampleRate
                else {
                    // Nothing to run into (or it needs another rate): the sound ends here.
                    if ended == nil { ended = ring.framesWritten }
                    break
                }
                upNext = nil
                self.file = opened
                fileToken = next.token
                segments.append(Segment(start: ring.framesWritten, token: next.token, url: next.url, fileFrame: 0,
                                        length: Int(opened.length), sampleRate: opened.processingFormat.sampleRate))
                continue
            }
            let format = file.processingFormat
            if buffer == nil || buffer?.format != format {
                buffer = AVAudioPCMBuffer(pcmFormat: format, frameCapacity: Self.chunk)
            }
            guard let buffer, let channels = buffer.floatChannelData else { break }
            let wanted = AVAudioFrameCount(min(Int64(Self.chunk), file.length - file.framePosition))
            do {
                try file.read(into: buffer, frameCount: wanted)
            } catch {
                file.framePosition = file.length
                continue
            }
            guard buffer.frameLength > 0 else {
                file.framePosition = file.length
                continue
            }
            ring.write(left: channels[0], right: channels[format.channelCount > 1 ? 1 : 0], frames: Int(buffer.frameLength))
        }
        let played = ring.framesPlayed
        if let current = segments.last(where: { $0.start <= played }) {
            if current.token != reportedToken {
                reportedToken = current.token
                events.append(.advanced(token: current.token))
            }
            // Songs already left behind.
            segments.removeAll { $0.start < current.start }
        }
        if let ended, played >= ended, !reportedEnd {
            reportedEnd = true
            events.append(.finished)
        }
        lock.unlock()
        for event in events { notify(event) }
    }
}

/// Whether the render thread may take sound from the ring: false while paused,
/// so nothing is played (or counted as played) as the engine winds down.
final class PlayFlag: Sendable {
    let value = Atomic<Bool>(false)
}

/// Takes the frames just played, on Core Audio's thread.
typealias AnalysisPush = @convention(c) (UnsafePointer<Float>, UnsafePointer<Float>, UInt32) -> Void

/// The audio graph the songs play through.
enum SongOutput {
    /// The graph: the ring, the equalizer, the mixer (which converts to the
    /// device's rate). Also what `scripts/test-youtube.sh` renders offline.
    ///
    /// `analysis` is handed every frame played, on the render thread: a C
    /// function (`floe_push_analysis`), so nothing there can allocate or wait.
    static func build(_ engine: AVAudioEngine, ring: PlaybackRing, playing: PlayFlag, sampleRate: Double, analysis: AnalysisPush?) -> AVAudioUnitEQ {
        let format = AVAudioFormat(standardFormatWithSampleRate: sampleRate, channels: 2)!
        let source = makeSourceNode(format: format, ring: ring, playing: playing, analysis: analysis)
        let unit = AVAudioUnitEQ(numberOfBands: Equalizer.frequencies.count)
        engine.attach(source)
        engine.attach(unit)
        engine.connect(source, to: unit, format: format)
        engine.connect(unit, to: engine.mainMixerNode, format: format)
        return unit
    }

    static func apply(_ equalizer: Equalizer, to unit: AVAudioUnitEQ, sampleRate: Double) {
        EqualizerOutput.apply(equalizer, to: unit, sampleRate: sampleRate)
        // Unlike Soloist's sound, this passes through the unit whether the equalizer is on or not.
        unit.bypass = !equalizer.isOn
    }

    /// Built outside the main actor on purpose: the render block runs on Core Audio's
    /// real-time thread and must not inherit main-actor isolation checks.
    private static func makeSourceNode(format: AVAudioFormat, ring: PlaybackRing, playing: PlayFlag, analysis: AnalysisPush?) -> AVAudioSourceNode {
        AVAudioSourceNode(format: format) { @Sendable isSilence, _, frameCount, bufferList in
            let buffers = UnsafeMutableAudioBufferListPointer(bufferList)
            guard buffers.count >= 2,
                  let left = buffers[0].mData?.assumingMemoryBound(to: Float.self),
                  let right = buffers[1].mData?.assumingMemoryBound(to: Float.self)
            else { return noErr }
            let frames = Int(frameCount)
            let count = playing.value.load(ordering: .acquiring) ? ring.read(left: left, right: right, frames: frames) : 0
            if count < frames {
                (left + count).update(repeating: 0, count: frames - count)
                (right + count).update(repeating: 0, count: frames - count)
            }
            if count > 0 {
                analysis?(left, right, UInt32(count))
            } else {
                isSilence.pointee = true
            }
            return noErr
        }
    }
}
