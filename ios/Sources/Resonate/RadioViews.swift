import ResonateLogic
import ResonateNative
import SwiftUI

struct LiveMark: View {
    var body: some View {
        HStack(spacing: 5) {
            Image(systemName: "dot.radiowaves.left.and.right").accessibilityHidden(true)
            Text("radio.live")
        }
        .font(.caption.weight(.semibold))
        .foregroundStyle(Color.wornInk)
        .padding(.horizontal, 10)
        .padding(.vertical, 4)
        .background(Color.worn, in: .capsule)
        .fixedSize()
        .accessibilityElement(children: .combine)
    }
}

struct StartStationButton: View {
    @Environment(Library.self) private var library
    let uri: String

    var body: some View {
        if library.native?.startsAStation(uri: uri) == true {
            Button("radio.start", systemImage: "dot.radiowaves.left.and.right") { library.startStation(from: uri) }
        }
    }
}

struct RadioView: View {
    @Environment(Library.self) private var library
    @State private var chosen: String?
    @State private var reading = ReadFrom<RadioShelves>()

    var body: some View {
        let features = library.features
        let services = features.served.radios
        let service = services.first { $0.scheme == chosen } ?? services.first
        ThemedList {
            if services.count > 1 {
                Section {
                    Picker("server.service", selection: Binding(get: { service?.scheme ?? "" }, set: { chosen = $0 })) {
                        ForEach(services, id: \.scheme) { offered in
                            Text(offered.title).tag(offered.scheme)
                        }
                    }
                    .pickerStyle(.segmented)
                    .labelsHidden()
                }
            }
            if let service {
                shelves(of: service.scheme)
            } else if features.online, features.serviceBackends.isEmpty {
                ProgressView().accessibilityLabel("common.loading").frame(maxWidth: .infinity)
            } else {
                Text("radio.none").foregroundStyle(Color.quiet)
            }
        }
        .navigationTitle("radio.title")
        .refreshable { if let service { await load(service.scheme) } }
        .task(id: ServedPageLoad(service: service?.scheme ?? "", words: "", generation: features.servedGeneration)) {
            if let service { await load(service.scheme) }
        }
    }

    @ViewBuilder
    private func shelves(of service: String) -> some View {
        switch reading.standing {
        case .reading:
            ProgressView().accessibilityLabel("common.loading").frame(maxWidth: .infinity)
        case .unreached(let sentence):
            ReadFailure(text: sentence) { Task { await load(service) } }
        case .read(let radio) where radio.isEmpty:
            Text("radio.empty").foregroundStyle(Color.quiet)
        case .read(let radio):
            ForEach(radio.filled) { shelf in
                SearchSubheader(title: shelf.title, more: false, first: shelf == radio.filled.first) {}
                StationShelf(stations: shelf.stations(of: radio))
            }
        }
    }

    private func load(_ service: String) async {
        let request = reading.ask(service)
        do {
            let radio = try await library.features.serverAnswer { try $0.servedRadio(service: service) }
            reading.land(radio, to: request)
        } catch {
            reading.fail(explained(error), to: request)
        }
    }
}

private struct StationShelf: View {
    @ScaledMetric(relativeTo: .subheadline) private var edge: CGFloat = 140
    let stations: [Station]

    var body: some View {
        Shelf(spacing: 14) {
            ForEach(stations, id: \.uri) { station in
                NavigationLink(value: Destination.served(ServedPlace(station))) {
                    VStack(alignment: .leading, spacing: 4) {
                        ServedCoverView(uri: station.uri, cover: nil, edge: edge, corner: 10)
                        SearchCardCaption(title: Text(station.name), detail: Text(station.tagline ?? ""))
                    }
                    .frame(width: edge, alignment: .leading)
                    .contentShape(.rect)
                }
                .buttonStyle(.plain)
                .accessibilityHint("radio.station.open.hint")
                .servedActions(station.uri, station: true)
            }
        }
        .listRowInsets(EdgeInsets(top: 8, leading: 0, bottom: 8, trailing: 0))
        .listRowSeparator(.hidden)
    }
}

struct StationView: View {
    @Environment(Library.self) private var library
    let place: ServedPlace
    @State private var reading = ReadFrom<StationPage>()

    var body: some View {
        let page = reading.value
        let uris = page?.songs.map(\.uri) ?? []
        List {
            ServedHeader(
                title: page?.station.name ?? place.name,
                subtitle: page?.station.tagline ?? place.artist,
                summary: page?.summary ?? "",
                playable: page?.playable == true,
                offersPlayback: library.features.served.plays(place.uri),
                play: { library.playStation(place.uri, songs: uris) },
                shuffle: nil
            ) { edge in
                ServedCoverView(uri: place.uri, cover: place.cover, edge: edge, corner: 0)
            }
            Group {
                switch reading.standing {
                case .reading:
                    ProgressView().accessibilityLabel("common.loading").frame(maxWidth: .infinity)
                case .unreached(let sentence):
                    ReadFailure(text: sentence) { Task { await load() } }
                case .read(let page) where !page.playable:
                    Text("radio.station.empty").foregroundStyle(Color.quiet)
                case .read(let page):
                    ForEach(Array(page.songs.enumerated()), id: \.offset) { index, song in
                        ServedSongRow(song: song, number: page.onAir ? nil : UInt32(index + 1), pictured: true) {
                            library.playStation(place.uri, songs: uris, at: index)
                        }
                    }
                }
            }
            .listRowBackground(Color.clear)
            .listRowSeparator(.hidden)
        }
        .listStyle(.plain)
        .scrollContentBackground(.hidden)
        .modifier(SleevePage(title: place.name))
        .task { if reading.value == nil { await load() } }
    }

    private func load() async {
        let uri = place.uri
        let request = reading.ask(uri)
        do {
            let page = try await library.features.serverAnswer { try $0.servedStation(uri: uri) }
            reading.land(page, to: request)
        } catch {
            reading.fail(explained(error), to: request)
        }
    }
}
