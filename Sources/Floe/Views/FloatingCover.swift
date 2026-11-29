import AppKit
import SwiftUI

/// The cover as a card standing in perspective over its own reflection, swaying
/// slowly while the song plays. Core Animation turns it: driving continuous
/// motion from SwiftUI re-rendered the whole window on every frame (~10% CPU
/// for the cover that used to crawl here). So playback costs no per-frame work,
/// and SwiftUI updates only when the image, size or running state changes.
struct FloatingCover: NSViewRepresentable {
    /// The reflection's room under the card, as a share of the cover's width:
    /// the view is that much taller than it is wide.
    nonisolated static let foot: CGFloat = 0.16
    /// The card's side as a share of the width. The rest is room for the near
    /// edge, which perspective draws about 6% taller than the card.
    nonisolated static let inset: CGFloat = 0.9

    let image: CGImage
    let running: Bool
    let sways: Bool
    let fade: Bool

    func makeNSView(context: Context) -> FloatingCoverView { FloatingCoverView() }

    func updateNSView(_ view: FloatingCoverView, context: Context) {
        view.update(image: image, running: running, sways: sways, fade: fade)
    }
}

final class FloatingCoverView: NSView {
    /// The card turns this far to each side, in radians (about 19°).
    static let swing = 0.34
    /// Where the card stands when it doesn't sway, and where a sway starts (12°).
    static let rest = -0.21
    /// One sway there and back.
    private static let period: CFTimeInterval = 11.4

    /// Carries the clock: pausing it freezes the sway and the crossfade.
    private let content = CALayer()
    /// Gives its sublayers perspective, from the middle of the card.
    private let stage = CALayer()
    private let card = CALayer()
    /// The light on the card's glossy film: a soft diagonal wash that crosses the card as it turns.
    private let glare = CAGradientLayer()
    /// Turns with the card, about the same axis; its image hangs upside down.
    private let mirror = CALayer()
    private let mirrorImage = CALayer()
    private let mirrorFade = CAGradientLayer()
    private var image: CGImage?
    private var running = false
    private var sways = false

