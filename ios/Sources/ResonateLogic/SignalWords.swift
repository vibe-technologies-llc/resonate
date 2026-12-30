import Foundation
import ResonateNative

public enum SignalWords {
    static let separator = " · "

    public static func mode(_ mode: SignalMode) -> String {
        switch mode {
        case .bitPerfect: said("signal.mode.bit-perfect")
        case .repacked: said("signal.mode.repacked")
        case .dithered: said("signal.mode.dithered")
        case .converted: said("signal.mode.converted")
        case .mixed: said("signal.mode.mixed")
        }
    }

    public static func modeDetail(_ mode: SignalMode) -> String {
        switch mode {
        case .bitPerfect: said("signal.mode.bit-perfect.detail")
        case .repacked: said("signal.mode.repacked.detail")
        case .dithered: said("signal.mode.dithered.detail")
        case .converted: said("signal.mode.converted.detail")
        case .mixed: said("signal.mode.mixed.detail")
        }
    }

    public static func stage(_ stage: SignalStage) -> String {
        switch stage {
        case .remix: said("signal.stage.remix")
        case .speed: said("signal.stage.speed")
        case .restoration: said("signal.stage.restoration")
        case .singAlong: said("signal.stage.sing-along")
        case .resample: said("signal.stage.resample")
        case .roomCorrection: said("signal.stage.room-correction")
        case .crossfeed: said("signal.stage.crossfeed")
        case .equaliser: said("signal.stage.equaliser")
        case .replayGain: said("signal.stage.replay-gain")
        case .volume: said("signal.stage.volume")
        case .balance: said("signal.stage.balance")
        case .peakGuard: said("signal.stage.peak-guard")
        case .dither: said("signal.stage.dither")
        case .rounding: said("signal.stage.rounding")
        }
    }

    public static func stageDetail(_ stage: SignalStage, of path: SignalPath) -> String? {
        switch stage {
        case .resample:
            said("signal.from-to", kilohertz(path.source.rate), kilohertz(path.route.format.rate))
        case .remix:
            if let folded = path.foldedThrough {
                said(
                    "signal.from-through-to",
                    channels(path.source.channels),
                    channels(folded),
                    channels(path.route.format.channels)
                )
            } else {
                said("signal.from-to", channels(path.source.channels), channels(path.route.format.channels))
            }
        case .balance:
            path.balance.flatMap(balanceDetail)
        case .dither, .rounding:
            said("signal.to", depth(path.route.format))
        default:
            nil
        }
    }

    public static func balanceDetail(_ balance: SignalBalance) -> String? {
        var parts: [String] = []
        let hundredths = Int(balance.balance)
        if hundredths < 0 {
            parts.append(said("signal.balanced.left", abs(hundredths)))
        } else if hundredths > 0 {
            parts.append(said("signal.balanced.right", hundredths))
        }
        if balance.swapChannels {
            parts.append(said("signal.channels-swapped"))
        }
        switch balance.invertPolarity {
        case .normal: break
        case .invertLeft: parts.append(said("signal.polarity.left"))
        case .invertRight: parts.append(said("signal.polarity.right"))
        case .invertBoth: parts.append(said("signal.polarity.both"))
        }
        return parts.isEmpty ? nil : parts.joined(separator: separator)
    }

    public static func kilohertz(_ rate: UInt32) -> String {
        said("player.quality.rate", String(format: "%g", Double(rate) / 1000))
    }

    public static func depth(_ format: SignalFormat) -> String {
        format.float ? said("signal.depth.float") : said("player.quality.bits", Int(format.bits))
    }

    public static func channels(_ count: UInt32) -> String {
        switch count {
        case 1: said("signal.mono")
        case 2: said("signal.stereo")
        default: said("signal.channels", Int(count))
        }
    }

    public static func format(_ format: SignalFormat) -> String {
        [kilohertz(format.rate), depth(format), channels(format.channels)].joined(separator: separator)
    }

    public static func quality(_ source: SignalSource) -> String {
        [
            source.codec.isEmpty ? nil : source.codec,
            source.rate > 0 ? kilohertz(source.rate) : nil,
            source.bits.map { said("player.quality.bits", Int($0)) },
        ]
        .compactMap { $0 }
        .joined(separator: separator)
    }

    public static func source(_ source: SignalSource) -> String {
        [
            source.rate > 0 ? kilohertz(source.rate) : nil,
            source.bits.map { said("player.quality.bits", Int($0)) },
            channels(source.channels),
        ]
        .compactMap { $0 }
        .joined(separator: separator)
    }

    public static func kind(_ route: SignalRoute) -> String {
        switch route.kind {
        case nil: said("signal.route.this-phone")
        case .builtIn: said("signal.route.built-in")
        case .wired: said("signal.route.wired")
        case .usb: said("signal.route.usb")
        case .bluetooth: said("signal.route.bluetooth")
        case .hdmi: said("signal.route.hdmi")
        case .airPlay: said("signal.route.air-play")
        case .car: said("signal.route.car")
        case .renderer: said("signal.route.renderer")
        case .castReceiver: said("signal.route.cast-receiver")
        case .other: said("signal.route.other")
        }
    }

    public static func route(_ route: SignalRoute) -> String {
        guard let name = route.name, !name.isEmpty else { return kind(route) }
        return name
    }

    public static func compact(_ path: SignalPath) -> String {
        [quality(path.source), mode(path.mode)].filter { !$0.isEmpty }.joined(separator: separator)
    }

    public static func described(_ path: SignalPath) -> String {
        said("signal.described", [compact(path), route(path.route)].joined(separator: separator))
    }

    public static func symbol(_ route: SignalRoute) -> String {
        switch route.kind {
        case nil: "waveform"
        case .builtIn: "iphone"
        case .wired: "headphones"
        case .usb: "cable.connector"
        case .bluetooth: "wave.3.right"
        case .hdmi: "tv"
        case .airPlay: "airplay.audio"
        case .car: "car"
        case .renderer: "hifispeaker.2"
        case .castReceiver: "tv.and.mediabox"
        case .other: "speaker.wave.2"
        }
    }
}
