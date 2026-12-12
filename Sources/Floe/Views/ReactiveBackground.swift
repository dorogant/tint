import AppKit
import Metal
import QuartzCore
import SwiftUI
import Synchronization
import os

/// A Metal layer behind the glass, drawn in step with the display (up to 60 Hz)
/// at about one pixel per point, on a thread of its own. On pause it comes to
/// rest over a couple of seconds and its clock stops; it never recompiles the
/// shaders per frame.
struct ReactiveBackground: NSViewRepresentable {
    /// The cover's colours, accent first.
    var colors: [RGB]
    /// A black-and-white or grey cover, drawn as clean white stage light.
    var neutral = false
    /// Whether a pause winds the motion down before it stops: true while the
    /// window is in view and motion is allowed. Covered, minimised or with
    /// Reduce Motion on, it stops where it is.
    var coasts = false
    @Environment(VisualizationModel.self) private var visualization
    @Environment(VisualSettings.self) private var settings

    func makeCoordinator() -> Coordinator { Coordinator() }

    func makeNSView(context: Context) -> BackgroundMetalView {
        let view = BackgroundMetalView(frame: .zero, device: MTLCreateSystemDefaultDevice())
        do {
            context.coordinator.renderer = try BackgroundRenderer(view: view, status: visualization)
        } catch {
            DispatchQueue.main.async { visualization.backgroundFailure = L10n.string("Live background is unavailable on this Mac.") }
        }
        return view
    }

    func updateNSView(_ view: BackgroundMetalView, context: Context) {
        // The renderer reads each analysis frame itself; observing it here would
        // put the whole window through a SwiftUI update 30 times a second.
        context.coordinator.renderer?.update(running: visualization.isRunning, coasts: coasts, configuration: configuration)
    }

    private var configuration: BackgroundConfiguration {
        BackgroundConfiguration(kind: settings.backgroundKind, colors: colors, neutral: neutral,
                                reactivity: Float(settings.reactivity), speed: Float(settings.motionSpeed),
                                glow: Float(settings.glow), punch: Float(settings.punch),
                                vividness: Float(settings.vividness), beamCount: settings.beamCount,
                                strobe: settings.strobe, blur: Float(settings.liveBlur), figureSize: Float(settings.figureSize),
                                chladniMode: settings.chladniMode, offCenterDrive: settings.offCenterDrive)
    }

    static func dismantleNSView(_ view: BackgroundMetalView, coordinator: Coordinator) {
        view.onResize = nil
        view.onWindowChange = nil
        coordinator.renderer?.stop()
        coordinator.renderer = nil
    }

    final class Coordinator { var renderer: BackgroundRenderer? }
}

/// The view the background's Metal layer lives in. It draws nothing itself: it
/// tells the renderer its size, its display's scale and when its window changes.
final class BackgroundMetalView: NSView {
    let metalLayer = CAMetalLayer()
    var onResize: (() -> Void)?
    var onWindowChange: (() -> Void)?
    private var lastSize = CGSize.zero

    init(frame: CGRect, device: MTLDevice?) {
        super.init(frame: frame)
        metalLayer.device = device
        metalLayer.pixelFormat = .bgra8Unorm
        metalLayer.framebufferOnly = true
        metalLayer.isOpaque = false
        // A drawable smaller than the Retina backing is filtered up, never blocky.
        metalLayer.magnificationFilter = .linear
        wantsLayer = true
        layerContentsRedrawPolicy = .duringViewResize
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { fatalError("init(coder:) is not used") }

    override func makeBackingLayer() -> CALayer { metalLayer }

    /// The pixels of the frame last asked for.
    var drawableSize: CGSize { metalLayer.drawableSize }

    override func layout() {
        super.layout()
        guard bounds.size != lastSize else { return }
        lastSize = bounds.size
        onResize?()
    }

    override func viewDidChangeBackingProperties() {
        super.viewDidChangeBackingProperties()
        onResize?()
    }

    override func viewDidMoveToWindow() {
        super.viewDidMoveToWindow()
        onWindowChange?()
    }
}

/// The main thread's side of the live background: what SwiftUI and the view
/// tell it goes to `RenderLoop`, which owns the motion and draws every frame on
/// its own thread. A busy interface (a page being built, a list scrolling)
/// therefore can't make the background drop frames. Measured in a real window
/// with the main thread blocked for half a second: Beams showed all 30 of its
/// frames, where it showed none before.
@MainActor
final class BackgroundRenderer {
    enum Failure: Error { case unavailable }
    /// One pipeline per kind (and Beams' haze), all compiled once when the view is made.
    struct Pipelines {
        let fluid: MTLRenderPipelineState
        let beams: MTLRenderPipelineState
        let haze: MTLRenderPipelineState
        let rain: MTLRenderPipelineState
        /// Highway's three steps: the street, putting it out of focus, and the wet pane over it.
        let street: MTLRenderPipelineState
        let defocus: MTLRenderPipelineState
        let pane: MTLRenderPipelineState
        /// Chladni's sand: moving the grains, dimming the last frames, drawing the grains, and the plate under their light.
        let sandStep: MTLComputePipelineState
        let physicalDensity: MTLComputePipelineState
        let physicalStep: MTLComputePipelineState
        let sandFade: MTLRenderPipelineState
        let sandGrains: MTLRenderPipelineState
        let sandLight: MTLRenderPipelineState
    }
    /// Pixels per frame at most: a large window draws Beams at about one pixel
    /// per point, a small one at full Retina. The shaders pre-filter every line
    /// for the pixel size they get, so Core Animation's upscale stays smooth.
    /// Fluid has no hard edges anywhere, so it gets by with far fewer. Rain's
    /// drops are small and round, and their rims are a few pixels wide.
    nonisolated static func pixelBudget(_ kind: VisualSettings.BackgroundKind) -> CGFloat {
        switch kind {
        case .beams: 1_600_000
        case .fluid: 600_000
        case .rain: 1_000_000
        case .highway: 750_000
        // A grain is two points across: fewer pixels than points and it is a smudge.
        case .chladni: 1_500_000
        }
    }

