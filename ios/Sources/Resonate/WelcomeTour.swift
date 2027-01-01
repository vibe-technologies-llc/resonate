import ResonateLogic
import ResonateNative
import SwiftUI
import UniformTypeIdentifiers

@MainActor
@Observable
final class Welcoming {
    var shown = false
    @ObservationIgnored private var owedAtLaunch: Bool
    @ObservationIgnored private let store: WelcomeStore

    init(staging: Bool) {
        let store = WelcomeStore()
        let accounts = AccountStore(secrets: Keychain())
        self.store = store
        owedAtLaunch = !staging && Welcome.owed(store) {
            InstallTraces(support: Library.supportFolder) { try accounts.holdsAnAccount() }.read()
        }
    }

    func arrive() {
        guard owedAtLaunch else { return }
        owedAtLaunch = false
        var unanimated = Transaction()
        unanimated.disablesAnimations = true
        withTransaction(unanimated) { shown = true }
    }

    func open() {
        shown = true
    }

    func finish() {
        store.keep(.seen)
        shown = false
    }

    func leave() {
        owedAtLaunch = false
        shown = false
    }
}

struct WelcomeTour: View {
    private static let travel = Animation.smooth(duration: 0.45)
    private static let calm = Animation.easeInOut(duration: 0.2)

    @Environment(Welcoming.self) private var welcoming
    @Environment(Navigation.self) private var navigation
    @Environment(\.accessibilityReduceMotion) private var reduceMotion
    @State private var place = WelcomePlace()
    @State private var forward = true

    var body: some View {
        VStack(spacing: 0) {
            WelcomeHeader(place: place, skip: finish)
            ZStack {
                step(place.step)
                    .id(place.step)
                    .transition(arrival)
            }
            .frame(maxWidth: .infinity, maxHeight: .infinity)
            .clipped()
            WelcomeControls(place: place, back: back, next: next)
        }
        .background { WelcomeGround() }
        .sensoryFeedback(.selection, trigger: place)
    }

    @ViewBuilder
    private func step(_ step: WelcomeStep) -> some View {
        switch step {
        case .welcome: WelcomeHero()
        case .look: WelcomeLook()
        case .library: WelcomeLibrary()
        case .accounts: WelcomeAccounts()
        case .mainService: WelcomeMainService()
        case .guide: WelcomeGuide(card: $place.card)
        case .done: WelcomeDone()
        }
    }

    private var arrival: AnyTransition {
        guard !reduceMotion else { return .opacity }
        return .asymmetric(
            insertion: .move(edge: forward ? .trailing : .leading).combined(with: .opacity),
            removal: .scale(scale: 0.94).combined(with: .opacity)
        )
    }

    private func next() {
        guard place.step != .done else {
            finish()
            return
        }
        move(forward: true) { place.forward() }
    }

    private func back() {
        move(forward: false) { place.back() }
    }

    private func move(forward going: Bool, _ change: () -> Void) {
        forward = going
        withAnimation(reduceMotion ? Self.calm : Self.travel, change)
    }

    private func finish() {
        navigation.tab = .home
        welcoming.finish()
    }
}

private struct WelcomeGround: View {
    var body: some View {
        if AppearanceState.shared.themedBackground {
            AppBackdrop()
        } else {
            Color(.systemBackground).ignoresSafeArea()
        }
    }
}

private struct WelcomeHeader: View {
    @Environment(\.accessibilityReduceMotion) private var reduceMotion
    @ScaledMetric(relativeTo: .caption) private var dot: CGFloat = 8
    let place: WelcomePlace
    let skip: @MainActor () -> Void

    var body: some View {
        HStack(spacing: 12) {
            HStack(spacing: 6) {
                ForEach(WelcomeStep.allCases, id: \.self) { step in
                    Capsule()
                        .fill(step.rawValue <= place.step.rawValue ? AnyShapeStyle(Color.worn) : AnyShapeStyle(.quaternary))
                        .frame(width: step == place.step ? dot * 3 : dot, height: dot)
                }
            }
            .animation(reduceMotion ? nil : .smooth, value: place.step)
            .accessibilityElement(children: .ignore)
            .accessibilityLabel("welcome.progress.label")
            .accessibilityValue(place.spokenPosition)
            Spacer(minLength: 0)
            if place.skippable {
                Button("welcome.skip", action: skip)
                    .buttonStyle(.glass)
                    .accessibilityHint("welcome.skip.hint")
            }
        }
        .frame(minHeight: 44)
        .padding(.horizontal, 20)
        .padding(.top, 8)
    }
}

private struct WelcomeControls: View {
    private static let besideBack: CGFloat = 220
    private static let alone: CGFloat = 320

    @Environment(\.dynamicTypeSize) private var size
    let place: WelcomePlace
    let back: @MainActor () -> Void
    let next: @MainActor () -> Void