    override init(frame: NSRect) {
        super.init(frame: frame)
        wantsLayer = true
        layer?.addSublayer(content)
        content.addSublayer(stage)
        stage.addSublayer(mirror)
        stage.addSublayer(card)
        card.addSublayer(glare)
        mirror.addSublayer(mirrorImage)
        mirror.mask = mirrorFade
        mirrorImage.transform = CATransform3DMakeScale(1, -1, 1)
        for layer in [card, mirrorImage] {
            layer.contentsGravity = .resizeAspectFill
            layer.masksToBounds = true
            layer.cornerCurve = .continuous
        }
        // A turned layer's edges are jagged without this.
        for layer in [card, mirror, mirrorImage] { layer.allowsEdgeAntialiasing = true }
        card.borderWidth = 1
        card.borderColor = NSColor.white.withAlphaComponent(0.28).cgColor
        // Across the wash: a bell from 20% white in the middle to nothing at the
        // sides. Any line or hard edge in it read as a stripe painted on the cover.
        let rings: [Double] = [1, 0.8, 0.6, 0.45, 0.3, 0.15, 0]
        let half = rings.map { (at: $0, light: $0 == 1 ? 0 : 0.2 * exp(-pow($0 / 0.45, 2))) }
        let across = half.map { (at: 0.5 - $0.at / 2, light: $0.light) } + half.reversed().dropFirst().map { (at: 0.5 + $0.at / 2, light: $0.light) }
        glare.colors = across.map { NSColor.white.withAlphaComponent($0.light).cgColor }
        glare.locations = across.map { NSNumber(value: $0.at) }
        // The reflection is a third as bright where it meets the card and gone at the view's foot.
        mirrorFade.colors = [NSColor.black.withAlphaComponent(0.32).cgColor, NSColor.black.withAlphaComponent(0).cgColor]
        mirrorFade.startPoint = CGPoint(x: 0.5, y: 0)
        // Start frozen; `update` sets the clock running.
        content.speed = 0
        stand()
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { fatalError("init(coder:) is not used") }

    /// Top-down, like the layout below; AppKit carries this to the layers.
    override var isFlipped: Bool { true }

    override func hitTest(_ point: NSPoint) -> NSView? { nil }

    /// The card's on-screen turn, for the motion checks.
    var tilt: Double {
        (card.presentation()?.value(forKeyPath: "transform.rotation.y") as? Double) ?? Self.rest
    }

    func update(image: CGImage, running: Bool, sways: Bool, fade: Bool) {
        // Implicit animations would freeze halfway while the clock is paused, so
        // every change lands immediately; only a playing cover gets the crossfade.
        CATransaction.begin()
        CATransaction.setDisableActions(true)
        if image !== self.image {
            if fade && running && self.image != nil {
                for layer in [card, mirrorImage] {
                    let transition = CATransition()
                    transition.type = .fade
                    transition.duration = 0.35
                    layer.add(transition, forKey: "contents")
                }
            }
            card.contents = image
            mirrorImage.contents = image
            self.image = image
        }
        if sways != self.sways {
            self.sways = sways
            sways ? sway() : stand()
        }
        CATransaction.commit()
        if running != self.running {
            self.running = running
            running ? content.resumeClock() : content.pauseClock()
        }
    }

    override func layout() {
        super.layout()
        CATransaction.begin()
        CATransaction.setDisableActions(true)
        // The card sits in the square at the top; the reflection takes what is below it.
        let width = bounds.width, side = width * FloatingCover.inset
        content.frame = bounds
        stage.frame = CGRect(x: 0, y: 0, width: width, height: width)
        var perspective = CATransform3DIdentity
        // The eye is 2.8 card widths away: near enough to read as depth, too far to distort the artwork.
        perspective.m34 = side > 0 ? -1 / (2.8 * side) : 0
        stage.sublayerTransform = perspective
        let square = CGRect(x: 0, y: 0, width: side, height: side)
        // Bounds and position, not frames: a frame is undefined on a turned layer.
        card.bounds = square
        card.position = CGPoint(x: width / 2, y: width / 2)
        mirror.bounds = square
        mirror.position = CGPoint(x: width / 2, y: width / 2 + side + 1)
        mirrorImage.bounds = square
        mirrorImage.position = CGPoint(x: side / 2, y: side / 2)
        glare.frame = square
        mirrorFade.frame = square
        for layer in [card, mirrorImage] { layer.cornerRadius = side * 0.085 }
        // The hero flight starts from a square with no room below; the reflection grows in with it.
        let room = bounds.height - (width / 2 + side / 2 + 1)
        mirror.isHidden = room <= 1 || side <= 0
        if !mirror.isHidden { mirrorFade.endPoint = CGPoint(x: 0.5, y: min(1, room / side)) }
        CATransaction.commit()
    }

    override func viewDidChangeBackingProperties() {
        super.viewDidChangeBackingProperties()
        let scale = window?.backingScaleFactor ?? 2
        for layer in [content, stage, card, glare, mirror, mirrorImage, mirrorFade] { layer.contentsScale = scale }
    }

    /// Holds the card at one turn: its resting turn, unless a check asks for another.
    func stand(at turn: Double = FloatingCoverView.rest) {
        // An implicit animation started under a stopped clock never arrives.
        CATransaction.begin()
        CATransaction.setDisableActions(true)
        for layer in [card, mirror] {
            layer.removeAnimation(forKey: "sway")
            layer.setValue(turn, forKeyPath: "transform.rotation.y")
        }
        glare.removeAnimation(forKey: "sway")
        let ends = Self.glareEnds(turn: turn)
        glare.startPoint = ends.start
        glare.endPoint = ends.end
        CATransaction.commit()
    }

    /// Where the middle of the wash crosses the card's middle row at a turn, as
    /// a share of the card's width from its left edge. The lamp hangs to the
    /// upper left, so a card facing the viewer has the wash left of the middle.
    /// A mirror throws a reflection toward whichever edge it turns nearer, so
    /// the wash runs off the left at one end of the swing and reaches the right
    /// edge at the other.
    static func glareCentre(turn: Double) -> Double { 0.3 - 0.6 * turn / swing }

    /// The wash's gradient axis at a turn, in the card's unit square, so one
    /// sway fits every size of card. The wash leans 20° from upright and is
    /// 1.2 cards wide along a row.
    static func glareEnds(turn: Double) -> (start: CGPoint, end: CGPoint) {
        let centre = glareCentre(turn: turn), lean = 20 * Double.pi / 180, width = 1.2 * cos(lean)
        let x = width / 2 * cos(lean), y = width / 2 * sin(lean)
        return (CGPoint(x: centre - x, y: 0.5 - y), CGPoint(x: centre + x, y: 0.5 + y))
    }

    /// One sway as turns a 48th of the period apart: a sine that starts from
    /// the resting turn, so switching it on or showing a paused card never jumps.
    static var swayTurns: [Double] {
        let steps = 48, phase = asin(rest / swing)
        return (0...steps).map { swing * sin(2 * .pi * Double($0) / Double(steps) + phase) }
    }

    private func sway() {
        let turns = Self.swayTurns
        // A beginTime of exactly 0 means "now" to Core Animation; never hand it a 0.
        let start = max(content.convertTime(CACurrentMediaTime(), from: nil), 1e-6)
        for layer in [card, mirror] {
            let sway = CAKeyframeAnimation(keyPath: "transform.rotation.y")
            sway.values = turns
            sway.duration = Self.period
            sway.repeatCount = .infinity
            sway.beginTime = start
            layer.add(sway, forKey: "sway")
        }
        // The light follows the same samples on the same clock, so it never
        // parts from the turn it belongs to.
        let ends = turns.map(Self.glareEnds)
        let slide = CAAnimationGroup()
        slide.animations = [("startPoint", ends.map(\.start)), ("endPoint", ends.map(\.end))].map { path, points in
            let move = CAKeyframeAnimation(keyPath: path)
            move.values = points.map { NSValue(point: $0) }
            move.duration = Self.period
            return move
        }
        slide.duration = Self.period
        slide.repeatCount = .infinity
        slide.beginTime = start
        glare.add(slide, forKey: "sway")
    }
}
