import ResonateLogic
import ResonateNative
import SwiftUI

struct MarksPresentation: ViewModifier {
    @Environment(Navigation.self) private var navigation

    func body(content: Content) -> some View {
        content.sheet(isPresented: Binding(
            get: { navigation.nowPlaying && navigation.marks },
            set: { navigation.marks = $0 }
        )) {
            MarksSheet().sheetSized().presentationDetents([.medium, .large])
        }
    }
}

struct MarksSheet: View {
    @Environment(Library.self) private var library
    @Environment(\.dismiss) private var dismiss
    @State private var bookmarks: [Bookmark] = []
    @State private var naming: Bookmark?
    @State private var typed = ""

    var body: some View {
        let track = library.playingTrack
        let song = track.flatMap { $0.isServed ? nil : $0.id }
        NavigationStack {
            List {
                LoopSection(looped: library.looped, enabled: track != nil)
                Section("player.bookmarks") {
                    Button {
                        library.bookmarkHere { read(song) }
                    } label: {
                        Label("player.bookmark.this-moment", systemImage: "bookmark.circle")
                    }
                    .disabled(song == nil)
                    if track != nil, song == nil {
                        Text("player.bookmarks.unkept")
                            .foregroundStyle(Color.quiet)
                    } else if bookmarks.isEmpty {
                        Text("player.bookmarks.none")
                            .foregroundStyle(Color.quiet)
                    }
                    ForEach(bookmarks, id: \.id) { bookmark in
                        Button {
                            library.jumpTo(bookmark)
                        } label: {
                            Label(Looping.named(bookmark), systemImage: "bookmark")
                        }
                        .accessibilityHint("player.bookmark.jump")
                        .contextMenu {
                            Button("player.bookmark.name", systemImage: "pencil") { name(bookmark) }
                            Button("player.bookmark.forget", systemImage: "trash", role: .destructive) { forget(bookmark, song) }
                        }
                        .swipeActions {
                            Button("player.bookmark.forget", systemImage: "trash", role: .destructive) { forget(bookmark, song) }
                            Button("player.bookmark.name", systemImage: "pencil") { name(bookmark) }
                        }
                    }
                }
            }
            .navigationTitle("player.marks")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) {
                    Button(role: .close) { dismiss() }
                }
            }
            .task(id: song) { read(song) }
            .alert("player.bookmark.name.title", isPresented: Binding(
                get: { naming != nil },
                set: { if !$0 { naming = nil } }
            )) {
                TextField("player.bookmark.name", text: $typed)
                Button("common.save") { save(song) }
                Button("common.cancel", role: .cancel) { naming = nil }
            } message: {
                Text("player.bookmark.name.blank")
            }
        }
    }

    private func read(_ song: UInt64?) {
        guard let song else {
            bookmarks = []
            return
        }
        library.bookmarks(of: song) { bookmarks = $0 }
    }

    private func name(_ bookmark: Bookmark) {
        typed = bookmark.name ?? ""
        naming = bookmark
    }

    private func save(_ song: UInt64?) {
        guard let bookmark = naming else { return }
        naming = nil
        library.renameBookmark(bookmark.id, to: Looping.nameKept(typed)) { read(song) }
    }

    private func forget(_ bookmark: Bookmark, _ song: UInt64?) {
        library.forgetBookmark(bookmark.id) { read(song) }
    }
}

struct LoopSection: View {
    @Environment(Library.self) private var library
    let looped: LoopedPassage?
    let enabled: Bool

    var body: some View {
        Section {
            if let looped {
                Text(Looping.reading(looped))
            } else {
                Text("player.loop.none")
                    .foregroundStyle(Color.quiet)
            }
            Button("player.loop.from-here", systemImage: "arrow.right.to.line") { library.loopFromHere() }
                .disabled(!enabled)
            Button("player.loop.to-here", systemImage: "arrow.left.to.line") { library.loopToHere() }
                .disabled(!enabled)
            if let looped {
                LoopNudges(
                    side: .start,
                    label: LocalizedStringKey("player.loop.start"),
                    earlier: LocalizedStringKey("player.loop.start.earlier"),
                    later: LocalizedStringKey("player.loop.start.later")
                )
                if looped.endMs != nil {
                    LoopNudges(
                        side: .end,
                        label: LocalizedStringKey("player.loop.end"),
                        earlier: LocalizedStringKey("player.loop.end.earlier"),
                        later: LocalizedStringKey("player.loop.end.later")
                    )
                }
                Button("player.loop.clear", systemImage: "xmark.circle", role: .destructive) { library.clearLoop() }
            }
        } header: {
            Text("player.loop")
        }
    }
}

struct LoopNudges: View {
    @Environment(Library.self) private var library
    let side: LoopSide
    let label: LocalizedStringKey
    let earlier: LocalizedStringKey
    let later: LocalizedStringKey

    var body: some View {
        HStack {
            Text(label)
            Spacer()
            Button { library.nudgeLoop(side, .earlier) } label: {
                Image(systemName: "chevron.backward")
                    .frame(minWidth: 44, minHeight: 44)
            }
            .accessibilityLabel(earlier)
            Button { library.nudgeLoop(side, .later) } label: {
                Image(systemName: "chevron.forward")
                    .frame(minWidth: 44, minHeight: 44)
            }
            .accessibilityLabel(later)
        }
        .buttonStyle(.borderless)
    }
}

struct LoopReading: View {
    @Environment(Library.self) private var library
    @Environment(Navigation.self) private var navigation

    var body: some View {
        if let looped = library.looped {
            Button {
                navigation.marks = true
            } label: {
                Label(Looping.span(looped), systemImage: "repeat")
                    .font(.footnote.monospacedDigit())
                    .nowPlayingInk()
            }
            .buttonStyle(.plain)
            .accessibilityLabel("player.marks")
            .accessibilityValue(Looping.reading(looped))
            .accessibilityHint("player.loop.hint")
        }
    }
}

struct LoopMarks: View {
    private static let edge: CGFloat = 3
    private static let seenThrough = 0.55

    let band: LoopBand

    var body: some View {
        let worn = Color.worn
        Canvas { context, size in
            let start = band.from * size.width
            let end = (band.to ?? band.from) * size.width
            let tint = GraphicsContext.Shading.color(worn)
            context.fill(
                Path(CGRect(x: start, y: 0, width: max(end - start, 0), height: size.height)),
                with: .color(worn.opacity(Self.seenThrough))
            )
            context.fill(Path(CGRect(x: start, y: 0, width: Self.edge, height: size.height)), with: tint)
            if band.to != nil {
                context.fill(Path(CGRect(x: end - Self.edge, y: 0, width: Self.edge, height: size.height)), with: tint)
            }
        }
        .allowsHitTesting(false)
        .accessibilityHidden(true)
    }
}