    var body: some View {
        let stacked = size.isAccessibilitySize
        let layout = stacked ? AnyLayout(VStackLayout(spacing: 10)) : AnyLayout(HStackLayout(spacing: 12))
        GlassEffectContainer(spacing: 16) {
            layout {
                if place.canGoBack {
                    Button(action: back) {
                        Label("welcome.back", systemImage: "chevron.backward")
                            .frame(maxWidth: stacked ? .infinity : nil)
                    }
                    .buttonStyle(.glass)
                }
                if !stacked, place.canGoBack { Spacer(minLength: 0) }
                Button(action: next) {
                    Text(nextTitle)
                        .fontWeight(.semibold)
                        .frame(maxWidth: stacked ? .infinity : place.canGoBack ? Self.besideBack : Self.alone)
                }
                .buttonStyle(.glassProminent)
            }
            .controlSize(.large)
            .frame(maxWidth: .infinity)
        }
        .padding(.horizontal, 20)
        .padding(.top, 8)
        .padding(.bottom, 12)
    }

    private var nextTitle: String {
        switch place.step {
        case .welcome: said("welcome.get-started")
        case .done: said("welcome.start-listening")
        case .look, .library, .accounts, .mainService, .guide: said("welcome.next")
        }
    }
}

private struct WelcomeHeading: View {
    let step: WelcomeStep
    let detail: String?
    @AccessibilityFocusState private var focused: Bool

    var body: some View {
        VStack(alignment: .leading, spacing: 8) {
            Text(step.title)
                .font(.largeTitle.weight(.heavy))
                .tracking(-0.8)
                .accessibilityAddTraits(.isHeader)
                .accessibilityFocused($focused)
            if let detail {
                Text(detail)
                    .font(.body)
                    .foregroundStyle(Color.quiet)
            }
        }
        .frame(maxWidth: .infinity, alignment: .leading)
        .fixedSize(horizontal: false, vertical: true)
        .task {
            try? await Task.sleep(for: .milliseconds(450))
            focused = true
        }
    }
}

private struct WelcomePage<Content: View>: View {
    @ViewBuilder let content: Content

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 24) {
                content
            }
            .frame(maxWidth: 560)
            .padding(.horizontal, 20)
            .padding(.vertical, 16)
            .frame(maxWidth: .infinity)
        }
        .scrollBounceBehavior(.basedOnSize)
    }
}

private struct WelcomeCard<Content: View>: View {
    @ViewBuilder let content: Content

    var body: some View {
        VStack(alignment: .leading, spacing: 14) {
            content
        }
        .frame(maxWidth: .infinity, alignment: .leading)
    }
}

private struct WelcomeHero: View {
    @Environment(\.accessibilityReduceMotion) private var reduceMotion
    @ScaledMetric(relativeTo: .largeTitle) private var markEdge: CGFloat = 92
    @State private var arrived = false
    @AccessibilityFocusState private var focused: Bool

    private var promises: [(symbol: String, text: String)] {
        [
            ("waveform", said("welcome.promise.sound")),
            ("folder", said("welcome.promise.library")),
            ("person.crop.circle.badge.checkmark", said("welcome.promise.services")),
        ]
    }

    var body: some View {
        WelcomePage {
            VStack(spacing: 28) {
                ResonanceMark(edge: markEdge)
                    .padding(.top, 24)
                    .scaleEffect(arrived ? 1 : 0.7)
                    .opacity(arrived ? 1 : 0)
                VStack(spacing: 10) {
                    Text(verbatim: "Resonate")
                        .font(.largeTitle.weight(.heavy))
                        .tracking(-0.8)
                        .accessibilityAddTraits(.isHeader)
                        .accessibilityFocused($focused)
                    Text("welcome.promise")
                        .font(.title3)
                        .foregroundStyle(Color.quiet)
                        .multilineTextAlignment(.center)
                }
                .fixedSize(horizontal: false, vertical: true)
                .opacity(arrived ? 1 : 0)
                WelcomeCard {
                    ForEach(Array(promises.enumerated()), id: \.offset) { index, promise in
                        PromiseRow(symbol: promise.symbol, text: promise.text)
                            .opacity(arrived ? 1 : 0)
                            .offset(y: arrived || reduceMotion ? 0 : 14)
                            .animation(reduceMotion ? nil : .smooth(duration: 0.5).delay(0.35 + 0.12 * Double(index)), value: arrived)
                    }
                }
            }
            .frame(maxWidth: .infinity)
        }
        .onAppear {
            withAnimation(reduceMotion ? nil : .spring(duration: 0.8, bounce: 0.3)) { arrived = true }
        }
        .task {
            try? await Task.sleep(for: .milliseconds(450))
            focused = true
        }
    }
}

private struct PromiseRow: View {
    @ScaledMetric(relativeTo: .body) private var column: CGFloat = 28
    let symbol: String
    let text: String

    var body: some View {
        HStack(spacing: 14) {
            Image(systemName: symbol)
                .font(.body.weight(.semibold))
                .foregroundStyle(Color.primary)
                .frame(width: column)
                .accessibilityHidden(true)
            Text(text)
                .frame(maxWidth: .infinity, alignment: .leading)
                .fixedSize(horizontal: false, vertical: true)
        }
    }
}

private struct ResonanceMark: View {
    private static let rings = 3
    private static let period = 3.2
    private static let restingPhases = [0.25, 0.55, 0.85]

    @Environment(\.accessibilityReduceMotion) private var reduceMotion
    let edge: CGFloat

