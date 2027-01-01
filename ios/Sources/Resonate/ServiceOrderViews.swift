import ResonateLogic
import ResonateNative
import SwiftUI

struct RankedRow: View {
    @ScaledMetric(relativeTo: .body) private var column: CGFloat = 28
    let title: String
    let detail: String
    let rank: Int
    let count: Int

    var body: some View {
        HStack(spacing: 14) {
            Text("\(rank + 1)")
                .font(.body.weight(.semibold).monospacedDigit())
                .foregroundStyle(Color.quiet)
                .frame(minWidth: column)
                .accessibilityHidden(true)
            VStack(alignment: .leading, spacing: 2) {
                Text(title).titleLines(2)
                Text(detail).font(.subheadline).foregroundStyle(Color.quiet).titleLines(2)
            }
            Spacer(minLength: 0)
            Image(systemName: "line.3.horizontal")
                .foregroundStyle(Color.quiet)
                .accessibilityHidden(true)
        }
        .contentShape(.rect)
        .accessibilityElement(children: .combine)
        .accessibilityValue(said("ranking.place", rank + 1, count))
    }
}

struct RankMoves: ViewModifier {
    let rank: Int
    let count: Int
    var removal: RankRemoval?
    let move: (Int) -> Void

    func body(content: Content) -> some View {
        content
            .contextMenu { choices }
            .accessibilityActions { choices }
    }

    @ViewBuilder
    private var choices: some View {
        if let above = RankMove.up.landing(from: rank, among: count) {
            Button("ranking.move-up", systemImage: "arrow.up") { move(above) }
        }
        if let below = RankMove.down.landing(from: rank, among: count) {
            Button("ranking.move-down", systemImage: "arrow.down") { move(below) }
        }
        if let removal {
            Button(removal.title, systemImage: "minus.circle", role: .destructive, action: removal.remove)
        }
    }
}

struct RankRemoval {
    let title: String
    let remove: () -> Void
}

struct ProviderOrderView: View {
    @Environment(Library.self) private var library

    var body: some View {
        let features = library.features
        let services = features.orders.ranked(features.serviceBackends)
        ThemedList {
            Section {
                if services.isEmpty {
                    Text("provider-order.unread").foregroundStyle(Color.quiet)
                }
                ForEach(Array(services.enumerated()), id: \.element.scheme) { rank, service in
                    let use = ServiceUse.of(service, chosen: features.serviceRoles, providers: features.providers)
                    NavigationLink {
                        ServicePage(scheme: service.scheme).modifier(ThemedPage())
                    } label: {
                        RankedRow(title: service.title, detail: use.title, rank: rank, count: services.count)
                    }
                    .accessibilityHint(said(use == .notSetUp ? "ranking.sign-in.hint" : "ranking.open.hint"))
                    .modifier(RankMoves(rank: rank, count: services.count) { move(service.scheme, onto: $0) })
                }
                .onMove { offsets, gap in
                    guard let from = offsets.first,
                        let landing = RankMove.landing(dragged: from, before: gap, among: services.count)
                    else { return }
                    move(services[from].scheme, onto: landing)
                }
            } footer: {
                Text("provider-order.footer")
            }
            if !features.orders.providersAreAsBuilt {
                Section {
                    Button("ranking.put-back", systemImage: "arrow.uturn.backward") {
                        features.rankProviders { $0.putProvidersBack() }
                    }
                }
            }
        }
        .navigationTitle("settings.provider-order.title")
    }

    private func move(_ scheme: String, onto rank: Int) {
        library.features.rankProviders { $0.moveProvider(scheme, onto: rank) }
    }
}

struct ServicePage: View {
    @Environment(Library.self) private var library
    let scheme: String

    var body: some View {
        let features = library.features
        let provider = MusicProvider.settingUp(scheme)
        if provider == .appleMusic {
            AppleMusicView()
        } else {
            ThemedForm {
                if let provider {
                    ProviderSection(saved: features.providers.account(provider), on: features.providers.isOn(provider))
                }
                ServiceRoleToggles(scheme: scheme)
            }
            .navigationTitle(title(provider))
        }
    }

    private func title(_ provider: MusicProvider?) -> String {
        library.features.serviceBackends.first { $0.scheme == scheme }?.title ?? provider?.title ?? scheme
    }
}

