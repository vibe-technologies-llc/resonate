import ResonateLogic
import ResonateNative
import SwiftUI

struct SearchTab: View {
    @Environment(Library.self) private var library

    var body: some View {
        @Bindable var search = library.tabSearch
        SearchTabContent(search: search)
            .searchable(text: $search.text, prompt: "search.prompt")
            .textInputAutocapitalization(.never)
            .autocorrectionDisabled()
            .onSubmit(of: .search) {
                if !OnlineAsked.isLink(search.query) { search.remember() }
            }
            .navigationTitle("search.title")
            .toolbar {
                ToolbarItem(placement: .topBarTrailing) {
                    DownloadsButton()
                }
            }
    }
}

private struct SearchTabContent: View {
    @Environment(Library.self) private var library
    @State private var seeAll: SearchScope?
    @State private var onlineSeeAll: OnlineSeeAll?
    @State private var actions = OnlineSongActions()
    let search: SearchModel

    var body: some View {
        let query = search.query
        let link = OnlineAsked.isLink(query)
        let online = library.features.online

        List {
            Group {
                if query.isEmpty {
                    SearchStart(search: search, choose: { search.text = $0 })
                } else {
                    if !link {
                        Section {
                            SearchHeading(title: said("search.heading.library"), first: true)
                            LibraryFindings(search: search, seeAll: $seeAll, chosen: stowKeyboard)
                                .equatable()
                        }
                        .listSectionSeparator(.hidden)
                    }
                    if link {
                        SearchHeading(title: said("search.heading.online"), first: true)
                        if online {
                            OnlineSearchContent(actions: $actions, seeAll: $onlineSeeAll)
                        } else {
                            OnlineOffRow()
                        }
                    } else {
                        Section {
                            SearchHeading(title: said("search.heading.online"), first: false)
                            if online {
                                OnlineSearchContent(actions: $actions, seeAll: $onlineSeeAll)
                            } else {
                                OnlineOffRow()
                            }
                        }
                        .listSectionSeparator(.hidden)
                    }
                }
            }
            .themedRows()
        }
        .listStyle(.plain)
        .scrollDismissesKeyboard(.interactively)
        .navigationDestination(item: $seeAll) { LibrarySearchPage(scope: $0) }
        .navigationDestination(item: $onlineSeeAll) { page in
            switch page {
            case .songs(let songs): OnlineSongsPage(songs: songs)
            case .albums(let albums): OnlineAlbumsPage(albums: albums)
            case .artists(let artists): OnlineArtistsPage(artists: artists)
            }
        }
        .onlineSongActions($actions)
        .onAppear { search.recallRecents() }
        .onChange(of: query, initial: true) { _, query in library.features.onlineQuery = query }
    }

    private func stowKeyboard() {
        Keyboard.stow()
    }
}

struct SearchHeading: View {
    let title: String
    var first = false

    var body: some View {
        Text(title)
            .font(.title3.weight(.bold))
            .listRowInsets(EdgeInsets(top: first ? 8 : 20, leading: 16, bottom: 2, trailing: 16))
            .listRowSeparator(.hidden)
            .environment(\.defaultMinListRowHeight, 1)
            .accessibilityAddTraits(.isHeader)
    }
}

struct OnlineOffRow: View {
    @Environment(Navigation.self) private var navigation

    var body: some View {
        Button { navigation.tab = .settings } label: {
            HStack {
                Label("search.online-off", systemImage: "globe")
                    .foregroundStyle(.secondary)
                Spacer(minLength: 0)
                Image(systemName: "chevron.forward")
                    .font(.footnote.weight(.semibold))
                    .foregroundStyle(.secondary)
                    .accessibilityHidden(true)
            }
            .contentShape(.rect)
        }
        .buttonStyle(.plain)
        .listRowSeparator(.hidden)
        .accessibilityHint("search.online-off.hint")
    }
}

private struct SearchStart: View {
    let search: SearchModel
    let choose: (String) -> Void