    /// How often a running clock is looked at, in seconds (see `checkClock`).
    nonisolated static let heartbeat: TimeInterval = 2
    private enum Clock { case link, timer }
    private weak var view: BackgroundMetalView?
    private weak var status: VisualizationModel?
    private let loop: RenderLoop
    /// What `update` was last asked for. SwiftUI asks again on every update of
    /// the backdrop; only a change is passed on to the render thread.
    private var request: (running: Bool, coasts: Bool, configuration: BackgroundConfiguration)?
    /// Paused, with the clock still going while the motion comes to rest, and
    /// the timer that ends it. The end is timed here, on the main thread, and
    /// not reported by the clock: a display link can stop firing without a word
    /// (its display sleeps, its window is covered), and a wind-down waiting on
    /// one never ended. Its dead clock was then kept through every pause and
    /// play, and the background stood still until Tint was restarted.
    private var isCoasting = false
    private var coastEnd: Timer?
    private var clock: Clock?
    /// While the clock runs: looks every `heartbeat` seconds whether it still fires.
    private var pulse: Timer?
    private var attemptsSeen = 0
    private let log = Logger(subsystem: "com.antonchurchyn.floe", category: "background")
    private var rate: Float = 60
    /// While the frames come from a timer: looks for the window coming on screen.
    private var watch: Timer?

    init(view: BackgroundMetalView, status: VisualizationModel) throws {
        guard let device = view.metalLayer.device, let queue = device.makeCommandQueue() else { throw Failure.unavailable }
        let pipelines = try Self.makePipelines(device: device, pixelFormat: view.metalLayer.pixelFormat)
        loop = RenderLoop(layer: view.metalLayer, commandQueue: queue, pipelines: pipelines,
                          targets: Targets(device: device), feed: status.feed)
        self.view = view
        self.status = status
        loop.onFailure = { [weak self] in
            DispatchQueue.main.async { self?.failed() }
        }
        view.onResize = { [weak self] in self?.layoutChanged() }
        view.onWindowChange = { [weak self] in self?.windowChanged() }
        layoutChanged()
        DispatchQueue.main.async { status.backgroundFailure = nil }
    }

    deinit { loop.shutDown() }

    nonisolated static func makePipelines(device: MTLDevice, pixelFormat: MTLPixelFormat) throws -> Pipelines {
        let library = try device.makeLibrary(source: ReactiveShader.source, options: nil)
        /// `adding` lays what is drawn over what is there; `keeping` leaves of what is
        /// there the share the encoder's blend colour says, and draws nothing.
        enum Blend { case none, adding, keeping }
        func pipeline(_ fragment: String, _ format: MTLPixelFormat, vertex: String = "floeBackgroundVertex",
                      blend: Blend = .none) throws -> MTLRenderPipelineState {
            let descriptor = MTLRenderPipelineDescriptor()
            descriptor.vertexFunction = library.makeFunction(name: vertex)
            descriptor.fragmentFunction = library.makeFunction(name: fragment)
            let attachment = descriptor.colorAttachments[0]!
            attachment.pixelFormat = format
            if blend != .none {
                attachment.isBlendingEnabled = true
                attachment.sourceRGBBlendFactor = blend == .adding ? .one : .zero
                attachment.sourceAlphaBlendFactor = attachment.sourceRGBBlendFactor
                attachment.destinationRGBBlendFactor = blend == .adding ? .one : .blendColor
                attachment.destinationAlphaBlendFactor = attachment.destinationRGBBlendFactor
            }
            return try device.makeRenderPipelineState(descriptor: descriptor)
        }
        guard let step = library.makeFunction(name: "floeSandStep"),
              let density = library.makeFunction(name: "floePhysicalDensity"),
              let physical = library.makeFunction(name: "floePhysicalStep") else { throw Failure.unavailable }
        return Pipelines(fluid: try pipeline("floeFluidFragment", pixelFormat), beams: try pipeline("floeBeamsFragment", pixelFormat),
                         haze: try pipeline("floeHazeFragment", Targets.hazeFormat), rain: try pipeline("floeRainFragment", pixelFormat),
                         street: try pipeline("floeHighwayFragment", Targets.lightFormat),
                         defocus: try pipeline("floeDefocusFragment", Targets.lightFormat),
                         pane: try pipeline("floeHighwayPaneFragment", pixelFormat),
                         sandStep: try device.makeComputePipelineState(function: step),
                         physicalDensity: try device.makeComputePipelineState(function: density),
                         physicalStep: try device.makeComputePipelineState(function: physical),
                         sandFade: try pipeline("floeSandFadeFragment", Targets.sandFormat, blend: .keeping),
                         sandGrains: try pipeline("floeSandGrainFragment", Targets.sandFormat, vertex: "floeSandVertex", blend: .adding),
                         sandLight: try pipeline("floeSandFragment", pixelFormat))
    }

    /// Beams' smoke at a quarter of the drawable's resolution, with the pass
    /// that draws it, made again only when its size changes.
    final class Targets {
        static let hazeFormat = MTLPixelFormat.rg16Float
        /// Highway's pictures hold light far above white (a head lamp is 22 where a wall is 0.01).
        static let lightFormat = MTLPixelFormat.rgba16Float
        /// The street sharp, out of focus, and far out of focus, with the pass that draws each.
        struct Street {
            let drawableSize: SIMD2<Int>
            let sharp, soft, bloom: MTLTexture
            let draw, defocus, spread: MTLRenderPassDescriptor
        }
        /// The sand's light: no alpha to keep, and half the bytes of the street's format.
        static let sandFormat = MTLPixelFormat.rg11b10Float
        final class PhysicalGrains {
            let flights: MTLBuffer
            let density: MTLBuffer
            var generation: UInt64 = 0
            var initializedCount = 0

            init?(device: MTLDevice) {
                let bytes = SandGrains.capacity * MemoryLayout<SIMD4<Float16>>.stride
                let gridBytes = PhysicalPlate.gridSide * PhysicalPlate.gridSide * MemoryLayout<UInt32>.stride
                guard let flights = device.makeBuffer(length: bytes, options: .storageModePrivate),
                      let density = device.makeBuffer(length: gridBytes, options: .storageModePrivate) else { return nil }
                self.flights = flights
                self.density = density
            }
        }