    var body: some View {
        TimelineView(.animation(paused: reduceMotion)) { timeline in
            let time = timeline.date.timeIntervalSinceReferenceDate
            ZStack {
                ForEach(0..<Self.rings, id: \.self) { ring in
                    let phase = reduceMotion ? Self.restingPhases[ring] : Self.phase(time, ring: ring)
                    Circle()
                        .strokeBorder(Color.worn, lineWidth: 2)
                        .frame(width: edge * 1.3, height: edge * 1.3)
                        .scaleEffect(1 + phase * 0.9)
                        .opacity((1 - phase) * 0.45)
                }
                Circle()
                    .fill(Color.worn.opacity(0.14))
                    .frame(width: edge * 1.3, height: edge * 1.3)
                ResonateMark()
                    .fill(Color.worn)
                    .frame(width: edge, height: edge)
                    .scaleEffect(reduceMotion ? 1 : 1 + 0.04 * sin(time * 2 * .pi / Self.period))
            }
            .frame(width: edge * 2.6, height: edge * 2.6)
        }
        .accessibilityHidden(true)
    }

    private static func phase(_ time: Double, ring: Int) -> Double {
        let along = time / period + Double(ring) / Double(rings)
        return along - along.rounded(.down)
    }
}

private struct WelcomeLook: View {
    @ScaledMetric(relativeTo: .body) private var swatch: CGFloat = 40

    var body: some View {
        let appearance = AppearanceState.shared
        WelcomePage {
            WelcomeHeading(step: .look, detail: said("welcome.look.detail"))
            LookPreview()
            WelcomeCard {
                Text("welcome.look.accent")
                    .font(.headline)
                    .accessibilityAddTraits(.isHeader)
                LazyVGrid(columns: [GridItem(.adaptive(minimum: swatch + 24), spacing: 12)], spacing: 14) {
                    AccentSwatch(
                        name: "Resonate",
                        fill: AnyShapeStyle(AppearanceView.packaged),
                        ink: AppearanceView.packagedInk,
                        chosen: appearance.accent == nil,
                        edge: swatch
                    ) {
                        appearance.wear(nil)
                    }
                    ForEach(ResonateAccent.every) { accent in
                        AccentSwatch(
                            name: accent.name.capitalized,
                            fill: AnyShapeStyle(AppearanceState.color(of: accent)),
                            ink: AppearanceState.ink(on: accent),
                            chosen: appearance.accent == accent,
                            edge: swatch
                        ) {
                            appearance.wear(accent)
                        }
                    }
                }
            }
            WelcomeCard {
                Text("welcome.look.background")
                    .font(.headline)
                    .accessibilityAddTraits(.isHeader)
                BackgroundChoices()
                Text("welcome.look.background.detail")
                    .font(.footnote)
                    .foregroundStyle(Color.quiet)
                    .fixedSize(horizontal: false, vertical: true)
            }
        }
    }
}

private struct LookPreview: View {
    private static let playedOver = 12.0

    @Environment(\.accessibilityReduceMotion) private var reduceMotion
    @ScaledMetric(relativeTo: .body) private var cover: CGFloat = 64
    @ScaledMetric(relativeTo: .body) private var button: CGFloat = 48

    var body: some View {
        let appearance = AppearanceState.shared
        let accentName = appearance.accent.map { $0.name.capitalized } ?? "Resonate"
        HStack(spacing: 16) {
            RoundedRectangle(cornerRadius: 14, style: .continuous)
                .fill(Color.worn.opacity(0.2))
                .frame(width: cover, height: cover)
                .overlay {
                    ResonateMark()
                        .fill(Color.worn)
                        .padding(cover * 0.18)
                }
            VStack(alignment: .leading, spacing: 8) {
                Capsule().fill(.primary.opacity(0.75)).frame(width: 120, height: 9)
                Capsule().fill(.secondary.opacity(0.5)).frame(width: 78, height: 7)
                TimelineView(.animation(minimumInterval: 1.0 / 30, paused: reduceMotion)) { timeline in
                    let played = reduceMotion ? 0.4 : Self.played(at: timeline.date)
                    Capsule()
                        .fill(.quaternary)
                        .frame(height: 5)
                        .overlay(alignment: .leading) {
                            GeometryReader { proxy in
                                Capsule()
                                    .fill(Color.worn)
                                    .frame(width: proxy.size.width * played)
                            }
                        }
                }
            }
            .frame(maxWidth: .infinity)
            Circle()
                .fill(Color.worn)
                .frame(width: button, height: button)
                .overlay {
                    Image(systemName: "play.fill")
                        .font(.title3)
                        .foregroundStyle(Color.wornInk)
                        .accessibilityHidden(true)
                }
        }
        .animation(reduceMotion ? nil : .smooth, value: appearance.accent)
        .accessibilityElement(children: .ignore)
        .accessibilityLabel(said("welcome.look.preview", accentName))
    }

    private static func played(at date: Date) -> Double {
        let along = date.timeIntervalSinceReferenceDate / playedOver
        return along - along.rounded(.down)
    }
}

private struct BackgroundChoices: View {
    @Environment(\.dynamicTypeSize) private var size

    var body: some View {
        let appearance = AppearanceState.shared
        let chosen = WelcomeBackground(themed: appearance.themedBackground, moving: appearance.movingBackground)
        let layout = size.isAccessibilitySize ? AnyLayout(VStackLayout(spacing: 12)) : AnyLayout(HStackLayout(spacing: 12))
        layout {
            ForEach(WelcomeBackground.allCases, id: \.self) { background in
                BackgroundTile(background: background, chosen: background == chosen) {
                    appearance.themedBackground = background.themed
                    if background.themed { appearance.movingBackground = background.moving }
                }
            }
        }
    }
}

