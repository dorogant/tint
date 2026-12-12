import AppKit
import AVFoundation
import Metal
import simd
import SwiftUI

/// Actual Metal submissions from the production renderer. Synthetic colors and
/// spectrum only: this process never starts Floe or reads saved login details.
@main
@MainActor
struct BackgroundTests {
    static let red = RGB(r: 1, g: 0.1, b: 0.1)
    static let green = RGB(r: 0.1, g: 1, b: 0.1)
    static let blue = RGB(r: 0.1, g: 0.1, b: 1)
    /// The brightest a pixel may get (Rec. 709 luma of the premultiplied output).
    /// Under the window's 28% scrim that's ≤ 0.43, so white text keeps ≥ 4.5:1.
    static let legibleLuma: Float = 0.6
    static var checks = 0

    static func main() {
        _ = NSApplication.shared
        guard let device = MTLCreateSystemDefaultDevice() else {
            fail("Metal device is required for the background regression check")
        }
        // FLOE_BACKGROUND_ONLY=beams,presets runs just those parts, for tuning a look
        // without waiting for the rest; a pass then says nothing about the others.
        let only = ProcessInfo.processInfo.environment["FLOE_BACKGROUND_ONLY"].map { Set($0.split(separator: ",").map(String.init)) }
        func part(_ name: String, _ run: () -> Void) { if only?.contains(name) ?? true { run() } }
        part("renderer") { rendererChecks(device: device); pausedSwiftUIResize(); pausedFlashChecks(device: device) }
        part("coast") { coastChecks(device: device); coastingRendererChecks(device: device) }
        part("memory") { memoryChecks(device: device) }
        part("settings") { paletteChecks(); settingsChecks() }
        part("detectors") { layerChecks(); detectorChecks() }
        part("response") { responseChecks(device: device); phrasingChecks(device: device) }
        part("themes") { themeChecks(device: device) }
        part("fluid") { fluidChecks(device: device) }
        part("beams") { beamChecks(device: device) }
        part("rain") { rainChecks(device: device) }
        part("highway") { highwayChecks(device: device) }
        part("chladni") { chladniChecks(device: device) }
        part("physical") { physicalChecks(device: device) }
        part("mapping") { mappingChecks(device: device) }
        part("crispness") { crispnessChecks(device: device) }
        part("smoke") { smokeChecks(device: device) }
        part("blur") { blurChecks(device: device) }
        part("presets") { presetPreviews(device: device) }
        part("performance") { performanceReport(device: device) }
        if let only { print("Only: \(only.sorted().joined(separator: ", "))") }
        print("PASS: \(checks) background checks (renderer, palette, settings, layers, beats, Fluid, Beams, Rain, Highway, Chladni, mapping, flash rate, crispness, blur)")
        if !Previews.written.isEmpty { print("Previews:\n" + Previews.written.joined(separator: "\n")) }
    }

    static func configuration(_ color: RGB, reactivity: Float = 1,
                              kind: VisualSettings.BackgroundKind = .fluid) -> BackgroundConfiguration {
        BackgroundConfiguration(kind: kind, colors: [color], reactivity: reactivity)
    }

    // MARK: - Renderer

    static func rendererChecks(device: MTLDevice) {
        let fixture = Fixture(device: device)
        defer { fixture.renderer.stop(); fixture.window.close() }

        fixture.renderer.update(running: false, configuration: configuration(red))
        waitUntil("the first paused frame must complete") { fixture.status.backgroundFramesDrawn == 1 }
        let initialPixel = fixture.pixel()
        check(initialPixel.red > initialPixel.green, "the initial paused frame must use the requested color")
        settle()
        let initialDraws = fixture.renderer.drawAttempts
        for _ in 0..<5 { fixture.renderer.update(running: false, configuration: configuration(red)) }
        settle()
        check(fixture.status.backgroundFramesDrawn == 1 && fixture.renderer.drawAttempts == initialDraws,
              "unchanged paused configuration must neither redraw nor start a timer")

        fixture.renderer.update(running: false, configuration: configuration(green))
        waitUntil("a paused color change must complete") { fixture.status.backgroundFramesDrawn == 2 }
        let greenPixel = fixture.pixel()
        check(greenPixel.green > greenPixel.red && greenPixel.green > greenPixel.blue,
              "a paused color change must reach the real GPU texture at once, without a crossfade")
        fixture.renderer.update(running: false, configuration: configuration(green, reactivity: 1.5))
        waitUntil("a paused reactivity change must complete") { fixture.status.backgroundFramesDrawn == 3 }
        settle()
        check(fixture.status.backgroundFramesDrawn == 3, "paused setting changes must draw once")

        // No run-loop turn occurs between these updates. The first submission
        // sets busy synchronously, so the later colors arrive while it is in flight.
        let beforeBurst = fixture.status.backgroundFramesDrawn
        fixture.renderer.update(running: false, configuration: configuration(red))
        fixture.renderer.update(running: false, configuration: configuration(green, reactivity: 1.2))
        fixture.renderer.update(running: false, configuration: configuration(blue, reactivity: 1.7))
        waitUntil("in-flight paused updates must get a replacement frame") {
            fixture.status.backgroundFramesDrawn > beforeBurst
        }
        settle()
        let bluePixel = fixture.pixel()
        check(bluePixel.blue > bluePixel.red && bluePixel.blue > bluePixel.green,
              "the newest in-flight color must survive, rather than leaving the first color displayed")
        // The render thread may take all three before it draws (one frame) or
        // draw the first as the others arrive (two); never one for each.
        check(fixture.status.backgroundFramesDrawn <= beforeBurst + 2,
              "multiple in-flight paused changes must coalesce into one replacement")

        let beforeKind = fixture.status.backgroundFramesDrawn
        fixture.renderer.update(running: false, configuration: configuration(blue, reactivity: 1.7, kind: .beams))
        waitUntil("a paused kind change must draw with the other pipeline") {
            fixture.status.backgroundFramesDrawn == beforeKind + 1
        }

        let beforeMotion = fixture.status.backgroundFramesDrawn
        fixture.status.frame = SpectrumFrame(bands: [Float](repeating: 0.5, count: 48),
                                             levels: [Float](repeating: 0.5, count: 48), rms: 0.2)
        fixture.renderer.update(running: true, configuration: configuration(blue, reactivity: 1.7))
        waitUntil("a running background must submit repeated frames") {
            fixture.status.backgroundFramesDrawn >= beforeMotion + 4
        }
        // The frames are drawn on their own thread: a main thread that is busy
        // (here, asleep) doesn't hold them up. Off screen a 30 Hz timer stands in
        // for the display link, so a quarter of a second is seven frames.
        let beforeStall = fixture.status.backgroundFramesDrawn
        Thread.sleep(forTimeInterval: 0.25)
        let duringStall = fixture.status.backgroundFramesDrawn - beforeStall
        print("Frames drawn while the main thread was blocked for 250 ms: \(duringStall)")
        check(duringStall >= 5, "a blocked main thread must not stop the background's frames (\(duringStall) in 250 ms)")
        fixture.renderer.update(running: false, configuration: configuration(blue, reactivity: 1.7))
        settle() // an already submitted command may finish after the pause
        let pausedFrames = fixture.status.backgroundFramesDrawn
        let pausedDraws = fixture.renderer.drawAttempts
        settle()
        check(fixture.status.backgroundFramesDrawn == pausedFrames && fixture.renderer.drawAttempts == pausedDraws,
              "running-to-paused must stop repeated GPU submissions")
        check(fixture.status.backgroundFailure == nil, "all GPU commands must complete successfully")

        // Each renderer has a thread; turning the live background off must end it.
        func threads() -> Int {
            var list: thread_act_array_t?
            var count = mach_msg_type_number_t(0)
            guard task_threads(mach_task_self_, &list, &count) == KERN_SUCCESS, let list else { return 0 }
            vm_deallocate(mach_task_self_, vm_address_t(UInt(bitPattern: list)), vm_size_t(Int(count) * MemoryLayout<thread_act_t>.stride))
            return Int(count)
        }
        settle()
        let threadsBefore = threads()
        for _ in 0..<12 {
            let short = Fixture(device: device)
            short.renderer.update(running: true, configuration: configuration(red))
            pump(for: 0.05)
            short.renderer.stop()
            short.window.close()
        }
        settle()
        check(threads() < threadsBefore + 6, "a renderer that is let go must end its thread (\(threadsBefore) threads before twelve of them, \(threads()) after)")
    }

    static func pausedSwiftUIResize() {
        let status = VisualizationModel()
        let settings = VisualSettings(defaults: TestDefaults.make())
        let host = NSHostingView(rootView: ReactiveBackground(colors: Covers.palette(Covers.sunset))
            .environment(status).environment(settings))
        let bounds = CGRect(x: 0, y: 0, width: 512, height: 320)
        let window = NSWindow(contentRect: bounds, styleMask: [.borderless], backing: .buffered, defer: false)
        defer { window.close() }
        window.contentView = host
        window.displayIfNeeded()
        waitUntil("the SwiftUI-hosted paused background must render") { status.backgroundFramesDrawn > 0 }
        settle()
        let beforeResize = status.backgroundFramesDrawn
        window.setContentSize(CGSize(width: 512, height: 512))
        host.layoutSubtreeIfNeeded()
        window.displayIfNeeded()
        waitUntil("resizing a paused SwiftUI-hosted background must refresh its Metal frame") {
            status.backgroundFramesDrawn > beforeResize
        }
        guard let view = metalView(in: host) else { fail("the SwiftUI host must contain its production Metal view") }
        check(view.drawableSize == BackgroundRenderer.drawableSize(points: CGSize(width: 512, height: 512), scale: window.backingScaleFactor,
                                                                   kind: settings.backgroundKind)
              && view.drawableSize.width >= 512 && view.drawableSize.width == view.drawableSize.height,
              "the paused resize must use the new aspect ratio, at least a pixel per point (\(view.drawableSize))")
        settle()
        let settledFrames = status.backgroundFramesDrawn
        settle()
        check(status.backgroundFramesDrawn == settledFrames && status.backgroundFailure == nil,
              "a paused resize must finish successfully without continuous redraw")

        let beforeSetting = status.backgroundFramesDrawn
        settings.glow = 1.6
        waitUntil("a paused settings change must redraw through SwiftUI") { status.backgroundFramesDrawn > beforeSetting }
        settings.backgroundKind = .fluid
        settle()
        let afterKind = status.backgroundFramesDrawn
        settle()
        check(afterKind > beforeSetting + 1 && status.backgroundFramesDrawn == afterKind && status.backgroundFailure == nil,
              "switching kinds while paused must draw once and stay idle")
    }

    // MARK: - Coming to rest after a pause

    /// A pause mustn't freeze a kind in the middle of a movement: what drifts
    /// keeps most of its pace on the first frame and glides out, what the music
    /// was driving is let go of, and at the end nothing moves at all.
    static func coastChecks(device: MTLDevice) {
        let renderer = try! OffscreenRenderer(device: device, width: 400, height: 250)
        let frames = SyntheticTrack.frames([(SyntheticTrack(kick: 0.95, bass: 0.5, pad: 0.3, hats: 0.3, snare: 0.4, vocal: 0.4), 4)])
        let dt: Float = 1 / 60
        let steps = Int((BackgroundAnimator.windDown / dt).rounded(.up)) + 1
        // For the previews: each kind as the song is paused, and 0.2, 0.5, 1 s and the whole wind-down later.
        var sheet: [[RenderedFrame]] = []
        for kind in VisualSettings.BackgroundKind.allCases {
            let configuration = BackgroundConfiguration(kind: kind, colors: Covers.palette(Covers.sunset), strobe: true)
            // What moves by itself in each kind, as one number that only ever grows.
            func travelled(_ animator: BackgroundAnimator) -> Float {
                switch kind {
                case .fluid: animator.fluid.flow
                case .beams: animator.beams.clock + animator.beams.haze
                case .rain: animator.rain.running + animator.rain.clock
                case .highway: animator.highway.cars.reduce(0) { $0 + abs($1.x) } + animator.rain.clock
                case .chladni: 0
                }
            }
            var animator = BackgroundAnimator()
            animator.configure(configuration, animated: false)
            var playing: Float = 0, picture = renderer.render(animator), playingChange: Float = 0
            for (i, frame) in frames.enumerated() {
                animator.receive(frame)
                for _ in 0..<2 {
                    let before = travelled(animator)
                    animator.step(by: dt)
                    playing = abs(travelled(animator) - before)
                    if i >= frames.count - 30 {
                        let next = renderer.render(animator)
                        playingChange += next.difference(from: picture) / 60
                        picture = next
                    } else if i == frames.count - 31 {
                        picture = renderer.render(animator)
                    }
                }
            }
            check(animator.momentum == 1 && !animator.isAtRest, "\(kind): a playing background has all its momentum")
            let drive = animator.plate.drive
            let strikes = animator.rain.strikes, flashes = animator.beams.flashes

            var first: Float = 0, halfway: Float = 0, last: Float = 0, momentum = animator.momentum
            var firstChange: Float = 0, lastChange: Float = 0
            var falling = true
            var row = [picture]
            let paused = picture.meanLuma
            for step in 0..<steps {
                let before = travelled(animator)
                animator.coast(by: dt)
                let moved = abs(travelled(animator) - before)
                if step == 0 { first = moved }
                if step == Int(BackgroundAnimator.glide / dt / 2) { halfway = moved }
                last = moved
                falling = falling && animator.momentum <= momentum
                momentum = animator.momentum
                // Every frame is drawn, as the view draws them: the sand's light is built up over several.
                let next = renderer.render(animator)
                if step == 0 { firstChange = next.difference(from: picture) }
                if step == steps - 1 { lastChange = next.difference(from: picture) }
                picture = next
                if [12, 30, 60, steps - 1].contains(step + 1) { row.append(next) }
                if step == steps - 2 { check(!animator.isAtRest || steps < 3, "\(kind): the wind-down takes its whole time") }
            }
            sheet.append(row)
            print(String(format: "Coming to rest, %@: picture changes per frame %.5f playing, %.5f on the first frame of the pause, %.6f on the last; mean luma %.3f paused, %.3f at rest",
                         "\(kind)", playingChange, firstChange, lastChange, paused, picture.meanLuma))
            check(animator.isAtRest && animator.momentum == 0 && falling, "\(kind): the momentum must run out, never rising, and say when it has")
            if kind == .chladni {
                // The sand is on the GPU: its pace is the picture's.
                check(drive > 0.3 && animator.plate.drive > drive * 0.8,
                      "chladni: the plate keeps the figure and the light it had (drive \(drive) to \(animator.plate.drive))")
                check(firstChange > playingChange * 0.4,
                      "chladni: the sand must still be hopping on the first frame of a pause (\(firstChange) against \(playingChange) playing)")
                check(lastChange < 0.00005, "chladni: every grain must lie still at the end (\(lastChange) a frame)")
            } else {
                check(playing > 0, "\(kind): the fixture must be moving")
                check(first > playing * 0.9, "\(kind): the first frame of a pause must keep its pace (\(first) against \(playing) playing)")
                check(halfway < first * 0.6 && halfway > first * 0.02,
                      "\(kind): halfway through the glide it must be slower and still moving (\(halfway) against \(first))")
                check(last == 0, "\(kind): at rest nothing drifts (\(last))")
            }
            check(firstChange < max(playingChange * 3, 0.004),
                  "\(kind): a pause must not jolt the picture (\(firstChange) on its first frame against \(playingChange) playing)")
            // The fixture's kicks keep half the sand in the air, pale and wide of its lines, which is
            // as bright as a plate gets: lying on them at rest it gives 0.47 of that light.
            check(picture.meanLuma > paused * (kind == .chladni ? 0.4 : 0.75),
                  "\(kind): a paused background keeps its light (mean luma \(paused) to \(picture.meanLuma))")
            check(firstChange > lastChange * 4 || firstChange < 0.0005,
                  "\(kind): the picture must still be moving on the first frame of a pause (\(firstChange) against \(lastChange) at rest)")
            check(lastChange < 0.0008, "\(kind): the picture must be still when the wind-down ends (\(lastChange) a frame)")
            check(animator.rain.strikes == strikes && animator.beams.flashes == flashes, "\(kind): nothing may flash once the song is paused")
            check(animator.beams.flash < 0.001 && animator.rain.flash < 0.001, "\(kind): a flash must have faded out by the end")

            // The song goes on: the drift is back within half a second, and stays.
            for (i, frame) in frames.prefix(30).enumerated() {
                animator.advance(by: 1 / 30, frame: frame)
                if i == 0 { check(!animator.isAtRest && animator.momentum > 0.15, "\(kind): playing again must move at once") }
                if i == 14 { check(animator.momentum > 0.9, "\(kind): half a second on, the drift is back (\(animator.momentum))") }
            }
            check(animator.momentum == 1, "\(kind): a second on, all of it")
            // Paused again before it was back: the glide starts from what there was.
            animator.coast(by: 1)
            animator.step(by: 0.05)
            let regained = animator.momentum
            animator.coast(by: dt)
            check(animator.momentum <= regained && animator.momentum > regained * 0.9,
                  "\(kind): a second pause straight after must carry on from the pace there was")
        }

        Previews.sheet(sheet, "coast", scale: 1)

        // Paused in the middle of a flash: it fades out as it would have, and isn't held on screen.
        for kind in [VisualSettings.BackgroundKind.beams, .rain, .highway] {
            var animator = BackgroundAnimator()
            animator.configure(BackgroundConfiguration(kind: kind, colors: Covers.palette(Covers.sunset), strobe: true), animated: false)
            let flashing = SyntheticTrack.frames([(SyntheticTrack(kick: 0.95, bass: 0.3, pad: 0.25, snare: 0.3), 20)])
            func flash() -> Float { kind == .beams ? animator.beams.flash : animator.rain.flash }
            for frame in flashing {
                animator.advance(by: 1 / 30, frame: frame)
                if flash() > 0.6 { break }
            }
            check(flash() > 0.6, "\(kind): fixture must reach a flash")
            let lit = renderer.render(animator)
            for _ in 0..<steps { animator.coast(by: dt) }
            let after = renderer.render(animator)
            check(flash() < 0.001 && after.meanLuma < lit.meanLuma - 0.02,
                  "\(kind): a pause during a flash must let it fade (\(flash()), luma \(lit.meanLuma) to \(after.meanLuma))")
        }
    }

    /// The real renderer and its thread: a pause in view goes on drawing until
    /// the motion is at rest and then stops its clock; out of view it stops at once.
    static func coastingRendererChecks(device: MTLDevice) {
        let fixture = Fixture(device: device)
        defer { fixture.renderer.stop(); fixture.window.close() }
        let playing = configuration(red)
        let windDown = TimeInterval(BackgroundAnimator.windDown)
        func play() {
            let before = fixture.status.backgroundFramesDrawn
            fixture.renderer.update(running: true, coasts: true, configuration: playing)
            waitUntil("a running background must draw") { fixture.status.backgroundFramesDrawn >= before + 4 }
        }

        play()
        fixture.renderer.update(running: false, coasts: true, configuration: playing)
        let atPause = fixture.status.backgroundFramesDrawn
        pump(for: 1)
        let early = fixture.status.backgroundFramesDrawn - atPause
        check(early >= 15, "a pause in view must go on drawing while the motion comes to rest (\(early) frames in the first second)")
        // Changing a setting in the middle doesn't start it again or cut it short.
        fixture.renderer.update(running: false, coasts: true, configuration: configuration(green))
        pump(for: windDown - 1 + 0.4)
        let rested = fixture.status.backgroundFramesDrawn, restedDraws = fixture.renderer.drawAttempts
        pump(for: 0.5)
        print("Frames drawn after a pause in view: \(rested - atPause), over \(BackgroundAnimator.windDown) s")
        check(fixture.status.backgroundFramesDrawn == rested && fixture.renderer.drawAttempts == restedDraws,
              "once at rest the clock must stop: no frames and no attempts (\(fixture.renderer.drawAttempts - restedDraws) more)")
        check(rested - atPause <= Int((windDown + 0.3) * 30) + 3, "the wind-down must not outlast its time (\(rested - atPause) frames)")
        let green = fixture.pixel()
        check(green.green > green.red, "a colour chosen during the wind-down must be the one left on screen")

        // At rest it is the paused background it always was: a change draws once.
        fixture.renderer.update(running: false, coasts: true, configuration: configuration(blue))
        waitUntil("a change after the wind-down must draw") { fixture.status.backgroundFramesDrawn == rested + 1 }
        settle()
        check(fixture.status.backgroundFramesDrawn == rested + 1, "and draw once")

        // Played again in the middle of a wind-down: it goes on past the time the wind-down had left.
        play()
        fixture.renderer.update(running: false, coasts: true, configuration: playing)
        pump(for: 0.5)
        fixture.renderer.update(running: true, coasts: true, configuration: playing)
        pump(for: windDown)
        let before = fixture.status.backgroundFramesDrawn
        pump(for: 0.4)
        check(fixture.status.backgroundFramesDrawn >= before + 6,
              "playing again during a wind-down must keep the clock running (\(fixture.status.backgroundFramesDrawn - before) frames in 0.4 s)")

        // The window is covered, or Reduce Motion comes on, during a wind-down: it stops where it is.
        fixture.renderer.update(running: false, coasts: true, configuration: playing)
        pump(for: 0.3)
        fixture.renderer.update(running: false, coasts: false, configuration: playing)
        settle()
        let hidden = fixture.status.backgroundFramesDrawn, hiddenDraws = fixture.renderer.drawAttempts
        pump(for: 0.5)
        check(fixture.status.backgroundFramesDrawn == hidden && fixture.renderer.drawAttempts == hiddenDraws,
              "out of view a wind-down must stop at once")
        // A clock can stop firing without a word: a display link does when its display
        // sleeps. Whatever state that happens in, the background must come back. Before
        // this was checked, a clock that died during a wind-down was kept for good, and
        // the background stood still through every pause and play until Tint was restarted.
        play()
        fixture.renderer.update(running: false, coasts: true, configuration: playing)
        pump(for: 0.2)
        fixture.renderer.stallClock()
        pump(for: 0.3)
        var stalled = fixture.status.backgroundFramesDrawn
        fixture.renderer.update(running: true, coasts: true, configuration: playing)
        pump(for: 0.6)
        check(fixture.status.backgroundFramesDrawn >= stalled + 8,
              "playing again after the clock died in a wind-down must draw (\(fixture.status.backgroundFramesDrawn - stalled) frames in 0.6 s)")

        fixture.renderer.update(running: false, coasts: true, configuration: playing)
        pump(for: 0.2)
        fixture.renderer.stallClock()
        pump(for: windDown + 0.6)
        stalled = fixture.status.backgroundFramesDrawn
        fixture.renderer.update(running: false, coasts: true, configuration: configuration(Self.green))
        waitUntil("a wind-down whose clock died must still end, and a change after it draw") {
            fixture.status.backgroundFramesDrawn == stalled + 1
        }

        play()
        fixture.renderer.stallClock()
        pump(for: 0.3)
        stalled = fixture.status.backgroundFramesDrawn
        pump(for: 2 * BackgroundRenderer.heartbeat + 0.6)
        check(fixture.status.backgroundFramesDrawn >= stalled + 8,
              "a clock that dies while the song plays must be started again (\(fixture.status.backgroundFramesDrawn - stalled) frames after it)")

        // And stopped while out of view, there is no wind-down to see.
        fixture.renderer.update(running: true, coasts: false, configuration: playing)
        pump(for: 0.2)
        fixture.renderer.update(running: false, coasts: false, configuration: playing)
        settle()
        let unseen = fixture.renderer.drawAttempts
        pump(for: 0.5)
        check(fixture.renderer.drawAttempts == unseen, "a background nobody is looking at must stop without winding down")
        check(fixture.status.backgroundFailure == nil, "all GPU commands must complete successfully")
    }

    // MARK: - Memory

    static func megabytes() -> Double {
        var info = task_vm_info_data_t()
        var count = mach_msg_type_number_t(MemoryLayout<task_vm_info_data_t>.size / MemoryLayout<integer_t>.size)
        let status = withUnsafeMutablePointer(to: &info) { pointer in
            pointer.withMemoryRebound(to: integer_t.self, capacity: Int(count)) {
                task_info(mach_task_self_, task_flavor_t(TASK_VM_INFO), $0, &count)
            }
        }
        return status == KERN_SUCCESS ? Double(info.phys_footprint) / 1_048_576 : 0
    }