        /// Chladni's grains, and the picture their light is gathered in, which keeps a moment of the frames before.
        final class Sand {
            let grains: MTLBuffer
            let physical: PhysicalGrains?
            let light: MTLTexture
            let draw = MTLRenderPassDescriptor()
            /// The moment the grains were last moved to, and the settings their light was last drawn with.
            var moved: Double?
            var drawn: BackgroundConfiguration?
            var frames: Float = 0

            init?(device: MTLDevice, width: Int, height: Int, physical: Bool, previous: Sand?) {
                let descriptor = MTLTextureDescriptor.texture2DDescriptor(pixelFormat: Targets.sandFormat, width: width, height: height, mipmapped: true)
                descriptor.mipmapLevelCount = min(5, descriptor.mipmapLevelCount)
                descriptor.usage = [.renderTarget, .shaderRead]
                descriptor.storageMode = .private
                guard let light = device.makeTexture(descriptor: descriptor),
                      let grains = previous?.grains ?? Self.scatter(device: device) else { return nil }
                self.light = light
                self.grains = grains
                moved = previous?.moved
                if physical {
                    guard let state = previous?.physical ?? PhysicalGrains(device: device) else { return nil }
                    self.physical = state
                } else {
                    self.physical = nil
                }
                draw.colorAttachments[0].texture = light
                draw.colorAttachments[0].storeAction = .store
                draw.colorAttachments[0].clearColor = MTLClearColorMake(0, 0, 0, 0)
            }

            /// Sand shaken evenly over the plate, each grain with its own run of chances.
            private static func scatter(device: MTLDevice) -> MTLBuffer? {
                let stride = MemoryLayout<SIMD4<Float>>.stride
                guard let buffer = device.makeBuffer(length: SandGrains.capacity * stride, options: .storageModeShared) else { return nil }
                let raw = buffer.contents()
                var state: UInt32 = 0x9E37_79B9
                func next() -> UInt32 { state ^= state << 13; state ^= state >> 17; state ^= state << 5; return state }
                for i in 0..<SandGrains.capacity {
                    let x = Float(next() >> 8) / Float(1 << 23) - 1, y = Float(next() >> 8) / Float(1 << 23) - 1
                    raw.storeBytes(of: SIMD3<Float>(x, y, 0), toByteOffset: i * stride, as: SIMD3<Float>.self)
                    // Never 0, which is where this kind of chance stays for good.
                    raw.storeBytes(of: next() | 1, toByteOffset: i * stride + 12, as: UInt32.self)
                }
                return buffer
            }
        }
        private let device: MTLDevice
        private var haze: MTLTexture?
        private var street: Street?
        private(set) var sand: Sand?
        /// The moment and the settings of the street as last drawn.
        private var streetDrawn: (elapsed: Double, configuration: BackgroundConfiguration)?
        private let smoke = MTLRenderPassDescriptor()

        init(device: MTLDevice) {
            self.device = device
            smoke.colorAttachments[0].loadAction = .dontCare
            smoke.colorAttachments[0].storeAction = .store
        }

        /// The smoke texture for a drawable of this size, and the pass that renders into it.
        func haze(width: Int, height: Int) -> (texture: MTLTexture, pass: MTLRenderPassDescriptor)? {
            let w = max(1, (width + 3) / 4), h = max(1, (height + 3) / 4)
            if let haze, haze.width == w, haze.height == h { return (haze, smoke) }
            haze = texture(Self.hazeFormat, width: w, height: h)
            smoke.colorAttachments[0].texture = haze
            return haze.map { ($0, smoke) }
        }

        /// Half-resolution street and near blur, quarter-resolution bloom. The
        /// drops shrink the street further; more detail isn't visible through them.
        func street(width: Int, height: Int) -> Street? {
            let size = SIMD2(width, height)
            let w = max(1, width / 2), h = max(1, height / 2)
            if let street, street.drawableSize == size { return street }
            streetDrawn = nil
            guard let sharp = texture(Self.lightFormat, width: w, height: h, sizes: 3),
                  let soft = texture(Self.lightFormat, width: max(1, width / 2), height: max(1, height / 2), sizes: 3),
                  let bloom = texture(Self.lightFormat, width: max(1, width / 4), height: max(1, height / 4)) else { return nil }
            func pass(_ texture: MTLTexture) -> MTLRenderPassDescriptor {
                let pass = MTLRenderPassDescriptor()
                pass.colorAttachments[0].texture = texture
                pass.colorAttachments[0].loadAction = .dontCare
                pass.colorAttachments[0].storeAction = .store
                return pass
            }
            street = Street(drawableSize: size, sharp: sharp, soft: soft, bloom: bloom,
                            draw: pass(sharp), defocus: pass(soft), spread: pass(bloom))
            return street
        }

        /// Lets go of what the other kinds drew into. Each used to stay for as long
        /// as the background was on: in a 1539×975 drawable, 9.9 MB of street after
        /// Highway and 11.4 MB of sand after Chladni, still held under Fluid, which
        /// needs neither. A plate come back to starts from fresh sand.
        func keep(only kind: VisualSettings.BackgroundKind) {
            if kind != .beams, haze != nil {
                haze = nil
                smoke.colorAttachments[0].texture = nil
            }
            if kind != .highway, street != nil {
                street = nil
                streetDrawn = nil
            }
            if kind != .chladni, sand != nil { sand = nil }
        }

        /// The sand for a drawable of this size. The grains outlive a resize; the picture of their light doesn't.
        func sand(width: Int, height: Int, physical: Bool = false) -> Sand? {
            let previous = (sand?.physical != nil) == physical ? sand : nil
            if let previous, previous.light.width == width, previous.light.height == height { return previous }
            sand = Sand(device: device, width: width, height: height, physical: physical, previous: previous)
            return sand
        }