private struct BackgroundTile: View {
    @ScaledMetric(relativeTo: .body) private var height: CGFloat = 84
    let background: WelcomeBackground
    let chosen: Bool
    let choose: @MainActor () -> Void

    var body: some View {
        Button(action: choose) {
            VStack(spacing: 8) {
                RoundedRectangle(cornerRadius: 16, style: .continuous)
                    .fill(Color(.systemBackground))
                    .overlay {
                        if background.themed {
                            FieldSketch(moving: background.moving)
                                .clipShape(.rect(cornerRadius: 16, style: .continuous))
                        }
                    }
                    .frame(height: height)
                    .overlay {
                        RoundedRectangle(cornerRadius: 16, style: .continuous)
                            .strokeBorder(chosen ? AnyShapeStyle(Color.worn) : AnyShapeStyle(.quaternary), lineWidth: chosen ? 3 : 1)
                    }
                Text(background.title)
                    .font(.subheadline.weight(chosen ? .semibold : .regular))
                    .foregroundStyle(chosen ? Color.primary : Color.quiet)
                    .titleLines()
            }
            .frame(maxWidth: .infinity)
            .contentShape(.rect)
        }
        .buttonStyle(.plain)
        .accessibilityLabel(background.title)
        .accessibilityAddTraits(chosen ? .isSelected : [])
    }
}

private struct FieldSketch: View {
    private static let blobs: [(x: Double, y: Double, size: Double, speed: Double)] = [
        (0.25, 0.35, 0.9, 0.5),
        (0.75, 0.6, 0.8, 0.7),
        (0.5, 0.9, 0.7, 0.4),
    ]

    @Environment(\.accessibilityReduceMotion) private var reduceMotion
    let moving: Bool

    var body: some View {
        let flowing = moving && !reduceMotion
        TimelineView(.animation(minimumInterval: 1.0 / 30, paused: !flowing)) { timeline in
            let time = flowing ? timeline.date.timeIntervalSinceReferenceDate : 0
            GeometryReader { proxy in
                let side = max(proxy.size.width, proxy.size.height)
                ZStack {
                    ForEach(Array(Self.blobs.enumerated()), id: \.offset) { index, blob in
                        Circle()
                            .fill(Color.worn.opacity(0.55 - 0.12 * Double(index)))
                            .frame(width: side * blob.size, height: side * blob.size)
                            .position(
                                x: proxy.size.width * (blob.x + 0.12 * sin(time * blob.speed + Double(index))),
                                y: proxy.size.height * (blob.y + 0.12 * cos(time * blob.speed * 0.8 + Double(index)))
                            )
                    }
                }
                .blur(radius: side * 0.12)
            }
        }
        .accessibilityHidden(true)
    }
}

private struct WelcomeLibrary: View {
    @Environment(Library.self) private var library
    @State private var choosing = false

    var body: some View {
        let chosen = library.folderList.filter { $0.id != Folders.local }
        WelcomePage {
            WelcomeHeading(step: .library, detail: said("welcome.library.detail"))
            FolderIllustration(filled: !chosen.isEmpty || library.catalogCount > 0)
                .frame(maxWidth: .infinity)
            Button {
                choosing = true
            } label: {
                Label(chosen.isEmpty ? said("folders.add") : said("welcome.library.another"), systemImage: "folder.badge.plus")
                    .frame(maxWidth: .infinity)
            }
            .buttonStyle(.glassProminent)
            .controlSize(.large)
            .disabled(library.erasing)
            if !chosen.isEmpty {
                WelcomeCard {
                    Text("welcome.library.chosen")
                        .font(.headline)
                        .accessibilityAddTraits(.isHeader)
                    ForEach(chosen) { folder in
                        ChosenFolderRow(folder: folder)
                    }
                }
                .transition(.opacity)
            }
            ScanStanding()
            Text("welcome.library.local")
                .font(.footnote)
                .foregroundStyle(Color.quiet)
                .fixedSize(horizontal: false, vertical: true)
        }
        .fileImporter(isPresented: $choosing, allowedContentTypes: [.folder]) { library.chose($0) }
        .task { library.folderList = await library.folders.refreshed() }
    }
}

private struct ChosenFolderRow: View {
    let folder: MusicFolder

    var body: some View {
        HStack(alignment: .firstTextBaseline, spacing: 12) {
            Image(systemName: folder.readable ? "checkmark.circle.fill" : "exclamationmark.circle.fill")
                .foregroundStyle(folder.readable ? Color.confirmation : Color.failure)
                .accessibilityHidden(true)
            VStack(alignment: .leading, spacing: 2) {
                Text(folder.name).titleLines(2)
                Text(folder.standing)
                    .font(.caption)
                    .foregroundStyle(Color.quiet)
                    .titleLines(2)
            }
        }
        .accessibilityElement(children: .combine)
    }
}

private struct ScanStanding: View {
    @Environment(Library.self) private var library
    @Environment(\.accessibilityReduceMotion) private var reduceMotion

