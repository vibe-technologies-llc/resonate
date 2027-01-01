package org.resonate.android.lab

import android.content.Context
import android.graphics.Bitmap
import android.graphics.BitmapFactory
import androidx.compose.runtime.mutableStateOf
import java.time.LocalDate
import java.util.Base64
import java.util.Locale
import org.json.JSONArray
import org.json.JSONObject
import org.resonate.android.Pace
import org.resonate.android.RankedServices
import org.resonate.android.lyricsKey
import org.resonate.android.nativecore.AlbumHit
import org.resonate.android.nativecore.StationPage
import org.resonate.android.nativecore.StationKind
import org.resonate.android.nativecore.Station
import org.resonate.android.nativecore.ServiceBackend
import org.resonate.android.nativecore.ServedSong
import org.resonate.android.nativecore.ServedArtist
import org.resonate.android.nativecore.ServedAlbum
import org.resonate.android.nativecore.SearchStanding
import org.resonate.android.nativecore.SearchPlace
import org.resonate.android.nativecore.SearchFrom
import org.resonate.android.nativecore.SearchFound
import org.resonate.android.nativecore.SearchAnswers
import org.resonate.android.nativecore.RadioShelves
import org.resonate.android.nativecore.ExploreSong
import org.resonate.android.nativecore.ArtistHit
import org.resonate.android.nativecore.Bookmark
import org.resonate.android.nativecore.BuiltInTarget
import org.resonate.android.nativecore.ChannelFold
import org.resonate.android.nativecore.CrossfeedLevel
import org.resonate.android.nativecore.EqualiserBand
import org.resonate.android.nativecore.EqualiserCurve
import org.resonate.android.nativecore.EqualiserFilter
import org.resonate.android.nativecore.EqualiserLimits
import org.resonate.android.nativecore.EqualiserPreset
import org.resonate.android.nativecore.FiledSong
import org.resonate.android.nativecore.GainMode
import org.resonate.android.nativecore.HeardKey
import org.resonate.android.nativecore.IdenticalSongs
import org.resonate.android.nativecore.Inspector
import org.resonate.android.nativecore.LibraryBreakdown
import org.resonate.android.nativecore.LibrarySearch
import org.resonate.android.nativecore.LibraryShare
import org.resonate.android.nativecore.LibraryStatistics
import org.resonate.android.nativecore.ListenedOnDay
import org.resonate.android.nativecore.ListenedTo
import org.resonate.android.nativecore.ListeningDetail
import org.resonate.android.nativecore.ListeningParty
import org.resonate.android.nativecore.LoopedPassage
import org.resonate.android.nativecore.LossyRestoration
import org.resonate.android.nativecore.LyricDetail
import org.resonate.android.nativecore.LyricFrame
import org.resonate.android.nativecore.LyricReads
import org.resonate.android.nativecore.LyricRow
import org.resonate.android.nativecore.LyricSheet
import org.resonate.android.nativecore.LyricTiming
import org.resonate.android.nativecore.MeasurementOffers
import org.resonate.android.nativecore.MixAccent
import org.resonate.android.nativecore.MixAccents
import org.resonate.android.nativecore.MusicPlaylist
import org.resonate.android.nativecore.OrganisePlan
import org.resonate.android.nativecore.OutputPath
import org.resonate.android.nativecore.PartyChatLine
import org.resonate.android.nativecore.PartyConnection
import org.resonate.android.nativecore.PartyFollowing
import org.resonate.android.nativecore.PartyReactionKind
import org.resonate.android.nativecore.PartyRequest
import org.resonate.android.nativecore.PartySaying
import org.resonate.android.nativecore.PlaybackPreferences
import org.resonate.android.nativecore.PlayerZone
import org.resonate.android.nativecore.ResamplingPhase
import org.resonate.android.nativecore.ResamplingQuality
import org.resonate.android.nativecore.RouteKind
import org.resonate.android.nativecore.SavedSearch
import org.resonate.android.nativecore.SearchColumn
import org.resonate.android.nativecore.SearchOrder
import org.resonate.android.nativecore.SearchSong
import org.resonate.android.nativecore.ShuffleStyle
import org.resonate.android.nativecore.SignalFormat
import org.resonate.android.nativecore.SignalMode
import org.resonate.android.nativecore.SignalPath
import org.resonate.android.nativecore.SignalRoute
import org.resonate.android.nativecore.SignalSource
import org.resonate.android.nativecore.Polarity
import org.resonate.android.nativecore.SignalBalance
import org.resonate.android.nativecore.SignalStage
import org.resonate.android.nativecore.SizedSong
import org.resonate.android.nativecore.SongFeel
import org.resonate.android.nativecore.SpeakerLimits
import org.resonate.android.nativecore.SpeedHold
import org.resonate.android.nativecore.SuggestedList
import org.resonate.android.nativecore.SuggestionReason
import org.resonate.android.nativecore.SuggestionShelf
import org.resonate.android.nativecore.SungOffer
import org.resonate.android.nativecore.SyncControl
import org.resonate.android.nativecore.SyncControlChoice
import org.resonate.android.nativecore.SyncControlOffered
import org.resonate.android.nativecore.TestedSetting
import org.resonate.android.nativecore.TextRange
import org.resonate.android.nativecore.TogetherPerson
import org.resonate.android.nativecore.Track
import org.resonate.android.nativecore.Transport
import org.resonate.android.nativecore.WantedSong
import org.resonate.android.nativecore.WrappedBar
import org.resonate.android.nativecore.WrappedRow
import org.resonate.android.nativecore.WrappedSlide
import org.resonate.android.nativecore.WrappedYear
import org.resonate.android.ui.components.HeldCovers
import org.resonate.android.ui.home.HeardAlbum
import org.resonate.android.ui.home.ListeningGlance
import org.resonate.android.ui.home.PlayedArtist
import org.resonate.android.ui.library.AlbumPage
import org.resonate.android.ui.library.AlbumScreenState
import org.resonate.android.ui.library.ArtistPage
import org.resonate.android.ui.library.ArtistScreenState
import org.resonate.android.ui.library.Loaded
import org.resonate.android.ui.library.PlaylistScreenState
import org.resonate.android.ui.library.playlistEntries
import org.resonate.android.ui.player.SpeedState
import org.resonate.android.ui.search.LibraryAnswer
import org.resonate.android.ui.search.Lit
import org.resonate.android.ui.search.litRanges
import org.resonate.android.ui.tools.LyricsState

