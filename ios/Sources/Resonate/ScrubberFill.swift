import Observation
import QuartzCore
import ResonateLogic
import ResonateNative
import SwiftUI
import UIKit

enum ScrubberPace: Equatable {
    case snap
    case flow(over: Double)
    case settle(over: Double)
}

struct ScrubberCourse: Equatable {
    let to: Double
    let pace: ScrubberPace
}

struct ScrubberSetting {
    let clock: PlayClock
    let durationMs: UInt64
    let song: String?
    let transport: Transport
    let dragging: Double?
    let held: Double?
    let committed: Int
    let reduceMotion: Bool
    let sceneActive: Bool
}

struct ScrubberFill: UIViewRepresentable {
    let setting: ScrubberSetting
    let ink: Double
    let dark: Bool
    let turnsInk: Bool
    let reachedHeld: () -> Void

    func makeUIView(context: Context) -> ScrubberFillView {
        ScrubberFillView(frame: .zero)
    }

    func updateUIView(_ view: ScrubberFillView, context: Context) {
        let traits = UITraitCollection(userInterfaceStyle: dark ? .dark : .light)
        view.reachedHeld = reachedHeld
        view.ink(UIColor.label.withAlphaComponent(ink).resolvedColor(with: traits).cgColor, turning: turnsInk)
        view.take(setting)
    }

    static func dismantleUIView(_ view: ScrubberFillView, coordinator: ()) {
        view.stop()
    }
}

final class ScrubberFillView: UIView {
    var reachedHeld: () -> Void = {}

    private static let nearEnoughMs: Double = 1500
    private static let flowKey = "flow"
    private static let inkKey = "ink"
    private static let inkTurnsOver: CFTimeInterval = 0.3
    private static let narrowest: CGFloat = 0.0001
    private static let unmoved: CGFloat = 0.00001
    private static let unanimated: [String: any CAAction] = [
        "bounds": NSNull(),
        "position": NSNull(),
        "transform": NSNull(),
        "backgroundColor": NSNull(),
    ]
    private static let linear = CAMediaTimingFunction(name: .linear)
    private static let settling = CAMediaTimingFunction(
        controlPoints: Float(MotionCurve.settling.x1),
        Float(MotionCurve.settling.y1),
        Float(MotionCurve.settling.x2),
        Float(MotionCurve.settling.y2)
    )

    private let fill = CALayer()
    private var setting: ScrubberSetting?
    private var watching = false
    private var watchSerial = 0
    private var lastPosition: Double?
    private var lastReadingAt: CFTimeInterval = 0
    private var lastSong: String?
    private var clearedHeld: Double?
    private var followed: ScrubberCourse?
    private var shown: CGFloat?
    private var inked: CGColor?

    override init(frame: CGRect) {
        super.init(frame: frame)
        isUserInteractionEnabled = false
        isOpaque = false
        backgroundColor = .clear
        isAccessibilityElement = false
        layer.masksToBounds = true
        layer.cornerCurve = .circular
        fill.anchorPoint = CGPoint(x: 0, y: 0.5)
        fill.allowsEdgeAntialiasing = true
        fill.actions = Self.unanimated
        fill.transform = CATransform3DMakeScale(Self.narrowest, 1, 1)
        layer.addSublayer(fill)
    }

    required init?(coder: NSCoder) {
        return nil
    }

    override func didMoveToWindow() {
        super.didMoveToWindow()
        if window == nil {
            stop()
        } else if let setting {
            lastReadingAt = 0
            let target = setting.dragging ?? setting.held ?? Double(setting.clock.positionMs)
            lastPosition = Double(setting.clock.positionMs)
            apply(course: ScrubberCourse(to: target, pace: .snap), of: setting)
            watchClock()
        }
    }

    override func layoutSubviews() {
        super.layoutSubviews()
        layer.cornerRadius = bounds.height / 2
        fill.bounds = CGRect(origin: .zero, size: bounds.size)
        fill.position = CGPoint(x: 0, y: bounds.midY)
    }

    func stop() {
        watchSerial &+= 1
        watching = false
    }