    var body: some View {
        if library.scanning {
            WelcomeCard {
                HStack(spacing: 12) {
                    ProgressView()
                        .accessibilityHidden(true)
                    Text(said("scan.reading.counted", library.scanned))
                        .monospacedDigit()
                        .contentTransition(reduceMotion ? .identity : .numericText())
                        .frame(maxWidth: .infinity, alignment: .leading)
                    Button("common.stop") { library.stopScanning() }
                        .buttonStyle(.glass)
                }
                .animation(reduceMotion ? nil : .smooth, value: library.scanned)
            }
            .accessibilityElement(children: .combine)
        } else if library.catalogCount > 0 {
            WelcomeCard {
                HStack(spacing: 12) {
                    Image(systemName: "music.note.list")
                        .foregroundStyle(Color.worn)
                        .accessibilityHidden(true)
                    Text(said("welcome.library.songs", library.catalogCount))
                        .monospacedDigit()
                        .frame(maxWidth: .infinity, alignment: .leading)
                }
            }
            .accessibilityElement(children: .combine)
        }
    }
}

private struct FolderIllustration: View {
    private static let notes = ["music.note", "music.quarternote.3", "music.note"]
    private static let rises = 2.6

    @Environment(\.accessibilityReduceMotion) private var reduceMotion
    @ScaledMetric(relativeTo: .largeTitle) private var edge: CGFloat = 76
    let filled: Bool

    var body: some View {
        TimelineView(.animation(paused: reduceMotion)) { timeline in
            let time = timeline.date.timeIntervalSinceReferenceDate
            ZStack {
                ForEach(0..<Self.notes.count, id: \.self) { index in
                    let along = reduceMotion ? 0.35 + 0.2 * Double(index) : Self.along(time, index)
                    Image(systemName: Self.notes[index])
                        .font(.title2.weight(.semibold))
                        .foregroundStyle(Color.worn)
                        .offset(x: edge * (Double(index) - 1) * 0.45, y: -edge * 0.2 - edge * 0.7 * along)
                        .opacity(reduceMotion ? 0.8 : 1 - along)
                        .accessibilityHidden(true)
                }
                Image(systemName: filled ? "folder.fill" : "folder")
                    .font(.system(.largeTitle).weight(.medium))
                    .imageScale(.large)
                    .foregroundStyle(Color.worn)
                    .contentTransition(reduceMotion ? .identity : .symbolEffect(.replace))
                    .accessibilityHidden(true)
            }
            .frame(width: edge * 2.4, height: edge * 1.9, alignment: .bottom)
        }
        .accessibilityHidden(true)
    }

    private static func along(_ time: Double, _ index: Int) -> Double {
        let phase = time / rises + Double(index) / Double(notes.count)
        return phase - phase.rounded(.down)
    }
}

private struct WelcomeAccounts: View {
    @Environment(Library.self) private var library
    @State private var opened: WelcomeAccount?

    var body: some View {
        let features = library.features
        let setUp = WelcomeAccount.setUp(
            providers: features.downloadAccounts,
            scrobbling: features.scrobbleAccount,
            spotifySignedIn: features.spotifyAccount.signedIn,
            otherDevices: features.syncSummary?.devices.filter { !$0.thisDevice }.count ?? 0
        )
        WelcomePage {
            WelcomeHeading(step: .accounts, detail: said("welcome.accounts.detail"))
            WelcomeCard {
                OnlineSwitch(matched: nil)
            }
            ForEach(WelcomeAccount.allCases) { account in
                AccountCard(account: account, signedIn: setUp.contains(account)) { opened = account }
            }
            Text("welcome.accounts.later")
                .font(.footnote)
                .foregroundStyle(Color.quiet)
                .fixedSize(horizontal: false, vertical: true)
        }
        .sheet(item: $opened) { account in
            AccountSheet(place: account.place)
                .environment(library)
                .sheetSized(.long)
        }
    }
}

private struct WelcomeMainService: View {
    @Environment(Library.self) private var library
    @State private var opened: MainSignIn?

    var body: some View {
        let features = library.features
        let linked = features.providers.linked
        let main = features.orders.main
        let standing = MainServiceStanding.of(main, linked: linked)
        WelcomePage {
            WelcomeHeading(step: .mainService, detail: said("welcome.main-service.question"))
            WelcomeCard {
                ForEach(MainService.offered, id: \.self) { provider in
                    MainServiceRow(title: provider.title, chosen: main == provider) { choose(provider) }
                }
                MainServiceRow(title: said("welcome.main-service.none"), chosen: main == nil) { choose(nil) }
            }
            .accessibilityElement(children: .contain)
            Text(standing.line { $0.title })
                .font(.subheadline)
                .foregroundStyle(Color.quiet)
                .fixedSize(horizontal: false, vertical: true)
            if case .waits(let provider) = standing {
                Button {
                    opened = MainSignIn(provider: provider)
                } label: {
                    Text(said("welcome.main-service.sign-in", provider.title)).frame(maxWidth: .infinity)
                }
                .buttonStyle(.glassProminent)
                .controlSize(.large)
            }
        }
        .sheet(item: $opened) { signIn in
            AccountSheet(place: signIn.provider == .appleMusic ? .appleMusic : .providers)
                .environment(library)
                .sheetSized(.long)
        }
    }