    /// Nothing may pile up: not over a long run of frames, not over resizes, not
    /// over renderers made and let go, and not from kinds that are no longer shown.
    /// GPU memory is read from the device, which counts every texture and buffer;
    /// the footprint is the number Activity Monitor shows, and wanders by a megabyte or two.
    static func memoryChecks(device: MTLDevice) {
        let frames = SyntheticTrack.frames([(SyntheticTrack(kick: 0.95, bass: 0.5, pad: 0.3, hats: 0.3, snare: 0.4, vocal: 0.4), 2)])
        func gpu() -> Double { Double(device.currentAllocatedSize) / 1_048_576 }
        func animator(_ kind: VisualSettings.BackgroundKind, mode: VisualSettings.ChladniMode = .musical) -> BackgroundAnimator {
            var animator = BackgroundAnimator()
            animator.configure(BackgroundConfiguration(kind: kind, colors: Covers.palette(Covers.sunset), chladniMode: mode), animated: false)
            return animator
        }
        func play(_ renderer: OffscreenRenderer, _ animator: inout BackgroundAnimator, frames count: Int) {
            for i in 0..<count {
                animator.advance(by: 1 / 60, frame: frames[i % frames.count])
                autoreleasepool { renderer.encodeOnly(animator, frames: 1) }
            }
        }

        // One renderer, every kind in turn, and back to the first.
        autoreleasepool {
            let renderer = try! OffscreenRenderer(device: device, width: 1539, height: 975)
            var kept: [String] = []
            var first = 0.0
            for (i, kind) in [VisualSettings.BackgroundKind.fluid, .beams, .highway, .chladni, .rain, .fluid].enumerated() {
                var a = animator(kind)
                play(renderer, &a, frames: 30)
                if i == 0 { first = gpu() }
                kept.append(String(format: "%@ %.1f", "\(kind)", gpu() - first))
                if kind == .chladni {
                    var physical = animator(.chladni, mode: .physical)
                    play(renderer, &physical, frames: 30)
                    kept.append(String(format: "physical %.1f", gpu() - first))
                }
            }
            print("GPU memory beyond Fluid's, one 1539x975 renderer through every kind (MB): " + kept.joined(separator: ", "))
            check(gpu() < first + 1, "a kind that is no longer shown must give its textures back (\(gpu() - first) MB kept after a round of them)")
        }

        // A long run of the kind with the most state.
        for mode in [VisualSettings.ChladniMode.musical, .physical] {
            autoreleasepool {
                let renderer = try! OffscreenRenderer(device: device, width: 1539, height: 975)
                var plate = animator(.chladni, mode: mode)
                play(renderer, &plate, frames: 600)
                let before = megabytes(), beforeGPU = gpu()
                play(renderer, &plate, frames: 3000)
                print(String(format: "Chladni \(mode) over 3000 frames: footprint %+.2f MB, GPU %+.2f MB", megabytes() - before, gpu() - beforeGPU))
                check(megabytes() - before < 4 && gpu() - beforeGPU < 0.5, "playing must not grow the memory (\(megabytes() - before) MB over 3000 frames)")
            }
        }

        // Resizes: a new picture of the sand's light for each size, and the old one given back.
        autoreleasepool {
            var a = animator(.chladni)
            let targets = BackgroundRenderer.Targets(device: device)
            let pipelines = try! BackgroundRenderer.makePipelines(device: device, pixelFormat: .bgra8Unorm)
            let queue = device.makeCommandQueue()!
            var early = 0.0, earlyGPU = 0.0
            for i in 0..<300 {
                autoreleasepool {
                    let w = 1200 + (i * 37) % 400, h = 700 + (i * 53) % 300
                    let descriptor = MTLTextureDescriptor.texture2DDescriptor(pixelFormat: .bgra8Unorm, width: w, height: h, mipmapped: false)
                    descriptor.usage = [.renderTarget]
                    descriptor.storageMode = .private
                    let pass = MTLRenderPassDescriptor()
                    pass.colorAttachments[0].texture = device.makeTexture(descriptor: descriptor)!
                    pass.colorAttachments[0].loadAction = .dontCare
                    pass.colorAttachments[0].storeAction = .store
                    a.advance(by: 1 / 60, frame: frames[i % frames.count])
                    let command = queue.makeCommandBuffer()!
                    BackgroundRenderer.encode(command, pass: pass, pipelines: pipelines, targets: targets, animator: a,
                                              width: Float(w), height: Float(h))
                    command.commit()
                    command.waitUntilCompleted()
                }
                if i == 99 { early = megabytes(); earlyGPU = gpu() }
            }
            print(String(format: "Chladni over 200 more sizes: footprint %+.1f MB, GPU %+.1f MB", megabytes() - early, gpu() - earlyGPU))
            check(megabytes() - early < 12 && gpu() - earlyGPU < 12,
                  "resizing must not pile up textures (\(megabytes() - early) MB, \(gpu() - earlyGPU) MB of GPU over 200 sizes)")
        }

        // Real renderers with their threads, each paused into a wind-down and let go.
        func cycle(_ count: Int) {
            for _ in 0..<count {
                autoreleasepool {
                    let fixture = Fixture(device: device, bounds: CGRect(x: 0, y: 0, width: 1024, height: 640))
                    fixture.renderer.update(running: true, coasts: true, configuration: configuration(red, kind: .chladni))
                    pump(for: 0.12)
                    fixture.renderer.update(running: false, coasts: true, configuration: configuration(red, kind: .chladni))
                    pump(for: 0.08)
                    fixture.renderer.stop()
                    fixture.window.close()
                }
            }
            pump(for: 0.3)
        }
        cycle(4)
        let before = megabytes(), beforeGPU = gpu()
        cycle(16)
        print(String(format: "Sixteen renderers made, paused and let go: footprint %+.1f MB, GPU %+.1f MB", megabytes() - before, gpu() - beforeGPU))
        check(megabytes() - before < 6 && gpu() - beforeGPU < 2,
              "a renderer that is let go must give back what it held (\(megabytes() - before) MB, \(gpu() - beforeGPU) MB of GPU after sixteen)")
    }

    // MARK: - Palette

    /// Disabling flashing must also update a paused frame, with no motion step.
    static func pausedFlashChecks(device: MTLDevice) {
        let renderer = try! OffscreenRenderer(device: device, width: 400, height: 250)
        let frames = SyntheticTrack.frames([(SyntheticTrack(kick: 0.95, bass: 0.3, pad: 0.25, snare: 0.3), 20)])
        for kind in [VisualSettings.BackgroundKind.beams, .rain, .highway] {
            var configuration = BackgroundConfiguration(kind: kind, colors: Covers.palette(Covers.sunset), strobe: true)
            var animator = BackgroundAnimator()
            animator.configure(configuration, animated: false)
            for frame in frames {
                animator.advance(by: 1 / 30, frame: frame)
                if (kind == .beams ? animator.beams.flash : animator.rain.flash) > 0.6 { break }
            }
            let flash = kind == .beams ? animator.beamUniforms(width: 400, height: 250).motion.z
                : animator.rainPaneUniforms(width: 400, height: 250).light.y
            check(flash > 0.6, "\(kind): fixture must reach a flash")
            let lit = renderer.render(animator)
            configuration.strobe = false
            animator.configure(configuration, animated: false)
            let dark = renderer.render(animator)
            check(dark.meanLuma < lit.meanLuma - 0.02, "\(kind): disabling flashing while paused must remove the visible flash")
        }
    }

    static func paletteChecks() {
        for (name, cover) in [("sunset", Covers.sunset), ("ocean", Covers.ocean)] {
            let colors = Covers.palette(cover)
            check(colors.count == CoverColorExtractor.paletteSize, "\(name): the palette must fill every slot")
            let closest = colors.indices.flatMap { i in colors.indices.filter { $0 > i }.map { colors[i].distance(to: colors[$0]) } }.min()!
            check(closest > 0.1, "\(name): palette colours must be distinct (closest pair \(closest))")
            let hues = Set(colors.map { Int(CoverColorExtractor.hsv($0).0 * 12) })
            check(hues.count >= 3, "\(name): a multicoloured cover must give at least three hues, got \(hues.count)")
        }
        let accent = CoverColorExtractor.extract(of: Covers.sunset)!
        let sunset = Covers.palette(Covers.sunset)
        check(CoverColorExtractor.hsv(sunset[0]).0.distance(to: CoverColorExtractor.hsv(accent).0) < 0.03,
              "the cover's accent must lead its palette")

        for (name, cover) in [("navy", Covers.navy), ("grey", Covers.grey)] {
            let colors = Covers.palette(cover)
            check(colors.count == CoverColorExtractor.paletteSize, "\(name): a plain cover must still fill every slot")
            // A coloured cover gets shades of its colour; a grey one its own greys, never a borrowed hue.
            check(colors.allSatisfy { (CoverColorExtractor.hsv($0).1 > 0.25) == (name == "navy") },
                  "\(name): plain covers get shades of their own colour")
            let closest = colors.indices.flatMap { i in colors.indices.filter { $0 > i }.map { colors[i].distance(to: colors[$0]) } }.min()!
            check(closest > 0.05, "\(name): derived shades must still differ (closest pair \(closest))")
        }
        let navy = Covers.palette(Covers.navy)
        check(navy.allSatisfy { $0.b > $0.r }, "a navy cover's shades must stay blue")
        check(CoverColorExtractor.colors(of: Covers.grey)?.isNeutral == true, "a greyscale cover reads as neutral")
    }

    // MARK: - Settings

    static func settingsChecks() {
        let defaults = TestDefaults.make()
        let fresh = VisualSettings(defaults: defaults)
        check(fresh.backgroundPreset == .balanced && fresh.backgroundLook == BackgroundPreset.balanced.look && !fresh.strobe,
              "a fresh install must start on Balanced, with the strobe off")
        for (key, value) in [("backgroundSpeed", 9.0), ("backgroundGlow", -3.0), ("backgroundPunch", 40.0),
                             ("backgroundVividness", 0.0), ("backgroundReactivity", 7.0)] { defaults.set(value, forKey: key) }
        defaults.set(99, forKey: "backgroundBeamCount")
        defaults.set("lasers", forKey: "backgroundKind")
        var clamped = VisualSettings(defaults: defaults)
        check(clamped.motionSpeed == VisualSettings.speedRange.upperBound && clamped.glow == VisualSettings.glowRange.lowerBound
              && clamped.punch == VisualSettings.punchRange.upperBound && clamped.vividness == VisualSettings.vividnessRange.lowerBound
              && clamped.reactivity == 2 && clamped.beamCount == VisualSettings.beamCountRange.upperBound
              && clamped.backgroundKind == BackgroundPreset.balancedLook.kind,
              "out-of-range stored settings must clamp, and an unknown kind must fall back")
        defaults.set(1, forKey: "backgroundBeamCount")
        clamped = VisualSettings(defaults: defaults)
        check(clamped.beamCount == VisualSettings.beamCountRange.lowerBound, "too few beams must clamp up")
        clamped.backgroundKind = .beams; clamped.motionSpeed = 1.5; clamped.strobe = true; clamped.punch = 0.4
        let reloaded = VisualSettings(defaults: defaults)
        check(reloaded.backgroundKind == .beams && reloaded.motionSpeed == 1.5 && reloaded.strobe && reloaded.punch == 0.4,
              "background settings must persist")

        // The blur is a taste, like the strobe: it persists and clamps, and moving it leaves the preset alone.
        let tastes = TestDefaults.make()
        let plain = VisualSettings(defaults: tastes)
        check(plain.liveBlur == 1, "a fresh install must draw the live background as designed")
        plain.liveBlur = 1.6
        check(plain.backgroundPreset == .balanced, "moving the blur must leave the preset alone")
        check(VisualSettings(defaults: tastes).liveBlur == 1.6, "the blur must persist")
        tastes.set(9.0, forKey: "backgroundLiveBlur")
        check(VisualSettings(defaults: tastes).liveBlur == VisualSettings.liveBlurRange.upperBound, "an out-of-range blur must clamp")
        // The plate's figure size is another.
        check(plain.figureSize == 1, "a fresh install must draw the plate's figures as designed")
        plain.figureSize = 1.5
        check(plain.backgroundPreset == .balanced, "moving the figure size must leave the preset alone")
        check(VisualSettings(defaults: tastes).figureSize == 1.5, "the figure size must persist")
        tastes.set(0.1, forKey: "backgroundFigureSize")
        check(VisualSettings(defaults: tastes).figureSize == VisualSettings.figureSizeRange.lowerBound, "an out-of-range figure size must clamp")
        check(plain.chladniMode == .musical && !plain.offCenterDrive, "existing settings must keep the musical plate")
        plain.autoPreset = true
        plain.chladniMode = .physical
        plain.offCenterDrive = true
        check(plain.backgroundPreset == .balanced && plain.autoPreset, "the plate is independent of presets")
        plain.applyAutomatically(.rock)
        let restored = VisualSettings(defaults: tastes)
        check(restored.chladniMode == .physical && restored.offCenterDrive, "presets and relaunch must preserve the physical plate")
        tastes.set("unknown", forKey: "chladniMode")
        check(VisualSettings(defaults: tastes).chladniMode == .musical, "unknown plate modes must fall back to musical")

        // The old Shake scaled Fluid's random jolt, which is gone: it's dropped, not carried into Punch.
        let old = TestDefaults.make()
        old.set(0.26, forKey: "backgroundShake")
        old.set(0.54, forKey: "backgroundSpeed")
        let migrated = VisualSettings(defaults: old)
        check(migrated.punch == 1 && old.object(forKey: "backgroundShake") == nil && migrated.motionSpeed == 0.54,
              "the retired Shake value must be removed and the other knobs kept")
        check(migrated.backgroundPreset == .custom, "someone who tuned the knobs before presets keeps them, as Custom")
        presetChecks()
    }

    /// One click per preset; touching a knob makes it Custom; Custom keeps the
    /// last hand-tuned values to compare against; all of it persists.
    static func presetChecks() {
        let defaults = TestDefaults.make()
        let settings = VisualSettings(defaults: defaults)
        settings.reactivity = 1.59; settings.glow = 1.86; settings.punch = 2; settings.vividness = 1.5; settings.motionSpeed = 0.91
        check(settings.backgroundPreset == .custom, "touching a knob must switch to Custom")
        let mine = settings.backgroundLook
        settings.choose(.club)
        check(settings.backgroundPreset == .club && settings.backgroundLook == BackgroundPreset.club.look, "a preset must set every knob")
        settings.choose(.rock)
        check(settings.backgroundLook == BackgroundPreset.rock.look, "presets must switch with one choice")
        check(VisualSettings(defaults: defaults).backgroundPreset == .rock, "the chosen preset must persist")
        settings.choose(.custom)
        check(settings.backgroundPreset == .custom && settings.backgroundLook == mine, "Custom must bring back the hand-tuned values")
        settings.choose(.subtle)
        settings.beamCount = 7
        check(settings.backgroundPreset == .custom && settings.beamCount == 7, "editing a preset's knob must make it Custom")
        settings.strobe = true
        settings.choose(.intense)
        check(settings.backgroundPreset == .intense && settings.strobe, "presets must leave the opt-in strobe alone")
        let reloaded = VisualSettings(defaults: defaults)
        check(reloaded.backgroundPreset == .intense && reloaded.customLook.beamCount == 7,
              "the preset and the last custom values must survive a relaunch")

        let looks = BackgroundPreset.allCases.compactMap(\.look)
        check(looks.count == BackgroundPreset.allCases.count - 1 && Set(looks.map { "\($0)" }).count == looks.count,
              "every preset except Custom must have its own look")
        check(looks.allSatisfy { VisualSettings.speedRange.contains($0.speed) && VisualSettings.glowRange.contains($0.glow)
                                 && VisualSettings.punchRange.contains($0.punch) && VisualSettings.vividnessRange.contains($0.vividness)
                                 && VisualSettings.beamCountRange.contains($0.beamCount) && (0...2).contains($0.reactivity) },
              "preset values must be inside the sliders' ranges")
    }

    // MARK: - Layers

    static func layers(_ sections: [(SyntheticTrack, Float)]) -> [MusicLayers] {
        SyntheticTrack.frames(sections).map(\.layers)
    }

    static func hits(_ layers: [MusicLayers], _ key: KeyPath<MusicLayers, Float>, after second: Float = 0) -> [Int] {
        layers.indices.filter { Float($0) >= second * 30 && layers[$0][keyPath: key] > 0 }
    }

    static func mean(_ layers: [MusicLayers], _ key: KeyPath<MusicLayers, Float>, after second: Float = 1) -> Float {
        let slice = layers.dropFirst(Int(second * 30))
        return slice.map { $0[keyPath: key] }.reduce(0, +) / Float(max(1, slice.count))
    }

    /// Each instrument has to land in its own layer, hits have to be found at
    /// any loudness, and the tempo has to lock onto a steady groove.
    static func layerChecks() {
        check(layers([(SyntheticTrack(), 3)]).allSatisfy { $0 == MusicLayers() }, "silence must leave every layer at rest")

        let kicks = layers([(SyntheticTrack(kick: 0.9), 6)])
        let hats = layers([(SyntheticTrack(pad: 0.05, hats: 0.12), 6)])
        let vocal = layers([(SyntheticTrack(vocal: 0.3), 6)])
        let snares = layers([(SyntheticTrack(snare: 0.4), 6)])
        let kickHits = hits(kicks, \.kick).count, hatHits = hits(hats, \.hat).count
        let snareHits = hits(snares, \.snare).count
        print(String(format: "Layers: kicks %d kick / %d hat hits; hats %d hat / %d kick; snares %d snare / %d kick; vocal %d hits",
                     kickHits, hits(kicks, \.hat).count, hatHits, hits(hats, \.kick).count, snareHits, hits(snares, \.kick).count,
                     hits(vocal, \.kick).count + hits(vocal, \.hat).count + hits(vocal, \.snare).count))
        print(String(format: "Layers: envelopes (bass, low-mid, mid, high) kicks %.2f %.2f %.2f %.2f; hats %.2f %.2f %.2f %.2f; vocal %.2f %.2f %.2f %.2f",
                     mean(kicks, \.bass), mean(kicks, \.lowMid), mean(kicks, \.mid), mean(kicks, \.high),
                     mean(hats, \.bass), mean(hats, \.lowMid), mean(hats, \.mid), mean(hats, \.high),
                     mean(vocal, \.bass), mean(vocal, \.lowMid), mean(vocal, \.mid), mean(vocal, \.high)))
        check((11...13).contains(kickHits), "12 kicks in 6 s must give about 12 kick hits (\(kickHits))")
        check(hits(kicks, \.hat).isEmpty && hits(kicks, \.snare).count <= 1, "kicks must not read as hats or snares")
        check(hatHits >= 40, "hats on the eighths must be found nearly every time (\(hatHits) of 48)")
        check(hits(hats, \.kick).isEmpty, "hats must not read as kicks")
        check((5...7).contains(snareHits), "a snare every second must be found (\(snareHits) in 6 s)")
        check(hits(vocal, \.kick).isEmpty && hits(vocal, \.hat).isEmpty, "a sung vowel must not read as drums")
        check(mean(kicks, \.bass) > mean(kicks, \.high) + 0.2, "kicks must live in the bass layer")
        check(mean(hats, \.high) > mean(hats, \.bass) + 0.2, "hats must live in the high layer")
        check(mean(vocal, \.mid) > mean(vocal, \.bass) + 0.15 && mean(vocal, \.mid) > mean(vocal, \.high) + 0.15,
              "a vocal must live in the mid layer")

        // The lead layer is the singer, not the band: what's in the centre and
        // holds. A chord spread to the sides as loud as the voice, and a snare's
        // crack in the same octaves, fill the mids and leave the lead alone.
        let guitars = layers([(SyntheticTrack(spread: 0.3), 6)])
        let sung = layers([(SyntheticTrack(vocal: 0.3, spread: 0.3), 6)])
        print(String(format: "Layers: lead / mid with a vocal %.2f / %.2f; a chord spread wide %.2f / %.2f; the vocal over it %.2f / %.2f; snares %.2f / %.2f",
                     mean(vocal, \.lead), mean(vocal, \.mid), mean(guitars, \.lead), mean(guitars, \.mid),
                     mean(sung, \.lead), mean(sung, \.mid), mean(snares, \.lead), mean(snares, \.mid)))
        check(mean(vocal, \.lead) > 0.3, "a vocal must fill the lead layer (\(mean(vocal, \.lead)))")
        check(mean(guitars, \.mid) > 0.3 && mean(guitars, \.lead) < 0.4 * mean(guitars, \.mid),
              "a chord spread to the sides must sound in the mids and count for only a third of that in the lead (\(mean(guitars, \.mid)), \(mean(guitars, \.lead)))")
        check(mean(sung, \.lead) > 0.3 && mean(sung, \.lead) > 1.6 * mean(guitars, \.lead),
              "a vocal must lead through the chord around it (\(mean(sung, \.lead)) against \(mean(guitars, \.lead)))")
        check(mean(snares, \.lead) < 0.05, "a snare must not read as a lead (\(mean(snares, \.lead)))")
        // A hit under a loud chord: the chord's partials hold every band's level
        // where it is, and only the level between them shows the snare.
        let buried = layers([(SyntheticTrack(snare: 0.25, spread: 0.6), 6)])
        let buriedHats = layers([(SyntheticTrack(hats: 0.06, spread: 0.6), 6)])
        print("Layers: under a loud chord, \(hits(buried, \.snare).count) of 6 snares and \(hits(buriedHats, \.hat).count) of 48 hats are found")
        check((5...7).contains(hits(buried, \.snare).count), "a snare under a loud chord must still be found (\(hits(buried, \.snare).count) of 6)")
        check(hits(guitars, \.snare).isEmpty && hits(guitars, \.hat).isEmpty && hits(guitars, \.kick).isEmpty, "a held chord must not read as drums")

        check(mean(guitars, \.width) > 0.8 && mean(vocal, \.width) < 0.05, "stereo chords must register separately from a mono lead")
        let isolatedHats = layers([(SyntheticTrack(hats: 0.15), 6)])
        check(hits(isolatedHats, \.snare).count <= 1, "an isolated hat has no snare body")
        check(hits(hats, \.snare).count <= 1, "a sustained pad under a hat must not lend it a snare body")
        let hiss = layers([(SyntheticTrack(hats: 0.1, gain: 0.0001), 3)])
        check(hits(hiss, \.hat).isEmpty && mean(hiss, \.high) < 0.001, "gain must leave a very low noise floor alone")

        // The bass envelope pumps with the kicks instead of sitting flat.
        let pump = kicks.dropFirst(60).prefix(30).map(\.bass)
        check(pump.max()! - pump.min()! > 0.4, "the bass envelope must pump with the kicks (\(pump.min()!)…\(pump.max()!))")

        // Quiet songs still register their hits; loud, clipped masters don't fire on everything.
        let groove = SyntheticTrack(kick: 0.8, bass: 0.15, pad: 0.1, hats: 0.08, snare: 0.3)
        let quiet = layers([(groove.scaled(0.05), 6)])
        let loud = layers([(groove.scaled(2.5, clip: true), 6)])
        let soft = layers([(SyntheticTrack(vocal: 0.008), 6)])
        check(mean(soft, \.lead) > 0.25, "quiet sustained notes must still reach the lead")
        let detailed = layers([(SyntheticTrack(kick: 0.8, bass: 0.15, pad: 0.1, hats: 0.08, snare: 0.3, vocal: 0.1, gain: 0.05), 6)])
        check(hits(detailed, \.hat).count >= 25 && mean(detailed, \.lead) > 0.15, "quiet hats and melody must survive the mix")
        let quietKicks = hits(quiet, \.kick).count, loudKicks = hits(loud, \.kick).count
        check((10...14).contains(quietKicks), "kicks 26 dB down must still be found (\(quietKicks))")
        check((10...15).contains(loudKicks) && hits(loud, \.hat).count < 60, "a clipped master must not fire on every frame (\(loudKicks) kicks)")

        // A steady groove locks the tempo, and its beats line up with the kicks.
        let song = layers([(SyntheticTrack(kick: 0.8, bass: 0.15, pad: 0.1, hats: 0.08, snare: 0.3, vocal: 0.1), 12)])
        let last = song.last!
        let onBeat = hits(song, \.kick, after: 6).map { abs(song[$0].beats - song[$0].beats.rounded()) }
        print(String(format: "Layers: tempo %.1f BPM, confidence %.2f, kicks off the beat clock by at most %.2f beats",
                     last.tempo, last.confidence, onBeat.max() ?? -1))
        check(abs(last.tempo - 120) < 2 && last.confidence > 0.5, "a 120 BPM groove must lock (\(last.tempo) BPM, \(last.confidence))")
        check(onBeat.filter { $0 < 0.15 }.count >= onBeat.count - 1, "kicks must land on the beat clock (\(onBeat))")
        let fading = layers([(SyntheticTrack(kick: 0.8, bass: 0.15, pad: 0.1, hats: 0.08, snare: 0.3), 8), (SyntheticTrack(pad: 0.08), 6)])
        let silent = layers([(groove, 8), (SyntheticTrack(), 4)])
        check(silent.last == MusicLayers(), "silence must retire a locked beat clock as well as its confidence")
        check(fading.last!.confidence < 0.3, "the beat clock must lose confidence when the drums stop (\(fading.last!.confidence))")
    }