        /// Reuse the soft street on the next 60 Hz frame, while the pane keeps
        /// moving. Still frames, rewinds and settings changes always draw afresh.
        func streetIsCurrent(for animator: BackgroundAnimator) -> Bool {
            guard let drawn = streetDrawn, drawn.configuration == animator.configuration else { return false }
            let later = animator.elapsed - drawn.elapsed
            return later > 0 && later < 0.025
        }

        func drewStreet(for animator: BackgroundAnimator) { streetDrawn = (animator.elapsed, animator.configuration) }

        /// Extra levels are filled by a blit after rendering the base level.
        private func texture(_ format: MTLPixelFormat, width: Int, height: Int, sizes: Int = 1) -> MTLTexture? {
            let descriptor = MTLTextureDescriptor.texture2DDescriptor(pixelFormat: format, width: width, height: height, mipmapped: sizes > 1)
            if sizes > 1 { descriptor.mipmapLevelCount = min(sizes, descriptor.mipmapLevelCount) }
            descriptor.usage = [.renderTarget, .shaderRead]
            descriptor.storageMode = .private
            return device.makeTexture(descriptor: descriptor)
        }
    }

    /// The pixels to draw for a view of `points` on a display of `scale`.
    nonisolated static func drawableSize(points: CGSize, scale: CGFloat, kind: VisualSettings.BackgroundKind = .beams) -> CGSize {
        let area = max(1, points.width * points.height)
        let s = min(max(scale, 1), max(0.5, (pixelBudget(kind) / area).squareRoot()))
        return CGSize(width: max(1, (points.width * s).rounded()), height: max(1, (points.height * s).rounded()))
    }

    /// Encodes one frame of the animator's current state into `pass`.
    /// `scale` is the drawable's pixels to a point, for what is sized in points (a grain of sand).
    @discardableResult
    nonisolated static func encode(_ command: MTLCommandBuffer, pass: MTLRenderPassDescriptor, pipelines: Pipelines, targets: Targets,
                                   animator: BackgroundAnimator, width: Float, height: Float, scale: Float = 1) -> Bool {
        targets.keep(only: animator.configuration.kind)
        switch animator.configuration.kind {
        case .fluid:
            var uniforms = animator.fluidUniforms(width: width, height: height)
            guard let encoder = command.makeRenderCommandEncoder(descriptor: pass) else { return false }
            encoder.setRenderPipelineState(pipelines.fluid)
            encoder.setFragmentBytes(&uniforms, length: MemoryLayout<FluidUniforms>.stride, index: 0)
            encoder.drawPrimitives(type: .triangle, vertexStart: 0, vertexCount: 3)
            encoder.endEncoding()
            return true
        case .beams:
            return encodeBeams(command, pass: pass, pipelines: pipelines, targets: targets, animator: animator, width: width, height: height)
        case .rain:
            var uniforms = animator.rainUniforms(width: width, height: height)
            guard let encoder = command.makeRenderCommandEncoder(descriptor: pass) else { return false }
            encoder.setRenderPipelineState(pipelines.rain)
            encoder.setFragmentBytes(&uniforms, length: MemoryLayout<RainUniforms>.stride, index: 0)
            encoder.drawPrimitives(type: .triangle, vertexStart: 0, vertexCount: 3)
            encoder.endEncoding()
            return true
        case .highway:
            return encodeHighway(command, pass: pass, pipelines: pipelines, targets: targets, animator: animator, width: width, height: height)
        case .chladni:
            return encodeSand(command, pass: pass, pipelines: pipelines, targets: targets, animator: animator,
                              width: width, height: height, scale: scale)
        }
    }

    /// How long a grain's light stays in the picture: a grain in flight draws a streak three frames long.
    private nonisolated static let sandTrail: Float = 0.047
    /// Steps the plate rings one steady figure for before a new window's first frame, so it opens on a figure and not on spilt
    /// sand: 2.5 seconds of it, in steps of a twentieth of a second (the longest a step may be). As 150 steps of a sixtieth
    /// the first frame took 30.5 ms of GPU at 1539×975 on an M3, two frames lost on choosing the kind; these take 12.6.
    private nonisolated static let sandSettling = 50