    private func choose(_ provider: MusicProvider?) {
        let features = library.features
        features.rankSearch { $0.choose(provider, linked: features.providers.linked) }
    }
}

private struct MainSignIn: Identifiable {
    let provider: MusicProvider

    var id: String { provider.scheme }
}

private struct MainServiceRow: View {
    let title: String
    let chosen: Bool
    let choose: () -> Void

    var body: some View {
        Button(action: choose) {
            HStack(spacing: 12) {
                Text(title)
                    .font(.body.weight(chosen ? .semibold : .regular))
                    .foregroundStyle(.primary)
                    .multilineTextAlignment(.leading)
                    .frame(maxWidth: .infinity, alignment: .leading)
                Image(systemName: chosen ? "checkmark.circle.fill" : "circle")
                    .font(.title3)
                    .foregroundStyle(chosen ? AnyShapeStyle(Color.worn) : AnyShapeStyle(.tertiary))
                    .accessibilityHidden(true)
            }
            .frame(minHeight: Measure.touch)
            .contentShape(.rect)
        }
        .buttonStyle(.pressed)
        .accessibilityAddTraits(chosen ? .isSelected : [])
    }
}

private struct AccountCard: View {
    @Environment(Library.self) private var library
    @Environment(\.accessibilityReduceMotion) private var reduceMotion
    @ScaledMetric(relativeTo: .title3) private var column: CGFloat = 36
    let account: WelcomeAccount
    let signedIn: Bool
    let open: @MainActor () -> Void

    var body: some View {
        let place = account.place
        Button(action: open) {
            HStack(alignment: .top, spacing: 14) {
                Image(systemName: place.symbol)
                    .font(.title3.weight(.semibold))
                    .foregroundStyle(Color.primary)
                    .frame(width: column)
                    .accessibilityHidden(true)
                VStack(alignment: .leading, spacing: 4) {
                    Text(place.title)
                        .font(.headline)
                        .foregroundStyle(.primary)
                    Text(account.purpose)
                        .font(.subheadline)
                        .foregroundStyle(Color.quiet)
                    Text(place.status(in: library))
                        .font(.footnote.weight(.medium))
                        .foregroundStyle(signedIn ? Color.confirmation : Color.quiet)
                        .titleLines(2)
                }
                .multilineTextAlignment(.leading)
                .fixedSize(horizontal: false, vertical: true)
                .frame(maxWidth: .infinity, alignment: .leading)
                Image(systemName: signedIn ? "checkmark.circle.fill" : "chevron.forward")
                    .font(signedIn ? .title3 : .footnote.weight(.semibold))
                    .foregroundStyle(signedIn ? AnyShapeStyle(Color.confirmation) : AnyShapeStyle(.tertiary))
                    .contentTransition(reduceMotion ? .identity : .symbolEffect(.replace))
                    .accessibilityHidden(true)
            }
            .frame(minHeight: Measure.touch)
            .contentShape(.rect)
        }
        .buttonStyle(.pressed)
        .animation(reduceMotion ? nil : .smooth, value: signedIn)
        .accessibilityElement(children: .combine)
        .accessibilityValue(said(signedIn ? "welcome.accounts.signed-in" : "welcome.accounts.not-signed-in"))
        .accessibilityHint("welcome.accounts.open.hint")
    }
}

private struct AccountSheet: View {
    @Environment(\.dismiss) private var dismiss
    @State private var navigation = Navigation()
    @State private var path: [Destination] = []
    let place: SettingsPlace

    var body: some View {
        NavigationStack(path: $path) {
            if case .page(let destination) = place.opening {
                DestinationView(destination: destination)
                    .modifier(ThemedPage())
                    .navigationDestination(for: Destination.self) { DestinationView(destination: $0).modifier(ThemedPage()) }
                    .toolbar {
                        ToolbarItem(placement: .confirmationAction) {
                            Button("common.done") { dismiss() }
                        }
                    }
            }
        }
        .environment(navigation)
    }
}

private struct WelcomeGuide: View {
    @Binding var card: GuideCard

    var body: some View {
        VStack(spacing: 8) {
            WelcomeHeading(step: .guide, detail: nil)
                .padding(.horizontal, 20)
                .padding(.top, 16)
                .frame(maxWidth: 600)
            TabView(selection: $card) {
                ForEach(GuideCard.allCases, id: \.self) { shown in
                    GuidePage(card: shown, active: shown == card)
                        .tag(shown)
                }
            }
            .tabViewStyle(.page(indexDisplayMode: .always))
            .indexViewStyle(.page(backgroundDisplayMode: .interactive))
        }
    }
}

private struct GuidePage: View {
    let card: GuideCard
    let active: Bool

    var body: some View {
        ScrollView {
            VStack(spacing: 20) {
                GuideIllustration(card: card, active: active)
                    .frame(maxWidth: .infinity)
                    .frame(height: 220)
                VStack(alignment: .leading, spacing: 10) {
                    Text(card.heading)
                        .font(.title2.weight(.heavy))
                        .tracking(-0.5)
                        .accessibilityAddTraits(.isHeader)
                    ForEach(card.lines, id: \.self) { line in
                        Text(line)
                            .foregroundStyle(Color.quiet)
                    }
                }
                .frame(maxWidth: .infinity, alignment: .leading)
                .fixedSize(horizontal: false, vertical: true)
            }
            .frame(maxWidth: 560)
            .padding(.horizontal, 20)
            .padding(.top, 8)
            .padding(.bottom, 56)
            .frame(maxWidth: .infinity)
        }
        .scrollBounceBehavior(.basedOnSize)
    }
}