    /// The same waveform, changing only the sign in the right channel.
    /// The stereo power is identical, the centre and side cues exchange roles.
    static func responseChecks(device: MTLDevice) {
        // A busy consumer gets one wakeup and the most recent picture.
        let feed = BackgroundFeed()
        var hit = SpectrumFrame.quiet
        hit.layers.kick = 1
        check(feed.post(hit) && !feed.post(.quiet), "only the first pending frame needs a wakeup")
        check(feed.take()?.layers.kick == 1 && feed.take() == nil, "fold an unread attack exactly once")
        for _ in 0..<90 { feed.post(.quiet) }
        feed.post(hit)
        feed.clear()
        check(feed.post(.quiet) && feed.take() == .quiet, "a seek must discard the previous track's unread attacks")

        let mono = SpectrumAnalyzer()!, side = SpectrumAnalyzer()!
        let colors = Covers.palette(Covers.sunset)
        let renderer = try! OffscreenRenderer(device: device, width: 480, height: 300)
        var centred = SpectrumFrame.quiet, spread = SpectrumFrame.quiet
        for frame in 0..<90 {
            let samples = (0..<1470).map { 0.1 * sinf(2 * .pi * 880 * Float(frame * 1470 + $0) / 44100) }
            centred = mono.process(left: samples, right: samples, count: samples.count)
            spread = side.process(left: samples, right: samples.map { -$0 }, count: samples.count)
        }
        check(centred.bands == spread.bands && centred.rms == spread.rms, "the stereo test must hold all band powers fixed")
        check(centred.layers.width == 0 && spread.layers.width > 0.95, "the side signal must control width")
        check(centred.layers.lead > 3 * spread.layers.lead, "lead must prefer a centred tone at identical power")
        for kind in [VisualSettings.BackgroundKind.fluid, .beams, .rain] {
            var a = BackgroundAnimator()
            a.configure(BackgroundConfiguration(kind: kind, colors: colors), animated: false)
            var b = a
            // Change only width. A different rendered frame must come from
            // the stereo cue, not an accompanying change in the lead.
            var widthOnly = centred
            widthOnly.layers.width = spread.layers.width
            for _ in 0..<90 {
                a.advance(by: 1 / 30, frame: centred)
                b.advance(by: 1 / 30, frame: widthOnly)
            }
            switch kind {
            case .fluid:
                check(b.fluid.width > 0.9 && a.fluid.body == b.fluid.body, "stereo moves pools independently of lead ink")
            case .beams:
                check(b.beams.reach > a.beams.reach + 0.1 && a.beams.hazeFill == b.beams.hazeFill,
                      "stereo opens the truss independently of haze")
            case .rain:
                check(b.rain.width > 0.9 && a.rain.thump == b.rain.thump, "side energy lights the distant lamps independently")
            default: break
            }
            let difference = renderer.render(a).difference(from: renderer.render(b))
            print("Stereo width alone, \(kind): mean pixel difference \(difference)")
            check(difference > 0.0001, "\(kind) must draw the changed width")
        }

        for count in VisualSettings.beamCountRange {
            func rig(contour: Float, reactivity: Float = 1) -> BackgroundAnimator {
                var animator = BackgroundAnimator()
                animator.configure(BackgroundConfiguration(kind: .beams, colors: colors, reactivity: reactivity, beamCount: count), animated: false)
                var note = centred
                note.layers.contour = contour
                play(&animator, Array(repeating: note, count: 8))
                return animator
            }
            let low = rig(contour: -0.2), high = rig(contour: 0.2)
            let lower = headValues(low), higher = headValues(high)
            let right = (count + 1) / 2
            check(higher[right].x > lower[right].x + 0.04 && higher[0] == lower[0],
                  "higher notes must open the inner pair without moving the bass heads (\(count))")
            check(asymmetry(high, heads: count) < 0.0005 && asymmetry(low, heads: count) < 0.0005,
                  "pitch must keep every pair mirrored and the unpaired head vertical (\(count))")
            check(high.beams.hazeFill == low.beams.hazeFill && high.beams.clock == low.beams.clock,
                  "pitch alone must not change the haze or beat clock")
            check(renderer.render(high).difference(from: renderer.render(low)) > 0.0001,
                  "pitch alone must move the rendered beams (\(count))")
            check(headValues(rig(contour: 0.2, reactivity: 0)) == headValues(rig(contour: -0.2, reactivity: 0)),
                  "zero reactivity must disable pitch bending")
        }

        var fluid = BackgroundAnimator()
        fluid.configure(BackgroundConfiguration(kind: .fluid, colors: colors), animated: false)
        var flat = fluid
        let octave = tones([(523.25, 0.25, 2), (1046.5, 0.25, 2), (523.25, 0.25, 2)])
        let bend = octave.map { frame in
            fluid.advance(by: 1 / 30, frame: frame)
            var control = frame
            control.layers.contour = 0
            flat.advance(by: 1 / 30, frame: control)
            return fluid.fluid.contour
        }
        check(renderer.render(fluid).difference(from: renderer.render(flat)) > 0.0001,
              "pitch alone must bend the rendered currents")
        for change in [60, 120] {
            let direction: Float = change == 60 ? 1 : -1
            let start = bend[change - 1], end = bend[change + 59]
            let halfway = (start + end) / 2
            let ticks = bend[change..<(change + 60)].prefix { ($0 - halfway) * direction < 0 }.count + 1
            print("Fluid octave: half of \(start) → \(end) after \(ticks) analysis ticks")
            check((end - start) * direction > 0.05 && (3...6).contains(ticks),
                  "Fluid must follow an equal-level octave change within 200 ms without snapping")
        }

        // Include analysis and visual smoothing, in ticks from the start
        // of a known syllable. No device or display latency is measured.
        let entrance = SyntheticTrack.frames([(.init(), 1), (.init(vocal: 0.3), 3), (.init(), 2)])
        for kind in [VisualSettings.BackgroundKind.beams, .fluid] {
            var animator = BackgroundAnimator()
            animator.configure(BackgroundConfiguration(kind: kind, colors: colors), animated: false)
            let response = entrance.map { frame in
                animator.advance(by: 1 / 30, frame: frame)
                return kind == .beams ? animator.beams.hazeFill : animator.fluid.body
            }
            let half = response.max()! / 2
            let ticks = (response.firstIndex { $0 >= half } ?? response.count) - 29
            print("Lead entrance, \(kind): half of peak after \(ticks) analysis ticks")
            check(half > 0.1 && (3...10).contains(ticks), "respond to a sustained entrance within a third of a second")
            check(response[149] < 0.04, "a lead must clear within one second of silence")
        }

        var rain = BackgroundAnimator()
        rain.configure(BackgroundConfiguration(kind: .rain, colors: colors, strobe: true), animated: false)
        for _ in 0..<900 { rain.advance(by: 1 / 30, frame: .quiet) }
        check(rain.rain.strikes == 0, "the fallback storm timer must not flash in silence")
    }

    static func themeChecks(device: MTLDevice) {
        let verse: [Float] = [440, 554, 659, 494, 554, 440, 659, 554, 494, 440, 554, 659]
        let hook: [Float] = [784, 1047, 932, 698, 784, 932, 1047, 698, 932, 1047, 784, 698]
        func phrase(_ pitches: [Float], _ gain: Float) -> [(Float, Float, Float)] {
            pitches.map { ($0, gain, 0.5) }
        }
        let soft = phrase(verse, 0.026), loud = phrase(hook, 0.32)
        let frames = tones(soft + loud + soft + loud)
        let themes = frames.map(\.layers.theme)
        check(themes.prefix(360).allSatisfy { $0.lagBlocks == 0 }, "a first hearing must not be a reprise")
        let first = themes.firstIndex { $0.lagBlocks != 0 } ?? themes.count
        print("Theme: first recall after \(first - 360) ticks, verse \(themes[539]), chorus \(themes[719])")
        check((360...510).contains(first), "find the verse within five seconds of its return")
        for tick in [539, 719] {
            let cue = themes[tick]
            check(cue.lagBlocks == 36 && cue.motif != 0 && cue.motif == themes[tick - 360].motif,
                  "return the original look on the aligned phrase at \(tick)")
            check(cue.section == (tick == 539 ? .verse : .chorus), "contrast the recurring quiet and full sections")
        }
        check(themes[179].motif != themes[359].motif, "the two melodies must have distinct looks")
        let shifted = tones(soft + loud + [(0, 0, 0.17)] + phrase(verse, 0.0026))
        check(shifted.suffix(45).contains { (36...37).contains($0.layers.theme.lagBlocks) }, "allow a half-block offset and −20 dB")
        let reordered = tones(soft + loud + phrase(verse.reversed(), 0.026))
        check(reordered.allSatisfy { $0.layers.theme.lagBlocks == 0 }, "sharing notes in a different order isn't a reprise")
        let forward = phrase(verse, 0.18), backward = phrase(verse.reversed(), 0.25)
        let close = tones(forward + backward + forward + backward).map(\.layers.theme)
        for end in [540, 720] {
            let label: MusicalTheme.Section = end == 540 ? .verse : .chorus
            check(close[(end - 30)..<end].allSatisfy { $0.lagBlocks == 36 && $0.section == label },
                  "the last second of a same-key return stays classified at 3 dB: \(close[end-1])")
        }
        check(close[179].motif != close[359].motif, "a different phrase in the same key gets its own gesture")
        let faster = tones(soft + loud + verse.map { ($0, 0.026, 0.475) })
        check(faster.suffix(45).contains { (35...36).contains($0.layers.theme.lagBlocks) }, "allow a faster reprise")
        for length in [4, 7] {
            let fast = Array(repeating: verse, count: length == 4 ? 4 : 2).flatMap { $0 }.map { ($0, Float(0.16), Float(length) / 30) }
            let rapid = tones(fast + loud + [(0, 0, 0.17)] + fast)
            let recognized = rapid.suffix(45).filter { $0.layers.theme.lagBlocks > 0 }.count
            print("Theme: \(length)-tick notes, shifted by five ticks, \(recognized) of last 45 frames recalled")
            check(recognized >= 20, "allow a shifted rapid figure to return")
        }
        layeredThemeChecks(verse: verse, hook: hook)
        let loop = Array(repeating: phrase([440, 554, 659, 494], 0.25), count: 30).flatMap { $0 }
        check(tones(loop).allSatisfy { $0.layers.theme.lagBlocks == 0 }, "a continuous vamp needs a contrast before returning")
        let levelOnly = Array(repeating: phrase([440, 554, 659, 494], 0.02), count: 3).flatMap { $0 }
        let louder = Array(repeating: phrase([440, 554, 659, 494], 0.4), count: 3).flatMap { $0 }
        check(tones(levelOnly + louder + levelOnly).allSatisfy { $0.layers.theme.lagBlocks == 0 }, "a volume ride on a loop isn't a verse")
        let drums = SyntheticTrack.frames([(SyntheticTrack(kick: 0.5, hats: 0.2, snare: 0.2), 20)])
        check(drums.allSatisfy { $0.layers.theme == MusicalTheme() }, "percussion cannot supply the tune")
        check(tones([(440, 0.2, 20)]).allSatisfy { $0.layers.theme == MusicalTheme() }, "a drone has no phrase")
        let analyzer = SpectrumAnalyzer()!
        _ = tones(soft + loud, analyzer: analyzer)
        analyzer.reset(keepingThemes: true)
        let resumed = tones(soft, analyzer: analyzer)
        check(resumed.prefix(119).allSatisfy { $0.layers.theme == MusicalTheme() }, "no phrase may bridge a pause")
        check(resumed.last?.layers.theme.lagBlocks == 36, "a completed phrase survives a pause")
        analyzer.reset()
        check(tones(soft, analyzer: analyzer).allSatisfy { $0.layers.theme.lagBlocks == 0 }, "a reset forgets the previous song")
        let gap = tones(loud + [(0, 0, 2)] + soft, analyzer: analyzer)
        check(gap[210..<340].allSatisfy { $0.layers.theme.lagBlocks == 0 }, "do not match through an audio gap")
        themeRendering(device: device, passage: Array(frames.suffix(90)))
        themeCapacity()
    }

    static func layeredThemeChecks(verse: [Float], hook: [Float]) {
        let size = Int(SpectrumAnalyzer.sampleRate / 30)
        let pad: [Float] = [370, 587, 830, 622]
        let replacement: [Float] = [659, 440, 554, 659, 440, 494, 440, 659, 554, 494, 659, 554]
        for changeLead in [false, true] {
            let analyzer = SpectrumAnalyzer()!
            let notes = verse + hook + (changeLead ? replacement : verse)
            var left = [Float](repeating: 0, count: size), right = left
            var matches = 0
            for tick in 0..<540 {
                let pitch = notes[tick / 15]
                let backing = pad[tick / 15 % pad.count]
                for sample in left.indices {
                    let phase = 2 * Float.pi * Float((tick % 15) * size + sample) / SpectrumAnalyzer.sampleRate
                    let voice = 0.1 * sinf(phase * pitch) + (tick < 360 ? 0.09 : 0.04) * sinf(2 * phase * pitch)
                        + (tick < 360 ? 0.04 : 0.09) * sinf(3 * phase * pitch)
                    let chord = 0.17 * (sinf(phase * backing) + 0.5 * sinf(2 * phase * backing))
                    left[sample] = voice + chord
                    right[sample] = voice - chord
                }
                let theme = analyzer.process(left: left, right: right, count: size).layers.theme
                if theme.lagBlocks > 0 { matches += 1 }
            }
            check(changeLead ? matches == 0 : matches >= 20, "follow a changing lead timbre over the same stereo accompaniment (\(changeLead), \(matches))")
        }
    }

    static func themeCapacity() {
        var memory = SongMemory()
        var partials = Partials()
        partials.amplitude[0] = 0.1
        let power = partials.amplitude * partials.amplitude
        let notes: [Float] = [440, 554, 659, 494, 554, 440, 659, 554, 494, 440, 554, 659,
                              784, 1047, 932, 698, 784, 932, 1047, 698, 932, 1047, 784, 698]
        var recalls = 0
        let start = DispatchTime.now().uptimeNanoseconds
        let allocations = AllocationCounter.allocations {
            for tick in 0..<21600 {
                partials.frequency[0] = notes[(tick / 15) % notes.count]
                memory.listen(partials, powers: power, centre: .one, level: 0.6, energy: 0.6)
                if tick > 21000, memory.theme.lagBlocks > 0 { recalls += 1 }
            }
        }
        let micros = Double(DispatchTime.now().uptimeNanoseconds - start) / 21600000
        print(String(format: "Theme memory, 12 minutes: %.2f µs/tick, %d allocations", micros, allocations))
        check(allocations == 0 && recalls > 300, "recognition must survive wrapping and allocate nothing per frame")
        var seed: UInt64 = 173
        var falseReturns = 0
        var slowest: UInt64 = 0
        let searchStart = DispatchTime.now().uptimeNanoseconds
        for tick in 0..<21600 {
            if tick.isMultiple(of: 10) {
                seed = seed &* 6364136223846793005 &+ 1
                partials.frequency[0] = 440 * exp2f(Float((seed >> 32) % 12) / 12)
            }
            let before = DispatchTime.now().uptimeNanoseconds
            memory.listen(partials, powers: power, centre: .one, level: 0.6, energy: 0.6)
            slowest = max(slowest, DispatchTime.now().uptimeNanoseconds - before)
            if tick > 120, memory.theme.lagBlocks > 0 { falseReturns += 1 }
        }
        let search = Double(DispatchTime.now().uptimeNanoseconds - searchStart) / 21600000
        print(String(format: "Theme full history search: %.2f µs/tick, slowest %.1f µs, %d stray ticks", search, Double(slowest) / 1000, falseReturns))
        check(falseReturns == 0, "unrelated notes must not trigger returns across a long history")
    }

    static func themeRendering(device: MTLDevice, passage: [SpectrumFrame]) {
        let control = passage.map { frame in
            var clean = frame
            clean.layers.theme = MusicalTheme()
            return clean
        }
        let colors = Covers.palette(Covers.sunset)
        var sheet: [[RenderedFrame]] = []
        for kind in VisualSettings.BackgroundKind.allCases {
            let renderer = try! OffscreenRenderer(device: device, width: 480, height: 300)
            let twin = try! OffscreenRenderer(device: device, width: 480, height: 300)
            var plain = BackgroundAnimator()
            plain.configure(BackgroundConfiguration(kind: kind, colors: colors), animated: false)
            var themed = plain
            if kind == .chladni {
                shake(renderer, &plain, control)
                shake(twin, &themed, passage)
            } else {
                play(&plain, control)
                play(&themed, passage)
            }
            let before = renderer.render(plain), after = twin.render(themed)
            sheet.append([before, after])
            let delta = after.difference(from: before)
            print("Theme, \(kind): mean pixel difference \(delta)")
            let legible = kind == .highway ? after.share(above: legibleLuma) < 0.06 && after.meanLuma < 0.2
                : after.maxLuma <= legibleLuma
            check(delta > 0.0001 && legible, "\(kind) must visibly recall the motif within the light budget")
            for _ in 0..<160 { themed.coast(by: 1 / 60) }
            let still = themed.motif
            themed.coast(by: 1 / 30)
            check(themed.motif == still, "\(kind) must stop easing the motif when paused")
            themed.receive(.quiet, discontinuity: true)
            check(themed.motif == .zero, "\(kind) cannot inherit another song's motif")
        }
        Previews.sheet(sheet, "themes", scale: 0.75)
        var disabled = BackgroundAnimator()
        disabled.configure(BackgroundConfiguration(colors: colors, reactivity: 0), animated: false)
        play(&disabled, passage)
        check(disabled.motif == .zero, "zero reactivity leaves the arrangement alone")
    }

    /// Keep the level constant while changing one musical property at a time.
    static func phrasingChecks(device: MTLDevice) {
        let analyzer = SpectrumAnalyzer()!
        let block = Int(SpectrumAnalyzer.sampleRate / 30)
        let zero = [Float](repeating: 0, count: block)
        func panned(_ hz: Float) -> MusicLayers {
            var heard = MusicLayers()
            for tick in 0..<45 {
                let left = (0..<block).map { 0.18 * sinf(2 * .pi * hz * Float(tick * block + $0) / 44100) }
                heard = analyzer.process(left: left, right: zero, count: block).layers
            }
            return heard
        }
        let low = panned(510), high = panned(1320)
        check(low.contour < -0.04 && high.contour > 0.1, "hard-panned pitch must bend the melody cue (\(low.contour), \(high.contour))")
        check(high.lead > 0.5 * high.mid, "a lone wide melody must escape the centre-only fallback")
        let chord = layers([(SyntheticTrack(spread: 0.3), 3)])
        check(mean(chord, \.harmony) > high.harmony + 0.1, "a chord must move the harmony cue independently of the lead")
        var late = zero
        for i in (block - 120)..<block { late[i] = i.isMultiple(of: 2) ? 0.2 : -0.2 }
        analyzer.reset()
        let crack = analyzer.process(left: zero, right: late, count: block)
        check(crack.layers.edge > 0.9, "a short right-channel attack near the Hann edge must register now")
        check(analyzer.process(left: zero, right: zero, count: 0).layers.edge == 0, "a gap can't repeat the attack")
        let buried = layers([(SyntheticTrack(bass: 0.5, hats: 0.065), 6)])
        let hats = hits(buried, \.hat)
        let expected = (0..<48).map { Int(Float($0) * 3.75) }
        let timed = expected.filter { tick in hats.contains { abs($0 - tick) <= 1 } }.count
        print("Short windows: \(timed) of 48 soft hats over bass, \(hats.count - timed) unmatched")
        check(timed >= 40 && hats.count - timed < 3, "recover short hats under a sustained bass note at the right time")

        var detector = BeatDetector()
        var sound = SpectrumFrame.quiet
        sound.rms = 0.2
        sound.layers.activity = 0.55
        sound.layers.tempo = 120
        sound.layers.confidence = 1
        sound.layers.beats = 0.5
        sound.layers.kick = 1
        let off = detector.update(sound, dt: 1 / 30)
        sound.layers.beats = 1
        let on = detector.update(sound, dt: 0.25)
        check(off.kick >= 0.85 && off.beat == 0 && on.beat == 1, "syncopation should move the picture without taking the downbeat")
        sound.layers.kick = 0

        var sequence = BeatDetector()
        var changes: [BeatDetector.Change] = []
        var rig = BackgroundAnimator()
        rig.configure(BackgroundConfiguration(kind: .beams), animated: false)
        for i in 0..<360 {
            sound.layers.beats = Float(i) / 15
            sound.layers.kick = i % 15 == 0 && !(210..<300).contains(i) ? 1 : 0
            for bin in sound.bands.indices {
                sound.bands[bin] = (bin < 24) == (i < 150) ? 0.6 : 0.1
            }
            let pulse = sequence.update(sound, dt: 1 / 30)
            if pulse.change != .none { changes.append(pulse.change) }
            rig.advance(by: 1 / 30, frame: sound)
            if i == 205 { check(rig.beams.pattern != .fan, "a sustained timbre change should cue Beams before 32 beats") }
        }
        check(changes == [.instrumentation, .breakdown, .drop], "equal-level instrumentation, break and return, once each (\(changes))")
        print("Phrasing: \(changes); strong offbeat \(off.kick), grid beat \(on.beat)")
        var crescendo = BeatDetector()
        var peak: Float = 0
        var falseChanges = 0
        for tick in 0..<240 {
            var rise = sound
            rise.bands = SpectrumBands()
            for bin in rise.bands.indices { rise.bands[bin] = 0.08 + Float(tick) / 340 }
            rise.layers.activity = rise.bands[0]
            let pulse = crescendo.update(rise, dt: 1 / 30)
            peak = max(peak, pulse.build)
            if pulse.change != .none { falseChanges += 1 }
        }
        check(falseChanges == 0, "level alone must not invent a drop or instrumentation change")
        check(peak > 0.55, "a sustained rise should build before the drums return")
        for _ in 0..<90 { _ = crescendo.update(.quiet, dt: 1 / 30) }
        check(crescendo.pulse.build == 0 && crescendo.pulse.groove == 0 && crescendo.pulse.texture == 0,
              "a long silence clears phrase history")

        // The control and variant share the same sound level, tempo and
        // palette. Verify the effect at the output of the actual shaders.
        let renderer = try! OffscreenRenderer(device: device, width: 480, height: 300)
        let colors = Covers.palette(Covers.sunset)
        for kind in [VisualSettings.BackgroundKind.fluid, .rain, .highway] {
            var a = BackgroundAnimator()
            a.configure(BackgroundConfiguration(kind: kind, colors: colors), animated: false)
            var b = a
            var changed = sound
            switch kind {
            case .fluid: changed.layers.harmony = 0.6
            case .rain: changed.layers.high = 0.85; changed.layers.edge = 0.9
            case .highway: changed.layers.harmony = 0.6
            default: break
            }
            for i in 0..<120 {
                if kind == .highway { changed.layers.snare = i % 10 == 0 ? 0.8 : 0 }
                a.advance(by: 1 / 30, frame: sound)
                b.advance(by: 1 / 30, frame: changed)
            }
            if kind == .highway { check(a.highway.cars != b.highway.cars && b.highway.level > a.highway.level, "groove drives traffic and harmony lights the street") }
            if kind == .rain { check(b.rain.amount > a.rain.amount + 0.04, "high texture should thicken rain at the same level") }
            let difference = renderer.render(a).difference(from: renderer.render(b))
            print("Phrasing, \(kind): mean pixel difference \(difference)")
            check(difference > 0.0001, "\(kind) must draw its new musical cue")
        }
    }

    // MARK: - Beats

    static func beats(_ frames: [SpectrumFrame]) -> [Int] {
        var detector = BeatDetector()
        return frames.indices.filter { detector.update(frames[$0], dt: 1 / 30).beat > 0 }
    }

    static func detectorChecks() {
        check(beats(Array(repeating: .quiet, count: 120)).isEmpty, "silence must never beat")
        let pad = SyntheticTrack(pad: 0.1)
        check(beats(SyntheticTrack.frames([(pad, 4)])).isEmpty, "a soft pad without drums must not beat")
        let drone = SyntheticTrack(bass: 0.6, pad: 0.2)
        let droneBeats = beats(SyntheticTrack.frames([(drone, 4)]))
        check(droneBeats.count <= 1, "a sustained bassline must not wobble on every frame (\(droneBeats.count) beats)")

        let groove = SyntheticTrack(kicksPerSecond: 2, kick: 0.8, bass: 0.15, pad: 0.1, hats: 0.08)
        let grooveBeats = beats(SyntheticTrack.frames([(groove, 6)]))
        check((10...13).contains(grooveBeats.count), "2 kicks a second for 6 s must give about 12 beats, got \(grooveBeats.count)")
        let kickFrames = (0..<12).map { Int((groove.kickOffset + Float($0) * 0.5) * 30) }
        let onTime = grooveBeats.filter { beat in kickFrames.contains { abs($0 - beat) <= 2 } }
        check(onTime.count >= grooveBeats.count - 1, "beats must land on the kicks (\(onTime.count) of \(grooveBeats.count))")

        let frantic = SyntheticTrack(kicksPerSecond: 8, kick: 0.8, bass: 0.2, pad: 0.15, hats: 0.1)
        let franticBeats = beats(SyntheticTrack.frames([(frantic, 4)]))
        let gaps = zip(franticBeats.dropFirst(), franticBeats).map { $0 - $1 }
        check(franticBeats.count >= 6 && franticBeats.count <= 12 && gaps.allSatisfy { $0 >= 10 },
              "8 kicks a second must still beat, but no more than 3 times a second (\(franticBeats))")

        var detector = BeatDetector()
        var quietEnergy: Float = 0, loudEnergy: Float = 0, peakLift: Float = 0
        for (i, frame) in SyntheticTrack.frames([(pad, 4), (groove, 3)]).enumerated() {
            let pulse = detector.update(frame, dt: 1 / 30)
            if i == 119 { quietEnergy = pulse.energy }
            if i >= 120 { peakLift = max(peakLift, pulse.lift) }
            loudEnergy = pulse.energy
        }
        check(loudEnergy > quietEnergy + 0.25, "energy must follow loudness (\(quietEnergy) → \(loudEnergy))")
        check(peakLift > 0.8, "a drop after a quiet passage must lift (\(peakLift))")
    }

    // MARK: - Driving the animator like the app

    /// Analysis at 30 Hz, the display at 60: each analysis frame is received once
    /// and the motion steps twice. `each` sees every display frame.
    static func play(_ animator: inout BackgroundAnimator, _ frames: [SpectrumFrame],
                     each: (inout BackgroundAnimator, _ analysis: Int, _ display: Int) -> Void = { _, _, _ in }) {
        for (i, frame) in frames.enumerated() {
            animator.receive(frame)
            for half in 0..<2 {
                animator.step(by: 1 / 60)
                each(&animator, i, i * 2 + half)
            }
        }
    }

    static let neutral = [RGB(r: 0.86, g: 0.87, b: 0.9), RGB(r: 0.62, g: 0.63, b: 0.66), RGB(r: 0.95, g: 0.93, b: 0.88),
                          RGB(r: 0.5, g: 0.52, b: 0.56), RGB(r: 0.78, g: 0.78, b: 0.8)]

    // MARK: - Fluid