    /// Chladni moves its grains (when time has passed since it last did), adds
    /// their light to what is left of the last frames', and draws the plate
    /// under it. Paused, the grains lie where they are: the same frame again.
    private nonisolated static func encodeSand(_ command: MTLCommandBuffer, pass: MTLRenderPassDescriptor, pipelines: Pipelines,
                                               targets: Targets, animator: BackgroundAnimator, width: Float, height: Float, scale: Float) -> Bool {
        let physical = animator.configuration.chladniMode == .physical
        guard let sand = targets.sand(width: Int(width), height: Int(height), physical: physical) else { return false }
        let count = BackgroundAnimator.grains(width: width, height: height, scale: scale)
        let fresh = sand.moved == nil
        let passed = sand.moved.map { Float(min(0.1, max(0, animator.elapsed - $0))) } ?? 0
        func move<Uniforms>(_ uniforms: Uniforms, pipeline: MTLComputePipelineState, steps: Int) -> Bool {
            var uniforms = uniforms
            if let state = sand.physical {
                guard let clear = command.makeBlitCommandEncoder() else { return false }
                clear.fill(buffer: state.density, range: 0..<state.density.length, value: 0)
                clear.endEncoding()
            }
            guard let compute = command.makeComputeCommandEncoder() else { return false }
            compute.setBuffer(sand.grains, offset: 0, index: 0)
            withUnsafeBytes(of: &uniforms) { bytes in
                compute.setBytes(bytes.baseAddress!, length: bytes.count, index: 1)
            }
            if let state = sand.physical {
                compute.setComputePipelineState(pipelines.physicalDensity)
                compute.setBuffer(state.density, offset: 0, index: 3)
                compute.dispatchThreads(MTLSize(width: count, height: 1, depth: 1),
                                        threadsPerThreadgroup: MTLSize(width: pipelines.physicalDensity.threadExecutionWidth, height: 1, depth: 1))
                compute.setBuffer(state.flights, offset: 0, index: 2)
            }
            compute.setComputePipelineState(pipeline)
            let width = pipeline.threadExecutionWidth
            for _ in 0..<steps {
                compute.dispatchThreadgroups(MTLSize(width: (count + width - 1) / width, height: 1, depth: 1),
                                             threadsPerThreadgroup: MTLSize(width: width, height: 1, depth: 1))
            }
            compute.endEncoding()
            return true
        }
        if let state = sand.physical {
            if state.generation != animator.plateGeneration {
                state.initializedCount = 0
                state.generation = animator.plateGeneration
            }
            state.initializedCount = min(count, state.initializedCount)
            if passed > 0 && animator.momentum > 0 {
                let uniforms = animator.physicalUniforms(width: width, height: height, dt: passed, grains: count, continuing: state.initializedCount)
                guard move(uniforms, pipeline: pipelines.physicalStep, steps: 1) else { return false }
                state.initializedCount = count
            }
        } else if fresh {
            guard move(animator.sandUniforms(width: width, height: height, dt: 1 / 20, grains: count, settling: true),
                       pipeline: pipelines.sandStep, steps: sandSettling) else { return false }
        } else if passed > 0 {
            guard move(animator.sandUniforms(width: width, height: height, dt: passed, grains: count),
                       pipeline: pipelines.sandStep, steps: 1) else { return false }
        }
        // Still, with nothing changed: the picture of the light is as it should be.
        let redraw = fresh || passed > 0 || sand.drawn != animator.configuration
        if redraw {
            let running = passed > 0 && !fresh && sand.drawn != nil
            let kept = running ? expf(-passed / sandTrail) : 0
            sand.frames += 1
            var look = animator.sandLook(width: width, height: height, scale: scale, deposit: 1 - kept, frame: sand.frames)
            sand.draw.colorAttachments[0].loadAction = running ? .load : .clear
            guard let encoder = command.makeRenderCommandEncoder(descriptor: sand.draw) else { return false }
            if running {
                encoder.setRenderPipelineState(pipelines.sandFade)
                encoder.setBlendColor(red: kept, green: kept, blue: kept, alpha: kept)
                encoder.drawPrimitives(type: .triangle, vertexStart: 0, vertexCount: 3)
            }
            encoder.setRenderPipelineState(pipelines.sandGrains)
            encoder.setVertexBuffer(sand.grains, offset: 0, index: 0)
            encoder.setVertexBytes(&look, length: MemoryLayout<SandLook>.stride, index: 1)
            encoder.drawPrimitives(type: .point, vertexStart: 0, vertexCount: count)
            encoder.endEncoding()
            guard let smaller = command.makeBlitCommandEncoder() else { return false }
            smaller.generateMipmaps(for: sand.light)
            smaller.endEncoding()
        }
        var look = animator.sandLook(width: width, height: height, scale: scale, deposit: 1, frame: sand.frames)
        guard let encoder = command.makeRenderCommandEncoder(descriptor: pass) else { return false }
        encoder.setRenderPipelineState(pipelines.sandLight)
        encoder.setFragmentBytes(&look, length: MemoryLayout<SandLook>.stride, index: 0)
        encoder.setFragmentTexture(sand.light, index: 0)
        encoder.drawPrimitives(type: .triangle, vertexStart: 0, vertexCount: 3)
        encoder.endEncoding()
        sand.moved = animator.elapsed
        sand.drawn = animator.configuration
        return true
    }

    /// The street sharp, then out of focus twice. Each blur reads a smaller copy
    /// of its picture, made by a blit after the pass that drew it.
    private nonisolated static func encodeStreet(_ command: MTLCommandBuffer, street: Targets.Street, pipelines: Pipelines,
                                                 animator: BackgroundAnimator, aspect: Float) -> Bool {
        var scene = animator.highwayUniforms(width: Float(street.sharp.width), height: Float(street.sharp.height))
        guard let first = command.makeRenderCommandEncoder(descriptor: street.draw) else { return false }
        first.setRenderPipelineState(pipelines.street)
        first.setFragmentBytes(&scene, length: MemoryLayout<HighwayUniforms>.stride, index: 0)
        first.drawPrimitives(type: .triangle, vertexStart: 0, vertexCount: 3)
        first.endEncoding()
        guard let halve = command.makeBlitCommandEncoder() else { return false }
        halve.generateMipmaps(for: street.sharp)
        halve.endEncoding()
        func defocus(_ picture: MTLTexture, into pass: MTLRenderPassDescriptor, radius: Float, taps: Float, size: Float, fading: Bool) -> Bool {
            var uniforms = DefocusUniforms(spread: SIMD4(radius, aspect, taps, size), shape: SIMD4(fading ? 1 : 0, 0, 0, 0))
            guard let encoder = command.makeRenderCommandEncoder(descriptor: pass) else { return false }
            encoder.setRenderPipelineState(pipelines.defocus)
            encoder.setFragmentBytes(&uniforms, length: MemoryLayout<DefocusUniforms>.stride, index: 0)
            encoder.setFragmentTexture(picture, index: 0)
            encoder.drawPrimitives(type: .triangle, vertexStart: 0, vertexCount: 3)
            encoder.endEncoding()
            return true
        }
        // The near blur reads a smaller copy the more it spreads: its taps stand further apart then,
        // and must each take in the ground up to the next. With the pane clear they are close, and
        // a copy that small would only blunt the street.
        guard defocus(street.sharp, into: street.defocus, radius: animator.defocus, taps: 32,
                      size: min(1, 0.3 + 0.7 * animator.configuration.blur), fading: false),
              let quarter = command.makeBlitCommandEncoder() else { return false }
        quarter.generateMipmaps(for: street.soft)
        quarter.endEncoding()
        // The far one is a sixteenth of the pixels, so it can afford every tap. It reads the picture
        // at a quarter of its size: with the pane clear (Blur at 0) a lamp is still a point in the
        // soft picture, and read at full size the far one drew it 64 times over, a disc of dots.
        return defocus(street.soft, into: street.spread, radius: 0.085, taps: 64, size: 2, fading: true)
    }