class LabQueue(val tracks: List<Track>, val row: Int, val positionMs: Long, val playing: Boolean) {
    val current: Track?
        get() = tracks.getOrNull(row)

    val next: Track?
        get() = tracks.getOrNull(row + 1)
}

class LabCollectionPages(
    val album: AlbumScreenState,
    val artist: ArtistScreenState,
    val playlist: PlaylistScreenState,
)

class LabHome(
    val played: List<HeardAlbum>,
    val recent: List<AlbumHit>,
    val mixes: List<SuggestedList>,
    val artists: List<PlayedArtist>,
    val heard: ListeningGlance.Heard,
    val day: LocalDate,
)

class LabEqualiser(
    val limits: EqualiserLimits,
    val frequencies: List<Float>,
    val presets: List<EqualiserPreset>,
    val shown: EqualiserPreset,
    val response: List<Float>,
)

class LabListeningTest(val lengths: List<UInt>, val resampling: TestedSetting.Resampling)

class LabStatistics(
    val totals: LibraryStatistics,
    val detail: ListeningDetail,
    val breakdown: LibraryBreakdown,
)

class LabSongPages(
    val favourites: List<Track>,
    val mix: LabSuggestedPage,
    val inspector: Inspector,
    val identical: List<IdenticalSongs>,
    val organise: LabOrganise,
)

class LabSuggestedPage(
    val name: String,
    val detail: String,
    val tracks: List<Track>,
    val covers: List<ULong>,
)

class LabOrganise(val rootId: String, val layout: String, val plan: OrganisePlan)

class LabRadio(val service: String, val shelves: RadioShelves, val pages: List<StationPage>)

class LabSearchBeyond(val text: String, val asking: SearchFrom, val steps: List<SearchFound>)

class LabServices(val radio: LabRadio, val searchBeyond: LabSearchBeyond, val ranked: RankedServices)