    static func fluidChecks(device: MTLDevice) {
        guard let renderer = try? OffscreenRenderer(device: device) else { fail("cannot build the offscreen renderer") }
        let palettes: [(String, [RGB])] = [("sunset", Covers.palette(Covers.sunset)), ("ocean", Covers.palette(Covers.ocean)),
                                          ("navy", Covers.palette(Covers.navy)), ("neutral", neutral)]
        let quietTrack = SyntheticTrack(pad: 0.05)
        let groove = SyntheticTrack(kicksPerSecond: 2, kick: 0.9, bass: 0.2, pad: 0.15, hats: 0.08, snare: 0.25, vocal: 0.1)
        let quietFrames = SyntheticTrack.frames([(quietTrack, 3)])
        // One kick after a quiet stretch: the twin keeps the quiet frames.
        let hitFrames = SyntheticTrack.frames([(quietTrack, 3), (SyntheticTrack(kicksPerSecond: 0.25, kick: 1, pad: 0.05, kickOffset: 3.0), 1.5)])
        let loudFrames = SyntheticTrack.frames([(groove, 6)])
        var rows: [[RenderedFrame]] = []

        for (index, (name, colors)) in palettes.enumerated() {
            let settings = BackgroundConfiguration(kind: .fluid, colors: colors)
            var quiet = BackgroundAnimator()
            quiet.configure(settings, animated: false)
            play(&quiet, quietFrames)
            let quietFrame = renderer.render(quiet)

            var hit = BackgroundAnimator()
            hit.configure(settings, animated: false)
            var twin = hit
            var hitIndex = -1
            var swell: (frame: RenderedFrame, twin: RenderedFrame)?
            var settled: (frame: RenderedFrame, twin: RenderedFrame)?
            var peakBreath: Float = 0
            for (i, frame) in hitFrames.enumerated() {
                hit.advance(by: 1 / 30, frame: frame)
                twin.advance(by: 1 / 30, frame: i < quietFrames.count ? frame : quietFrames[quietFrames.count - 1])
                if hitIndex < 0, hit.pulse.kick > 0, i >= quietFrames.count { hitIndex = i }
                peakBreath = max(peakBreath, hit.fluid.breath.position)
                // The breath peaks a few frames after the kick, then lets go.
                if hitIndex >= 0, i == hitIndex + 6 { swell = (renderer.render(hit), renderer.render(twin)) }
                if hitIndex >= 0, i == hitIndex + 36 { settled = (renderer.render(hit), renderer.render(twin)) }
            }
            guard let swell, let settled else { fail("\(name): the kick after a quiet stretch must register") }
            let moved = swell.frame.difference(from: swell.twin)
            check(peakBreath > 0.3, "\(name): a kick must make the field breathe (\(peakBreath))")
            check(moved > 0.004, "\(name): the breath must visibly move the ink (\(moved))")
            check(settled.frame.difference(from: settled.twin) < moved * 0.5, "\(name): the breath must settle within a second")
            check(swell.frame.meanLuma > swell.twin.meanLuma * 1.04,
                  "\(name): a kick must swell the glow (\(swell.twin.meanLuma) → \(swell.frame.meanLuma))")
            // A breath, not a shove: with the glow off, the frame after a kick is
            // mostly the frame without it zoomed in about the centre (the kick's
            // click also fills the ink a little through the mids).
            var still = BackgroundAnimator(), breathing = BackgroundAnimator()
            let dark = BackgroundConfiguration(kind: .fluid, colors: colors, glow: 0, punch: 2)
            still.configure(dark, animated: false)
            breathing.configure(dark, animated: false)
            for (i, frame) in hitFrames.prefix(hitIndex + 7).enumerated() {
                breathing.advance(by: 1 / 30, frame: frame)
                still.advance(by: 1 / 30, frame: i < quietFrames.count ? frame : quietFrames[quietFrames.count - 1])
            }
            let breathed = renderer.render(breathing), unbreathed = renderer.render(still)
            let factor = 1 / (1 - 0.035 * breathing.fluid.breath.position)
            let asZoom = breathed.difference(from: unbreathed.zoomed(factor))
            check(asZoom < breathed.difference(from: unbreathed) * 0.7 && factor > 1.02,
                  "\(name): the breath must be a zoom about the centre (\(breathed.difference(from: unbreathed)) → \(asZoom) once zoomed)")

            var loud = BackgroundAnimator()
            loud.configure(settings, animated: false)
            var loudFrame: RenderedFrame?
            play(&loud, loudFrames) { animator, i, display in
                if display == loudFrames.count * 2 - 16 { loudFrame = renderer.render(animator) }
            }
            check(loudFrame!.meanLuma > quietFrame.meanLuma, "\(name): a loud passage must glow more than a quiet one")

            // Crossfade from the previous palette while the music plays.
            let previous = palettes[(index + palettes.count - 1) % palettes.count].1
            var fade = BackgroundAnimator()
            fade.configure(BackgroundConfiguration(kind: .fluid, colors: previous), animated: false)
            for frame in quietFrames.prefix(30) { fade.advance(by: 1 / 30, frame: frame) }
            let start = renderer.render(fade).meanColor
            fade.configure(settings, animated: true)
            var steps: [RenderedFrame] = []
            for frame in quietFrames.dropFirst(30).prefix(Int(BackgroundAnimator.crossfade * 30) + 2) {
                fade.advance(by: 1 / 30, frame: frame)
                steps.append(renderer.render(fade))
            }
            let end = steps.last!.meanColor
            let distances = steps.map { simd_distance($0.meanColor, end) }
            let jumps = zip(steps.dropFirst(), steps).map { simd_distance($0.meanColor, $1.meanColor) }
            check(simd_distance(start, end) > 0.01, "\(name): palettes must differ for the crossfade check")
            check(jumps.max()! < simd_distance(start, end) * 0.2,
                  "\(name): a cover change must crossfade, not snap (largest step \(jumps.max()!))")
            check(distances[distances.count / 2] > 0.1 * simd_distance(start, end) && distances[distances.count / 2] < simd_distance(start, end),
                  "\(name): halfway through the crossfade, both palettes must show")

            for frame in [quietFrame, swell.frame, loudFrame!] + steps {
                check(frame.maxLuma <= legibleLuma, "\(name): Fluid must stay under the legibility limit (\(frame.maxLuma))")
            }
            Previews.write(quietFrame, "fluid-\(name)-1-quiet")
            Previews.write(swell.frame, "fluid-\(name)-2-bass-breath")
            Previews.write(loudFrame!, "fluid-\(name)-3-loud")
            rows.append([quietFrame, swell.twin, swell.frame, settled.frame, loudFrame!, steps[steps.count / 2]])
        }
        Previews.sheet(rows, "fluid-sheet", scale: 0.4)

        // Calm: with the glow off, the picture moves as smoothly on a kick as
        // between kicks. The old random jolt spiked several times the median here.
        var calm = BackgroundAnimator()
        calm.configure(BackgroundConfiguration(kind: .fluid, colors: Covers.palette(Covers.sunset), glow: 0), animated: false)
        var last: RenderedFrame?
        var changes: [Float] = []
        play(&calm, Array(loudFrames.prefix(120))) { animator, i, _ in
            guard i >= 45 else { return }
            let frame = renderer.render(animator)
            if let last { changes.append(frame.difference(from: last)) }
            last = frame
        }
        let median = changes.sorted()[changes.count / 2]
        print(String(format: "Fluid motion per 60 Hz frame through a groove: median %.4f, largest %.4f (%.1f×)",
                     median, changes.max()!, changes.max()! / median))
        check(changes.max()! < median * 2.5, "Fluid must not jolt on the beat (largest step \(changes.max()!) vs median \(median))")

        // The brightest settings with the loudest music still keep text readable.
        var extreme = BackgroundAnimator()
        extreme.configure(BackgroundConfiguration(kind: .fluid, colors: [RGB(r: 1, g: 0.95, b: 0.6), RGB(r: 0.9, g: 1, b: 0.9)],
                                                  reactivity: 2, speed: 2, glow: 2, punch: 2, vividness: 1.5), animated: false)
        var brightest: Float = 0, meanest: Float = 0
        for (i, frame) in loudFrames.enumerated() {
            extreme.advance(by: 1 / 30, frame: frame)
            if i % 3 == 0 || extreme.pulse.beat > 0 {
                let rendered = renderer.render(extreme)
                brightest = max(brightest, rendered.maxLuma)
                meanest = max(meanest, rendered.meanLuma)
            }
        }
        check(brightest <= legibleLuma && meanest < 0.32,
              "Fluid at full glow on a pale cover must stay dark enough for white text (peak \(brightest), mean \(meanest))")
    }

    // MARK: - Rain

    static func rainChecks(device: MTLDevice) {
        guard let renderer = try? OffscreenRenderer(device: device) else { fail("cannot build the offscreen renderer") }
        let palettes: [(String, [RGB])] = [("sunset", Covers.palette(Covers.sunset)), ("ocean", Covers.palette(Covers.ocean)),
                                          ("navy", Covers.palette(Covers.navy)), ("neutral", neutral)]
        let quietTrack = SyntheticTrack(pad: 0.05)
        let groove = SyntheticTrack(kicksPerSecond: 2, kick: 0.9, bass: 0.2, pad: 0.15, hats: 0.08, snare: 0.25, vocal: 0.1)
        let quietFrames = SyntheticTrack.frames([(quietTrack, 3)])
        // One kick after a quiet stretch, then quiet again until its drops have dried.
        let hitFrames = SyntheticTrack.frames([(quietTrack, 3), (SyntheticTrack(kicksPerSecond: 0.2, kick: 1, pad: 0.05, kickOffset: 3.0), 4)])
        let loudFrames = SyntheticTrack.frames([(groove, 6)])
        var rows: [[RenderedFrame]] = []

        for (name, colors) in palettes {
            let settings = BackgroundConfiguration(kind: .rain, colors: colors)
            var quiet = BackgroundAnimator()
            quiet.configure(settings, animated: false)
            play(&quiet, quietFrames)
            let quietFrame = renderer.render(quiet)
            check(renderer.render(quiet).difference(from: quietFrame) == 0, "\(name): rain that isn't stepped must not move")

            var hit = BackgroundAnimator()
            hit.configure(settings, animated: false)
            var twin = hit
            var hitIndex = -1
            var landed: (frame: RenderedFrame, twin: RenderedFrame)?
            var dried: (frame: RenderedFrame, twin: RenderedFrame)?
            var shake: Float = 0
            for (i, frame) in hitFrames.enumerated() {
                hit.advance(by: 1 / 30, frame: frame)
                twin.advance(by: 1 / 30, frame: quietFrames[min(i, quietFrames.count - 1)])
                if hitIndex < 0, hit.pulse.kick > 0, i >= quietFrames.count { hitIndex = i }
                shake = max(shake, abs(hit.rain.jolt.position))
                if hitIndex >= 0, i == hitIndex + 6 { landed = (renderer.render(hit), renderer.render(twin)) }
                if hitIndex >= 0, i == hitIndex + 100 { dried = (renderer.render(hit), renderer.render(twin)) }
            }
            guard let landed, let dried else { fail("\(name): the kick after a quiet stretch must register") }
            let struck = landed.frame.difference(from: landed.twin)
            check(hit.rain.kicks.0.z > 0, "\(name): a kick must land heavy drops")
            check(shake > 0.0004 && shake < 0.004, "\(name): a kick must shiver the pane, by a point or two at most (\(shake) of the height)")
            check(struck > 0.002, "\(name): the drops a kick lands must show (\(struck))")
            check(dried.frame.difference(from: dried.twin) < struck * 0.6,
                  "\(name): a kick's drops must dry within a few seconds (\(struck) → \(dried.frame.difference(from: dried.twin)))")

            var loud = BackgroundAnimator()
            loud.configure(settings, animated: false)
            var loudFrame: RenderedFrame?
            var lumas: [Float] = []
            play(&loud, loudFrames) { animator, i, display in
                if display == loudFrames.count * 2 - 16 { loudFrame = renderer.render(animator) }
                if i >= 90, i < 150 { lumas.append(renderer.render(animator).meanLuma) }
            }
            check(loud.rain.amount > quiet.rain.amount + 0.2,
                  "\(name): a loud passage must rain harder than a quiet one (\(quiet.rain.amount) → \(loud.rain.amount))")
            check(loud.rain.running > quiet.rain.running * 1.5, "\(name): and its drops must run faster")
            // Nothing in it flashes: the whole frame's light changes by little from one frame to the next, kick or no kick.
            let steps = zip(lumas.dropFirst(), lumas).map { abs($0 - $1) }
            check(steps.max()! < 0.02, "\(name): rain must not flash on the beat (largest step in mean luma \(steps.max()!))")

            for frame in [quietFrame, landed.frame, loudFrame!] {
                check(frame.maxLuma <= legibleLuma && frame.meanLuma < 0.2,
                      "\(name): Rain must stay dark enough for text (peak \(frame.maxLuma), mean \(frame.meanLuma))")
            }
            print(String(format: "Rain, %@: mean luma %.3f quiet, %.3f loud; a kick's drops change %.4f of the frame", name,
                         quietFrame.meanLuma, loudFrame!.meanLuma, struck))
            Previews.write(quietFrame, "rain-\(name)-1-quiet")
            Previews.write(landed.frame, "rain-\(name)-2-kick")
            Previews.write(loudFrame!, "rain-\(name)-3-loud")
            rows.append([quietFrame, landed.twin, landed.frame, dried.frame, loudFrame!])
        }
        Previews.sheet(rows, "rain-sheet", scale: 0.4)

        // The brightest settings with the loudest music on a pale cover still keep text readable.
        var extreme = BackgroundAnimator()
        extreme.configure(BackgroundConfiguration(kind: .rain, colors: [RGB(r: 1, g: 0.95, b: 0.6), RGB(r: 0.9, g: 1, b: 0.9)],
                                                  reactivity: 2, speed: 2, glow: 2, punch: 2, vividness: 1.5), animated: false)
        var brightest: Float = 0, meanest: Float = 0
        for (i, frame) in loudFrames.enumerated() {
            extreme.advance(by: 1 / 30, frame: frame)
            if i % 3 == 0 || extreme.pulse.beat > 0 {
                let rendered = renderer.render(extreme)
                brightest = max(brightest, rendered.maxLuma)
                meanest = max(meanest, rendered.meanLuma)
            }
        }
        check(brightest <= legibleLuma && meanest < 0.32,
              "Rain at full glow on a pale cover must stay dark enough for white text (peak \(brightest), mean \(meanest))")

        // Lightning is what the strobe setting means here: off unless asked for, on a beat
        // where the song steps up, two strokes and gone, and never close to three flashes a second.
        let storm = SyntheticTrack.frames([(quietTrack, 4), (groove, 8)])
        for strobe in [false, true] {
            var configuration = BackgroundConfiguration(kind: .rain, colors: Covers.palette(Covers.sunset), glow: 2)
            configuration.strobe = strobe
            var animator = BackgroundAnimator()
            animator.configure(configuration, animated: false)
            var cells: [[Float]] = Array(repeating: [], count: 17)
            var strikes: [Int] = []
            var peak: Float = 0
            var lit: RenderedFrame?
            var unlit: Float = 0
            for (i, frame) in storm.enumerated() {
                let before = animator.rain.strikes
                if lit == nil { unlit = renderer.render(animator).meanLuma }
                animator.advance(by: 1 / 30, frame: frame)
                if animator.rain.strikes > before { strikes.append(i) }
                let rendered = renderer.render(animator)
                peak = max(peak, rendered.maxLuma)
                if lit == nil, animator.rain.flash > 0.6 { lit = rendered }
                let grid = rendered.relativeLuminance(columns: 4, rows: 4)
                for (c, value) in grid.enumerated() { cells[c].append(value) }
                cells[16].append(grid.reduce(0, +) / 16)
            }
            let worst = cells.map { mostFlashesPerSecond(transitions($0)) }.max()!
            if strobe {
                guard let lit else { fail("lightning must strike when the song steps up") }
                check(strikes.first! >= 4 * 30, "lightning must wait for the song to step up (first strike at frame \(strikes.first!))")
                check(zip(strikes.dropFirst(), strikes).allSatisfy { $0 - $1 >= Int(RainMotion.strikeInterval * 30) },
                      "strikes must be at least \(RainMotion.strikeInterval) s apart (\(strikes))")
                check(lit.meanLuma > unlit + 0.06, "a strike must light the whole pane (mean luma \(unlit) → \(lit.meanLuma))")
                check(worst <= 2, "a strike is two strokes: no region may flash more often (\(worst) a second)")
                check(peak <= legibleLuma, "lightning must stay under the legibility limit (\(peak))")
                print("Rain with lightning: \(strikes.count) strikes in 8 s of a groove after 4 s of quiet; at most \(worst) WCAG flashes a second; mean luma \(lit.meanLuma) in the flash")
                // A song with no drums at all still gets its storm: a strike every 10 to 20 s, never two within 5.
                var calm = BackgroundAnimator()
                calm.configure(configuration, animated: false)
                var calmStrikes: [Int] = []
                for (i, frame) in SyntheticTrack.frames([(SyntheticTrack(pad: 0.1, vocal: 0.15), 90)]).enumerated() {
                    let before = calm.rain.strikes
                    calm.advance(by: 1 / 30, frame: frame)
                    if calm.rain.strikes > before { calmStrikes.append(i) }
                }
                check((4...10).contains(calmStrikes.count), "a drumless song must still have lightning (\(calmStrikes.count) strikes in 90 s)")
                check(zip(calmStrikes.dropFirst(), calmStrikes).allSatisfy { $0 - $1 >= Int(RainMotion.strikeInterval * 30) },
                      "and never two strikes within \(RainMotion.strikeInterval) s (\(calmStrikes))")
                print("Rain with lightning, no drums: strikes at \(calmStrikes.map { $0 / 30 }) s of 90")
                Previews.write(lit, "rain-lightning")
            } else {
                check(strikes.isEmpty && worst == 0, "lightning is opt-in (\(strikes.count) strikes, \(worst) flashes a second without it)")
            }
        }
    }

    // MARK: - Chladni

    /// Analysis frames of plain tones, one after another: each a pitch in Hz (0
    /// for silence), how loud, and for how long. The phase runs on through a
    /// change of pitch, as a singer's does.
    static func tones(_ notes: [(pitch: Float, level: Float, seconds: Float)], analyzer: SpectrumAnalyzer = SpectrumAnalyzer()!) -> [SpectrumFrame] {
        let block = Int(SpectrumAnalyzer.sampleRate / 30)
        var frames: [SpectrumFrame] = []
        var phase: Float = 0
        var samples = [Float](repeating: 0, count: block)
        for note in notes {
            for _ in 0..<Int(note.seconds * 30) {
                for i in 0..<block {
                    phase += 2 * .pi * note.pitch / SpectrumAnalyzer.sampleRate
                    if phase > 2 * .pi { phase -= 2 * .pi }
                    samples[i] = note.level * sinf(phase)
                }
                frames.append(analyzer.process(left: samples, right: samples, count: block))
            }
        }
        return frames
    }

    /// Analysis frames of sound files mixed together and looped to `seconds`.
    static func recorded(_ paths: [String], seconds: Float) -> [SpectrumFrame] {
        let block = Int(SpectrumAnalyzer.sampleRate / 30), length = Int(seconds * 30) * block
        var left = [Float](repeating: 0, count: length), right = left
        for path in paths {
            guard let file = try? AVAudioFile(forReading: URL(fileURLWithPath: path)),
                  let buffer = AVAudioPCMBuffer(pcmFormat: file.processingFormat, frameCapacity: AVAudioFrameCount(file.length)),
                  (try? file.read(into: buffer)) != nil, let data = buffer.floatChannelData, buffer.frameLength > 0 else {
                print("Chladni: cannot read \(path)")
                continue
            }
            let n = Int(buffer.frameLength), stereo = file.processingFormat.channelCount > 1
            for i in 0..<length {
                left[i] += data[0][i % n]
                right[i] += data[stereo ? 1 : 0][i % n]
            }
        }
        let analyzer = SpectrumAnalyzer()!
        return stride(from: 0, to: length, by: block).map {
            analyzer.process(left: Array(left[$0..<$0 + block]), right: Array(right[$0..<$0 + block]), count: block)
        }
    }

    /// Plays `frames` to a plate, moving its sand at every display frame as the
    /// app does. The grains are the renderer's, so each plate needs its own.
    static func shake(_ renderer: OffscreenRenderer, _ animator: inout BackgroundAnimator, _ frames: [SpectrumFrame],
                      each: (BackgroundAnimator, _ analysis: Int, _ display: Int) -> Void = { _, _, _ in }) {
        play(&animator, frames) { animator, i, display in
            renderer.encodeOnly(animator, frames: 1)
            each(animator, i, display)
        }
    }

    /// How much more light lies where the figure `p`, `q` is still than where
    /// it swings widest: 1 for sand spread evenly.
    static func gathered(_ frame: RenderedFrame, p: Int, q: Int) -> Float {
        let aspect = Float(frame.width) / Float(frame.height)
        var still: Float = 0, stillCount: Float = 0, swinging: Float = 0, swingingCount: Float = 0
        let scale: Float = p == 0 || p == q ? 1 : Float(2).squareRoot()
        for y in 0..<frame.height {
            let v = (1 - (Float(y) + 0.5) / Float(frame.height) * 2) / max(aspect, 1)
            for x in 0..<frame.width {
                let u = ((Float(x) + 0.5) / Float(frame.width) * 2 - 1) * aspect / max(aspect, 1)
                let shape = scale * (cosf(Float(p) * .pi * u) * cosf(Float(q) * .pi * v) + cosf(Float(q) * .pi * u) * cosf(Float(p) * .pi * v))
                if abs(shape) < 0.12 { still += frame.luma(x, y); stillCount += 1 }
                if abs(shape) > 0.9 { swinging += frame.luma(x, y); swingingCount += 1 }
            }
        }
        return (still / max(stillCount, 1)) / max(swinging / max(swingingCount, 1), 1e-4)
    }

    /// The size at which the plate rings from 30 Hz: its finest but for a hair,
    /// and the plate the figures named in these checks belong to.
    static let finestSize = Float(0.6).squareRoot()

    static func plate(_ colors: [RGB], reactivity: Float = 1, glow: Float = 1, punch: Float = 1, blur: Float = 1,
                      size: Float = finestSize) -> BackgroundAnimator {
        var animator = BackgroundAnimator()
        animator.configure(BackgroundConfiguration(kind: .chladni, colors: colors, reactivity: reactivity, glow: glow, punch: punch, blur: blur,
                                                   figureSize: size),
                           animated: false)
        return animator
    }

    /// A root quieter than both its overtones, an unrelated loud click,
    /// and then a genuine change of note. Use the same fixture in the GPU check.
    static func platePhrase() -> [SpectrumFrame] {
        var frames: [SpectrumFrame] = []
        for tick in 0..<100 {
            let root: Float = tick < 90 ? 500 : 750
            var frame = SpectrumFrame.quiet
            frame.rms = 0.24
            frame.partials.frequency = SIMD8(2 * root, 3 * root, root, 654, 983, 1773, 0, 0)
            frame.partials.amplitude = SIMD8(0.26, 0.22, 0.19, 0.14, 0.1, 0.08, 0, 0)
            frame.partials.rest = 0.22
            if tick == 60 {
                frame.partials.frequency[0] = 3200
                frame.partials.amplitude[0] = 0.55
            }
            frames.append(frame)
        }
        return frames
    }