    /// Highway draws its street sharp, puts it out of focus twice (a little, so
    /// a car is still a car; then far, for the glow wet glass spreads), and
    /// lays Rain's pane over the three. Half-resolution street passes at 30 Hz
    /// and fewer pane samples cut GPU time from 0.91 to 0.58 ms at 1088x689 on
    /// the M3 (offline, 2026-11-29); the pane still moves at 60 Hz.
    private nonisolated static func encodeHighway(_ command: MTLCommandBuffer, pass: MTLRenderPassDescriptor, pipelines: Pipelines,
                                                  targets: Targets, animator: BackgroundAnimator, width: Float, height: Float) -> Bool {
        guard let street = targets.street(width: Int(width), height: Int(height)) else { return false }
        let redrawStreet = !targets.streetIsCurrent(for: animator)
        if redrawStreet {
            guard encodeStreet(command, street: street, pipelines: pipelines, animator: animator, aspect: width / max(height, 1)) else { return false }
        }
        guard let encoder = command.makeRenderCommandEncoder(descriptor: pass) else { return false }
        var glass = animator.rainPaneUniforms(width: width, height: height)
        encoder.setRenderPipelineState(pipelines.pane)
        encoder.setFragmentBytes(&glass, length: MemoryLayout<RainPaneUniforms>.stride, index: 0)
        encoder.setFragmentTexture(street.sharp, index: 0)
        encoder.setFragmentTexture(street.soft, index: 1)
        encoder.setFragmentTexture(street.bloom, index: 2)
        encoder.drawPrimitives(type: .triangle, vertexStart: 0, vertexCount: 3)
        encoder.endEncoding()
        // Only cache a complete submission: a failed encoder discards the command.
        if redrawStreet { targets.drewStreet(for: animator) }
        return true
    }

    /// Beams draws its smoke small first, then the light over it.
    private nonisolated static func encodeBeams(_ command: MTLCommandBuffer, pass: MTLRenderPassDescriptor, pipelines: Pipelines,
                                                targets: Targets, animator: BackgroundAnimator, width: Float, height: Float) -> Bool {
        var uniforms = animator.beamUniforms(width: width, height: height)
        guard let (haze, smoke) = targets.haze(width: Int(width), height: Int(height)),
              let first = command.makeRenderCommandEncoder(descriptor: smoke) else { return false }
        first.setRenderPipelineState(pipelines.haze)
        first.setFragmentBytes(&uniforms, length: MemoryLayout<BeamUniforms>.stride, index: 0)
        first.drawPrimitives(type: .triangle, vertexStart: 0, vertexCount: 3)
        first.endEncoding()
        guard let encoder = command.makeRenderCommandEncoder(descriptor: pass) else { return false }
        encoder.setRenderPipelineState(pipelines.beams)
        encoder.setFragmentBytes(&uniforms, length: MemoryLayout<BeamUniforms>.stride, index: 0)
        encoder.setFragmentTexture(haze, index: 0)
        encoder.drawPrimitives(type: .triangle, vertexStart: 0, vertexCount: 3)
        encoder.endEncoding()
        return true
    }

    /// `coasts` says what a stop looks like: true, and a background that was
    /// running takes `BackgroundAnimator.windDown` seconds to come to rest before
    /// its clock stops; false (nobody is looking, or Reduce Motion), and it stops
    /// where it is, as every pause once did.
    func update(running: Bool, coasts: Bool = false, configuration: BackgroundConfiguration) {
        if let request, request.running == running, request.coasts == coasts, request.configuration == configuration { return }
        let changed = request?.configuration != configuration
        let wasRunning = request?.running == true
        request = (running, coasts, configuration)
        // The rain kinds draw an opaque picture; the others let a little of the cover backdrop through.
        // Opaque, the compositor has one layer fewer to blend at every frame it is shown.
        if changed { view?.metalLayer.isOpaque = configuration.kind != .fluid && configuration.kind != .beams }
        // A running palette change crossfades; paused (and Reduce Motion) ones apply at once.
        if changed { loop.perform { $0.configure(configuration, animated: running) } }
        guard running else {
            guard coasts, clock != nil, wasRunning || isCoasting else { return rest(changed: changed) }
            if !isCoasting { beginCoast() }
            return
        }
        // Playing again during a wind-down starts on a new clock, as every play
        // does: the old one may have stopped firing while nobody was looking.
        if isCoasting {
            endCoast()
            stopClock()
        }
        if clock == nil {
            startClock()
        } else if rate != Self.frameRate(configuration.kind) {
            stopClock()
            startClock()
        }
    }

    /// Beams' punches and wobbles need every refresh up to 60 Hz; Fluid only
    /// drifts and swells, so half that looks the same at half the cost. A drop
    /// running down Rain's pane covers a cell (0.45 of the height) in as little
    /// as half a second: 28 points a frame at 30 Hz in a 950-point window.
    private static func frameRate(_ kind: VisualSettings.BackgroundKind) -> Float { kind == .fluid ? 30 : 60 }

