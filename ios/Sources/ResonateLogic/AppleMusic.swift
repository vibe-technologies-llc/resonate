import Foundation
import ResonateNative

public enum AppleMusicCodeSent: Equatable, Sendable {
    case toDevices
    case texted(String?)

    public var sentence: String {
        switch self {
        case .toDevices: said("apple-music.code.devices")
        case .texted(let number?): said("apple-music.code.texted-to", number)
        case .texted(nil): said("apple-music.code.texted")
        }
    }
}

public enum AppleMusicStep: Equatable, Sendable {
    case credentials
    case code(AppleMusicCodeSent)
}

public enum AppleMusicWait: Equatable, Sendable {
    case signingIn
    case checkingTheCode
    case askingForAText
}

public struct AppleMusicSigning: Equatable, Sendable {
    public private(set) var step = AppleMusicStep.credentials
    public private(set) var waiting: AppleMusicWait?
    public private(set) var refusal: String?
    private var latest = 0

    public init() {}

    public var underway: Bool { waiting != nil || step != .credentials }

    public func awaits(_ request: Int) -> Bool { request == latest && waiting != nil }

    public mutating func ask(_ wait: AppleMusicWait) -> Int? {
        guard waiting == nil, (wait == .signingIn) == (step == .credentials) else { return nil }
        latest += 1
        waiting = wait
        refusal = nil
        return latest
    }

    public mutating func cancel() {
        latest += 1
        startOver()
    }

    @discardableResult
    public mutating func take(_ answer: AppleMusicSignIn, to request: Int) -> Bool {
        guard awaits(request) else { return false }
        waiting = nil
        switch answer {
        case .signedIn:
            startOver()
            return true
        case .codeOnYourDevices: step = .code(.toDevices)
        case .codeTexted(let number): step = .code(.texted(number))
        case .refused(_, let sentence, let codeStands):
            refusal = sentence
            if !codeStands { step = .credentials }
        case .abandoned: startOver()
        }
        return false
    }

    public mutating func fail(_ sentence: String, to request: Int) {
        guard awaits(request) else { return }
        waiting = nil
        refusal = sentence
    }

    private mutating func startOver() {
        step = .credentials
        waiting = nil
        refusal = nil
    }
}

public enum AppleMusicCode {
    public static let digits = 6

    public static func typed(_ text: String) -> String {
        String(text.compactMap(\.wholeNumberValue).filter { $0 < 10 }.map(String.init).joined().prefix(digits))
    }

    public static func isWhole(_ code: String) -> Bool { code.count == digits }
}