    static func physicalChecks(device: MTLDevice) {
        let colors = Covers.palette(Covers.sunset)
        let unit = PhysicalPlate.frequencyUnit(size: 1)
        check(abs(unit - 12.1417) < 0.001 && PhysicalPlate.frequencyUnit(size: 2) == 4 * unit,
              "the aluminum plate's frequencies must scale with inverse length squared")
        check(MemoryLayout<PhysicalPlate.Uniforms>.stride == 720, "the CPU and Metal must agree on six waves of three mode pairs")
        func setup(offset: Bool = false, gain: Float = 1) -> BackgroundAnimator {
            var animator = BackgroundAnimator()
            animator.configure(BackgroundConfiguration(kind: .chladni, colors: colors, reactivity: gain,
                                                        chladniMode: .physical, offCenterDrive: offset), animated: false)
            return animator
        }
        func note(_ pitch: Float, level: Float = 0.2) -> SpectrumFrame {
            var frame = SpectrumFrame.quiet
            frame.partials.frequency[0] = pitch
            frame.partials.amplitude[0] = level * sqrtf(pitch / 1000)
            return frame
        }
        func renderer() -> OffscreenRenderer {
            guard let renderer = try? OffscreenRenderer(device: device, width: 768, height: 480) else { fail("physical renderer unavailable") }
            return renderer
        }
        var centered = setup(), offset = setup(offset: true)
        let even = note(13 * unit)
        centered.receive(even)
        offset.receive(even)
        let centeredMode = centered.physicalPlate.waves[0].modes[0]
        let offsetMode = offset.physicalPlate.waves[0].modes[0]
        check(centeredMode.shape.x == 1 && centeredMode.shape.y == 3 && offsetMode.shape.x == 2 && offsetMode.shape.y == 3,
              "the central drive must reject even modes that an offset drive reaches")
        check(abs(offsetMode.response.y + PhysicalPlate.quality) < 0.001 && abs(offsetMode.response.x) < 0.001,
              "the resonant response must lag by a quarter cycle")
        check(offsetMode.response.z > 10 * centeredMode.response.z, "detuning must reduce motion, not renormalize it")
        offset.step(by: 1 / 60)
        let first = offset.physicalPlate.waves[0].drive
        offset.step(by: 1 / 60)
        let second = offset.physicalPlate.waves[0].drive
        offset.advance(by: 1 / 60, frame: .quiet)
        let third = offset.physicalPlate.waves[0].drive
        func strength(_ drive: SIMD4<Float>) -> Float { simd_length(SIMD2(drive.x, drive.y)) }
        check(strength(first) < strength(second) && strength(third) > 0 && strength(third) < strength(second),
              "a resonance must take time to grow and ring down")
        let decay = expf(-Float.pi * 13 * unit / (60 * PhysicalPlate.quality))
        check(abs(strength(third) / strength(second) - decay) < 0.0001, "ring-down must use the resonant frequency and Q")

        var beating = setup()
        var pair = note(410.8)
        pair.partials.frequency[1] = 414.8
        pair.partials.amplitude[1] = pair.partials.amplitude[0]
        beating.advance(by: 1 / 60, frame: pair)
        pair.partials.frequency = SIMD8(414.8, 410.8, 0, 0, 0, 0, 0, 0)
        beating.advance(by: 1 / 60, frame: pair)
        let low = beating.physicalPlate.waves[0].drive, high = beating.physicalPlate.waves[1].drive
        let relative = (low.x * high.x + low.y * high.y) / (strength(low) * strength(high))
        check(low.w == 410.8 && high.w == 414.8 && abs(relative - cosf(2 * .pi * 4 / 30)) < 0.0001,
              "two tones 4 Hz apart must keep beating at 4 Hz when their order changes")

        for (lower, upper, offset) in [(1, 5, false), (3, 5, false), (5, 7, false), (2, 5, true)] {
            let pitch = unit * Float(lower * lower + upper * upper)
            let screen = renderer()
            var animator = setup(offset: offset)
            let initial = screen.render(animator)
            shake(screen, &animator, tones([(pitch, 0.18, 3)]))
            let frame = screen.render(animator)
            let contrast = physicalContrast(frame, lower: lower, upper: upper, offset: offset)
            print(String(format: "Physical (%d,%d), %.1f Hz: line contrast %.2f, mean light %.3f", lower, upper, pitch, contrast, frame.meanLuma))
            Previews.write(frame, "physical-\(lower)-\(upper)")
            check(contrast > 2, "physical sand must gather on the predicted nodes, not just move (\(contrast))")
            check(frame.maxLuma <= legibleLuma && frame.meanLuma > 0.01 && frame.difference(from: initial) > 0.01,
                  "the plate must form a visible, legible pattern")
            check(frame.bytes == screen.render(animator).bytes, "a still plate must not integrate another step")
        }

        let screen = renderer()
        var animator = setup()
        _ = screen.render(animator)
        guard let sand = screen.targets.sand, sand.physical != nil else { fail("physical flights missing") }
        func positions() -> [SIMD2<Float>] {
            (0..<4000).map { sand.grains.contents().load(fromByteOffset: $0 * 16, as: SIMD2<Float>.self) }
        }
        let initial = positions()
        var tap = note(unit * 34, level: 0.0001)
        tap.layers.kick = 1
        tap.layers.snare = 1
        tap.layers.hat = 1
        shake(screen, &animator, Array(repeating: tap, count: 15))
        check(initial == positions() && animator.plate.hop == 0 && animator.plate.glint == 0,
              "below gravity, neither a tone nor musical accents may move the physical sand")
        animator = setup(gain: 0)
        shake(screen, &animator, Array(repeating: note(34 * unit), count: 30))
        check(initial == positions(), "zero reactivity must not lift grains")
        animator = setup()
        shake(screen, &animator, Array(repeating: note(34 * unit), count: 45))
        let moving = positions()
        check(initial != moving, "resonance above gravity must lift grains")
        animator.receive(.quiet, discontinuity: true)
        animator.step(by: 1 / 60)
        screen.encodeOnly(animator, frames: 1)
        check(moving == positions() && animator.physicalPlate.energy == 0, "seeking clears resonance and airborne velocity, not position")
        shake(screen, &animator, Array(repeating: note(26 * unit), count: 30))
        shake(screen, &animator, Array(repeating: .quiet, count: 30))
        let settled = positions()
        shake(screen, &animator, Array(repeating: .quiet, count: 15))
        check(settled == positions(), "silence lets grains land and then leaves them still")
        shake(screen, &animator, platePhrase())
        for _ in 0..<135 { animator.coast(by: 1 / 60); screen.encodeOnly(animator, frames: 1) }
        let paused = screen.render(animator)
        let stopped = positions()
        animator.coast(by: 1 / 60)
        check(animator.isAtRest && paused.difference(from: screen.render(animator)) < 0.0001 && stopped == positions(),
              "pausing must stop the plate and its grains")
        let resized = screen.targets.sand(width: 720, height: 520, physical: true)!
        check(resized.grains === sand.grains && resized.physical === sand.physical, "resizing must keep the sand and its flight state")
        var change = animator.configuration
        change.chladniMode = .musical
        animator.configure(change, animated: false)
        _ = screen.render(animator)
        check(screen.targets.sand != nil && screen.targets.sand?.physical == nil && animator.physicalPlate.energy == 0,
              "switching back must discard the physical plate")
        change.chladniMode = .physical
        animator.configure(change, animated: false)
        _ = screen.render(animator)
        check(screen.targets.sand?.physical != nil && screen.targets.sand?.grains !== sand.grains,
              "a fresh physical plate starts with fresh sand")

        let groove = SyntheticTrack(kick: 0.9, bass: 0.2, pad: 0.15, hats: 0.08, snare: 0.25, vocal: 0.2)
        let music = SyntheticTrack.frames([(groove, 10)])
        var physical = setup(offset: true)
        let start = Date()
        var sink: Float = 0
        let allocations = AllocationCounter.allocations {
            for frame in music {
                physical.receive(frame)
                for _ in 0..<2 {
                    physical.step(by: 1 / 60)
                    let uniforms = physical.physicalUniforms(width: 1539, height: 975, dt: 1 / 60, grains: 90_000, continuing: 90_000)
                    sink += uniforms.waves[0].drive.x + physical.sandLook(width: 1539, height: 975, scale: 1, deposit: 0.3, frame: 1).grain.z
                }
            }
        }
        print(String(format: "Physical motion and uniforms: %.1f µs per display frame, %d allocations over %d frames",
                     Date().timeIntervalSince(start) * 1e6 / Double(music.count * 2), allocations, music.count * 2))
        check(sink.isFinite && allocations == 0, "physical motion and uniforms must allocate nothing")
        var examples = [("groove", music)]
        if Previews.directory != nil, let paths = ProcessInfo.processInfo.environment["FLOE_CHLADNI_AUDIO"] {
            for (index, mix) in paths.split(separator: ";").enumerated() {
                examples.append(("recorded-\(index + 1)", recorded(mix.split(separator: ",").map(String.init), seconds: 10)))
            }
        }
        for (name, frames) in examples {
            let display = renderer()
            var plate = setup()
            var cells: [(frame: RenderedFrame, label: String, mark: CGColor?)] = []
            for pass in 0..<3 {
                shake(display, &plate, frames) { state, _, tick in
                    guard Previews.directory != nil, tick % 120 == 119 else { return }
                    cells.append((display.render(state), "\(pass * 10 + (tick + 1) / 60) s", nil))
                }
            }
            guard let grains = display.targets.sand?.grains else { fail("no sand after the long run") }
            let edge = (0..<4000).filter { index in
                let position = grains.contents().load(fromByteOffset: index * 16, as: SIMD2<Float>.self)
                return simd_max(abs(position.x), abs(position.y)) > 0.96
            }.count
            print("Physical \(name) after 30 seconds: \(edge) of 4000 grains near the edge")
            if name == "groove" {
                check(edge < 600, "the outer 8% of the plate must not collect more than 15% of the sand")
            }
            Previews.strip(cells, "physical-strip-\(name)", columns: 5, scale: 0.5)
        }
    }

    static func physicalContrast(_ frame: RenderedFrame, lower: Int, upper: Int, offset: Bool) -> Float {
        let first = Float(lower) * .pi, second = Float(upper) * .pi
        let driver = offset ? SIMD2<Float>(0.37, 0.43) : SIMD2<Float>(0.5, 0.5)
        let direct = sinf(first * driver.x) * sinf(second * driver.y)
        let swapped = sinf(second * driver.x) * sinf(first * driver.y)
        let span = 0.94 / Float(max(frame.width, frame.height))
        var still: Float = 0, stillCount: Float = 0, moving: Float = 0, movingCount: Float = 0
        for row in 0..<frame.height {
            let vertical = 0.5 - (Float(row) + 0.5 - Float(frame.height) * 0.5) * span
            for column in 0..<frame.width {
                let horizontal = 0.5 + (Float(column) + 0.5 - Float(frame.width) * 0.5) * span
                let value = direct * sinf(first * horizontal) * sinf(second * vertical)
                          + swapped * sinf(second * horizontal) * sinf(first * vertical)
                let magnitude = abs(value) / (abs(direct) + abs(swapped))
                if magnitude < 0.07 { still += frame.luma(column, row); stillCount += 1 }
                if magnitude > 0.45 { moving += frame.luma(column, row); movingCount += 1 }
            }
        }
        return (still / max(stillCount, 1)) / max(moving / max(movingCount, 1), 0.0001)
    }

    static func plateExpressionChecks(_ renderer: OffscreenRenderer) {
        let colors = [red, green, blue]
        var held = SpectrumFrame.quiet
        held.rms = 0.2
        held.partials.frequency[0] = 500
        held.partials.amplitude[0] = 0.2
        var single = plate(colors, size: 1)
        shake(renderer, &single, Array(repeating: held, count: 60))
        var octave = held
        octave.partials.frequency[1] = 1000
        octave.partials.amplitude[1] = 0.2
        var chord = plate(colors, size: 1)
        play(&chord, Array(repeating: octave, count: 60))
        check(single.plate.melody > 0.9 && single.plate.harmony < 0.05 && chord.plate.harmony > 0.8,
              "an octave alone must keep both voices and their supporting colour")

        // Read the production kernel's positions before and after one kick.
        // The 16-byte grain starts with x,y. The same seed as sandMobility
        // identifies the grain class independently of how far it travelled.
        let sand = renderer.targets.sand(width: renderer.width, height: renderer.height)!
        func position(_ i: Int) -> SIMD2<Float> {
            sand.grains.contents().load(fromByteOffset: 16 * i, as: SIMD2<Float>.self)
        }
        let before = (0..<4000).map(position)
        var kick = held
        kick.layers.kick = 1
        single.advance(by: 1 / 60, frame: kick)
        renderer.encodeOnly(single, frames: 1)
        var distances = SIMD3<Float>.zero, counts = SIMD3<Float>.zero
        for i in before.indices {
            var n = UInt32(i) &* 747796405 &+ 2891336453
            n = ((n >> ((n >> 28) + 4)) ^ n) &* 277803737
            let seed = Float((n ^ (n >> 22)) >> 8) / 16777216
            let kind = (seed * 47).truncatingRemainder(dividingBy: 1)
            let group = kind < 0.3 ? 0 : (kind < 0.8 ? 1 : 2)
            distances[group] += min(0.05, simd_distance(before[i], position(i)))
            counts[group] += 1
        }
        let moved = distances / counts
        check(moved.x > 0 && moved.y > 1.3 * moved.x && moved.z > 1.3 * moved.y,
              "a kick must lift fine sand farther than ordinary and heavy grains (\(moved))")
        single.advance(by: 1 / 30, frame: .quiet)
        renderer.encodeOnly(single, frames: 1)
        let frozen = (0..<4000).map(position)
        shake(renderer, &single, Array(repeating: .quiet, count: 10))
        check(frozen == (0..<4000).map(position), "a break must freeze every grain even mid-kick")

        var accent = held
        accent.layers.bass = 1
        accent.layers.snare = 1
        accent.layers.hat = 1
        accent.layers.high = 1
        chord.advance(by: 1 / 30, frame: accent)
        check(chord.plate.pressure.velocity > 0 && chord.plate.scatter > 0.5 && chord.plate.glint > 0.4 &&
              chord.plate.hop == 0 && chord.plate.wash == 0, "bass flex, snare scatter and glints are not a kick or sustained hiss")
        accent.partials.rest = 0.5
        play(&chord, Array(repeating: accent, count: 12))
        check(chord.plate.wash > 0.6, "diffuse high energy should lift fine sand")
        var disabled = plate(colors, reactivity: 0)
        play(&disabled, [accent, kick])
        check(disabled.plate.drive == 0 && disabled.plate.scatter == 0 && disabled.plate.hop == 0 &&
              disabled.plate.glint == 0 && disabled.plate.wash == 0, "zero reactivity must suppress every accent")

        let groove = SyntheticTrack(kick: 0.95, bass: 0.3, pad: 0.25, hats: 0.12, snare: 0.3)
        var steady = plate(colors)
        play(&steady, SyntheticTrack.frames([(groove, 10)]))
        check(steady.plate.throwsCount == 0, "a steady beat is not a series of drops")
        var build = plate(colors)
        for tick in 0..<150 {
            var note = held
            let rise = Float(tick) / 150
            note.rms = 0.008 * powf(24, rise)
            note.layers.high = rise
            build.advance(by: 1 / 30, frame: note)
        }
        check(build.plate.tension > 0.5 && build.plate.throwsCount == 0, "a crescendo without a hit tightens the lines without throwing them")
        var seek = build
        let feed = BackgroundFeed()
        feed.clear()
        feed.deliver(to: &seek)
        feed.post(kick)
        feed.post(octave)
        feed.deliver(to: &seek)
        check(seek.plate.hop > 0 && seek.plate.tension == 0 && seek.plate.power == .zero,
              "a seek must forget the previous build but keep the first new kick")
        seek.step(by: 1 / 30)
        feed.post(octave)
        feed.deliver(to: &seek)
        check(seek.plate.power.max() > 0, "the plate must reset only once per discontinuity")
        play(&build, Array(repeating: .quiet, count: 12))
        var burst: Float = 0
        play(&build, SyntheticTrack.frames([(groove, 4)])) { animator, _, _ in burst = max(burst, animator.plate.burst) }
        check(build.plate.throwsCount == 1 && burst > 0.5, "the return after a build must break outward once (\(burst))")
        print("Plate: displacement heavy/ordinary/fine \(moved), peak burst \(burst)")
    }

    static func chladniChecks(device: MTLDevice) {
        let sunset = Covers.palette(Covers.sunset)
        func renderer(_ width: Int = 768, _ height: Int = 480) -> OffscreenRenderer {
            guard let renderer = try? OffscreenRenderer(device: device, width: width, height: height) else { fail("cannot build the offscreen renderer") }
            return renderer
        }
        // The analyzer has to name a tone's pitch far closer than a band is wide, or the wrong figure rings.
        for pitch: Float in [240, 441.3, 1020, 2917, 6200] {
            let heard = tones([(pitch, 0.4, 0.5)]).last!.partials
            check(abs(heard.frequency[0] - pitch) < 2.5, "a \(pitch) Hz tone must be heard at its pitch (\(heard.frequency[0]) Hz)")
            check(heard.amplitude[0] > 4 * heard.amplitude[1], "and as one tone, not several (\(heard.amplitude))")
        }
        check(tones([(0, 0, 0.5)]).last!.partials.amplitude == .zero, "silence has no tones")

        var phrase = plate(sunset, size: 1)
        let music = platePhrase()
        let phraseRenderer = renderer()
        var held: Float = 1, handover = 100
        shake(phraseRenderer, &phrase, music) { animator, tick, display in
            let plate = animator.plate, shares = plate.shares.voices
            for voice in 0..<PlateMotion.voices where shares[voice] == shares.max() {
                if (30..<90).contains(tick) {
                    held = min(held, plate.pitch[voice] == 500 ? shares[voice] : 0)
                }
                if tick >= 90, plate.pitch[voice] == 750 { handover = min(handover, tick - 90) }
            }
            if display == 179 {
                let frame = phraseRenderer.render(animator)
                let lines = gathered(frame, p: 1, q: 3)
                print("Plate phrase: 500 Hz line contrast \(lines), minimum share \(held)")
                check(lines > 2, "harmonics and percussion must leave the root's nodal lines visible")
                Previews.write(frame, "chladni-harmonics")
            }
        }
        check(held > 0.5, "one loud transient must not steal the root of a harmonic stack (\(held))")
        check(handover < 7, "a new note must take over within seven analysis frames (\(handover))")
        print("Plate phrase: dominant voice changed after \(handover) analysis ticks")
        plateExpressionChecks(renderer())

        // The plate itself: a tone on a figure's pitch rings that figure alone, one between two rings both, against each other.
        let onFigure = ChladniPlate.answer(to: 30 * 34, fundamental: 30)
        check(onFigure.p[0] == 3 && onFigure.q[0] == 5 && onFigure.strength > 0.99, "1020 Hz is the pitch of the figure 3, 5 (\(onFigure))")
        check(abs(onFigure.swing[0]) > 0.999, "which swings alone there (\(onFigure.swing))")
        let between = ChladniPlate.answer(to: 30 * 35, fundamental: 30)
        check(Set([between.q[0], between.q[1]]) == [5, 6] && between.swing[0] * between.swing[1] < 0,
              "a tone between two figures rings both, pulling against each other (\(between))")
        check(between.strength < 0.5, "and moves the plate less than a tone on either's pitch (\(between.strength))")
        // The size setting is the plate's own size: as designed a 1 kHz note is the figure 2, 4, and
        // on a plate twice as large in its figures the same note draws one with half the lines.
        check(abs(ChladniPlate.fundamental(size: 1) - 50) < 0.001 && abs(ChladniPlate.fundamental(size: finestSize) - 30) < 0.001,
              "the plate as designed rings from 50 Hz, the plate these checks were written on from 30")
        let designed = ChladniPlate.answer(to: 1000, fundamental: ChladniPlate.fundamental(size: 1))
        check(designed.p[0] == 2 && designed.q[0] == 4 && designed.strength > 0.99, "1 kHz draws 2, 4 on the plate as designed (\(designed))")
        let coarse = ChladniPlate.answer(to: 1000, fundamental: ChladniPlate.fundamental(size: 2))
        check(coarse.p[0] == 1 && coarse.q[0] == 2 && coarse.strength > 0.99, "and 1, 2 on the coarsest (\(coarse))")
        let figures = Set((0...12).map { semitone in
            let pitch = 440 * exp2f(Float(semitone) / 12)
            let answer = ChladniPlate.answer(to: pitch, fundamental: ChladniPlate.fundamental(size: 2))
            return SIMD2(answer.p[0], answer.q[0])
        })
        check(figures.count >= 5, "large figures must distinguish at least five shapes across A4–A5 (\(figures.count))")
        for size in [Float(VisualSettings.figureSizeRange.lowerBound), 1, Float(VisualSettings.figureSizeRange.upperBound)] {
            for pitch: Float in [230, 440, 1000, 3000, 7000] {
                let answer = ChladniPlate.answer(to: pitch, fundamental: ChladniPlate.fundamental(size: size))
                check(answer.strength > 0 && answer.q.max() <= Float(ChladniPlate.finest) && answer.swing[0] != 0,
                      "a \(pitch) Hz tone must find a figure the shader can draw at size \(size) (\(answer))")
            }
        }

        // New sand, before any music: already a figure, and the same picture however often it is drawn.
        let first = renderer()
        let still = plate(sunset)
        let opening = first.render(still)
        check(first.render(still).difference(from: opening) == 0, "sand that isn't shaken must not move")
        check(gathered(opening, p: 3, q: 5) > 3, "a new plate opens on a figure, not on spilt sand (\(gathered(opening, p: 3, q: 5)))")
        Previews.write(opening, "chladni-opening")

        // A held tone gathers the sand on its figure's still lines; another tone, another figure.
        var rows: [[RenderedFrame]] = []
        // Each against a figure it shares no line with (two with odd counts both ways share four).
        for (pitch, p, q, other) in [(Float(30 * 13), 2, 3, (3, 5)), (30 * 34, 3, 5, (2, 6)), (30 * 72, 6, 6, (4, 7)), (30 * 106, 5, 9, (4, 8))] {
            let own = renderer()
            var animator = plate(sunset)
            shake(own, &animator, tones([(pitch, 0.4, 3)]))
            let frame = own.render(animator)
            let here = gathered(frame, p: p, q: q), elsewhere = gathered(frame, p: other.0, q: other.1)
            check(here > 3, "a \(pitch) Hz tone must gather the sand on the figure \(p), \(q) (\(here) times the light on its still lines)")
            check(elsewhere < here * 0.8, "and on no other figure (\(elsewhere) against \(here))")
            check(frame.share(above: legibleLuma) == 0 && frame.meanLuma < 0.2, "sand must stay dark enough for text (mean \(frame.meanLuma))")
            print(String(format: "Chladni, %.0f Hz: %.1f times the light on the still lines of %d, %d; mean luma %.3f", pitch, here, p, q, frame.meanLuma))
            rows.append([frame])
        }
        // The same sand on the plate as designed and on the coarsest: one note, three sizes of figure.
        for (size, p, q, other) in [(Float(1), 2, 4, (3, 5)), (2, 1, 2, (2, 4))] {
            let own = renderer()
            var animator = plate(sunset, size: size)
            shake(own, &animator, tones([(1000, 0.4, 3)]))
            let frame = own.render(animator)
            let here = gathered(frame, p: p, q: q), elsewhere = gathered(frame, p: other.0, q: other.1)
            check(here > 3 && elsewhere < here * 0.8,
                  "at size \(size) a 1 kHz tone must gather the sand on the figure \(p), \(q) (\(here) times the light, \(elsewhere) on another)")
            print(String(format: "Chladni at size %.0f%%, 1000 Hz: %.1f times the light on the still lines of %d, %d", size * 100, here, p, q))
            rows.append([frame])
        }
        Previews.sheet(rows.map { $0 }, "chladni-tones", scale: 0.6)

        let large = renderer()
        var betweenNotes = plate(sunset, blur: 0, size: 2)
        shake(large, &betweenNotes, tones([(600, 0.4, 3)]))
        let inGap = large.render(betweenNotes)
        let third = gathered(inGap, p: 0, q: 3)
        let adjacent = max(gathered(inGap, p: 1, q: 1), gathered(inGap, p: 0, q: 2))
        check(third > 3 && adjacent < third * 0.8,
              "between 400 and 800 Hz, the third harmonic of 600 Hz must draw its own lines (\(third) vs \(adjacent))")
        check(inGap.share(above: legibleLuma) == 0 && inGap.meanLuma < 0.2, "large figures must leave text legible")
        Previews.write(inGap, "chladni-large-gap")

        // Louder, the sand travels faster. In silence it lies where it is.
        func after(_ seconds: Float, level: Float) -> Float {
            let own = renderer()
            var animator = plate(sunset)
            shake(own, &animator, tones([(30 * 72, level, seconds)]))
            return gathered(own.render(animator), p: 6, q: 6)
        }
        let loudSoon = after(0.4, level: 0.5), quietSoon = after(0.4, level: 0.012)
        check(loudSoon > quietSoon * 1.3, "a loud tone must draw its figure sooner than a quiet one (\(quietSoon) quiet, \(loudSoon) loud after 0.4 s)")
        let own = renderer()
        var animator = plate(sunset)
        var settled: RenderedFrame?
        shake(own, &animator, tones([(30 * 34, 0.4, 3), (0, 0, 4)])) { animator, i, display in
            if display == (3 * 30 + 45) * 2 { settled = own.render(animator) }
        }
        let later = own.render(animator)
        check(later.difference(from: settled!) < 0.0005, "in silence the sand must lie still (\(later.difference(from: settled!)))")
        check(gathered(later, p: 3, q: 5) > 3, "and keep the last figure (\(gathered(later, p: 3, q: 5)))")
        check(animator.plate.drive == 0, "a silent plate doesn't shake at all (\(animator.plate.drive))")

        // A kick makes all the sand hop, and it settles back on the same lines.
        let quietTone = SyntheticTrack(pad: 0.3)
        let struck = SyntheticTrack.frames([(quietTone, 3), (SyntheticTrack(kicksPerSecond: 0.2, kick: 1, pad: 0.3, kickOffset: 3.0), 3)])
        let unstruck = SyntheticTrack.frames([(quietTone, 6)])
        let hitPlate = renderer(), calmPlate = renderer()
        var hit = plate(sunset), calm = plate(sunset)
        var jumped: Float = 0, hop: Float = 0
        var landed: (hit: RenderedFrame, calm: RenderedFrame)?
        var calmFrames: [Int: RenderedFrame] = [:]
        shake(calmPlate, &calm, unstruck) { animator, i, display in
            if i >= 90, i < 110, display % 2 == 1 { calmFrames[i] = calmPlate.render(animator) }
        }
        shake(hitPlate, &hit, struck) { animator, i, display in
            hop = max(hop, animator.plate.hop)
            if i >= 90, i < 110, display % 2 == 1, let twin = calmFrames[i] {
                let frame = hitPlate.render(animator)
                if frame.difference(from: twin) > jumped { jumped = frame.difference(from: twin); landed = (frame, twin) }
            }
        }
        check(hop > 0.5, "a kick must make the plate jump (\(hop))")
        guard let landed else { fail("the kick must show in the sand") }
        check(jumped > 0.004, "a kick must make the sand hop (\(jumped))")
        let back = hitPlate.render(hit), never = calmPlate.render(calm)
        check(abs(back.meanLuma - never.meanLuma) < 0.01, "and the sand must settle again (\(never.meanLuma) → \(back.meanLuma))")
        Previews.sheet([[landed.calm, landed.hit, back]], "chladni-kick", scale: 0.6)

        // The same music twice is the same picture twice: nothing here is left to chance between runs.
        // And no cover, glow or blur may put more light on the plate than text can stand.
        var looks: [[RenderedFrame]] = []
        let groove = SyntheticTrack.frames([(SyntheticTrack(kicksPerSecond: 2, kick: 0.9, bass: 0.2, pad: 0.15, hats: 0.08, snare: 0.25, vocal: 0.2), 5)])
        let paper = [RGB(r: 1, g: 0.97, b: 0.9), RGB(r: 0.9, g: 0.95, b: 1), RGB(r: 1, g: 1, b: 0.85)]
        for (name, colors) in [("sunset", sunset), ("ocean", Covers.palette(Covers.ocean)), ("navy", Covers.palette(Covers.navy)), ("neutral", neutral), ("paper", paper)] {
            var row: [RenderedFrame] = []
            for (glow, blur) in [(Float(1), Float(1)), (2, 2), (2, 0)] {
                let own = renderer()
                var animator = plate(colors, reactivity: glow, glow: glow, blur: blur)
                var brightest: Float = 0, lightest: Float = 0
                shake(own, &animator, groove) { animator, i, display in
                    guard i >= 100, display % 8 == 0 else { return }
                    let frame = own.render(animator)
                    brightest = max(brightest, frame.share(above: legibleLuma)); lightest = max(lightest, frame.meanLuma)
                }
                check(brightest == 0 && lightest < 0.2,
                      "\(name): the plate at glow \(glow), blur \(blur) must stay dark enough for text (\(brightest * 100)% above the limit, mean \(lightest))")
                row.append(own.render(animator))
            }
            looks.append(row)
            print(String(format: "Chladni, %@: mean luma %.3f as designed, %.3f at full glow and blur", name, row[0].meanLuma, row[1].meanLuma))
        }
        Previews.sheet(looks, "chladni-looks", scale: 0.5)
        chladniStrips(device: device, colors: sunset)
    }