    /// Frames come from the display's own clock, so each is shown for the same
    /// number of refreshes and motion doesn't judder against an unrelated timer.
    /// The link is made here, where the view may be asked for it, and then
    /// runs on the render thread. A view that isn't on screen yet gets a plain
    /// timer there instead.
    private func startClock() {
        guard let configuration = request?.configuration else { return }
        let rate = Self.frameRate(configuration.kind)
        self.rate = rate
        attemptsSeen = drawAttempts
        let pulse = Timer(timeInterval: Self.heartbeat, repeats: true) { [weak self] _ in
            MainActor.assumeIsolated { self?.checkClock() }
        }
        // One comparison every two seconds, and only while the clock runs.
        pulse.tolerance = 0.5
        RunLoop.main.add(pulse, forMode: .common)
        self.pulse = pulse
        if let view, view.window?.isVisible == true {
            let link = view.displayLink(target: loop, selector: #selector(RenderLoop.tick(_:)))
            link.preferredFrameRateRange = CAFrameRateRange(minimum: 30, maximum: rate, preferred: rate)
            clock = .link
            // Handed over whole: nothing here touches the link again.
            nonisolated(unsafe) let handed = link
            loop.perform { $0.run(on: handed) }
        } else {
            clock = .timer
            loop.perform { $0.run(every: 1 / Double(rate)) }
            let watch = Timer(timeInterval: 0.25, repeats: true) { [weak self] timer in
                let alive = MainActor.assumeIsolated {
                    guard let self else { return false }
                    // The window came on screen: move over to its display's clock.
                    if self.view?.window?.isVisible == true { self.windowChanged() }
                    return true
                }
                if !alive { timer.invalidate() }
            }
            RunLoop.main.add(watch, forMode: .common)
            self.watch = watch
        }
    }

    /// Stops the clock at once and leaves one still frame.
    private func rest(changed: Bool) {
        endCoast()
        stopClock()
        loop.perform { $0.rest(changed: changed) }
    }

    /// The clock goes on while the motion comes to rest, for a little longer
    /// than that takes; then it is stopped from here whatever became of it.
    private func beginCoast() {
        isCoasting = true
        loop.perform { $0.coast() }
        let end = Timer(timeInterval: TimeInterval(BackgroundAnimator.windDown) + 0.2, repeats: false) { [weak self] _ in
            MainActor.assumeIsolated {
                guard let self, self.isCoasting else { return }
                self.rest(changed: false)
            }
        }
        RunLoop.main.add(end, forMode: .common)
        coastEnd = end
    }

    private func endCoast() {
        isCoasting = false
        coastEnd?.invalidate()
        coastEnd = nil
    }

    /// A running clock that hasn't tried a frame since the last look has stopped
    /// firing, and is started again. Nothing else would: the next pause used to
    /// stop it, and the play after that to start a new one, which is why a
    /// background that froze came back on its own until pauses wound down.
    /// The render thread counts an attempt on every tick, drawable or none, so
    /// a slow frame is never taken for a dead clock.
    private func checkClock() {
        let attempts = drawAttempts
        defer { attemptsSeen = attempts }
        // At the end of a wind-down nothing is drawn on purpose, and its timer ends it.
        guard clock != nil, !isCoasting, attempts == attemptsSeen else { return }
        log.notice("The live background's clock stopped firing; starting it again")
        stopClock()
        startClock()
    }

    private func stopClock() {
        pulse?.invalidate()
        pulse = nil
        watch?.invalidate()
        watch = nil
        guard clock != nil else { return }
        clock = nil
        loop.perform { $0.halt() }
    }

    /// The view moved to another window (or into its first), or its window came
    /// on screen: a running clock restarts on the right source.
    func windowChanged() {
        layoutChanged()
        guard clock != nil else { return }
        stopClock()
        startClock()
        // The new clock goes on with the wind-down the old one was in.
        if isCoasting { loop.perform { $0.coast() } }
    }

    /// The render thread can't ask the view for its size, so it is told. A
    /// paused background draws one fresh frame at the new size.
    private func layoutChanged() {
        guard let view else { return }
        let points = view.bounds.size, scale = view.window?.backingScaleFactor ?? 2
        loop.perform { $0.resize(points: points, scale: scale) }
    }

    /// Stops drawing. The next `update` starts from nothing, as the first did.
    func stop() {
        endCoast()
        stopClock()
        request = nil
    }

    private func failed() {
        status?.backgroundFailure = L10n.string("Live background stopped unexpectedly.")
        stop()
    }

    /// For the tests: the clock stops firing and nobody is told, which is what a
    /// display link does when its display sleeps or goes away.
    func stallClock() { loop.perform { $0.stall() } }

    /// Frames the render thread tried to draw, and the last texture it presented
    /// (kept only when the layer's textures can be read back). For the tests.
    var drawAttempts: Int { loop.attempts.load(ordering: .relaxed) }
    var lastTexture: MTLTexture? { loop.lastPresented }
}

/// The live background's own thread: its display link, the motion and every
/// draw. Unchecked because everything mutable here is touched only on that
/// thread, which is what `perform` and the link's callback run on. The
/// exceptions are the atomics, which a finished frame updates from Metal's
/// thread, and `presented`, which has a lock.
final class RenderLoop: NSObject, @unchecked Sendable {
    /// Frames allowed on the GPU at once while running; paused draws wait for none.
    private static let maximumInFlight = 2
    private let layer: CAMetalLayer
    private let commandQueue: MTLCommandQueue
    private let pipelines: BackgroundRenderer.Pipelines
    private let targets: BackgroundRenderer.Targets
    private let feed: BackgroundFeed
    private let runLoop: CFRunLoop
    private let pass = MTLRenderPassDescriptor()
    /// Set once, before the first frame.
    fileprivate var onFailure: (@Sendable () -> Void)?

    private var animator = BackgroundAnimator()
    private var configured = false
    private var link: CADisplayLink?
    private var timer: Timer?
    private var previous: CFTimeInterval?
    private var points = CGSize.zero
    private var scale: CGFloat = 2
    private var lastDrawableSize = CGSize.zero
    private var needsStaticDraw = true
    /// Paused and coming to rest: the clock still ticks, and no analysis is read.
    private var coasting = false

    private let inFlight = Atomic<Int>(0)
    /// A still frame was asked for while another was on the GPU: draw it when that one is done.
    private let stillPending = Atomic<Bool>(false)
    fileprivate let attempts = Atomic<Int>(0)
    private let presentedLock = NSLock()
    private var presented: MTLTexture?
    fileprivate var lastPresented: MTLTexture? { presentedLock.withLock { presented } }

    fileprivate init(layer: CAMetalLayer, commandQueue: MTLCommandQueue, pipelines: BackgroundRenderer.Pipelines,
                     targets: BackgroundRenderer.Targets, feed: BackgroundFeed) {
        self.layer = layer
        self.commandQueue = commandQueue
        self.pipelines = pipelines
        self.targets = targets
        self.feed = feed
        // Every shader draws a full-screen triangle that overwrites every pixel.
        pass.colorAttachments[0].loadAction = .dontCare
        pass.colorAttachments[0].storeAction = .store
        runLoop = Self.startThread()
        super.init()
    }

