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
                } else if let invitation = search.invitation {
                    InvitationFound(search: search, kind: invitation)
                } else {
                    if !link {
                        Section {
                            SearchHeading(title: said("search.heading.library"), first: true)
                            LibraryFindings(search: search, seeAll: $seeAll, chosen: stowKeyboard)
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
            case .offeredSongs(let found): OfferedSongsPage(found: found)
            case .offeredAlbums(let albums): OfferedAlbumsPage(albums: albums)
            case .offeredArtists(let artists): OfferedArtistsPage(artists: artists)
            }
        }
        .onlineSongActions($actions)
        .onAppear { search.recallRecents() }
        .background { CatalogReading { await library.features.home.read() } }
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
            .font(.title2.weight(.bold))
            .listRowInsets(EdgeInsets(top: first ? 8 : 36, leading: 16, bottom: 2, trailing: 16))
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
                    .foregroundStyle(Color.quiet)
                Spacer(minLength: 0)
                Image(systemName: "chevron.forward")
                    .font(.footnote.weight(.semibold))
                    .foregroundStyle(Color.quiet)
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
        SearchHeading(title: said("search.browse"), first: true)
        LibraryPlaces()
        if !search.recents.isEmpty {
            Group {
                HStack(alignment: .firstTextBaseline) {
                    Text("search.recents").font(.title2.weight(.bold)).accessibilityAddTraits(.isHeader)
                    Spacer()
                    Button { search.forgetRecents() } label: {
                        Text("search.recents.clear-short").font(.subheadline.weight(.medium)).touchTarget()
                    }
                    .buttonStyle(.pressed)
                    .foregroundStyle(.tint)
                    .padding(.vertical, -10)
                }
                .listRowInsets(EdgeInsets(top: 32, leading: Measure.gutter, bottom: 6, trailing: Measure.gutter))
                .listRowSeparator(.hidden)
                ForEach(search.recents, id: \.self) { recent in
                    Button { choose(recent) } label: {
                        Label {
                            Text(recent).foregroundStyle(.primary)
                        } icon: {
                            Image(systemName: "clock.arrow.circlepath").foregroundStyle(Color.quiet).accessibilityHidden(true)
                        }
                        .frame(maxWidth: .infinity, alignment: .leading)
                        .contentShape(.rect)
                    }
                    .buttonStyle(.plain)
                    .listRowSeparator(.hidden)
                }
            }
        }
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
            Text(said("search.library.nothing", said("common.quoted", search.answered)))
                .foregroundStyle(Color.quiet)
                .listRowSeparator(.hidden)
                .announced(said("search.library.nothing", search.answered))
        } else {
            SearchResults(
                search: search,
                scope: Binding(get: { .top }, set: { seeAll = $0 }),
                chosen: chosen
            )
        }
    }
}

struct LibrarySearchPage: View {
    @Environment(Library.self) private var library
    let scope: SearchScope

    var body: some View {
        List {
            SearchResults(search: library.tabSearch, scope: .constant(scope)).themedRows()
        }
        .listStyle(.plain)
        .navigationTitle(scope.label)
    }
}