    /// What the plate does through a tune, a groove and (FLOE_CHLADNI_AUDIO=a.caf,b.caf)
    /// recorded music, a frame every third of a second, at a window's size.
    static func chladniStrips(device: MTLDevice, colors: [RGB]) {
        guard Previews.directory != nil else { return }
        // A scale, a held note with vibrato, then a chord.
        var tune: [(pitch: Float, level: Float, seconds: Float)] = [262, 294, 330, 349, 392, 440, 494, 523, 587, 659, 784, 880].map { ($0, 0.35, 0.5) }
        tune += [(1020, 0.4, 1.5), (0, 0, 1), (1560, 0.2, 1.5)]
        var sources: [(String, [SpectrumFrame])] = [
            ("tune", tones(tune)),
            ("groove", SyntheticTrack.frames([(SyntheticTrack(kicksPerSecond: 2, kick: 0.9, bass: 0.2, pad: 0.15, hats: 0.08, snare: 0.25, vocal: 0.2), 8)])),
            ("quiet-then-drop", SyntheticTrack.frames([(SyntheticTrack(pad: 0.08, vocal: 0.05), 4),
                                                       (SyntheticTrack(kicksPerSecond: 2, kick: 0.95, bass: 0.3, pad: 0.25, hats: 0.12, snare: 0.3, vocal: 0.2), 4)])),
        ]
        if let audio = ProcessInfo.processInfo.environment["FLOE_CHLADNI_AUDIO"] {
            for (n, mix) in audio.split(separator: ";").enumerated() {
                sources.append(("recorded-\(n + 1)", recorded(mix.split(separator: ",").map(String.init), seconds: 10)))
            }
        }
        for (name, frames) in sources {
            guard let renderer = try? OffscreenRenderer(device: device, width: 1088, height: 689) else { continue }
            var animator = plate(colors, size: 1)
            var cells: [(frame: RenderedFrame, label: String, mark: CGColor?)] = []
            var last: RenderedFrame?
            var previous: Float = 0, changes = 0, contrast: Float = 0
            shake(renderer, &animator, frames) { animator, i, display in
                let plate = animator.plate, shares = plate.shares
                if display % 2 == 1, let voice = shares.voices.indices.first(where: { shares.voices[$0] == shares.voices.max() }),
                   shares.voices[voice] > 0.05 {
                    let pitch = plate.pitch[voice]
                    if previous > 0, abs(pitch / previous - 1) > PlateMotion.glide { changes += 1 }
                    previous = pitch
                }
                guard display % 20 == 19 else { return }
                var label = String(format: "%.1fs", Float(display) / 60)
                for voice in 0..<PlateMotion.voices where shares.voices[voice] > 0.05 {
                    label += String(format: " %.0f:%.0f%%", plate.pitch[voice], shares.voices[voice] * 100)
                }
                label += String(format: " rest %.0f%% drive %.2f", shares.rest * 100, plate.drive)
                let frame = renderer.render(animator)
                // Average over many grains per cell to measure large features,
                // not individual sparkles. Clumps can score high too: inspect the strip.
                let light = frame.relativeLuminance(columns: 34, rows: 21)
                let mean = light.reduce(0, +) / Float(light.count)
                let variance = light.reduce(Float(0)) { $0 + ($1 - mean) * ($1 - mean) } / Float(light.count)
                contrast += variance.squareRoot() / max(1e-6, mean)
                cells.append((frame, label, plate.hop > 0.3 ? CGColor(srgbRed: 1, green: 0.3, blue: 0.25, alpha: 1) : nil))
                last = frame
            }
            print(String(format: "Plate %@: %d dominant pitch changes, grid contrast %.3f, %d throws",
                         name, changes, contrast / Float(max(1, cells.count)), animator.plate.throwsCount))
            Previews.strip(cells, "chladni-strip-\(name)", columns: 5, scale: 0.5)
            if let last { Previews.write(last, "chladni-last-\(name)") }
        }
    }

    // MARK: - Highway

    static func highwayChecks(device: MTLDevice) {
        streetCacheChecks(device: device)
        guard let renderer = try? OffscreenRenderer(device: device, width: 800, height: 500) else { fail("cannot build the offscreen renderer") }
        let palettes: [(String, [RGB])] = [("sunset", Covers.palette(Covers.sunset)), ("ocean", Covers.palette(Covers.ocean)),
                                          ("navy", Covers.palette(Covers.navy)), ("neutral", neutral)]
        let quietTrack = SyntheticTrack(pad: 0.05)
        let groove = SyntheticTrack(kicksPerSecond: 2, kick: 0.9, bass: 0.2, pad: 0.15, hats: 0.08, snare: 0.25, vocal: 0.1)
        let quietFrames = SyntheticTrack.frames([(quietTrack, 6)])
        let hitFrames = SyntheticTrack.frames([(quietTrack, 3), (SyntheticTrack(kicksPerSecond: 0.2, kick: 1, pad: 0.05, kickOffset: 3.0), 2)])
        let loudFrames = SyntheticTrack.frames([(groove, 6)])
        /// How far the cars have come, whichever way each drives.
        func travelled(_ animator: BackgroundAnimator, from start: [SIMD4<Float>]) -> Float {
            zip(animator.highway.cars, start).map { abs($0.x - $1.x) }.filter { $0 < 2 }.reduce(0, +)
        }
        /// The least room between two cars in one lane.
        func room(_ animator: BackgroundAnimator) -> Float {
            let cars = animator.highway.cars
            var least = Float.infinity
            for (i, a) in cars.enumerated() { for b in cars.dropFirst(i + 1) where a.y == b.y { least = min(least, abs(a.x - b.x)) } }
            return least
        }
        var rows: [[RenderedFrame]] = []

        for (name, colors) in palettes {
            let settings = BackgroundConfiguration(kind: .highway, colors: colors)
            var quiet = BackgroundAnimator()
            quiet.configure(settings, animated: false)
            let start = quiet.highway.cars
            play(&quiet, quietFrames)
            let quietFrame = renderer.render(quiet)
            check(renderer.render(quiet).difference(from: quietFrame) == 0, "\(name): a highway that isn't stepped must not move")

            var loud = BackgroundAnimator()
            loud.configure(settings, animated: false)
            var loudFrame: RenderedFrame?
            var lumas: [Float] = []
            var tightest = Float.infinity, lit: Float = 0, dark: Float = 1
            play(&loud, loudFrames) { animator, i, display in
                if display == loudFrames.count * 2 - 16 { loudFrame = renderer.render(animator) }
                if i >= 90, i < 150 { lumas.append(renderer.render(animator).meanLuma) }
                tightest = min(tightest, room(animator))
                lit = max(lit, animator.highway.beacon); dark = min(dark, animator.highway.beacon)
            }
            check(travelled(loud, from: start) > travelled(quiet, from: start) * 1.5,
                  "\(name): traffic must move faster through a loud passage (\(travelled(quiet, from: start)) → \(travelled(loud, from: start)))")
            check(tightest >= HighwayMotion.headway * 0.99, "\(name): no car may drive into the one ahead (\(tightest) apart at the least)")
            check(lit > 0.9 && dark < 0.1, "\(name): the masts' beacons must blink (\(dark) to \(lit))")
            let steps = zip(lumas.dropFirst(), lumas).map { abs($0 - $1) }
            check(steps.max()! < 0.02, "\(name): the highway must not flash on the beat (largest step in mean luma \(steps.max()!))")

            var hit = BackgroundAnimator()
            hit.configure(settings, animated: false)
            var twin = hit
            var flare: Float = 1
            var braking: (frame: RenderedFrame, twin: RenderedFrame)?
            var hitIndex = -1
            for (i, frame) in hitFrames.enumerated() {
                hit.advance(by: 1 / 30, frame: frame)
                twin.advance(by: 1 / 30, frame: quietFrames[min(i, 89)])
                if hitIndex < 0, hit.pulse.kick > 0, i >= 90 { hitIndex = i }
                flare = max(flare, hit.highway.brake)
                if hitIndex >= 0, i == hitIndex + 4 { braking = (renderer.render(hit), renderer.render(twin)) }
            }
            guard let braking else { fail("\(name): the kick after a quiet stretch must register") }
            check(flare > 1.5, "\(name): a kick must flare the tail lamps (\(flare))")
            check(braking.frame.difference(from: braking.twin) > 0.0004, "\(name): the flare must show (\(braking.frame.difference(from: braking.twin)))")

            // Its lamps are small and may be brighter than the text limit, as Beams' cores are; the frame as a whole may not.
            for frame in [quietFrame, braking.frame, loudFrame!] {
                check(frame.share(above: legibleLuma) < 0.06 && frame.meanLuma < 0.2,
                      "\(name): Highway must stay dark enough for text (\(frame.share(above: legibleLuma) * 100)% above the limit, mean \(frame.meanLuma))")
            }
            print(String(format: "Highway, %@: mean luma %.3f quiet, %.3f loud", name, quietFrame.meanLuma, loudFrame!.meanLuma))
            Previews.write(quietFrame, "highway-\(name)-1-quiet")
            Previews.write(loudFrame!, "highway-\(name)-2-loud")
            rows.append([quietFrame, braking.twin, braking.frame, loudFrame!])
        }
        Previews.sheet(rows, "highway-sheet", scale: 0.4)

        // At the size a window draws at, the street out of focus must be smooth. Its taps once
        // stood further apart than the picture's detail is wide, and every lamp, lorry and streak
        // of rain came out as a grid of dots (seen in the app, 2026-11-29; a small preview hid it).
        if let window = try? OffscreenRenderer(device: device, width: 1088, height: 689) {
            var animator = BackgroundAnimator()
            animator.configure(BackgroundConfiguration(kind: .highway, colors: Covers.palette(Covers.sunset)), animated: false)
            play(&animator, loudFrames)
            let frame = window.render(animator)
            // How far each pixel stands from the mean of its four neighbours, against the light there is.
            var rough: Float = 0, light: Float = 0
            for y in stride(from: 1, to: frame.height - 1, by: 1) {
                for x in stride(from: 1, to: frame.width - 1, by: 1) {
                    let here = frame.luma(x, y)
                    rough += abs(here - (frame.luma(x - 1, y) + frame.luma(x + 1, y) + frame.luma(x, y - 1) + frame.luma(x, y + 1)) / 4)
                    light += here
                }
            }
            print(String(format: "Highway at 1088x689: pixel-to-pixel roughness %.4f of its light", rough / light))
            Previews.write(frame, "highway-window-size")
            // And as the owner had the sliders when the lamps came out as blotched columns with no
            // lamp to them (2026-11-29): everything up, and the pane clear.
            // On a pale cover, as it was: cream paper with red and blue pencil.
            let paper = [RGB(r: 0.93, g: 0.9, b: 0.82), RGB(r: 0.78, g: 0.32, b: 0.27), RGB(r: 0.36, g: 0.45, b: 0.72),
                         RGB(r: 0.55, g: 0.53, b: 0.5), RGB(r: 0.2, g: 0.19, b: 0.19)]
            var loudest = BackgroundAnimator()
            loudest.configure(BackgroundConfiguration(kind: .highway, colors: paper, reactivity: 2, speed: 1.17,
                                                      glow: 2, vividness: 1.5, blur: 0), animated: false)
            play(&loudest, loudFrames)
            Previews.write(window.render(loudest), "highway-window-size-all-up")
            // 0.0225 with the grid; 0.0164 without it, and 0.0183 once the hoarding had its frame and lamps.
            check(rough / light < 0.0205, "the highway out of focus must be smooth, not a grid of dots (roughness \(rough / light))")
        }

        // Lightning reaches the highway through the same pane, and must show there.
        var stormy = BackgroundConfiguration(kind: .highway, colors: Covers.palette(Covers.sunset))
        stormy.strobe = true
        var storm = BackgroundAnimator()
        storm.configure(stormy, animated: false)
        var unlit: Float = 0
        var lit: RenderedFrame?
        for frame in SyntheticTrack.frames([(quietTrack, 4), (groove, 4)]) where lit == nil {
            unlit = renderer.render(storm).meanLuma
            storm.advance(by: 1 / 30, frame: frame)
            if storm.rain.flash > 0.6 { lit = renderer.render(storm) }
        }
        guard let lit else { fail("lightning must strike over the highway when the song steps up") }
        check(lit.meanLuma > unlit + 0.04 && lit.share(above: legibleLuma) < 0.1,
              "a strike must light the highway's pane and leave text readable (mean luma \(unlit) → \(lit.meanLuma), \(lit.share(above: legibleLuma) * 100)% above the limit)")
        Previews.write(lit, "highway-lightning")

        // The brightest settings with the loudest music on a pale cover still keep text readable.
        var extreme = BackgroundAnimator()
        extreme.configure(BackgroundConfiguration(kind: .highway, colors: [RGB(r: 1, g: 0.95, b: 0.6), RGB(r: 0.9, g: 1, b: 0.9)],
                                                  reactivity: 2, speed: 2, glow: 2, punch: 2, vividness: 1.5), animated: false)
        var brightest: Float = 0, meanest: Float = 0
        for (i, frame) in loudFrames.enumerated() {
            extreme.advance(by: 1 / 30, frame: frame)
            if i % 3 == 0 || extreme.pulse.beat > 0 {
                let rendered = renderer.render(extreme)
                brightest = max(brightest, rendered.share(above: legibleLuma))
                meanest = max(meanest, rendered.meanLuma)
            }
        }
        check(brightest < 0.1 && meanest < 0.32,
              "Highway at full glow on a pale cover must stay dark enough for white text (\(brightest * 100)% above the limit, mean \(meanest))")
    }

    static func streetCacheChecks(device: MTLDevice) {
        let targets = BackgroundRenderer.Targets(device: device)
        var animator = BackgroundAnimator()
        var settings = BackgroundConfiguration(kind: .highway, colors: Covers.palette(Covers.sunset))
        animator.configure(settings, animated: false)
        check(targets.street(width: 1088, height: 689) != nil, "street targets must allocate")
        check(!targets.streetIsCurrent(for: animator), "new street targets must be drawn")
        targets.drewStreet(for: animator)
        check(!targets.streetIsCurrent(for: animator), "a still frame must draw afresh")
        var redraws = 0
        for _ in 0..<120 {
            animator.step(by: 1 / 60)
            if !targets.streetIsCurrent(for: animator) {
                redraws += 1
                targets.drewStreet(for: animator)
            }
        }
        check(redraws == 60, "the street must draw at 30 Hz while the pane draws at 60 Hz (\(redraws) draws)")
        animator.step(by: 1 / 60)
        check(targets.streetIsCurrent(for: animator), "the following pane frame must reuse the street")
        settings.glow = 1.5
        animator.configure(settings, animated: false)
        check(!targets.streetIsCurrent(for: animator), "a setting change must invalidate the street")
        targets.drewStreet(for: animator)
        animator.step(by: 1 / 60)
        // Both widths round to the same half-resolution texture size, but have different aspect ratios.
        check(targets.street(width: 1089, height: 689)?.drawableSize == SIMD2(1089, 689), "a one-pixel resize must update the street's drawable size")
        check(!targets.streetIsCurrent(for: animator), "even a one-pixel resize must invalidate the street")
        targets.drewStreet(for: animator)
        var earlier = BackgroundAnimator()
        earlier.configure(settings, animated: false)
        check(!targets.streetIsCurrent(for: earlier), "an earlier scene must not reuse a future street")
    }

    // MARK: - Beams

    static func beamChecks(device: MTLDevice) {
        guard let renderer = try? OffscreenRenderer(device: device) else { fail("cannot build the offscreen renderer") }
        let quietTrack = SyntheticTrack(pad: 0.05)
        let breakdown = SyntheticTrack(pad: 0.12, hats: 0.02)
        let drop = SyntheticTrack(kicksPerSecond: 2, kick: 0.95, bass: 0.3, pad: 0.25, hats: 0.12, snare: 0.3, kickOffset: 4.25)
        let quietFrames = SyntheticTrack.frames([(quietTrack, 3)])
        let dropFrames = SyntheticTrack.frames([(breakdown, 4), (drop, 5)])
        var rows: [[RenderedFrame]] = []

        for (name, colors) in [("sunset", Covers.palette(Covers.sunset)), ("ocean", Covers.palette(Covers.ocean)), ("neutral", neutral)] {
            let settings = BackgroundConfiguration(kind: .beams, colors: colors, neutral: name == "neutral")
            var quiet = BackgroundAnimator()
            quiet.configure(settings, animated: false)
            play(&quiet, quietFrames)
            let quietFrame = renderer.render(quiet)
            print(String(format: "Beams %@: quiet passage mean luma %.3f", name, quietFrame.meanLuma))
            check(quietFrame.meanLuma < 0.05, "\(name): Beams must stay dim in a quiet passage (\(quietFrame.meanLuma))")

            var animator = BackgroundAnimator()
            animator.configure(settings, animated: false)
            var beforeKick: RenderedFrame?, kick: RenderedFrame?, sustained: RenderedFrame?, change: RenderedFrame?
            var breakdownFrame: RenderedFrame?
            var changedAt = -1
            var pattern = animator.beams.pattern
            play(&animator, dropFrames) { animator, i, display in
                if display == 239 { breakdownFrame = renderer.render(animator) }
                if i >= 120, changedAt < 0, animator.beams.pattern != pattern { changedAt = i }
                pattern = animator.beams.pattern
                if changedAt >= 0, i == changedAt + 15, display % 2 == 1 { change = renderer.render(animator) }
                if i == 120 + 75, display % 2 == 1 { sustained = renderer.render(animator) }
            }
            // The third kick of the drop, against the frame just before it.
            var replay = BackgroundAnimator()
            replay.configure(settings, animated: false)
            for (i, frame) in dropFrames.enumerated() {
                if i >= 150, kick == nil {
                    var peek = replay
                    peek.receive(frame)
                    if peek.pulse.beat > 0 {
                        beforeKick = renderer.render(replay)
                        peek.step(by: 1 / 60)
                        peek.step(by: 1 / 60)
                        kick = renderer.render(peek)
                    }
                }
                replay.receive(frame)
                replay.step(by: 1 / 60)
                replay.step(by: 1 / 60)
            }
            guard let beforeKick, let kick, let sustained, let change, let breakdownFrame else {
                fail("\(name): the drop must beat and change the look (changed at \(changedAt))")
            }
            check(changedAt <= 120 + 45, "\(name): the drop must change the look within its first beats (frame \(changedAt))")
            check(kick.meanLuma > quietFrame.meanLuma * 3, "\(name): a kick on the drop must blow the beams up (\(quietFrame.meanLuma) → \(kick.meanLuma))")
            check(kick.meanLuma > beforeKick.meanLuma * 1.12, "\(name): each kick must punch the beams (\(beforeKick.meanLuma) → \(kick.meanLuma))")
            check(sustained.meanLuma > breakdownFrame.meanLuma * 1.5, "\(name): the drop must outshine the breakdown before it")
            for frame in [quietFrame, breakdownFrame, beforeKick, kick, sustained, change] {
                check(frame.meanLuma < 0.2 && frame.share(above: legibleLuma) < 0.1,
                      "\(name): the frame must stay dark apart from the beams (mean \(frame.meanLuma), bright \(frame.share(above: legibleLuma)))")
            }

            var strobe = BackgroundAnimator()
            strobe.configure(BackgroundConfiguration(kind: .beams, colors: settings.colors, strobe: true), animated: false)
            var flashFrame: RenderedFrame?
            play(&strobe, dropFrames) { animator, _, _ in
                if flashFrame == nil, animator.beams.flashes > 0 { flashFrame = renderer.render(animator) }
            }
            guard let flashFrame else { fail("\(name): the opt-in strobe must flash on the drop") }
            Previews.write(quietFrame, "beams-\(name)-1-quiet")
            Previews.write(breakdownFrame, "beams-\(name)-2-breakdown")
            Previews.write(kick, "beams-\(name)-3-kick")
            Previews.write(sustained, "beams-\(name)-4-drop")
            Previews.write(change, "beams-\(name)-5-new-look")
            Previews.write(flashFrame, "beams-\(name)-6-strobe")
            rows.append([quietFrame, breakdownFrame, beforeKick, kick, sustained, change, flashFrame])
        }
        Previews.sheet(rows, "beams-sheet", scale: 0.4)

        // A steady groove changes the look every eight bars, not just on drops.
        var steady = BackgroundAnimator()
        steady.configure(BackgroundConfiguration(kind: .beams), animated: false)
        var patterns: Set<Int> = []
        play(&steady, SyntheticTrack.frames([(SyntheticTrack(kicksPerSecond: 2, kick: 0.8, bass: 0.2, pad: 0.15, hats: 0.08), 40)])) { animator, _, _ in
            patterns.insert(animator.beams.pattern.rawValue)
        }
        check(patterns.count >= 3, "a steady groove must move through looks every eight bars (\(patterns.count) in 40 s)")
        let four = BackgroundConfiguration(kind: .beams, beamCount: 4)
        var counted = BackgroundAnimator()
        counted.configure(four, animated: false)
        let heads = counted.beamUniforms(width: 512, height: 336)
        check(heads.size.z == 4 && heads.heads.4 == .zero, "the beam count must limit the heads drawn")

        flashRateChecks(renderer: renderer)
        strobeChecks()
    }

    // MARK: - Beams: what plays what

    /// Per-head values from the uniforms the shader gets.
    static func headValues(_ animator: BackgroundAnimator) -> [SIMD4<Float>] {
        let u = animator.beamUniforms(width: 1600, height: 1000)
        return [u.heads.0, u.heads.1, u.heads.2, u.heads.3, u.heads.4, u.heads.5, u.heads.6, u.heads.7]
    }

    /// Per-floor-head values from the uniforms: source x, direction, intensity; colour and spread.
    static func floorValues(_ animator: BackgroundAnimator) -> (heads: [SIMD4<Float>], tints: [SIMD4<Float>]) {
        let u = animator.beamUniforms(width: 1600, height: 1000)
        return ([u.floorHeads.0, u.floorHeads.1, u.floorHeads.2, u.floorHeads.3, u.floorHeads.4, u.floorHeads.5],
                [u.floorTints.0, u.floorTints.1, u.floorTints.2, u.floorTints.3, u.floorTints.4, u.floorTints.5])
    }

    /// How far the rig is from its own mirror image: every head against its twin
    /// across the centre line (opposite angle, same light and colour), on the
    /// truss and on the floor. 0 is a perfect mirror.
    static func asymmetry(_ animator: BackgroundAnimator, heads count: Int) -> Float {
        let u = animator.beamUniforms(width: 1600, height: 1000)
        let heads = [u.heads.0, u.heads.1, u.heads.2, u.heads.3, u.heads.4, u.heads.5, u.heads.6, u.heads.7]
        let tints = [u.tints.0, u.tints.1, u.tints.2, u.tints.3, u.tints.4, u.tints.5, u.tints.6, u.tints.7]
        var worst: Float = 0
        for i in 0..<count {
            let j = count - 1 - i
            worst = max(worst, abs(heads[i].x + heads[j].x), abs(heads[i].y - heads[j].y), abs(heads[i].z - heads[j].z),
                        abs(heads[i].w - heads[j].w), simd_reduce_max(simd_abs(SIMD3(tints[i].x, tints[i].y, tints[i].z) - SIMD3(tints[j].x, tints[j].y, tints[j].z))))
        }
        let floor = floorValues(animator)
        for k in 0..<BeamRig.floorPairs(heads: count) {
            let l = floor.heads[2 * k], r = floor.heads[2 * k + 1]
            worst = max(worst, abs(l.x + r.x - 1.6), abs(l.y + r.y), abs(l.z - r.z), abs(l.w - r.w),
                        simd_reduce_max(simd_abs(floor.tints[2 * k] - floor.tints[2 * k + 1])))
        }
        return worst
    }