private struct GuideIllustration: View {
    @Environment(\.accessibilityReduceMotion) private var reduceMotion
    let card: GuideCard
    let active: Bool

    var body: some View {
        TimelineView(.animation(minimumInterval: 1.0 / 30, paused: reduceMotion || !active)) { timeline in
            let time = reduceMotion ? 0 : timeline.date.timeIntervalSinceReferenceDate
            switch card {
            case .library: ShelvesSketch(time: time)
            case .playing: QueueSketch(time: time)
            case .sound: EqualiserSketch(time: time)
            case .lyrics: LyricsSketch(time: time)
            case .together: DevicesSketch(time: time)
            }
        }
        .accessibilityHidden(true)
    }
}

private func cycle(_ time: Double, over seconds: Double) -> Double {
    let along = time / seconds
    return along - along.rounded(.down)
}

private struct ShelvesSketch: View {
    let time: Double

    var body: some View {
        HStack(spacing: 22) {
            VStack(spacing: 10) {
                Image(systemName: "house.fill")
                    .font(.title2)
                    .foregroundStyle(Color.worn)
                    .accessibilityHidden(true)
                Image(systemName: "square.stack.fill")
                    .font(.title2)
                    .foregroundStyle(Color.quiet)
                    .accessibilityHidden(true)
                Image(systemName: "magnifyingglass")
                    .font(.title2)
                    .foregroundStyle(Color.quiet)
                    .accessibilityHidden(true)
            }
            Grid(horizontalSpacing: 10, verticalSpacing: 10) {
                ForEach(0..<2, id: \.self) { row in
                    GridRow {
                        ForEach(0..<3, id: \.self) { column in
                            let index = row * 3 + column
                            RoundedRectangle(cornerRadius: 10, style: .continuous)
                                .fill(Color.worn.opacity(0.25 + 0.1 * Double(index % 3)))
                                .frame(width: 46, height: 46)
                                .overlay {
                                    Image(systemName: "music.note")
                                        .foregroundStyle(Color.worn)
                                        .accessibilityHidden(true)
                                }
                                .offset(y: -6 * max(0, sin(time * 2.2 - Double(index) * 0.7)))
                        }
                    }
                }
            }
        }
    }
}

private struct QueueSketch: View {
    private static let rows = 4
    private static let rowHeight = 34.0

    let time: Double

    private static func visibility(at place: Double) -> Double {
        let last = Double(rows - 1)
        if place < 0 { return max(0, 1 + place * 2) }
        if place > last { return max(0, 1 - (place - last)) }
        return 1
    }

    var body: some View {
        let moved = cycle(time, over: 2.4)
        let eased = min(1, moved * 2.5)
        HStack(spacing: 24) {
            VStack(spacing: 0) {
                ForEach(0..<Self.rows + 1, id: \.self) { index in
                    let place = Double(index) - eased
                    HStack(spacing: 10) {
                        RoundedRectangle(cornerRadius: 6, style: .continuous)
                            .fill(index == 0 || (index == 1 && eased > 0.5) ? AnyShapeStyle(Color.worn) : AnyShapeStyle(.quaternary))
                            .frame(width: 24, height: 24)
                        Capsule()
                            .fill(.secondary.opacity(0.5))
                            .frame(width: 90 - Double(index % 3) * 14, height: 7)
                        Spacer(minLength: 0)
                    }
                    .frame(width: 150, height: Self.rowHeight)
                    .opacity(Self.visibility(at: place))
                    .offset(y: -eased * Self.rowHeight)
                }
            }
            .frame(height: Self.rowHeight * Double(Self.rows), alignment: .top)
            .clipped()
            VStack(spacing: 14) {
                Image(systemName: "play.circle.fill")
                    .font(.largeTitle)
                    .foregroundStyle(Color.worn)
                    .accessibilityHidden(true)
                HStack(spacing: 6) {
                    Image(systemName: "hifispeaker.fill")
                        .accessibilityHidden(true)
                    Image(systemName: "headphones")
                        .accessibilityHidden(true)
                }
                .font(.title3)
                .foregroundStyle(Color.quiet)
            }
        }
    }
}

private struct EqualiserSketch: View {
    private static let bands = 7
    private static let track = 120.0

    let time: Double

    var body: some View {
        HStack(alignment: .center, spacing: 18) {
            HStack(spacing: 14) {
                ForEach(0..<Self.bands, id: \.self) { band in
                    let level = 0.5 + 0.35 * sin(time * 1.6 + Double(band) * 0.9)
                    ZStack(alignment: .bottom) {
                        Capsule().fill(.quaternary).frame(width: 6, height: Self.track)
                        Capsule().fill(Color.worn).frame(width: 6, height: Self.track * level)
                        Circle()
                            .fill(.white)
                            .shadow(radius: 1.5)
                            .frame(width: 16, height: 16)
                            .offset(y: -Self.track * level + 8)
                    }
                    .frame(height: Self.track)
                }
            }
            Image(systemName: "hifispeaker.2.fill")
                .font(.largeTitle)
                .foregroundStyle(Color.quiet)
                .accessibilityHidden(true)
        }
    }
}

