import ResonateLogic
import ResonateNative
import SwiftUI

struct SingAlongControl: View {
    @Environment(Library.self) private var library
    @Environment(\.accessibilityDifferentiateWithoutColor) private var differentiate
    @State private var pressed = 0

    let compact: Bool

    var body: some View {
        if let singing = library.snapshot?.singingAlong {
            VStack(alignment: .trailing, spacing: 4) {
                switchView(singing)
                if let reason = singing.reason {
                    Text(reason)
                        .font(.caption2)
                        .foregroundStyle(Color.quiet)
                        .multilineTextAlignment(.trailing)
                        .frame(maxWidth: Self.reasonWidth, alignment: .trailing)
                }
            }
            .padding(.top, compact ? 4 : 8)
            .padding(.trailing, 12)
            .sensoryFeedback(.selection, trigger: pressed)
        }
    }

    private func switchView(_ singing: SingingAlong) -> some View {
        let on = singing.chosen
        return Button {
            pressed += 1
            library.request { try $0.setSingAlong(on: !on) }
        } label: {
            HStack(spacing: 6) {
                Label("lyrics.sing-along", systemImage: "music.mic")
                if on && differentiate {
                    Image(systemName: "checkmark").accessibilityHidden(true)
                }
            }
            .font(compact ? .caption.weight(.semibold) : .subheadline.weight(.semibold))
            .padding(.horizontal, 12)
            .padding(.vertical, 8)
            .contentShape(.capsule)
        }
        .foregroundStyle(on ? Color.wornInk : Color.primary)
        .glassEffect(on ? .regular.tint(Color.worn).interactive() : .regular.interactive(), in: .capsule)
        .buttonStyle(.plain)
        .accessibilityAddTraits(.isToggle)
        .accessibilityValue(said(on ? "common.on" : "common.off"))
        .accessibilityHint(singing.reason ?? singing.hint)
    }

    private static let reasonWidth: CGFloat = 220
}
