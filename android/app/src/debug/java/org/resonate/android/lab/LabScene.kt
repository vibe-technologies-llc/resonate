package org.resonate.android.lab

import android.content.Context
import android.graphics.Bitmap
import android.graphics.BitmapFactory
import androidx.compose.runtime.mutableStateOf
import java.util.Base64
import org.json.JSONArray
import org.json.JSONObject
import org.resonate.android.lyricsKey
import org.resonate.android.nativecore.AlbumHit
import org.resonate.android.nativecore.ArtistHit
import org.resonate.android.nativecore.ChannelFold
import org.resonate.android.nativecore.CrossfeedLevel
import org.resonate.android.nativecore.EqualiserBand
import org.resonate.android.nativecore.EqualiserCurve
import org.resonate.android.nativecore.EqualiserFilter
import org.resonate.android.nativecore.GainMode
import org.resonate.android.nativecore.LossyRestoration
import org.resonate.android.nativecore.LyricDetail
import org.resonate.android.nativecore.LyricFrame
import org.resonate.android.nativecore.LyricReads
import org.resonate.android.nativecore.LyricRow
import org.resonate.android.nativecore.LyricSheet
import org.resonate.android.nativecore.LyricTiming
import org.resonate.android.nativecore.MusicPlaylist
import org.resonate.android.nativecore.PlaybackPreferences
import org.resonate.android.nativecore.ResamplingPhase
import org.resonate.android.nativecore.ResamplingQuality
import org.resonate.android.nativecore.ShuffleStyle
import org.resonate.android.nativecore.Track
import org.resonate.android.ui.components.HeldCovers
import org.resonate.android.ui.library.AlbumPage
import org.resonate.android.ui.library.AlbumScreenState
import org.resonate.android.ui.library.ArtistPage
import org.resonate.android.ui.library.ArtistScreenState
import org.resonate.android.ui.library.Loaded
import org.resonate.android.ui.library.PlaylistScreenState
import org.resonate.android.ui.library.playlistEntries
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
    val collectionPages: LabCollectionPages?,
    val queue: LabQueue?,
    val lyrics: LyricsState?,
    val covers: HeldCovers,
    val preferences: PlaybackPreferences,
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
                collectionPages = scene.optJSONObject("collectionPages")?.collectionPages(queue?.current?.id, online),
                queue = queue,
                lyrics = queue?.let { scene.optJSONObject("lyrics")?.lyrics(it, online) },
                covers = covers(scene.getJSONArray("covers"), scene.getJSONObject("coverOf")),
                preferences = scene.getJSONObject("preferences").preferences(),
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

        private fun covers(pictures: JSONArray, coverOf: JSONObject): HeldCovers {
            val decoded =
                List(pictures.length()) { index ->
                    val bytes = Base64.getDecoder().decode(pictures.getString(index))
                    BitmapFactory.decodeByteArray(bytes, 0, bytes.size)
                }
            val bySong = mutableMapOf<ULong, Bitmap>()
            coverOf.keys().forEach { song ->
                decoded.getOrNull(coverOf.getInt(song))?.let { bySong[song.toULong()] = it }
            }
            return HeldCovers(bySong)
        }

        private fun JSONArray.tracks(): List<Track> = List(length()) { getJSONObject(it).track() }

        private fun JSONArray.albums(): List<AlbumHit> = List(length()) { getJSONObject(it).album() }

        private fun JSONArray.artists(): List<ArtistHit> = List(length()) { getJSONObject(it).artist() }

        private fun JSONArray.playlists(): List<MusicPlaylist> = List(length()) { getJSONObject(it).playlist() }

        private fun JSONArray.songIds(): List<ULong> = List(length()) { getLong(it).toULong() }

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
                queueId = if (isNull("queueId")) null else getLong("queueId").toULong(),
            )

        private fun JSONObject.preferences(): PlaybackPreferences {
            val curve = getJSONObject("equaliser")
            val bands = curve.getJSONArray("bands")
            return PlaybackPreferences(
                equaliserEnabled = getBoolean("equaliserEnabled"),
                equaliser =
                    EqualiserCurve(
                        name = curve.getString("name"),
                        preampDb = curve.getDouble("preampDb").toFloat(),
                        bands = List(bands.length()) { bands.getJSONObject(it).band() },
                    ),
                replayGain = entry<GainMode>("replayGain"),
                quality = entry<ResamplingQuality>("quality"),
                phase = entry<ResamplingPhase>("phase"),
                truePeak = getBoolean("truePeak"),
                restoration = entry<LossyRestoration>("restoration"),
                bufferMs = getInt("bufferMs").toUInt(),
                dsdLikePcm = getBoolean("dsdLikePcm"),
                crossfeed = entry<CrossfeedLevel>("crossfeed"),
                channelFold = entry<ChannelFold>("channelFold"),
                carriesTheQueueOver = getBoolean("carriesTheQueueOver"),
                skipRepeatsTheQueue = getBoolean("skipRepeatsTheQueue"),
                previousRestarts = getBoolean("previousRestarts"),
                shuffle = entry<ShuffleStyle>("shuffle"),
                shuffleSpreadsArtists = getBoolean("shuffleSpreadsArtists"),
                shuffleSpreadsAlbums = getBoolean("shuffleSpreadsAlbums"),
                shuffleFreshFirst = getBoolean("shuffleFreshFirst"),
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

        private fun JSONObject.count(key: String): UInt? =
            if (isNull(key)) null else getInt(key).toUInt()

        private fun JSONObject.text(key: String): String? = if (isNull(key)) null else getString(key)
    }
}