    /// A thread that sleeps in its run loop until a link, a timer or `perform`
    /// has work for it. It costs nothing while the background is paused.
    private static func startThread() -> CFRunLoop {
        final class Started: @unchecked Sendable { var runLoop: CFRunLoop? }
        let started = Started(), ready = DispatchSemaphore(value: 0)
        let thread = Thread {
            started.runLoop = CFRunLoopGetCurrent()
            // A run loop with nothing in it returns at once; this never fires.
            RunLoop.current.add(Timer(fire: .distantFuture, interval: 0, repeats: false) { _ in }, forMode: .common)
            ready.signal()
            CFRunLoopRun()
        }
        thread.name = "com.antonchurchyn.floe.background"
        thread.qualityOfService = .userInteractive
        thread.start()
        ready.wait()
        return started.runLoop!
    }

    /// Runs `work` on the render thread, after everything asked before it.
    fileprivate func perform(_ work: @escaping @Sendable (RenderLoop) -> Void) {
        CFRunLoopPerformBlock(runLoop, CFRunLoopMode.commonModes.rawValue) { [self] in work(self) }
        CFRunLoopWakeUp(runLoop)
    }

    /// Ends the thread. The link holds this object until it is invalidated there.
    fileprivate func shutDown() {
        perform {
            $0.halt()
            CFRunLoopStop(CFRunLoopGetCurrent())
        }
    }

    // MARK: On the render thread

    fileprivate func configure(_ configuration: BackgroundConfiguration, animated: Bool) {
        animator.configure(configuration, animated: animated && configured)
        configured = true
        // A change that arrives as a wind-down ends, after its last frame, is drawn by `rest`.
        if coasting { needsStaticDraw = true }
    }

    fileprivate func resize(points: CGSize, scale: CGFloat) {
        guard points != self.points || scale != self.scale else { return }
        self.points = points
        self.scale = scale
        redrawIfPaused()
    }

    fileprivate func run(on link: CADisplayLink) {
        halt()
        link.add(to: .current, forMode: .common)
        self.link = link
    }

    fileprivate func run(every interval: TimeInterval) {
        halt()
        let timer = Timer(timeInterval: interval, repeats: true) { [weak self] _ in self?.advance(to: CACurrentMediaTime()) }
        timer.tolerance = 0.002
        RunLoop.current.add(timer, forMode: .common)
        self.timer = timer
    }

    fileprivate func halt() {
        link?.invalidate()
        link = nil
        timer?.invalidate()
        timer = nil
        previous = nil
        coasting = false
    }

    /// The clock as a display that went to sleep leaves it: still there, never firing.
    fileprivate func stall() {
        link?.isPaused = true
        timer?.invalidate()
    }

    /// Playback paused with the window in view: the clock goes on while the
    /// motion comes to rest, and the main thread stops it when the time is up.
    fileprivate func coast() {
        guard isTicking else { return }
        coasting = true
    }

    /// Paused: the motion comes to rest and one still frame shows it.
    fileprivate func rest(changed: Bool) {
        halt()
        if animator.settle() || changed || needsStaticDraw { redrawIfPaused() }
    }

    private var isTicking: Bool { link != nil || timer != nil }

    @objc fileprivate func tick(_ link: CADisplayLink) { advance(to: link.targetTimestamp) }

    /// New analysis is taken once per frame that arrived; the motion moves on by
    /// the display's own time step, so it's smooth between analysis frames.
    private func advance(to time: CFTimeInterval) {
        let dt = previous.map { Float(time - $0) } ?? 1 / 60
        previous = time
        if coasting {
            // At rest the clock is about to be stopped from the main thread; nothing more is drawn.
            guard !animator.isAtRest else { return }
            animator.coast(by: dt)
            draw()
            return
        }
        feed.deliver(to: &animator)
        animator.step(by: dt)
        draw()
    }

    private func redrawIfPaused() {
        // The size arrives before the first colours do; there's nothing to show until both have.
        guard configured, !isTicking else { return }
        needsStaticDraw = true
        // Before looking at the GPU, so the frame that is on it can't finish unseen in between.
        stillPending.store(true, ordering: .sequentiallyConsistent)
        if inFlight.load(ordering: .sequentiallyConsistent) == 0 { draw() }
    }

    private func draw() {
        attempts.add(1, ordering: .relaxed)
        let limit = isTicking ? Self.maximumInFlight : 1
        guard inFlight.load(ordering: .sequentiallyConsistent) < limit, points.width > 0, points.height > 0 else { return }
        autoreleasepool {
            let size = BackgroundRenderer.drawableSize(points: points, scale: scale, kind: animator.configuration.kind)
            if lastDrawableSize != size {
                layer.drawableSize = size
                lastDrawableSize = size
            }
            guard let drawable = layer.nextDrawable(), let command = commandQueue.makeCommandBuffer() else { return }
            pass.colorAttachments[0].texture = drawable.texture
            defer { pass.colorAttachments[0].texture = nil }
            guard BackgroundRenderer.encode(command, pass: pass, pipelines: pipelines, targets: targets, animator: animator,
                                            width: Float(size.width), height: Float(size.height),
                                            scale: Float(size.width / max(points.width, 1)))
            else { return }
            inFlight.add(1, ordering: .sequentiallyConsistent)
            needsStaticDraw = false
            stillPending.store(false, ordering: .sequentiallyConsistent)
            if !layer.framebufferOnly { presentedLock.withLock { presented = drawable.texture } }
            command.present(drawable)
            command.addCompletedHandler { [weak self] command in self?.finished(command.status == .completed) }
            command.commit()
        }
    }

    /// On Metal's thread, when a frame has left the GPU.
    private func finished(_ succeeded: Bool) {
        inFlight.subtract(1, ordering: .sequentiallyConsistent)
        guard succeeded else {
            perform { $0.halt() }
            onFailure?()
            return
        }
        feed.countFrame()
        // A colour or size change can arrive while the last frame is on the GPU.
        // Its replacement is drawn once, without a clock.
        if stillPending.load(ordering: .sequentiallyConsistent) {
            perform { if $0.needsStaticDraw { $0.redrawIfPaused() } }
        }
    }
}