private struct LyricsSketch: View {
    private static let widths = [150.0, 120, 170, 100, 140]
    private static let linesLast = 1.3
    private static let lightsWithin = 4.0

    let time: Double

    private static func light(_ line: Int, lit: Int, arriving: Double, count: Int) -> Double {
        if line == lit { return arriving }
        if line == (lit + count - 1) % count { return 1 - arriving }
        return 0
    }

    var body: some View {
        let sung = time / Self.linesLast
        let lit = Int(sung) % Self.widths.count
        let arriving = min(1, (sung - sung.rounded(.down)) * Self.lightsWithin)
        HStack(spacing: 22) {
            VStack(alignment: .leading, spacing: 12) {
                ForEach(0..<Self.widths.count, id: \.self) { line in
                    let light = Self.light(line, lit: lit, arriving: arriving, count: Self.widths.count)
                    Capsule()
                        .fill(.quaternary)
                        .overlay { Capsule().fill(Color.worn).opacity(light) }
                        .frame(width: Self.widths[line], height: 9 + 3 * light)
                }
            }
            VStack(spacing: 10) {
                Image(systemName: "quote.bubble.fill")
                    .font(.title)
                    .foregroundStyle(Color.worn)
                    .accessibilityHidden(true)
                Image(systemName: "waveform")
                    .font(.title)
                    .foregroundStyle(Color.quiet)
                    .scaleEffect(y: 0.8 + 0.25 * abs(sin(time * 2)))
                    .accessibilityHidden(true)
            }
        }
    }
}

private struct DevicesSketch: View {
    private static let devices = ["iphone", "laptopcomputer", "ipad"]
    private static let radius = 70.0

    let time: Double

    var body: some View {
        let travelled = cycle(time, over: 2.2)
        ZStack {
            Circle()
                .strokeBorder(.quaternary, style: StrokeStyle(lineWidth: 1.5, dash: [4, 5]))
                .frame(width: Self.radius * 2, height: Self.radius * 2)
            ForEach(0..<Self.devices.count, id: \.self) { index in
                let from = Self.point(index)
                let to = Self.point((index + 1) % Self.devices.count)
                Circle()
                    .fill(Color.worn)
                    .frame(width: 8, height: 8)
                    .offset(x: from.x + (to.x - from.x) * travelled, y: from.y + (to.y - from.y) * travelled)
                    .opacity(time == 0 ? 0 : 1)
                Image(systemName: Self.devices[index])
                    .font(.title)
                    .foregroundStyle(.primary)
                    .frame(width: 52, height: 52)
                    .background(.background, in: .circle)
                    .offset(x: from.x, y: from.y)
                    .accessibilityHidden(true)
            }
            Image(systemName: "person.2.fill")
                .font(.title2)
                .foregroundStyle(Color.worn)
                .scaleEffect(1 + 0.08 * sin(time * 3))
                .accessibilityHidden(true)
        }
    }

    private static func point(_ index: Int) -> CGPoint {
        let angle = -Double.pi / 2 + Double(index) * 2 * .pi / Double(devices.count)
        return CGPoint(x: radius * cos(angle), y: radius * sin(angle))
    }
}

private struct WelcomeDone: View {
    @Environment(Library.self) private var library
    @Environment(\.accessibilityReduceMotion) private var reduceMotion
    @State private var arrived = false

    var body: some View {
        let appearance = AppearanceState.shared
        let features = library.features
        let setUp = WelcomeAccount.setUp(
            providers: features.downloadAccounts,
            scrobbling: features.scrobbleAccount,
            spotifySignedIn: features.spotifyAccount.signedIn,
            otherDevices: features.syncSummary?.devices.filter { !$0.thisDevice }.count ?? 0
        )
        let summary = WelcomeSummary(
            accent: appearance.accent.map { $0.name.capitalized } ?? "Resonate",
            background: WelcomeBackground(themed: appearance.themedBackground, moving: appearance.movingBackground),
            folders: library.folderList.filter { $0.id != Folders.local }.count,
            songs: library.catalogCount,
            accounts: setUp.map(\.place.title)
        )
        WelcomePage {
            Image(systemName: "checkmark.circle.fill")
                .font(.system(.largeTitle).weight(.semibold))
                .imageScale(.large)
                .foregroundStyle(Color.worn)
                .symbolEffect(.bounce, value: reduceMotion ? false : arrived)
                .frame(maxWidth: .infinity)
                .padding(.top, 24)
                .accessibilityHidden(true)
            WelcomeHeading(step: .done, detail: said("welcome.done.detail"))
            WelcomeCard {
                ToolRow(title: said("welcome.done.row.look"), detail: summary.look, symbol: "paintpalette")
                Divider()
                ToolRow(title: said("welcome.done.row.library"), detail: summary.library, symbol: "folder")
                Divider()
                ToolRow(title: said("welcome.done.row.accounts"), detail: summary.signedIn, symbol: "person.crop.circle")
            }
            Text("welcome.done.tour")
                .font(.footnote)
                .foregroundStyle(Color.quiet)
                .fixedSize(horizontal: false, vertical: true)
        }
        .onAppear { arrived = true }
    }
}