    /// The opt-in strobe keeps the beat. Fed straight to the rig: a steady 120 BPM
    /// where the detector misses every fourth kick and reports a stray one half
    /// a beat after each miss. The strobe must flash once on every beat all the
    /// same (on the raw kicks it skipped the misses and fired on the strays),
    /// take every other beat when each beat would pass three flashes a second,
    /// and stop when the drums do.
    static func strobeChecks() {
        let configuration = BackgroundConfiguration(kind: .beams, strobe: true)
        /// Display frames (60 Hz) at which the strobe fired, and how far off the beat each was.
        func run(tempo: Float, seconds: Int, drumsUntil: Int = .max, energy: Float = 0.8) -> (frames: [Int], offBeat: [Float]) {
            var rig = BeamRig()
            var pulse = BeatDetector.Pulse()
            pulse.energy = energy
            pulse.tempo = tempo
            pulse.confidence = 0.9
            var frames: [Int] = [], offBeat: [Float] = []
            var lastBeat = -1, missed = false, sinceKick = 100
            for frame in 0..<(30 * seconds) {
                pulse.beats = Float(frame) * tempo / 60 / 30
                let beat = Int(pulse.beats)
                var kick: Float = 0
                if frame / 30 < drumsUntil {
                    if beat != lastBeat {
                        missed = beat % 4 == 3
                        if !missed { kick = 0.9 }
                    } else if missed, pulse.beats - Float(beat) >= 0.5, sinceKick > 11 {
                        kick = 0.8
                    }
                }
                lastBeat = beat
                sinceKick = kick > 0 ? 0 : sinceKick + 1
                pulse.kick = kick
                pulse.beat = kick
                rig.receive(pulse, configuration: configuration)
                for half in 0..<2 {
                    let before = rig.flashes
                    rig.step(by: 1 / 60, configuration: configuration)
                    if rig.flashes > before {
                        frames.append(frame * 2 + half)
                        let phase = (Float(frame) + Float(half + 1) / 2) * tempo / 60 / 30
                        offBeat.append(abs(phase - phase.rounded()))
                    }
                }
            }
            return (frames, offBeat)
        }
        func gaps(_ frames: [Int], after start: Int) -> [Int] {
            let late = frames.filter { $0 >= start * 60 }
            return zip(late.dropFirst(), late).map { $0 - $1 }
        }
        let steady = run(tempo: 120, seconds: 20)
        let steadyGaps = gaps(steady.frames, after: 4)
        let late = zip(steady.frames, steady.offBeat).filter { $0.0 >= 4 * 60 }.map(\.1)
        print("Strobe at 120 BPM with missed and stray kicks: \(steadyGaps.count + 1) flashes in 16 s, \(steadyGaps.min() ?? 0)–\(steadyGaps.max() ?? 0) frames apart, "
              + String(format: "%.2f beats off the beat at most", late.max() ?? -1))
        check(steadyGaps.count >= 30 && steadyGaps.allSatisfy { (28...32).contains($0) },
              "the strobe must flash once on every beat, whatever kicks the detector misses or adds (\(steadyGaps))")
        check(late.allSatisfy { $0 < 0.15 }, "the strobe must flash on the beat (\(late.max() ?? -1) beats off)")
        let fast = gaps(run(tempo: 172, seconds: 20).frames, after: 4)
        check(fast.count >= 20 && fast.allSatisfy { (40...44).contains($0) },
              "above 165 BPM the strobe must take every other beat, evenly (\(fast))")
        let stopped = run(tempo: 120, seconds: 12, drumsUntil: 6).frames
        check(stopped.contains { $0 > 5 * 60 } && !stopped.contains { $0 > 6 * 60 + 80 },
              "the strobe must stop within about a second of the drums (\(stopped.last ?? -1))")
        check(run(tempo: 120, seconds: 8, energy: 0.2).frames.isEmpty, "the strobe must stay dark in a quiet passage")
    }

    /// The mapping, pinned: kicks move the outer beams, snares the inner ones,
    /// hats and highs brighten the inner beams and the bass the outer ones,
    /// vocals fill the haze, sweeps turn on the beat, nothing jumps, and silence settles.
    static func mappingChecks(device: MTLDevice) {
        guard let renderer = try? OffscreenRenderer(device: device, width: 800, height: 500) else { fail("cannot build the offscreen renderer") }
        let colors = Covers.palette(Covers.sunset)
        let eight = BackgroundConfiguration(kind: .beams, colors: colors, beamCount: 8)
        let outer = [0, 7], inner = [3, 4]

        struct Run { var swing = [Float](repeating: 0, count: 8); var intensity = [Float](repeating: 0, count: 8); var frames = 0; var haze: Float = 0 }
        func run(_ track: SyntheticTrack, seconds: Float = 6, configuration: BackgroundConfiguration = eight) -> Run {
            var animator = BackgroundAnimator()
            animator.configure(configuration, animated: false)
            var result = Run()
            play(&animator, SyntheticTrack.frames([(track, seconds)])) { animator, i, _ in
                guard i >= 60 else { return }
                let heads = headValues(animator)
                for h in 0..<8 {
                    result.swing[h] = max(result.swing[h], abs(animator.beams.swing[h].position))
                    result.intensity[h] += heads[h].y
                }
                result.haze += animator.beamUniforms(width: 1600, height: 1000).motion.y
                result.frames += 1
            }
            result.intensity = result.intensity.map { $0 / Float(result.frames) }
            result.haze /= Float(result.frames)
            return result
        }
        func average(_ values: [Float], _ heads: [Int]) -> Float { heads.map { values[$0] }.reduce(0, +) / Float(heads.count) }

        let kicks = run(SyntheticTrack(kick: 0.9, bass: 0.15, pad: 0.1))
        let snares = run(SyntheticTrack(pad: 0.1, snare: 0.45))
        let hats = run(SyntheticTrack(pad: 0.1, hats: 0.12))
        let vocal = run(SyntheticTrack(pad: 0.05, vocal: 0.3))
        print(String(format: "Mapping: kicks swing outer %.3f / inner %.3f rad, light outer %.2f / inner %.2f",
                     average(kicks.swing, outer), average(kicks.swing, inner), average(kicks.intensity, outer), average(kicks.intensity, inner)))
        print(String(format: "Mapping: snares swing outer %.3f / inner %.3f rad; hats light outer %.2f / inner %.2f",
                     average(snares.swing, outer), average(snares.swing, inner), average(hats.intensity, outer), average(hats.intensity, inner)))
        print(String(format: "Mapping: haze fill with a vocal %.2f, with hats %.2f, with kicks %.2f", vocal.haze, hats.haze, kicks.haze))
        check(average(kicks.swing, outer) > 3 * average(kicks.swing, inner) && average(kicks.swing, outer) > 0.03,
              "kicks must swing the outer beams, not the inner ones")
        check(average(snares.swing, inner) > 2 * average(snares.swing, outer) && average(snares.swing, inner) > 0.015,
              "snares must flick the inner beams, not the outer ones")
        check(average(kicks.intensity, outer) > 1.4 * average(kicks.intensity, inner), "the bass must light the outer beams")
        check(average(hats.intensity, inner) > 1.4 * average(hats.intensity, outer), "the hats must light the inner beams")
        check(vocal.haze > 0.15 && vocal.haze > 2 * hats.haze && vocal.haze > 2 * kicks.haze, "a vocal must fill the haze")
        let calm = run(SyntheticTrack(kick: 0.9, bass: 0.15, pad: 0.1), configuration: BackgroundConfiguration(kind: .beams, colors: colors, punch: 0, beamCount: 8))
        check(calm.swing.max()! < 0.002, "Bass punch at 0 must keep the beams from swinging (\(calm.swing.max()!))")

        // A whole song: nothing jumps, the sweeps follow the beat, and silence settles.
        let song: [(SyntheticTrack, Float)] = [
            (SyntheticTrack(pad: 0.08, vocal: 0.15), 4),                                        // intro
            (SyntheticTrack(pad: 0.12, hats: 0.1, vocal: 0.15), 4),                             // build
            (SyntheticTrack(kick: 0.9, bass: 0.25, pad: 0.2, hats: 0.1, snare: 0.3, vocal: 0.15), 10), // drop
            (SyntheticTrack(pad: 0.1, vocal: 0.2), 4),                                          // breakdown
            (SyntheticTrack(kick: 0.9, bass: 0.25, pad: 0.2, hats: 0.1, snare: 0.3, vocal: 0.15), 6),  // drop
            (SyntheticTrack(), 5),                                                              // silence
        ]
        let frames = SyntheticTrack.frames(song)
        var animator = BackgroundAnimator()
        animator.configure(eight, animated: false)
        var previous: [SIMD4<Float>]?
        var largestStep: Float = 0, lastSecondStep: Float = 0
        var onBeat: [Float] = []
        var lopsided: Float = 0
        // Each floor pair's light: the most at the start of the first drop and
        // in the breakdown, and the least once the second drop has settled in.
        var floorOnDrop = [Float](repeating: 0, count: 3), floorInBreakdown = [Float](repeating: 0, count: 3)
        var floorHeld = [Float](repeating: .infinity, count: 3)
        var cells: [(frame: RenderedFrame, label: String, mark: CGColor?)] = []
        let sections = ["intro", "build", "drop", "breakdown", "drop", "silence"]
        var sectionStarts: [Int] = []
        var t: Float = 0
        for (_, seconds) in song { sectionStarts.append(Int(t * 30)); t += seconds }
        play(&animator, frames) { animator, i, display in
            let heads = headValues(animator)
            if let previous {
                let step = zip(heads, previous).map { abs($0.x - $1.x) }.max()!
                largestStep = max(largestStep, step)
                if i >= frames.count - 30 { lastSecondStep = max(lastSecondStep, step) }
            }
            previous = heads
            lopsided = max(lopsided, asymmetry(animator, heads: 8))
            let floor = floorValues(animator).heads
            for k in 0..<3 {
                if (30 * 8..<30 * 11).contains(i) { floorOnDrop[k] = max(floorOnDrop[k], floor[2 * k].w) }
                if (30 * 20..<30 * 22).contains(i) { floorInBreakdown[k] = max(floorInBreakdown[k], floor[2 * k].w) }
                if (30 * 26..<30 * 28).contains(i) { floorHeld[k] = min(floorHeld[k], floor[2 * k].w) }
            }
            if display % 2 == 0, animator.pulse.kick > 0.3, i > 30 * 10, i < 30 * 18 {
                onBeat.append(abs(animator.beams.clock - animator.beams.clock.rounded()))
            }
            // Two frames from the middle of each section, half a second apart.
            if let s = sectionStarts.firstIndex(where: { i == $0 + 75 || i == $0 + 90 }), display % 2 == 0 {
                cells.append((renderer.render(animator), "\(sections[s]) +\(i - sectionStarts[s] == 75 ? "2.5" : "3.0") s", nil))
            }
        }
        let settled = headValues(animator)
        print(String(format: "Mapping: largest head turn per 60 Hz frame %.3f rad; in the last second of silence %.4f; kicks %.2f beats off the sweep clock at most",
                     largestStep, lastSecondStep, onBeat.max() ?? -1))
        check(largestStep < 0.09, "no beam may jump between frames (\(largestStep) rad)")
        check(lastSecondStep < 0.002 && animator.beams.swing.allSatisfy { abs($0.position) < 0.003 },
              "silence must let every beam settle (\(lastSecondStep))")
        check(settled.allSatisfy { $0.y < 0.15 }, "silence must dim the rig")
        check(onBeat.count >= 10 && onBeat.filter { $0 < 0.15 }.count >= onBeat.count * 8 / 10,
              "the sweeps must turn on the beat once the tempo locks (\(onBeat))")
        Previews.strip(cells, "beams-song-sections", columns: 4, scale: 0.4)

        // The rig is its own mirror image, in every look and at every head count.
        var crooked: Float = 0
        for pattern in BeamRig.Pattern.allCases {
            for count in 1...BeamRig.maximumHeads {
                for step in 0..<64 {
                    let beats = Float(step) * 0.37
                    for i in 0..<count {
                        crooked = max(crooked, abs(BeamRig.aim(pattern, head: i, count: count, beats: beats, period: 8, reach: 1)
                                                   + BeamRig.aim(pattern, head: count - 1 - i, count: count, beats: beats, period: 8, reach: 1)))
                    }
                }
            }
        }
        for count in [5, 6] {
            var odd = BackgroundAnimator()
            odd.configure(BackgroundConfiguration(kind: .beams, colors: colors, beamCount: count), animated: false)
            play(&odd, SyntheticTrack.frames([(SyntheticTrack(kick: 0.9, bass: 0.25, pad: 0.2, hats: 0.1, snare: 0.3, vocal: 0.15), 8)])) { animator, _, _ in
                lopsided = max(lopsided, asymmetry(animator, heads: count))
            }
        }
        print(String(format: "Symmetry: looks are %.5f rad off their mirror image at most; the playing rig %.5f", crooked, lopsided))
        check(crooked < 0.0005, "every look must be mirrored about the centre (\(crooked) rad off)")
        check(lopsided < 0.002, "the playing rig must stay mirrored: angles, light and colours, truss and floor (\(lopsided))")

        print("Floor beams, corner pair inward: on the drop \(floorOnDrop), held through it \(floorHeld), in the breakdown \(floorInBreakdown)")
        check(floorOnDrop.allSatisfy { $0 > 0.3 }, "a drop must light every floor pair (\(floorOnDrop))")
        check(floorHeld[0] > 0.15, "the corner floor beams must stay lit through a loud passage (\(floorHeld))")
        check(floorInBreakdown.allSatisfy { $0 < 0.03 }, "a breakdown must put the floor beams out (\(floorInBreakdown))")

        mappingStrips(renderer: renderer, colors: colors)
    }

    /// Frame strips that make the mapping visible: a kick (outer beams punch and
    /// wobble), hats (the inner beams glint), a vocal (the haze fills).
    static func mappingStrips(renderer: OffscreenRenderer, colors: [RGB]) {
        guard Previews.directory != nil else { return }
        let configuration = BackgroundConfiguration(kind: .beams, colors: colors, beamCount: 8)
        let red = CGColor(srgbRed: 1, green: 0.3, blue: 0.25, alpha: 1), cyan = CGColor(srgbRed: 0.3, green: 0.85, blue: 1, alpha: 1)
        let yellow = CGColor(srgbRed: 1, green: 0.85, blue: 0.2, alpha: 1)
        let groove = SyntheticTrack(kick: 0.9, bass: 0.2, pad: 0.15, hats: 0.1, snare: 0.3, vocal: 0.12)
        for (name, track, palette) in [("groove", groove, colors), ("groove-neutral", groove, neutral)] {
            var animator = BackgroundAnimator()
            animator.configure(BackgroundConfiguration(kind: .beams, colors: palette, neutral: palette == neutral, beamCount: 8), animated: false)
            var cells: [(frame: RenderedFrame, label: String, mark: CGColor?)] = []
            play(&animator, SyntheticTrack.frames([(track, 9)])) { animator, i, display in
                // One beat and a half at 60 Hz, every other display frame (a 30 Hz strip).
                guard i >= 30 * 8 - 1, i < 30 * 8 + 23, display % 2 == 1 else { return }
                let p = animator.pulse
                let label = String(format: "%.2fs", Float(display) / 60) + (p.kick > 0 ? " KICK" : "") + (p.snare > 0 ? " SNARE" : "") + (p.hat > 0 ? " hat" : "")
                cells.append((renderer.render(animator), label, p.kick > 0 ? red : (p.snare > 0 ? yellow : (p.hat > 0 ? cyan : nil))))
            }
            Previews.strip(cells, "beams-mapping-\(name)", columns: 6, scale: 0.36)
        }
        for (name, track) in [("kicks-only", SyntheticTrack(kick: 0.9, bass: 0.2, pad: 0.1)),
                              ("hats-only", SyntheticTrack(pad: 0.1, hats: 0.12)),
                              ("vocal-only", SyntheticTrack(pad: 0.05, vocal: 0.3))] {
            var animator = BackgroundAnimator()
            animator.configure(configuration, animated: false)
            var cells: [(frame: RenderedFrame, label: String, mark: CGColor?)] = []
            play(&animator, SyntheticTrack.frames([(track, 6)])) { animator, i, display in
                guard i >= 30 * 5 - 1, i < 30 * 5 + 17, display % 2 == 1 else { return }
                let p = animator.pulse
                let label = String(format: "%.2fs", Float(display) / 60) + (p.kick > 0 ? " KICK" : "") + (p.snare > 0 ? " SNARE" : "") + (p.hat > 0 ? " hat" : "")
                cells.append((renderer.render(animator), label, p.kick > 0 ? red : (p.snare > 0 ? yellow : (p.hat > 0 ? cyan : nil))))
            }
            Previews.strip(cells, "beams-mapping-\(name)", columns: 6, scale: 0.36)
        }
    }

    // MARK: - Crispness

    /// The beams have to stay smooth at whatever resolution they're drawn. At
    /// 512 px the unfiltered core beaded by 14% row to row; pre-filtered, 7%;
    /// at the new drawable size about 2%.
    static func crispnessChecks(device: MTLDevice) {
        let colors = Covers.palette(Covers.ocean)
        var animator = BackgroundAnimator()
        animator.configure(BackgroundConfiguration(kind: .beams, colors: colors, beamCount: 4), animated: false)
        play(&animator, SyntheticTrack.frames([(SyntheticTrack(kick: 0.9, bass: 0.2, pad: 0.15, hats: 0.1), 3)]))
        let points = CGSize(width: 1500, height: 950)
        let budget = BackgroundRenderer.drawableSize(points: points, scale: 2)
        let old = CGSize(width: 512, height: 324)
        for (name, size) in [("512px", old), ("budget", budget)] {
            guard let renderer = try? OffscreenRenderer(device: device, width: Int(size.width), height: Int(size.height)) else { fail("renderer") }
            let frame = renderer.render(animator)
            // Head 0's beam, from just under its lens down a third of the frame.
            let u = animator.beamUniforms(width: Float(size.width), height: Float(size.height))
            let angle = u.heads.0.x
            let aspect = Float(size.width / size.height)
            let sourceX = 0.5 / 4 * aspect, sourceY: Float = 0.985
            // Down the narrow first stretch of the beam, its brightest pixel per row.
            // A core thinner than a pixel that isn't pre-filtered beads: it's caught
            // by a pixel centre on one row and missed on the next.
            var peaks: [Float] = []
            for row in Int(size.height * 0.04)..<Int(size.height * 0.22) {
                let y = 1 - (Float(row) + 0.5) / Float(size.height)   // uv, up from the bottom
                let along = (sourceY - y) / cos(angle)
                let x = (sourceX + sin(angle) * along) / aspect * Float(size.width)
                let half = max(3, Int(Float(size.height) * (0.006 + along * u.heads.0.z) * 0.8))
                var peak: Float = 0
                for column in max(0, Int(x) - half)..<min(Int(size.width), Int(x) + half + 1) { peak = max(peak, frame.luma(column, row)) }
                peaks.append(peak)
            }
            let bends = zip(zip(peaks.dropFirst(2), peaks.dropFirst()), peaks).map { abs($0.0 - 2 * $0.1 + $1) }
            let beading = bends.reduce(0, +) / Float(max(1, bends.count)) / (peaks.reduce(0, +) / Float(peaks.count))
            print(String(format: "Crispness at %@ (%dx%d): the beam's core flickers %.1f%% row to row", name, Int(size.width), Int(size.height), beading * 100))
            check(peaks.count > 12 && beading < 0.1, "\(name): a thin beam must not bead into pixels (\(beading))")
            // 100% crops near the lens of head 0, and what the window shows on a 2x display.
            let cropW = Int(size.width) / 5, cropH = Int(size.height) / 4
            let crop = frame.crop(x: max(0, Int(sourceX / aspect * Float(size.width)) - cropW / 2), y: 0, width: cropW, height: cropH)
            Previews.zoom(crop, "crisp-\(name)-100pct", scale: 1, smooth: false)
            Previews.zoom(crop, "crisp-\(name)-as-on-retina", scale: 2 * points.width / size.width, smooth: true)
        }
    }

    // MARK: - Smoke

    /// The fog has to read as smoke, not smudges on the glass: down the length
    /// of a beam its light may only swell and thin over large distances, with
    /// nothing blotchy at small scales, and frames a second apart must differ
    /// (it drifts; dirt doesn't). At the user's own settings: glow 186%,
    /// reactivity 159%, vividness 150%, punch 200%.
    static func smokeChecks(device: MTLDevice) {
        let size = BackgroundRenderer.drawableSize(points: CGSize(width: 1500, height: 950), scale: 2)
        guard let renderer = try? OffscreenRenderer(device: device, width: Int(size.width), height: Int(size.height)) else { fail("renderer") }
        let aspect = Float(size.width / size.height)
        let groove = SyntheticTrack(kick: 0.9, bass: 0.2, pad: 0.15, hats: 0.12, snare: 0.3, vocal: 0.12)
        let frames = SyntheticTrack.frames([(groove, 8)])
        for (name, colors, neutralCover) in [("sunset", Covers.palette(Covers.sunset), false), ("neutral", neutral, true)] {
            func settings(_ beams: Int) -> BackgroundConfiguration {
                BackgroundConfiguration(kind: .beams, colors: colors, neutral: neutralCover, reactivity: 1.59, speed: 0.91,
                                        glow: 1.86, punch: 2, vividness: 1.5, beamCount: beams)
            }
            // The user's own look, with hats, for the eye.
            var look = BackgroundAnimator()
            look.configure(settings(6), animated: false)
            var shots: [RenderedFrame] = []
            play(&look, frames) { animator, i, display in
                if display % 2 == 0, i == 30 * 6 || i == 30 * 7 { shots.append(renderer.render(animator)) }
            }
            Previews.write(shots[0], "smoke-\(name)-full")
            let cropW = Int(size.width) / 4, cropH = Int(size.height) * 3 / 5
            let crop = shots[0].crop(x: Int(size.width) * 3 / 8, y: Int(size.height) / 8, width: cropW, height: cropH)
            Previews.zoom(crop, "smoke-\(name)-retina-100pct", scale: 2 * 1500 / size.width, smooth: true)
            let drift = shots[1].difference(from: shots[0])

            // A lone head in the middle hangs straight down; the light beside its core, row by row.
            var lone = BackgroundAnimator()
            lone.configure(settings(1), animated: false)
            var frame: RenderedFrame?
            var u = lone.beamUniforms(width: Float(size.width), height: Float(size.height))
            play(&lone, frames) { animator, i, display in
                guard display % 2 == 0, i == 30 * 6 else { return }
                u = animator.beamUniforms(width: Float(size.width), height: Float(size.height))
                frame = renderer.render(animator)
            }
            guard let frame else { fail("smoke frame") }
            let sine = u.tints.0.w, cosine = (1 - sine * sine).squareRoot()
            var along: [Float] = []
            for row in Int(size.height / 6)..<Int(size.height * 5 / 6) {
                let y = 1 - (Float(row) + 0.5) / Float(size.height)
                // In the beam's glow, out past its core (and the motes in it), where the fog shows.
                let distance = (0.985 - y) / cosine
                let x = (0.5 * aspect + sine * distance + 1.5 * (0.006 + distance * u.heads.0.z)) / aspect * Float(size.width)
                var sum: Float = 0
                for dx in -2...2 { sum += frame.luma(Int(x) + dx, row) }
                along.append(sum / 5)
            }
            // Small-scale mottle: what's left after a running mean over a tenth of the height.
            let window = Int(size.height / 10)
            var residual: Float = 0, mean: Float = 0, n = 0
            for i in window..<(along.count - window) {
                let local = along[(i - window)...(i + window)].reduce(0, +) / Float(2 * window + 1)
                residual += (along[i] - local) * (along[i] - local)
                mean += along[i]
                n += 1
            }
            let mottle = (residual / Float(max(1, n))).squareRoot() / max(0.001, mean / Float(max(1, n)))
            print(String(format: "Smoke (%@, the user's settings): light down a beam mottles %.2f%% at small scales; frames a second apart differ %.4f",
                         name, mottle * 100, drift))
            // The specks and fine wisps the user saw as a dirty screen measured 6.2% here.
            check(along.count > 100 && mottle < 0.045, "\(name): the fog must not look blotchy along a beam (\(mottle))")
            check(drift > 0.004, "\(name): the fog must drift, not sit on the screen (\(drift))")
        }
    }

    // MARK: - Presets

    /// Every preset over the same groove and a quiet passage, for comparing them
    /// side by side; each must keep text readable.
    static func presetPreviews(device: MTLDevice) {
        guard let renderer = try? OffscreenRenderer(device: device, width: 640, height: 400) else { fail("renderer") }
        let groove = SyntheticTrack.frames([(SyntheticTrack(kick: 0.9, bass: 0.2, pad: 0.15, hats: 0.1, snare: 0.3, vocal: 0.12), 7)])
        let quiet = SyntheticTrack.frames([(SyntheticTrack(pad: 0.1, vocal: 0.15), 5)])
        var cells: [(frame: RenderedFrame, label: String, mark: CGColor?)] = []
        for preset in BackgroundPreset.general + BackgroundPreset.genres {
            guard let look = preset.look else { continue }
            let configuration = BackgroundConfiguration(kind: look.kind, colors: Covers.palette(Covers.sunset), reactivity: Float(look.reactivity),
                                                        speed: Float(look.speed), glow: Float(look.glow), punch: Float(look.punch),
                                                        vividness: Float(look.vividness), beamCount: look.beamCount)
            for (section, frames) in [("groove", groove), ("quiet", quiet)] {
                var animator = BackgroundAnimator()
                animator.configure(configuration, animated: false)
                var shot: RenderedFrame?
                play(&animator, frames) { animator, i, display in
                    // Just after a kick in the groove; anywhere late in the quiet passage.
                    if shot == nil, display % 2 == 1, i > frames.count - 40, section == "quiet" || animator.pulse.kick > 0.5 {
                        shot = renderer.render(animator)
                    }
                }
                guard let shot else { fail("\(preset): no frame") }
                print(String(format: "Preset %@, %@: mean luma %.3f, %.1f%% of the frame above the text limit", "\(preset)", section,
                             shot.meanLuma, shot.share(above: legibleLuma) * 100))
                check(shot.meanLuma < 0.2 && shot.share(above: legibleLuma) < 0.1, "\(preset): must stay dark enough for text (\(shot.meanLuma))")
                cells.append((shot, "\(preset.title), \(section)", nil))
            }
        }
        Previews.strip(cells, "presets-sheet", columns: 4, scale: 0.5)
    }