class LabScene(
    val name: String,
    val language: String,
    val rightToLeft: Boolean,
    val online: Boolean,
    val songs: Int,
    val favourites: Int,
    val library: List<Track>,
    val albumCount: Int,
    val albums: List<AlbumHit>,
    val artistCount: Int,
    val artists: List<ArtistHit>,
    val playlists: List<MusicPlaylist>,
    val statistics: LabStatistics,
    val suggestions: List<SuggestedList>,
    val largest: List<SizedSong>,
    val wanted: List<WantedSong>,
    val collectionPages: LabCollectionPages?,
    val songPages: LabSongPages?,
    val wrapped: WrappedYear?,
    val home: LabHome,
    val search: LibraryAnswer?,
    val queue: LabQueue?,
    val lyrics: LyricsState?,
    val zones: List<PlayerZone>,
    val speed: SpeedState,
    val looped: LoopedPassage?,
    val bookmarks: List<Bookmark>,
    val signalPath: SignalPath?,
    val covers: HeldCovers,
    val preferences: PlaybackPreferences,
    val failure: String?,
    val party: ListeningParty?,
    val equaliser: LabEqualiser,
    val measurementOffers: MeasurementOffers,
    val speakerLimits: SpeakerLimits,
    val listeningTest: LabListeningTest,
    val syncControl: SyncControlOffered,
    val services: LabServices?,
) {
    companion object {
        val NAMES =
            listOf(
                "empty",
                "huge-library",
                "long-titles",
                "hebrew-rtl",
                "playing-with-lyrics",
                "offline",
                "errors",
                "party-guest",
            )

        fun read(context: Context, name: String): LabScene =
            context.assets.open("lab/$name.json").bufferedReader().use { parsed(it.readText()) }

        fun parsed(text: String): LabScene {
            val scene = JSONObject(text)
            val queue = scene.optJSONObject("queue")?.queue()
            val online = scene.getBoolean("online")
            val search = scene.optJSONObject("search")
            return LabScene(
                name = scene.getString("scene"),
                language = scene.getString("language"),
                rightToLeft = scene.getBoolean("rightToLeft"),
                online = online,
                songs = scene.getInt("songs"),
                favourites = scene.getInt("favourites"),
                library = scene.getJSONArray("library").tracks(),
                albumCount = scene.getInt("albumCount"),
                albums = scene.getJSONArray("albums").albums(),
                artistCount = scene.getInt("artistCount"),
                artists = scene.getJSONArray("artists").artists(),
                playlists = scene.getJSONArray("playlists").playlists(),
                statistics = scene.getJSONObject("statistics").statistics(),
                suggestions = scene.getJSONArray("suggestions").mixes(),
                largest = scene.getJSONArray("largest").sizedSongs(),
                wanted = scene.getJSONArray("wanted").wantedSongs(),
                collectionPages = scene.optJSONObject("collectionPages")?.collectionPages(queue?.current?.id, online),
                songPages = scene.optJSONObject("songPages")?.songPages(),
                wrapped = scene.optJSONObject("wrapped")?.wrapped(),
                home = scene.getJSONObject("home").home(),
                search = search?.searchAnswer(),
                queue = queue,
                lyrics = queue?.let { scene.optJSONObject("lyrics")?.lyrics(it, online) },
                zones = scene.getJSONArray("zones").zones(),
                speed = scene.getJSONObject("speed").speed(),
                looped = scene.optJSONObject("looped")?.looped(),
                bookmarks = scene.getJSONArray("bookmarks").bookmarks(),
                signalPath = scene.optJSONObject("signalPath")?.signalPath(),
                covers =
                    covers(
                        scene.getJSONArray("covers"),
                        scene.getJSONObject("coverOf"),
                        scene.optJSONObject("services")?.getJSONObject("radio")?.getJSONObject("covers"),
                    ),
                preferences = scene.getJSONObject("preferences").preferences(),
                failure = scene.text("failure"),
                party = scene.optJSONObject("party")?.party(),
                equaliser = scene.getJSONObject("equaliser").equaliser(),
                measurementOffers = scene.getJSONObject("measurementOffers").measurementOffers(),
                speakerLimits = scene.getJSONObject("speakerLimits").speakerLimits(),
                listeningTest = scene.getJSONObject("listeningTest").listeningTest(),
                syncControl = scene.getJSONObject("syncControl").syncControl(),
                services = scene.optJSONObject("services")?.services(),
            )
        }

        private fun JSONObject.services(): LabServices {
            val radio = getJSONObject("radio")
            val beyond = getJSONObject("searchBeyond")
            val rankings = getJSONObject("rankings")
            return LabServices(
                radio =
                    LabRadio(
                        service = radio.getString("service"),
                        shelves =
                            RadioShelves(
                                live = radio.each("live") { it.station() },
                                stations = radio.each("stations") { it.station() },
                                shows = radio.each("shows") { it.station() },
                            ),
                        pages =
                            radio.each("pages") { page ->
                                StationPage(
                                    page.getJSONObject("station").station(),
                                    page.named<StationKind>("kind"),
                                    page.each("songs") { it.servedSong() },
                                )
                            },
                    ),
                searchBeyond =
                    LabSearchBeyond(
                        beyond.getString("text"),
                        beyond.getJSONObject("asking").searchFrom(),
                        beyond.each("steps") { it.searchFound() },
                    ),
                ranked =
                    RankedServices(
                        rankings.each("providers") { it.serviceBackend() },
                        rankings.each("searchPlaces") { it.searchPlace() },
                    ),
            )
        }

        private fun JSONObject.station() = Station(getString("uri"), getString("name"), text("tagline"))

        private fun JSONObject.searchFrom() = SearchFrom(getString("source"), getString("title"))

        private fun JSONObject.searchFound() =
            SearchFound(
                answeredBy = getJSONObject("answeredBy").searchFrom(),
                standing = named<SearchStanding>("standing"),
                songs = emptyList(),
                albums = emptyList(),
                artists = emptyList(),
                offeredSongs = each("offeredSongs") { it.offeredSong() },
                offeredAlbums = each("offeredAlbums") { it.servedAlbum() },
                offeredArtists = each("offeredArtists") { it.servedArtist() },
                unreached = each("unreached") { it.searchFrom() },
                refusal = text("refusal"),
                asking = optJSONObject("asking")?.searchFrom(),
            )

        private fun JSONObject.offeredSong(): ExploreSong {
            val song = getJSONObject("song").servedSong()
            return ExploreSong(
                song = song,
                service = getString("service"),
                downloads = getBoolean("downloads"),
                download =
                    SearchSong(
                        recording = "",
                        title = song.title,
                        artist = song.artist.orEmpty(),
                        album = song.album.orEmpty(),
                        durationMs = song.durationMs,
                        isrcs = emptyList(),
                        held = getBoolean("held"),
                        served = song.uri,
                    ),
            )
        }

        private fun JSONObject.servedSong() =
            ServedSong(
                uri = getString("uri"),
                title = getString("title"),
                artist = text("artist"),
                album = text("album"),
                track = if (isNull("track")) null else getInt("track").toUInt(),
                durationMs = if (isNull("durationMs")) null else getLong("durationMs").toULong(),
                format = text("format"),
                cover = text("cover"),
                favourite = if (isNull("favourite")) null else getBoolean("favourite"),
                explicit = getBoolean("explicit"),
                live = getBoolean("live"),
                downloads = getBoolean("downloads"),
            )

        private fun JSONObject.servedAlbum() =
            ServedAlbum(
                uri = getString("uri"),
                name = getString("name"),
                artist = text("artist"),
                year = if (isNull("year")) null else getInt("year").toUShort(),
                songs = if (isNull("songs")) null else getInt("songs").toUInt(),
                cover = text("cover"),
                explicit = getBoolean("explicit"),
                station = getBoolean("station"),
            )

        private fun JSONObject.servedArtist() =
            ServedArtist(
                uri = getString("uri"),
                name = getString("name"),
                albums = if (isNull("albums")) null else getInt("albums").toUInt(),
                cover = text("cover"),
            )

        private fun JSONObject.serviceBackend() =
            ServiceBackend(
                scheme = getString("scheme"),
                title = getString("title"),
                offersStream = getBoolean("offersStream"),
                offersDownload = getBoolean("offersDownload"),
                stream = getBoolean("stream"),
                download = getBoolean("download"),
                setUp = getBoolean("setUp"),
            )

        private fun JSONObject.searchPlace() =
            SearchPlace(
                source = getString("source"),
                title = getString("title"),
                rank = if (isNull("rank")) null else getInt("rank").toUInt(),
                answers = named<SearchAnswers>("answers"),
            )

        private fun <T> JSONObject.each(key: String, read: (JSONObject) -> T): List<T> =
            getJSONArray(key).let { rows -> List(rows.length()) { read(rows.getJSONObject(it)) } }

        private inline fun <reified T : Enum<T>> JSONObject.named(key: String): T =
            enumValues<T>().first { it.name.replace("_", "").equals(getString(key), ignoreCase = true) }

        private fun JSONObject.songPages(): LabSongPages {
            val mix = getJSONObject("mix")
            return LabSongPages(
                favourites = getJSONArray("favourites").tracks(),
                mix = LabSuggestedPage(
                    name = mix.getString("name"),
                    detail = mix.getString("detail"),
                    tracks = mix.getJSONArray("tracks").tracks(),
                    covers = mix.getJSONArray("covers").let { ids ->
                        List(ids.length()) { ids.getLong(it).toULong() }
                    },
                ),
                inspector = getJSONObject("inspector").inspector(),
                identical = getJSONArray("identical").let { sets ->
                    List(sets.length()) { index ->
                        val set = sets.getJSONObject(index)
                        IdenticalSongs(set.getJSONObject("kept").track(), set.getJSONArray("copies").tracks())
                    }
                },
                organise = getJSONObject("organise").organise(),
            )
        }

        private fun JSONObject.organise() =
            LabOrganise(
                rootId = getString("rootId"),
                layout = getString("layout"),
                plan = OrganisePlan(
                    moves = getJSONArray("moves").let { moves ->
                        List(moves.length()) { index ->
                            val move = moves.getJSONObject(index)
                            val destination = move.getJSONArray("to")
                            FiledSong(
                                move.getLong("id").toULong(),
                                move.getString("from"),
                                List(destination.length()) { destination.getString(it) },
                            )
                        }
                    },
                    unchanged = getInt("unchanged").toUInt(),
                    unplaced = getInt("unplaced").toUInt(),
                    taken = getInt("taken").toUInt(),
                ),
            )

        private fun JSONObject.wrapped() =
            WrappedYear(
                year = getLong("year"),
                years = getJSONArray("years").let { years -> List(years.length()) { years.getLong(it) } },
                slides = getJSONArray("slides").let { slides ->
                    List(slides.length()) { slides.getJSONObject(it).wrappedSlide() }
                },
                summary = getString("summary"),
            )

        private fun JSONObject.wrappedSlide() =
            WrappedSlide(
                eyebrow = getString("eyebrow"),
                headline = getString("headline"),
                detail = text("detail"),
                rows = getJSONArray("rows").let { rows ->
                    List(rows.length()) { index ->
                        val row = rows.getJSONObject(index)
                        WrappedRow(row.getString("name"), row.text("by"), row.getString("figure"))
                    }
                },
                bars = getJSONArray("bars").let { bars ->
                    List(bars.length()) { index ->
                        val bar = bars.getJSONObject(index)
                        WrappedBar(
                            bar.getString("label"),
                            bar.getString("said"),
                            bar.getInt("sharePermille").toUShort(),
                            bar.getBoolean("peak"),
                        )
                    }
                },
            )

        private fun JSONObject.inspector(): Inspector {
            val feel = getJSONObject("feel")
            val key = feel.optJSONObject("key")
            return Inspector(
                track = getJSONObject("track").track(),
                container = getString("container"),
                sampleFormat = getString("sampleFormat"),
                seekable = getBoolean("seekable"),
                encoder = getString("encoder"),
                copyright = getString("copyright"),
                comment = getString("comment"),
                isrc = getString("isrc"),
                feel = SongFeel(
                    beatsAMinute = if (feel.isNull("beatsAMinute")) null else feel.getInt("beatsAMinute").toUInt(),
                    key = key?.let {
                        HeardKey(it.getString("name"), it.getString("camelot"), it.getInt("surePercent").toUByte())
                    },
                    energyOutOfTen = if (feel.isNull("energyOutOfTen")) null else feel.getInt("energyOutOfTen").toUByte(),
                ),
            )
        }

        private fun JSONObject.collectionPages(playing: ULong?, online: Boolean): LabCollectionPages {
            val albumPage = getJSONObject("album")
            val album = albumPage.getJSONObject("album").album()
            val artistPage = getJSONObject("artist")
            val artist = artistPage.getJSONObject("artist").artist()
            val playlistPage = getJSONObject("playlist")
            val playlist = playlistPage.getJSONObject("playlist").playlist()
            return LabCollectionPages(
                album = AlbumScreenState(
                    title = album.title,
                    artist = album.artist,
                    artworkTrack = album.artworkTrack,
                    page = Loaded.Ready(AlbumPage(album, albumPage.getJSONArray("tracks").tracks(), emptyList())),
                    playing = playing,
                    standings = emptyMap(),
                    tagsWritable = false,
                ),
                artist = ArtistScreenState(
                    name = artist.name,
                    portraitSong = artist.artworkTrack,
                    page = Loaded.Ready(
                        ArtistPage(
                            artistPage.getJSONArray("albums").albums(),
                            artistPage.getJSONArray("tracks").tracks(),
                            releasesLacked = emptyList(),
                            songsLacked = emptyList(),
                        ),
                    ),
                    information = null,
                    playing = playing,
                    standings = emptyMap(),
                ),
                playlist = PlaylistScreenState(
                    name = playlist.name,
                    playlist = playlist,
                    rows = Loaded.Ready(playlistEntries(playlistPage.getJSONArray("tracks").tracks())),
                    sync = null,
                    shared = null,
                    playing = playing,
                    refreshing = false,
                    online = online,
                ),
            )
        }

        private fun JSONObject.statistics(): LabStatistics {
            val totals = getJSONObject("totals")
            val detail = getJSONObject("detail")
            val breakdown = getJSONObject("breakdown")
            return LabStatistics(
                totals =
                    LibraryStatistics(
                        songs = totals.getLong("songs").toULong(),
                        albums = totals.getLong("albums").toULong(),
                        artists = totals.getLong("artists").toULong(),
                        durationMs = totals.getLong("durationMs").toULong(),
                        plays = totals.getLong("plays").toULong(),
                        listenedMs = totals.getLong("listenedMs").toULong(),
                        topTracks = totals.getJSONArray("topTracks").tracks(),
                    ),
                detail =
                    ListeningDetail(
                        albums = detail.getJSONArray("albums").listenedTo(),
                        artists = detail.getJSONArray("artists").listenedTo(),
                        days = detail.getJSONArray("days").listenedDays(),
                        songsHeard = detail.getLong("songsHeard").toULong(),
                        firstHeard = detail.longCount("firstHeard"),
                    ),
                breakdown =
                    LibraryBreakdown(
                        formats = breakdown.getJSONArray("formats").shares(),
                        rates = breakdown.getJSONArray("rates").shares(),
                        genres = breakdown.getJSONArray("genres").shares(),
                        decades = breakdown.getJSONArray("decades").shares(),
                    ),
            )
        }

        private fun JSONArray.listenedTo(): List<ListenedTo> =
            List(length()) {
                val item = getJSONObject(it)
                ListenedTo(
                    key = item.getString("key"),
                    name = item.getString("name"),
                    by = item.getString("by"),
                    plays = item.getLong("plays").toULong(),
                    listenedMs = item.getLong("listenedMs").toULong(),
                )
            }

        private fun JSONArray.shares(): List<LibraryShare> =
            List(length()) {
                val item = getJSONObject(it)
                LibraryShare(
                    name = item.getString("name"),
                    songs = item.getLong("songs").toULong(),
                    durationMs = item.getLong("durationMs").toULong(),
                )
            }

        private fun JSONArray.sizedSongs(): List<SizedSong> =
            List(length()) {
                val item = getJSONObject(it)
                SizedSong(
                    track = item.getJSONObject("track").track(),
                    bytes = item.getLong("bytes").toULong(),
                )
            }

        private fun JSONArray.wantedSongs(): List<WantedSong> =
            List(length()) {
                val item = getJSONObject(it)
                val song = item.getJSONObject("song")
                WantedSong(
                    id = item.getLong("id").toULong(),
                    held = item.getBoolean("held"),
                    song =
                        SearchSong(
                            recording = song.getString("recording"),
                            title = song.getString("title"),
                            artist = song.getString("artist"),
                            album = song.getString("album"),
                            durationMs = song.longCount("durationMs"),
                            isrcs = emptyList(),
                        ),
                )
            }

        private fun JSONObject.party(): ListeningParty {
            val people = getJSONArray("people")
            val chat = getJSONArray("chat")
            return ListeningParty(
                hosting = getBoolean("hosting"),
                link = getString("link"),
                connection = entry<PartyConnection>("connection"),
                people = List(people.length()) { people.getJSONObject(it).person() },
                following = entry<PartyFollowing>("following"),
                song = optJSONObject("song")?.request(),
                requests = emptyList(),
                roundTripMs = if (isNull("roundTripMs")) null else getLong("roundTripMs").toULong(),
                apart = null,
                chat = List(chat.length()) { chat.getJSONObject(it).line() },
                handing = null,
                streamedBy = null,
            )
        }

        private fun JSONObject.person() =
            TogetherPerson(
                id = bytes("id"),
                name = getString("name"),
                isMe = getBoolean("isMe"),
                isHost = getBoolean("isHost"),
            )

        private fun JSONObject.request() =
            PartyRequest(id = bytes("id"), title = getString("title"), artist = getString("artist"))

        private fun JSONObject.line() =
            PartyChatLine(
                id = getLong("id").toULong(),
                name = getString("name"),
                isMe = getBoolean("isMe"),
                saying = getJSONObject("saying").saying(),
            )

        private fun JSONObject.saying(): PartySaying =
            if (has("words")) PartySaying.Words(getString("words"))
            else PartySaying.Reaction(entry<PartyReactionKind>("reaction"))

        private fun JSONObject.bytes(key: String): ByteArray = Base64.getDecoder().decode(getString(key))

        private fun JSONObject.queue() =
            LabQueue(
                tracks = getJSONArray("tracks").tracks(),
                row = getInt("row"),
                positionMs = getLong("positionMs"),
                playing = getBoolean("playing"),
            )

        private fun JSONObject.lyrics(queue: LabQueue, online: Boolean): LyricsState {
            val song = requireNotNull(queue.current).lyricsKey
            val detail = LyricDetail.valueOf(getString("detail").uppercase())
            val rows = getJSONArray("lines")
            val lines = List(rows.length()) { index -> rows.getJSONObject(index).lyricRow(index) }
            val sheet =
                LyricSheet(
                    trackId = song,
                    origin = "",
                    detail = detail,
                    twoVoices = false,
                    end = lines.size.toUInt(),
                    writtenEnd = lines.count { !it.blank }.toUInt(),
                    lines = lines,
                    timing = LyricTiming(aheadMs = 0, moved = false, said = ""),
                )
            val current =
                lines.indexOfLast { it.atMs?.let { at -> at <= queue.positionMs.toULong() } == true }
                    .takeIf { it >= 0 }
            val lit = current?.takeUnless { lines[it].blank }?.toUInt()
            val frame =
                LyricFrame(
                    line = lit,
                    active = listOfNotNull(lit),
                    voiceOne = lit,
                    voiceTwo = null,
                    readAt = current?.toUInt(),
                    reads = if (lit != null) LyricReads.At(lit) else LyricReads.Spent(current?.toUInt()),
                    waiting = null,
                    ended = false,
                    wipes = emptyList(),
                )
            return LyricsState(
                song = song,
                sheet = sheet,
                frame = mutableStateOf(frame),
                following = true,
                loading = false,
                unread = false,
                online = online,
            )
        }

        private fun JSONObject.lyricRow(index: Int): LyricRow {
            val text = getString("text")
            val at = if (isNull("atMs")) null else getLong("atMs").toULong()
            return LyricRow(
                text = text,
                atMs = at,
                heardAtMs = at,
                untilMs = null,
                voice = 1u,
                words = emptyList(),
                blank = text.isBlank(),
                written = index.toUInt(),
                breathes = false,
            )
        }

        private fun covers(pictures: JSONArray, coverOf: JSONObject, served: JSONObject?): HeldCovers {
            val decoded =
                List(pictures.length()) { index ->
                    pictured(pictures.getString(index))
                }
            val bySong = mutableMapOf<ULong, Bitmap>()
            coverOf.keys().forEach { song ->
                decoded.getOrNull(coverOf.getInt(song))?.let { bySong[song.toULong()] = it }
            }
            val byUri =
                served?.keys()?.asSequence()?.associateWith { pictured(served.getString(it)) }.orEmpty()
            return HeldCovers(bySong, byUri)
        }

        private fun pictured(encoded: String): Bitmap {
            val bytes = Base64.getDecoder().decode(encoded)
            return BitmapFactory.decodeByteArray(bytes, 0, bytes.size)
        }

        private fun JSONArray.tracks(): List<Track> = List(length()) { getJSONObject(it).track() }

        private fun JSONArray.albums(): List<AlbumHit> = List(length()) { getJSONObject(it).album() }

        private fun JSONArray.artists(): List<ArtistHit> = List(length()) { getJSONObject(it).artist() }

        private fun JSONArray.playlists(): List<MusicPlaylist> = List(length()) { getJSONObject(it).playlist() }

        private fun JSONArray.zones(): List<PlayerZone> = List(length()) { getJSONObject(it).zone() }

        private fun JSONArray.bookmarks(): List<Bookmark> = List(length()) { getJSONObject(it).bookmark() }

        private fun JSONArray.doubles(): List<Double> = List(length()) { getDouble(it) }

        private fun JSONArray.signalStages(): List<SignalStage> =
            List(length()) { SignalStage.valueOf(getString(it).screaming()) }

        private fun JSONArray.songIds(): List<ULong> = List(length()) { getLong(it).toULong() }

        private fun JSONArray.strings(): List<String> = List(length()) { getString(it) }

        private fun JSONObject.home() =
            LabHome(
                played = getJSONArray("played").playedAlbums(),
                recent = getJSONArray("recent").albums(),
                mixes = getJSONArray("mixes").mixes(),
                artists = getJSONArray("artists").playedArtists(),
                heard = getJSONObject("heard").heard(),
                day = LocalDate.parse(getString("day")),
            )

        private fun JSONArray.playedAlbums(): List<HeardAlbum> =
            List(length()) {
                val item = getJSONObject(it)
                HeardAlbum(
                    key = item.getString("key"),
                    title = item.getString("title"),
                    artist = item.getString("artist"),
                    cover = item.getLong("cover").toULong(),
                )
            }

        private fun JSONArray.playedArtists(): List<PlayedArtist> =
            List(length()) {
                val item = getJSONObject(it)
                PlayedArtist(
                    name = item.getString("name"),
                    plays = item.getLong("plays").toULong(),
                    cover = item.longCount("cover"),
                )
            }

        private fun JSONObject.heard() =
            ListeningGlance.Heard(
                days = getJSONArray("days").listenedDays(),
                firstHeard = longCount("firstHeard"),
                plays = getLong("plays").toULong(),
                listenedMs = getLong("listenedMs").toULong(),
                songsHeard = getLong("songsHeard").toULong(),
                songs = getLong("songs").toULong(),
            )

        private fun JSONArray.listenedDays(): List<ListenedOnDay> =
            List(length()) {
                val item = getJSONObject(it)
                ListenedOnDay(
                    starts = item.getLong("starts").toULong(),
                    plays = item.getLong("plays").toULong(),
                    listenedMs = item.getLong("listenedMs").toULong(),
                )
            }

        private fun JSONArray.mixes(): List<SuggestedList> = List(length()) { getJSONObject(it).mix() }

        private fun JSONObject.mix(): SuggestedList {
            val search = getJSONObject("search")
            val accents = getJSONObject("accents")
            return SuggestedList(
                id = getString("id"),
                name = getString("name"),
                detail = getString("detail"),
                reason = enumNamed(getString("reason")),
                shelf = enumNamed(getString("shelf")),
                shelfName = getString("shelfName"),
                search =
                    SavedSearch(
                        text = search.getString("text"),
                        order = enumNamed(search.getString("order")),
                        descending = search.getBoolean("descending"),
                        rows = search.count("rows"),
                        keptOrder = search.byteCount("keptOrder"),
                    ),
                songs = getInt("songs").toUInt(),
                durationMs = getLong("durationMs").toULong(),
                covers = getJSONArray("covers").songIds(),
                accents =
                    MixAccents(
                        from = enumNamed(accents.getString("from")),
                        to = enumNamed(accents.getString("to")),
                    ),
            )
        }

        private fun JSONObject.searchAnswer(): LibraryAnswer {
            val completions = getJSONArray("completions").strings()
            val sung =
                optJSONObject("sung")?.let {
                    SungOffer(query = it.getString("query"), songs = it.getInt("songs").toUInt())
                }
            val found =
                LibrarySearch(
                    tracks = getJSONArray("tracks").tracks(),
                    trackCount = getInt("trackCount").toUInt(),
                    albums = getJSONArray("albums").albums(),
                    artists = getJSONArray("artists").artists(),
                    reads = getJSONArray("reads").strings(),
                    didYouMean = text("didYouMean"),
                    completions = completions,
                    sung = sung,
                )
            return LibraryAnswer(
                query = getString("query"),
                found = found,
                lit = getJSONArray("lit").lit(),
                completions = completions,
            )
        }

        private fun JSONArray.lit(): Lit {
            val ranges = mutableMapOf<Pair<SearchColumn, String>, List<IntRange>>()
            for (index in 0 until length()) {
                val entry = getJSONObject(index)
                val column: SearchColumn = enumNamed(entry.getString("column"))
                val text = entry.getString("text")
                val runs = entry.getJSONArray("ranges")
                val textRanges =
                    List(runs.length()) { run ->
                        val item = runs.getJSONObject(run)
                        TextRange(
                            start = item.getInt("start").toUInt(),
                            end = item.getInt("end").toUInt(),
                        )
                    }
                ranges[column to text] = litRanges(text, textRanges)
            }
            return Lit(ranges)
        }

        private inline fun <reified E : Enum<E>> enumNamed(name: String): E =
            enumValueOf(name.screaming())

        private fun String.screaming(): String =
            replace(CAMEL_BOUNDARY, "$1_$2")
                .replace(ACRONYM_BOUNDARY, "$1_$2")
                .uppercase(Locale.ROOT)

        private val CAMEL_BOUNDARY = Regex("([a-z0-9])([A-Z])")
        private val ACRONYM_BOUNDARY = Regex("([A-Z]+)([A-Z][a-z])")

        private fun JSONObject.album() =
            AlbumHit(
                key = getString("key"),
                title = getString("title"),
                artist = getString("artist"),
                year = count("year"),
                songs = getInt("songs").toUInt(),
                durationMs = getLong("durationMs").toULong(),
                artworkTrack = getLong("artworkTrack").toULong(),
                variousArtists = getBoolean("variousArtists"),
            )

        private fun JSONObject.artist() =
            ArtistHit(
                name = getString("name"),
                songs = getInt("songs").toUInt(),
                albums = getInt("albums").toUInt(),
                artworkTrack = getLong("artworkTrack").toULong(),
            )

        private fun JSONObject.playlist() =
            MusicPlaylist(
                id = getLong("id").toULong(),
                name = getString("name"),
                songs = getLong("songs").toULong(),
                revision = getLong("revision").toULong(),
                covers = getJSONArray("covers").songIds(),
                followed = getBoolean("followed"),
                shared = getBoolean("shared"),
            )

        private fun JSONObject.zone() =
            PlayerZone(
                id = getInt("id").toUInt(),
                name = getString("name"),
                route = getString("route"),
                device = getInt("device"),
                shown = getBoolean("shown"),
                volume = getDouble("volume").toFloat(),
                transport = Transport.valueOf(getString("transport").screaming()),
                playing = text("playing"),
                renderer = text("renderer"),
                rendererName = text("rendererName"),
            )

        private fun JSONObject.speed() =
            SpeedState(
                pace =
                    Pace(
                        chosen = getDouble("speed"),
                        pitchFollows = getBoolean("pitchFollowsSpeed"),
                        heard = getDouble("speedHeard"),
                        held = text("speedHeld")?.let { SpeedHold.valueOf(it.screaming()) },
                    ),
                steps = getJSONArray("steps").doubles(),
            )

        private fun JSONObject.looped() =
            LoopedPassage(
                startMs = getLong("startMs").toULong(),
                endMs = if (isNull("endMs")) null else getLong("endMs").toULong(),
            )

        private fun JSONObject.bookmark() =
            Bookmark(
                id = getLong("id").toULong(),
                track = getLong("track").toULong(),
                atMs = getLong("atMs").toULong(),
                name = text("name"),
            )

        private fun JSONObject.signalPath() =
            SignalPath(
                source = getJSONObject("source").signalSource(),
                stages = getJSONArray("stages").signalStages(),
                foldedThrough = count("foldedThrough"),
                balance = optJSONObject("balance")?.signalBalance(),
                mode = SignalMode.valueOf(getString("mode").screaming()),
                route = getJSONObject("route").signalRoute(),
            )

        private fun JSONObject.signalBalance() =
            SignalBalance(
                balance = getInt("balance").toByte(),
                swapChannels = getBoolean("swapChannels"),
                invertPolarity = entry<Polarity>("invertPolarity"),
            )

        private fun JSONObject.signalSource() =
            SignalSource(
                codec = getString("codec"),
                lossless = getBoolean("lossless"),
                rate = getInt("rate").toUInt(),
                bits = count("bits"),
                channels = getInt("channels").toUInt(),
            )

        private fun JSONObject.signalRoute() =
            SignalRoute(
                kind = text("kind")?.let { RouteKind.valueOf(it.screaming()) },
                name = text("name"),
                format = getJSONObject("format").signalFormat(),
                path = text("path")?.let { OutputPath.valueOf(it.screaming()) },
            )

        private fun JSONObject.signalFormat() =
            SignalFormat(
                rate = getInt("rate").toUInt(),
                bits = getInt("bits").toUInt(),
                float = getBoolean("float"),
                channels = getInt("channels").toUInt(),
            )

        private fun JSONObject.track() =
            Track(
                id = getLong("id").toULong(),
                uri = getString("uri"),
                name = getString("name"),
                title = getString("title"),
                artist = getString("artist"),
                album = getString("album"),
                durationMs = getLong("durationMs").toULong(),
                rate = getInt("rate").toUInt(),
                codec = getString("codec"),
                favourite = getBoolean("favourite"),
                albumArtist = getString("albumArtist"),
                genre = getString("genre"),
                date = getString("date"),
                trackNumber = count("trackNumber"),
                discNumber = count("discNumber"),
                bits = count("bits"),
                channels = getInt("channels").toUInt(),
                recording = text("recording"),
                release = text("release"),
                artistMbid = text("artistMbid"),
                artRevision = getLong("artRevision").toULong(),
                queueId = longCount("queueId"),
            )

        private fun JSONObject.preferences(): PlaybackPreferences {
            return PlaybackPreferences(
                equaliserEnabled = getBoolean("equaliserEnabled"),
                equaliser = getJSONObject("equaliser").curve(),
                replayGain = entry<GainMode>("replayGain"),
                quality = entry<ResamplingQuality>("quality"),
                phase = entry<ResamplingPhase>("phase"),
                truePeak = getBoolean("truePeak"),
                restoration = entry<LossyRestoration>("restoration"),
                bufferMs = getInt("bufferMs").toUInt(),
                dsdLikePcm = getBoolean("dsdLikePcm"),
                crossfeed = entry<CrossfeedLevel>("crossfeed"),
                channelFold = entry<ChannelFold>("channelFold"),
                balance = getInt("balance").toByte(),
                swapChannels = getBoolean("swapChannels"),
                invertPolarity = entry<Polarity>("invertPolarity"),
                carriesTheQueueOver = getBoolean("carriesTheQueueOver"),
                skipRepeatsTheQueue = getBoolean("skipRepeatsTheQueue"),
                previousRestarts = getBoolean("previousRestarts"),
                shuffle = entry<ShuffleStyle>("shuffle"),
                shuffleSpreadsArtists = getBoolean("shuffleSpreadsArtists"),
                shuffleSpreadsAlbums = getBoolean("shuffleSpreadsAlbums"),
                shuffleFreshFirst = getBoolean("shuffleFreshFirst"),
            )
        }

        private fun JSONObject.curve(): EqualiserCurve {
            val bands = getJSONArray("bands")
            return EqualiserCurve(
                name = getString("name"),
                preampDb = getDouble("preampDb").toFloat(),
                bands = List(bands.length()) { bands.getJSONObject(it).band() },
            )
        }

        private fun JSONObject.equaliser(): LabEqualiser {
            val listed = getJSONArray("presets")
            val presets =
                List(listed.length()) {
                    val preset = listed.getJSONObject(it)
                    EqualiserPreset(
                        name = preset.getString("name"),
                        detail = preset.getString("detail"),
                        curve = preset.getJSONObject("curve").curve(),
                    )
                }
            return LabEqualiser(
                limits =
                    EqualiserLimits(
                        bandsAtMost = getInt("bandsAtMost").toUInt(),
                        lowestHz = getDouble("lowestHz").toFloat(),
                        highestHz = getDouble("highestHz").toFloat(),
                        gainAtMostDb = getDouble("gainAtMostDb").toFloat(),
                        preampAtMostDb = getDouble("preampAtMostDb").toFloat(),
                        qAtLeast = getDouble("qAtLeast").toFloat(),
                        qAtMost = getDouble("qAtMost").toFloat(),
                    ),
                frequencies = getJSONArray("frequencies").doubles().map { it.toFloat() },
                presets = presets,
                shown = presets[getInt("shownPreset")],
                response = getJSONArray("response").doubles().map { it.toFloat() },
            )
        }

        private fun JSONObject.measurementOffers(): MeasurementOffers {
            val targets = getJSONArray("targets")
            return MeasurementOffers(
                targets =
                    List(targets.length()) {
                        val target = targets.getJSONObject(it)
                        BuiltInTarget(
                            name = target.getString("name"),
                            label = target.getString("label"),
                            recommended = target.getBoolean("recommended"),
                        )
                    },
                bytesAtMost = getLong("bytesAtMost").toULong(),
            )
        }

        private fun JSONObject.speakerLimits() =
            SpeakerLimits(
                angleLeastDegrees = getInt("angleLeastDegrees").toUByte(),
                angleMostDegrees = getInt("angleMostDegrees").toUByte(),
                angleStandardDegrees = getInt("angleStandardDegrees").toUByte(),
                elevationLeastDegrees = getInt("elevationLeastDegrees").toShort(),
                elevationMostDegrees = getInt("elevationMostDegrees").toShort(),
                yawLeastDegrees = getInt("yawLeastDegrees").toShort(),
                yawMostDegrees = getInt("yawMostDegrees").toShort(),
            )

        private fun JSONObject.syncControl(): SyncControlOffered {
            val choices = getJSONArray("choices")

            return SyncControlOffered(
                title = getString("title"),
                asked = getString("asked"),
                told = getString("told"),
                choices =
                    (0 until choices.length()).map { index ->
                        val choice = choices.getJSONObject(index)

                        SyncControlChoice(
                            control =
                                SyncControl.valueOf(choice.getString("control").uppercase(Locale.ROOT)),
                            label = choice.getString("label"),
                            meaning = choice.getString("meaning"),
                        )
                    },
            )
        }

        private fun JSONObject.listeningTest(): LabListeningTest {
            val lengths = getJSONArray("lengths")
            val against = getJSONObject("resampling")
            return LabListeningTest(
                lengths = List(lengths.length()) { lengths.getInt(it).toUInt() },
                resampling =
                    TestedSetting.Resampling(
                        aQuality = against.entry("aQuality"),
                        aPhase = against.entry("aPhase"),
                        bQuality = against.entry("bQuality"),
                        bPhase = against.entry("bPhase"),
                    ),
            )
        }

        private fun JSONObject.band() =
            EqualiserBand(
                filter = entry<EqualiserFilter>("filter"),
                frequencyHz = getDouble("frequencyHz").toFloat(),
                gainDb = getDouble("gainDb").toFloat(),
                q = getDouble("q").toFloat(),
                channels = getInt("channels").toUByte(),
            )

        private inline fun <reified T : Enum<T>> JSONObject.entry(key: String): T {
            val named = getString(key)
            return enumValues<T>().first { it.name.replace("_", "").equals(named, ignoreCase = true) }
        }

        private fun JSONObject.byteCount(key: String): UByte? =
            if (isNull(key)) null else getInt(key).toUByte()

        private fun JSONObject.count(key: String): UInt? =
            if (isNull(key)) null else getInt(key).toUInt()

        private fun JSONObject.longCount(key: String): ULong? =
            if (isNull(key)) null else getLong(key).toULong()

        private fun JSONObject.text(key: String): String? = if (isNull(key)) null else getString(key)
    }
}