    func take(_ next: ScrubberSetting) {
        let previous = setting
        setting = next

        guard let previous else {
            let live = Double(next.clock.positionMs)
            lastPosition = live
            lastSong = next.song
            lastReadingAt = 0
            apply(course: ScrubberCourse(to: next.dragging ?? next.held ?? live, pace: .snap), of: next)
            watchClock()
            return
        }

        if next.song != previous.song {
            let live = Double(next.clock.positionMs)
            lastPosition = live
            lastSong = next.song
            clearedHeld = nil
            apply(course: ScrubberCourse(to: next.dragging ?? next.held ?? live, pace: .snap), of: next)
        } else if next.dragging != previous.dragging || next.committed != previous.committed {
            clearedHeld = nil
            let target = next.dragging ?? next.held ?? Double(next.clock.positionMs)
            apply(course: ScrubberCourse(to: target, pace: .snap), of: next)
        } else if next.held != previous.held {
            if next.held == nil, clearedHeld == previous.held {
                clearedHeld = nil
            } else {
                clearedHeld = nil
                let target = next.held ?? Double(next.clock.positionMs)
                apply(course: ScrubberCourse(to: target, pace: .snap), of: next)
            }
        } else if next.transport != previous.transport {
            let settles = MotionRendering.of(.flip, reduceMotion: next.reduceMotion, sceneActive: next.sceneActive) == .animated
            let target = next.held ?? Double(next.clock.positionMs)
            apply(course: ScrubberCourse(to: target, pace: settles ? .settle(over: MotionSpan.flipsOver) : .snap), of: next)
        } else if next.sceneActive != previous.sceneActive {
            lastReadingAt = 0
            let target = next.held ?? Double(next.clock.positionMs)
            apply(course: ScrubberCourse(to: target, pace: .snap), of: next)
        } else if next.durationMs != previous.durationMs {
            let target = next.dragging ?? next.held ?? followed?.to ?? Double(next.clock.positionMs)
            apply(course: ScrubberCourse(to: target, pace: .snap), of: next)
        }
        watchClock()
    }

    private func watchClock() {
        guard !watching, window != nil, let clock = setting?.clock else { return }
        watching = true
        watchSerial &+= 1
        let expected = watchSerial
        withObservationTracking {
            _ = clock.positionMs
        } onChange: { [weak self] in
            let view = self
            Task { @MainActor in view?.clockMoved(expected) }
        }
    }

    private func clockMoved(_ serial: Int) {
        guard serial == watchSerial else { return }
        watching = false
        guard window != nil, let setting else { return }
        watchClock()
        let now = Double(setting.clock.positionMs)
        let old = lastPosition ?? now
        lastPosition = now

        var held = setting.held
        if let target = held, abs(now - target) < Self.nearEnoughMs {
            held = nil
            clearedHeld = target
            reachedHeld()
        }
        guard setting.dragging == nil else { return }

        let at = CACurrentMediaTime()
        let reading = ProgressFlow.Reading(old: old, now: now, sinceLast: lastReadingAt == 0 ? nil : at - lastReadingAt)
        let conditions = ProgressFlow.Conditions(
            playing: setting.transport == .playing,
            touched: false,
            held: held,
            reduceMotion: setting.reduceMotion,
            songChanged: SongChange(from: lastSong, to: setting.song).handsOver,
            sceneActive: setting.sceneActive
        )
        lastReadingAt = at
        lastSong = setting.song
        let course: ScrubberCourse = switch ProgressFlow.step(reading, conditions) {
        case .snap(let target): ScrubberCourse(to: target, pace: .snap)
        case .flow(let target, let over): ScrubberCourse(to: target, pace: .flow(over: over))
        }
        apply(course: course, of: setting)
    }

    private func apply(course: ScrubberCourse, of setting: ScrubberSetting) {
        let duration = Double(max(setting.durationMs, 1))
        let drawn = min(max(course.to, 0), duration)
        move(to: drawn / duration, along: course)
    }

    func move(to fraction: Double, along course: ScrubberCourse) {
        let target = min(max(CGFloat(fraction), Self.narrowest), 1)
        let newCourse = course != followed
        followed = course
        guard target != shown || newCourse else { return }

        let from = fill.presentation()?.transform.m11 ?? fill.transform.m11
        let moving = shown != nil && newCourse ? course.pace : .snap
        shown = target
        fill.removeAnimation(forKey: Self.flowKey)
        fill.transform = CATransform3DMakeScale(target, 1, 1)
        guard abs(from - target) > Self.unmoved, let flow = Self.timed(moving) else { return }

        flow.fromValue = from
        flow.toValue = target
        fill.add(flow, forKey: Self.flowKey)
    }

    func ink(_ colour: CGColor, turning: Bool) {
        guard inked.map({ $0 != colour }) ?? true else { return }
        let before: CGColor? = inked == nil ? nil : fill.presentation()?.backgroundColor ?? fill.backgroundColor
        inked = colour
        fill.removeAnimation(forKey: Self.inkKey)
        fill.backgroundColor = colour
        guard turning, let before else { return }

        let turn = CABasicAnimation(keyPath: "backgroundColor")
        turn.fromValue = before
        turn.toValue = colour
        turn.duration = Self.inkTurnsOver
        turn.timingFunction = Self.settling
        fill.add(turn, forKey: Self.inkKey)
    }

    private static func timed(_ pace: ScrubberPace) -> CABasicAnimation? {
        switch pace {
        case .snap:
            return nil
        case .flow(let seconds):
            let animation = CABasicAnimation(keyPath: "transform.scale.x")
            animation.duration = seconds
            animation.timingFunction = linear
            return animation
        case .settle(let seconds):
            let animation = CABasicAnimation(keyPath: "transform.scale.x")
            animation.duration = seconds
            animation.timingFunction = settling
            return animation
        }
    }
}