    var body: some View {
        SearchBrowse()
        if !search.recents.isEmpty {
            Section {
                ForEach(search.recents, id: \.self) { recent in
                    Button { choose(recent) } label: {
                        Label {
                            Text(recent).foregroundStyle(.primary)
                        } icon: {
                            Image(systemName: "clock.arrow.circlepath").foregroundStyle(.secondary).accessibilityHidden(true)
                        }
                        .frame(maxWidth: .infinity, alignment: .leading)
                        .contentShape(.rect)
                    }
                    .buttonStyle(.plain)
                }
            } header: {
                HStack {
                    Text("search.recents")
                    Spacer()
                    Button { search.forgetRecents() } label: {
                        Text("search.recents.clear-short").touchTarget()
                    }
                    .font(.subheadline)
                    .textCase(nil)
                }
            }
        }
    }
}

private struct SearchBrowse: View {
    @Environment(\.dynamicTypeSize) private var typeSize
    @ScaledMetric(relativeTo: .subheadline) private var tileWidth: CGFloat = 146

    var body: some View {
        let columns = typeSize.isAccessibilitySize ? GridItem(.flexible()) : GridItem(.adaptive(minimum: tileWidth), spacing: 8)
        Section("search.browse") {
            LazyVGrid(columns: [columns], spacing: 8) {
                shortcut(said("favourites.title"), symbol: "heart", destination: .favourites)
                ForEach(SuggestedMix.searchBrowse) { mix in
                    shortcut(mix.title, symbol: mix.mark, destination: .mix(mix.id))
                }
                shortcut(said("wanted.title"), symbol: "bookmark", destination: .wanted)
            }
            .frame(maxWidth: 560)
            .frame(maxWidth: .infinity, alignment: .leading)
            .listRowSeparator(.hidden)
        }
    }

    private func shortcut(_ title: String, symbol: String, destination: Destination) -> some View {
        NavigationLink(value: destination) {
            HStack(spacing: 8) {
                Image(systemName: symbol)
                    .foregroundStyle(Color.worn)
                    .accessibilityHidden(true)
                Text(title)
                    .foregroundStyle(.primary)
            }
            .font(.subheadline.weight(.semibold))
            .padding(.horizontal, 12)
            .padding(.vertical, 10)
            .frame(maxWidth: .infinity, minHeight: 48, alignment: .leading)
            .background(Color.cardGroundOnAPlainPage, in: .rect(cornerRadius: 12))
            .contentShape(.rect(cornerRadius: 12))
        }
        .buttonStyle(.plain)
        .navigationLinkIndicatorVisibility(.hidden)
        .simultaneousGesture(TapGesture().onEnded { Keyboard.stow() })
    }
}

struct LibraryFindings: View, Equatable {
    let search: SearchModel
    @Binding var seeAll: SearchScope?
    let chosen: () -> Void
    private let searched: ObjectIdentifier

    init(search: SearchModel, seeAll: Binding<SearchScope?>, chosen: @escaping () -> Void) {
        self.search = search
        _seeAll = seeAll
        self.chosen = chosen
        searched = ObjectIdentifier(search)
    }

    nonisolated static func == (shown: LibraryFindings, other: LibraryFindings) -> Bool {
        shown.searched == other.searched
    }

    var body: some View {
        if search.matchedNothing {
            if let meant = search.found.didYouMean {
                Button { search.text = meant } label: {
                    Label {
                        Text(NothingFound.meaning(meant))
                    } icon: {
                        Image(systemName: "text.magnifyingglass")
                            .accessibilityHidden(true)
                    }
                }
            }
            Text(said("search.library.nothing", said("common.quoted", search.answered)))
                .foregroundStyle(.secondary)
                .listRowSeparator(.hidden)
                .announced(said("search.library.nothing", search.answered))
        } else {
            SearchResults(
                search: search,
                scope: Binding(get: { .top }, set: { seeAll = $0 }),
                chosen: chosen
            )
            .equatable()
        }
    }
}

struct LibrarySearchPage: View {
    @Environment(Library.self) private var library
    let scope: SearchScope

    var body: some View {
        List {
            SearchResults(search: library.tabSearch, scope: .constant(scope)).equatable().themedRows()
        }
        .listStyle(.plain)
        .navigationTitle(scope.label)
    }
}