    // MARK: - Blur

    /// The blur setting moves every kind from clear to soft: each step up
    /// leaves less fine detail in the same moment of the same music, the frame
    /// stays about as bright, and neither end costs white text its contrast.
    static func blurChecks(device: MTLDevice) {
        guard let renderer = try? OffscreenRenderer(device: device, width: 640, height: 400) else { fail("renderer") }
        let groove = SyntheticTrack.frames([(SyntheticTrack(kick: 0.9, bass: 0.2, pad: 0.15, hats: 0.1, snare: 0.3, vocal: 0.12), 7)])
        /// How much the light changes from one 4 px block to the next, against how
        /// much light there is. Blocks, because the dither alone moves single
        /// pixels by more than the ink does. The plate is the exception: its sand
        /// lies in lines a grain wide, far brighter than the dither and finer than
        /// any block, so it is measured pixel by pixel.
        func detail(_ frame: RenderedFrame, block: Int = 4) -> Float {
            let columns = frame.width / block, rows = frame.height / block
            let blocks = frame.relativeLuminance(columns: columns, rows: rows)
            var sum: Float = 0
            for y in 0..<(rows - 1) {
                for x in 0..<(columns - 1) {
                    let here = blocks[y * columns + x]
                    sum += abs(blocks[y * columns + x + 1] - here) + abs(blocks[(y + 1) * columns + x] - here)
                }
            }
            return sum / Float((columns - 1) * (rows - 1)) / max(blocks.reduce(0, +) / Float(blocks.count), 0.001)
        }
        var cells: [(frame: RenderedFrame, label: String, mark: CGColor?)] = []
        var kinds: [(kind: VisualSettings.BackgroundKind, shots: [(blur: Float, frame: RenderedFrame)])] = []
        for kind in VisualSettings.BackgroundKind.allCases {
            var shots: [(blur: Float, frame: RenderedFrame)] = []
            for blur: Float in [0, 0.5, 1, 1.5, 2] {
                var animator = BackgroundAnimator()
                animator.configure(BackgroundConfiguration(kind: kind, colors: Covers.palette(Covers.sunset), beamCount: 6, blur: blur),
                                   animated: false)
                play(&animator, groove)
                let frame = renderer.render(animator)
                shots.append((blur, frame))
                cells.append((frame, "\(kind), blur \(Int(blur * 100))%", nil))
                print(String(format: "Blur %.0f%%, %@: detail %.4f, mean luma %.3f, %.1f%% of the frame above the text limit", blur * 100,
                             "\(kind)", detail(frame, block: kind == .chladni ? 1 : 4), frame.meanLuma, frame.share(above: legibleLuma) * 100))
            }
            kinds.append((kind, shots))
        }
        // Written before the checks, so a look that fails one can still be looked at.
        Previews.strip(cells, "blur-sheet", columns: 5, scale: 0.5)
        for (kind, shots) in kinds {
            for shot in shots {
                check(shot.frame.meanLuma < 0.2 && shot.frame.share(above: legibleLuma) < 0.1,
                      "\(kind) at blur \(shot.blur): must stay dark enough for text")
            }
            let block = kind == .chladni ? 1 : 4
            for (clearer, softer) in zip(shots, shots.dropFirst()) {
                check(detail(clearer.frame, block: block) > detail(softer.frame, block: block) * 1.1,
                      "\(kind): blur \(softer.blur) must leave less detail than \(clearer.blur) (\(detail(clearer.frame, block: block)) → \(detail(softer.frame, block: block)))")
            }
            let designed = shots[2].frame.meanLuma
            for shot in shots {
                check(shot.frame.meanLuma > designed * 0.6 && shot.frame.meanLuma < designed * 1.5,
                      "\(kind): blur \(shot.blur) must leave the frame about as bright (\(designed) → \(shot.frame.meanLuma))")
            }
        }
    }

    // MARK: - Cost

    /// The production renderer's own CPU cost while running, over a window-sized
    /// view: its clock, the motion, encoding and presenting each frame (it's off
    /// screen, so a 60 Hz timer stands in for the display link). Analysis frames
    /// arrive at 30 Hz as they do from the worker.
    static func rendererCost(device: MTLDevice, frames: [SpectrumFrame]) {
        func cpuSeconds() -> Double {
            var usage = rusage()
            getrusage(RUSAGE_SELF, &usage)
            return Double(usage.ru_utime.tv_sec + usage.ru_stime.tv_sec) + Double(usage.ru_utime.tv_usec + usage.ru_stime.tv_usec) / 1_000_000
        }
        /// What the interface's own thread spent: the part that competes with SwiftUI.
        func mainThreadSeconds() -> Double {
            var info = thread_basic_info()
            var count = mach_msg_type_number_t(MemoryLayout<thread_basic_info>.size / MemoryLayout<integer_t>.size)
            let thread = mach_thread_self()
            defer { mach_port_deallocate(mach_task_self_, thread) }
            _ = withUnsafeMutablePointer(to: &info) {
                $0.withMemoryRebound(to: integer_t.self, capacity: Int(count)) { thread_info(thread, thread_flavor_t(THREAD_BASIC_INFO), $0, &count) }
            }
            return Double(info.user_time.seconds + info.system_time.seconds)
                + Double(info.user_time.microseconds + info.system_time.microseconds) / 1_000_000
        }
        for kind in VisualSettings.BackgroundKind.allCases {
            let fixture = Fixture(device: device, bounds: CGRect(x: 0, y: 0, width: 1500, height: 950))
            fixture.view.metalLayer.framebufferOnly = true
            let configuration = BackgroundConfiguration(kind: kind, colors: Covers.palette(Covers.sunset), beamCount: 8)
            fixture.renderer.update(running: true, configuration: configuration)
            pump(for: 0.5)
            let feed = DispatchSource.makeTimerSource(queue: .main)
            var next = 0
            feed.schedule(deadline: .now(), repeating: .nanoseconds(33_333_333))
            feed.setEventHandler { MainActor.assumeIsolated { fixture.status.frame = frames[next % frames.count]; next += 1 } }
            feed.resume()
            let drawn = fixture.status.backgroundFramesDrawn, cpu = cpuSeconds(), main = mainThreadSeconds(), start = Date()
            pump(for: 4)
            let wall = Date().timeIntervalSince(start)
            let rate = Double(fixture.status.backgroundFramesDrawn - drawn) / wall
            print(String(format: "Renderer CPU while running %@ (%dx%d drawable): %.1f%% of a core at %.0f frames/s (%.0f µs a frame, including this test's 30 Hz frame feed); %.1f%% of the main thread",
                         kind.rawValue, Int(fixture.view.drawableSize.width), Int(fixture.view.drawableSize.height),
                         (cpuSeconds() - cpu) / wall * 100, rate, (cpuSeconds() - cpu) / max(1, rate * wall) * 1_000_000,
                         (mainThreadSeconds() - main) / wall * 100))
            feed.cancel()
            fixture.renderer.update(running: false, configuration: configuration)
            fixture.renderer.stop()
            fixture.window.close()
            check(fixture.status.backgroundFailure == nil, "the running renderer must not fail")
        }
    }

    /// GPU time per frame at the sizes the app can draw, and the CPU cost of a
    /// display frame (analysis receive, motion step and uniforms).
    static func performanceReport(device: MTLDevice) {
        let frames = SyntheticTrack.frames([(SyntheticTrack(kick: 0.95, bass: 0.3, pad: 0.25, hats: 0.12, snare: 0.3, vocal: 0.1), 8)])
        var beams = BackgroundAnimator()
        beams.configure(BackgroundConfiguration(kind: .beams, colors: Covers.palette(Covers.sunset), beamCount: 8), animated: false)
        var fluid = BackgroundAnimator()
        fluid.configure(BackgroundConfiguration(kind: .fluid, colors: Covers.palette(Covers.sunset)), animated: false)
        var rain = BackgroundAnimator()
        rain.configure(BackgroundConfiguration(kind: .rain, colors: Covers.palette(Covers.sunset)), animated: false)
        var floorOn = beams
        play(&beams, frames) { animator, _, _ in if animator.beams.floorLevel > floorOn.beams.floorLevel { floorOn = animator } }
        var highway = BackgroundAnimator()
        highway.configure(BackgroundConfiguration(kind: .highway, colors: Covers.palette(Covers.sunset)), animated: false)
        var chladni = BackgroundAnimator()
        chladni.configure(BackgroundConfiguration(kind: .chladni, colors: Covers.palette(Covers.sunset)), animated: false)
        var physical = BackgroundAnimator()
        physical.configure(BackgroundConfiguration(kind: .chladni, colors: Covers.palette(Covers.sunset), chladniMode: .physical,
                                                    offCenterDrive: true), animated: false)
        play(&fluid, frames)
        play(&rain, frames)
        play(&highway, frames)
        play(&chladni, frames)
        play(&physical, frames)
        print("GPU: \(device.name)")
        rendererCost(device: device, frames: frames)
        let windows: [(String, CGSize)] = [("1200x750 pt window", CGSize(width: 1200, height: 750)),
                                           ("1500x950 pt window", CGSize(width: 1500, height: 950)),
                                           ("1728x1117 pt full screen", CGSize(width: 1728, height: 1117))]
        var sizes: [(String, CGSize, BackgroundAnimator)] = [("old 512 px, Beams", CGSize(width: 512, height: 324), floorOn),
                                                             ("old 512 px, Fluid", CGSize(width: 512, height: 324), fluid)]
        for (name, points) in windows {
            sizes.append(("\(name), Beams", BackgroundRenderer.drawableSize(points: points, scale: 2, kind: .beams), floorOn))
            sizes.append(("\(name), Fluid", BackgroundRenderer.drawableSize(points: points, scale: 2, kind: .fluid), fluid))
            sizes.append(("\(name), Rain", BackgroundRenderer.drawableSize(points: points, scale: 2, kind: .rain), rain))
            sizes.append(("\(name), Highway", BackgroundRenderer.drawableSize(points: points, scale: 2, kind: .highway), highway))
            sizes.append(("\(name), Chladni", BackgroundRenderer.drawableSize(points: points, scale: 2, kind: .chladni), chladni))
            sizes.append(("\(name), Physical", BackgroundRenderer.drawableSize(points: points, scale: 2, kind: .chladni), physical))
        }
        sizes.append(("full Retina 3456x2234, Beams", CGSize(width: 3456, height: 2234), floorOn))
        // The rows above are a drop, with every floor head lit; these are the two ends of ordinary playing.
        var quiet = BackgroundAnimator()
        quiet.configure(beams.configuration, animated: false)
        play(&quiet, SyntheticTrack.frames([(SyntheticTrack(pad: 0.1, vocal: 0.15), 3)]))
        let window = BackgroundRenderer.drawableSize(points: windows[1].1, scale: 2, kind: .beams)
        sizes.append(("\(windows[1].0), Beams in a steady groove", window, beams))
        sizes.append(("\(windows[1].0), Beams in a quiet passage", window, quiet))
        // The two ends of the blur setting, on the same drop: the clear end adds a
        // layer of current to Fluid, the soft end spreads every beam over more pixels.
        for blur: Float in [0, 2] {
            for (kind, source) in [("Beams", floorOn), ("Fluid", fluid), ("Rain", rain), ("Highway", highway)] {
                var blurred = source
                var configuration = source.configuration
                configuration.blur = blur
                blurred.configure(configuration, animated: false)
                sizes.append(("\(windows[1].0), \(kind) at blur \(Int(blur * 100))%",
                              BackgroundRenderer.drawableSize(points: windows[1].1, scale: 2, kind: source.configuration.kind), blurred))
            }
        }
        for (name, size, animator) in sizes {
            guard let renderer = try? OffscreenRenderer(device: device, width: Int(size.width), height: Int(size.height)) else { continue }
            // Highway redraws its street at every other frame of a running animation; a still one would time the worst frame.
            // The plate moves its sand only when time has passed; a still one would time the picture alone.
            let runs = animator.configuration.kind == .highway || animator.configuration.kind == .chladni
            let time = runs ? renderer.gpuMilliseconds(animator, playing: true) : renderer.gpuMilliseconds(animator)
            let rate: Double = name.contains("old") ? 30 : (animator.configuration.kind == .fluid ? 30 : 60)
            print(String(format: "GPU per frame, %@ (%dx%d): %.2f ms, %.1f%% of the GPU at %.0f Hz", name, Int(size.width), Int(size.height),
                         time, time * rate / 10, rate))
        }
        var animator = BackgroundAnimator()
        animator.configure(BackgroundConfiguration(kind: .beams, colors: Covers.palette(Covers.sunset), beamCount: 8), animated: false)
        let start = Date()
        var sink: Float = 0
        for _ in 0..<5 {
            for frame in frames {
                animator.receive(frame)
                for _ in 0..<2 {
                    animator.step(by: 1 / 60)
                    sink += animator.beamUniforms(width: 1600, height: 1000).heads.0.x
                }
            }
        }
        let perFrame = Date().timeIntervalSince(start) / Double(frames.count * 2 * 5) * 1_000_000
        print(String(format: "CPU per display frame (motion step + uniforms, Beams with 8 heads): %.1f µs%@", perFrame, sink.isNaN ? "!" : ""))
        // The plate looks its figures up for every tone at each analysis frame and each display frame.
        var plate = BackgroundAnimator()
        plate.configure(BackgroundConfiguration(kind: .chladni, colors: Covers.palette(Covers.sunset)), animated: false)
        let plateStart = Date()
        for _ in 0..<5 {
            for frame in frames {
                plate.receive(frame)
                for _ in 0..<2 {
                    plate.step(by: 1 / 60)
                    sink += plate.sandUniforms(width: 1600, height: 1000, dt: 1 / 60, grains: 90_000).state.y
                }
            }
        }
        print(String(format: "CPU per display frame (motion step + uniforms, Chladni): %.1f µs%@",
                     Date().timeIntervalSince(plateStart) / Double(frames.count * 2 * 5) * 1_000_000, sink.isNaN ? "!" : ""))
        // A new plate settles its sand before its first frame: once, when the kind is chosen.
        if let renderer = try? OffscreenRenderer(device: device, width: 1539, height: 975) {
            // With the device awake and the pipelines used, as when the kind is changed in a running app.
            _ = renderer.gpuMilliseconds(rain, frames: 10)
            let settleStart = Date()
            renderer.encodeOnly(plate, frames: 1)
            print(String(format: "Chladni, first frame with its sand settling (1539x975): %.1f ms", Date().timeIntervalSince(settleStart) * 1000))
        }
        // What the render thread itself spends on a frame, apart from what every kind pays to show one.
        for (name, animator) in [("Fluid", fluid), ("Beams", beams), ("Rain", rain), ("Highway", highway), ("Chladni", chladni)] {
            guard let renderer = try? OffscreenRenderer(device: device, width: 1539, height: 975) else { continue }
            print(String(format: "CPU to encode a playing frame, %@: %.0f µs", name, renderer.encodingMicroseconds(animator)))
        }
        frameAllocations(device: device, frames: frames)
    }

    /// Heap allocations on the main thread per frame of the paths that run
    /// while playing: the analyzer (30 Hz, on its own queue in the app), each
    /// kind's motion and uniforms, and encoding a frame for the GPU (60 Hz).
    static func frameAllocations(device: MTLDevice, frames: [SpectrumFrame]) {
        let block = Int(SpectrumAnalyzer.sampleRate / 30)
        let samples = (0..<block).map { sinf(Float($0) * 0.05) * 0.5 }
        let analyzer = SpectrumAnalyzer()!
        for _ in 0..<30 { _ = analyzer.process(left: samples, right: samples, count: block) }
        var kept = SpectrumFrame.quiet
        let analysis = AllocationCounter.allocations {
            for _ in 0..<300 { kept = analyzer.process(left: samples, right: samples, count: block) }
        }
        let start = DispatchTime.now().uptimeNanoseconds
        for _ in 0..<300 { kept = analyzer.process(left: samples, right: samples, count: block) }
        check(analysis == 0, "holding the previous spectrum must not allocate per frame (\(analysis) in 300 ticks)")
        let analysisMicros = Double(DispatchTime.now().uptimeNanoseconds - start) / 1000 / 300
        print(String(format: "Analyzer: %.1f µs and %.1f allocations per analysis frame%@", analysisMicros,
                     Double(analysis) / 300, kept.rms.isNaN ? "!" : ""))

        guard let renderer = try? OffscreenRenderer(device: device, width: 1600, height: 1000) else { return }
        for kind in VisualSettings.BackgroundKind.allCases {
            var animator = BackgroundAnimator()
            animator.configure(BackgroundConfiguration(kind: kind, colors: Covers.palette(Covers.sunset), beamCount: 8), animated: false)
            // Mid-crossfade, so the palette is blended as it is after a song change.
            for frame in frames.prefix(60) { animator.advance(by: 1 / 60, frame: frame) }
            animator.configure(BackgroundConfiguration(kind: kind, colors: Covers.palette(Covers.ocean), beamCount: 8), animated: true)
            var sink: Float = 0
            let motion = AllocationCounter.allocations {
                for frame in frames.prefix(120) {
                    animator.receive(frame)
                    for _ in 0..<2 {
                        animator.step(by: 1 / 60)
                        switch kind {
                        case .beams: sink += animator.beamUniforms(width: 1600, height: 1000).heads.0.x
                        case .fluid: sink += animator.fluidUniforms(width: 1600, height: 1000).motion.x
                        case .rain: sink += animator.rainUniforms(width: 1600, height: 1000).pane.motion.x
                        case .highway: sink += animator.highwayUniforms(width: 1600, height: 1000).motion.x + animator.rainPaneUniforms(width: 1600, height: 1000).motion.x
                        case .chladni: sink += animator.sandUniforms(width: 1600, height: 1000, dt: 1 / 60, grains: 60_000).plate.w
                            + animator.sandLook(width: 1600, height: 1000, scale: 1, deposit: 0.3, frame: 1).grain.x
                        }
                    }
                }
            }
            let encoding = AllocationCounter.allocations { renderer.encodeOnly(animator, frames: 60) }
            print(String(format: "Allocations per display frame, %@: %.1f for motion + uniforms, %.1f encoding the frame%@",
                         kind.rawValue, Double(motion) / 240, Double(encoding) / 60, sink.isNaN ? "!" : ""))
        }
    }

    /// WCAG 2.3.1: no more than three flashes in any second, over the whole frame
    /// or any 1/16 of it, while the music hammers eight kicks a second: with the
    /// strobe at the brightest settings, without it, and at the defaults.
    static func flashRateChecks(renderer: OffscreenRenderer) {
        let frantic = SyntheticTrack(kicksPerSecond: 8, kick: 0.95, bass: 0.3, pad: 0.25, hats: 0.12, kickOffset: 2)
        let frames = SyntheticTrack.frames([(SyntheticTrack(pad: 0.08), 2), (frantic, 4)])
        let colors = Covers.palette(Covers.sunset)
        let brightest = BackgroundConfiguration(kind: .beams, colors: colors, reactivity: 2, speed: 2, glow: 2, beamCount: 8)
        var strobing = brightest
        strobing.strobe = true
        for (name, configuration) in [("strobe at maximum", strobing), ("maximum", brightest),
                                      ("defaults", BackgroundConfiguration(kind: .beams, colors: colors))] {
            let strobe = configuration.strobe
            var animator = BackgroundAnimator()
            animator.configure(configuration, animated: false)
            var cells: [[Float]] = Array(repeating: [], count: 17)
            var strobes: [Int] = []
            for (i, frame) in frames.enumerated() {
                let before = animator.beams.flashes
                animator.advance(by: 1 / 30, frame: frame)
                if animator.beams.flashes > before { strobes.append(i) }
                guard i >= 50 else { continue }
                let rendered = renderer.render(animator)
                let grid = rendered.relativeLuminance(columns: 4, rows: 4)
                for (c, value) in grid.enumerated() { cells[c].append(value) }
                cells[16].append(grid.reduce(0, +) / 16)
            }
            let worst = cells.map { mostFlashesPerSecond(transitions($0)) }.max()!
            check(worst <= 3, "\(name): no region may flash more than 3 times a second (\(worst))")
            let strobesPerSecond = (0..<frames.count).map { start in strobes.filter { (start..<start + 30).contains($0) }.count }.max()!
            let whole = mostFlashesPerSecond(transitions(cells[16]))
            if strobe {
                check(strobes.count >= 6 && strobesPerSecond <= 3,
                      "the strobe must fire on the beat, but no more than 3 times a second (\(strobes.count) in 4 s, \(strobesPerSecond) per second)")
                check(transitions(cells[16]).count >= 2 * strobes.count - 1, "each strobe must flash the whole frame")
            } else {
                check(strobes.isEmpty, "\(name): the strobe is opt-in")
            }
            if configuration == BackgroundConfiguration(kind: .beams, colors: colors) {
                check(whole == 0, "at the defaults, the whole frame must never flash (\(whole) a second)")
            }
            print("Beams at 8 kicks/s, \(name): \(strobes.count) strobe flashes in 4 s; at most \(whole) WCAG flashes a second over the whole frame, \(worst) in any region")
        }
    }

    /// Frames where the luminance rose or fell by at least 0.1 since the last
    /// turn (with the darker side below 0.8): two of them make one WCAG flash.
    static func transitions(_ series: [Float], threshold: Float = 0.1) -> [Int] {
        guard var low = series.first else { return [] }
        var high = low, trend = 0, times: [Int] = []
        for (i, value) in series.enumerated() {
            low = min(low, value)
            high = max(high, value)
            if trend <= 0, value - low >= threshold, low < 0.8 {
                times.append(i); trend = 1; low = value; high = value
            } else if trend >= 0, high - value >= threshold, value < 0.8 {
                times.append(i); trend = -1; low = value; high = value
            }
        }
        return times
    }

    static func mostFlashesPerSecond(_ transitions: [Int]) -> Int {
        guard let last = transitions.last else { return 0 }
        return (0...last).map { start in transitions.filter { (start..<start + 30).contains($0) }.count / 2 }.max()!
    }

    // MARK: - Helpers

    static func metalView(in root: NSView) -> BackgroundMetalView? {
        if let metal = root as? BackgroundMetalView { return metal }
        return root.subviews.lazy.compactMap { metalView(in: $0) }.first
    }

    static func settle() { pump(for: 0.2) }

    static func pump(for seconds: TimeInterval) {
        let deadline = Date().addingTimeInterval(seconds)
        while Date() < deadline {
            RunLoop.main.run(until: min(deadline, Date().addingTimeInterval(0.01)))
        }
    }

    static func waitUntil(_ message: String, condition: () -> Bool) {
        let deadline = Date().addingTimeInterval(3)
        while !condition() && Date() < deadline { pump(for: 0.01) }
        check(condition(), message)
    }

    static func check(_ condition: Bool, _ message: String) {
        checks += 1
        if !condition { fail(message) }
    }

    static func fail(_ message: String) -> Never {
        print("FAIL: \(message)")
        exit(1)
    }

    @MainActor final class Fixture {
        let window: NSWindow
        let view: BackgroundMetalView
        let status = VisualizationModel()
        let renderer: BackgroundRenderer
        private let copyQueue: MTLCommandQueue

        init(device: MTLDevice, bounds: CGRect = CGRect(x: 0, y: 0, width: 512, height: 320)) {
            view = BackgroundMetalView(frame: bounds, device: device)
            // Readback is test-only; Floe's view keeps framebufferOnly enabled.
            view.metalLayer.framebufferOnly = false
            window = NSWindow(contentRect: bounds, styleMask: [.borderless], backing: .buffered, defer: false)
            // A window made in code releases itself on close unless told not to, which is one release too many under ARC.
            window.isReleasedWhenClosed = false
            window.contentView = view
            window.displayIfNeeded()
            do { renderer = try BackgroundRenderer(view: view, status: status) }
            catch { fail("cannot create the production background pipeline: \(error)") }
            guard let queue = device.makeCommandQueue() else { fail("cannot create texture readback queue") }
            copyQueue = queue
        }

        func pixel() -> (red: UInt8, green: UInt8, blue: UInt8) {
            guard let texture = renderer.lastTexture,
                  let device = view.metalLayer.device,
                  let buffer = device.makeBuffer(length: 256, options: .storageModeShared),
                  let command = copyQueue.makeCommandBuffer(),
                  let blit = command.makeBlitCommandEncoder() else { fail("cannot read the completed GPU texture") }
            blit.copy(from: texture, sourceSlice: 0, sourceLevel: 0,
                      sourceOrigin: MTLOrigin(x: texture.width / 2, y: texture.height / 2, z: 0),
                      sourceSize: MTLSize(width: 1, height: 1, depth: 1),
                      to: buffer, destinationOffset: 0, destinationBytesPerRow: 256, destinationBytesPerImage: 256)
            blit.endEncoding()
            command.commit()
            command.waitUntilCompleted()
            check(command.status == .completed, "texture readback must complete")
            let bytes = buffer.contents().assumingMemoryBound(to: UInt8.self)
            return (red: bytes[2], green: bytes[1], blue: bytes[0])
        }
    }
}