struct ServiceRoleToggles: View {
    @Environment(Library.self) private var library
    let scheme: String

    var body: some View {
        let features = library.features
        if let service = features.serviceBackends.first(where: { $0.scheme == scheme }), service.setUp {
            Section("providers.roles.title") {
                ForEach(service.roles) { role in
                    ServiceRoleToggle(role: role, service: service)
                }
            }
        }
    }
}

struct ServiceRoleToggle: View {
    @Environment(Library.self) private var library
    let role: ServiceRole
    let service: ServiceBackend

    var body: some View {
        let features = library.features
        Toggle(isOn: Binding(
            get: { features.serviceRoles.isOn(role, of: service.scheme) },
            set: { features.turn(role, of: service.scheme, on: $0) }
        )) {
            ExplainedChoice(title: role.title(of: service.title), explanation: role.explanation)
        }
    }
}

struct SearchOrderView: View {
    @Environment(Library.self) private var library

    var body: some View {
        let features = library.features
        let asked = features.orders.asked(among: features.searchPlaces)
        let leftOut = features.orders.leftOut(among: features.searchPlaces)
        ThemedList {
            Section {
                if asked.isEmpty {
                    Text(said(features.searchPlaces.isEmpty ? "provider-order.unread" : "search-order.nobody"))
                        .foregroundStyle(Color.quiet)
                }
                ForEach(Array(asked.enumerated()), id: \.element.source) { rank, place in
                    let removal = RankRemoval(title: said("search-order.remove", place.title)) {
                        features.rankSearch { $0.removeSource(place.source) }
                    }
                    SearchPlaceRow(place: place) {
                        RankedRow(title: place.title, detail: place.standing(at: rank), rank: rank, count: asked.count)
                    }
                    .modifier(RankMoves(rank: rank, count: asked.count, removal: removal) { move(place.source, onto: $0) })
                    .swipeActions(edge: .trailing) {
                        Button("common.remove", systemImage: "minus.circle", role: .destructive, action: removal.remove)
                            .tint(.red)
                    }
                }
                .onMove { offsets, gap in
                    guard let from = offsets.first,
                        let landing = RankMove.landing(dragged: from, before: gap, among: asked.count)
                    else { return }
                    move(asked[from].source, onto: landing)
                }
            } header: {
                Text("search-order.asked")
            } footer: {
                Text("search-order.footer")
            }
            if !leftOut.isEmpty {
                Section("search-order.left-out") {
                    ForEach(leftOut, id: \.source) { place in
                        HStack(spacing: 12) {
                            SearchPlaceRow(place: place) {
                                VStack(alignment: .leading, spacing: 2) {
                                    Text(place.title).titleLines(2)
                                    Text(place.standing(at: nil)).font(.subheadline).foregroundStyle(Color.quiet).titleLines(2)
                                }
                                .frame(maxWidth: .infinity, alignment: .leading)
                                .accessibilityElement(children: .combine)
                            }
                            Button {
                                features.rankSearch { $0.addSource(place.source) }
                            } label: {
                                Image(systemName: "plus.circle").font(.title3).touchTarget().buttonShape()
                            }
                            .buttonStyle(.borderless)
                            .accessibilityLabel(said("search-order.add", place.title))
                        }
                    }
                }
            }
            if !features.orders.searchIsAsBuilt {
                Section {
                    Button("ranking.put-back", systemImage: "arrow.uturn.backward") {
                        features.rankSearch { $0.putSearchBack() }
                    }
                }
            }
        }
        .navigationTitle("settings.search-order.title")
    }

    private func move(_ source: String, onto rank: Int) {
        library.features.rankSearch { $0.moveSource(source, onto: rank) }
    }
}

private struct SearchPlaceRow<Label: View>: View {
    let place: SearchPlace
    @ViewBuilder let label: Label

    var body: some View {
        if place.isMusicBrainz {
            label
        } else {
            NavigationLink {
                ServicePage(scheme: place.source).modifier(ThemedPage())
            } label: {
                label
            }
            .accessibilityHint(said(place.answers == .withoutAnAccount ? "ranking.sign-in.hint" : "ranking.open.hint"))
        }
    }
}
