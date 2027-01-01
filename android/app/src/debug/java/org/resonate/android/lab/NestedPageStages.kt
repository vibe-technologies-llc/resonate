package org.resonate.android.lab

import androidx.compose.runtime.Composable
import org.resonate.android.heldKey
import org.resonate.android.nativecore.ExplorePlaylist
import org.resonate.android.nativecore.ExplorePlaylistKind
import org.resonate.android.nativecore.ExploreSong
import org.resonate.android.nativecore.LyricDetail
import org.resonate.android.nativecore.MixAccent
import org.resonate.android.nativecore.MixAccents
import org.resonate.android.nativecore.RemoteDevice
import org.resonate.android.nativecore.RemotePlaying
import org.resonate.android.nativecore.RemoteSong
import org.resonate.android.nativecore.RemoteStanding
import org.resonate.android.nativecore.RemoteZoneState
import org.resonate.android.nativecore.SearchSong
import org.resonate.android.nativecore.ServedSong
import org.resonate.android.nativecore.Track
import org.resonate.android.ui.library.ExplorePlaylistPage
import org.resonate.android.ui.library.ExplorePlaylistState
import org.resonate.android.ui.library.Loaded
import org.resonate.android.ui.navigation.Screen
import org.resonate.android.ui.server.ServedAlbumPage
import org.resonate.android.ui.server.ServedAlbumState
import org.resonate.android.ui.server.ServedArtistPage
import org.resonate.android.ui.server.ServedArtistState
import org.resonate.android.ui.server.screen
import org.resonate.android.ui.settings.DrivenWatch
import org.resonate.android.ui.settings.SyncDevicePage
import org.resonate.android.ui.settings.SyncDeviceState
import org.resonate.android.ui.settings.mayDrive
import org.resonate.android.ui.tools.SongLyricsPage
import org.resonate.android.ui.tools.SongLyricsState

@Composable
fun ExplorePlaylistOnStage(scene: LabScene) {
    val mix = requireNotNull(scene.songPages).mix
    val songs = mix.tracks.map { track ->
        ExploreSong(
            song = servedSong(track),
            service = "Subsonic",
            downloads = true,
            download = SearchSong(
                recording = "lab-explore-${track.id}",
                title = track.title,
                artist = track.artist,
                album = track.album,
                durationMs = track.durationMs,
                isrcs = emptyList(),
            ),
        )
    }
    val playlist = ExplorePlaylist(
        id = "lab-explore",
        kind = ExplorePlaylistKind.DISCOVER_MIX,
        name = mix.name,
        detail = mix.detail,
        accents = MixAccents(MixAccent.MAUVE, MixAccent.TEAL),
        songs = songs,
        durationMs = mix.tracks.sumOf { it.durationMs },
    )
    val held = setOf(songs.first().download.heldKey())
    ExplorePlaylistPage(ExplorePlaylistState(playlist.name, playlist, loading = false, held = held), Unpressed)
}

@Composable
fun SyncDeviceOnStage(scene: LabScene) {
    val device = stagedSyncStatus(scene).devices.first(::mayDrive)
    val queue = requireNotNull(scene.queue)
    val rows = queue.tracks.take(3).map { RemoteSong(it.title, it.artist, it.durationMs) }
    val zones = scene.zones.map { zone ->
        RemoteZoneState(
            zone = zone.id,
            name = zone.name,
            playing = if (zone.shown) RemotePlaying.PLAYING else RemotePlaying.IDLE,
            playingRow = queue.row.toUInt().takeIf { zone.shown },
            positionMillis = if (zone.shown) queue.positionMs.toULong() else 0uL,
            lengthMillis = queue.current?.durationMs.takeIf { zone.shown },
            volumePermille = if (zone.shown) 750u else 1000u,
            queueLength = if (zone.shown) rows.size.toUInt() else 0u,
            firstRow = 0u,
            queueRevision = if (zone.shown) 1uL else null,
            rows = if (zone.shown) rows else emptyList(),
        )
    }
    val watch = DrivenWatch.Heard(RemoteDevice(RemoteStanding.MIRRORED, zones))
    SyncDevicePage(SyncDeviceState(device, watch), Unpressed)
}

@Composable
fun ServedArtistOnStage(scene: LabScene) {
    val served = stagedServed(scene)
    val artist = served.artists.first()
    val albums = served.albums.filter { it.artist == artist.name }
    ServedArtistPage(ServedArtistState(artist.screen(), Loaded.Ready(albums), plays = true), Unpressed)
}

@Composable
fun ServedAlbumOnStage(scene: LabScene) {
    val served = stagedServed(scene)
    val album = served.albums.first { it.artist == served.artists.first().name }
    val songs =
        scene.library.filter { it.album == album.name && it.albumArtist == album.artist }
            .sortedWith(compareBy({ it.discNumber ?: 1u }, { it.trackNumber ?: UInt.MAX_VALUE }))
            .map(::servedSong)
    ServedAlbumPage(ServedAlbumState(album.screen() as Screen.ServedAlbum, Loaded.Ready(songs), plays = true), Unpressed)
}

private fun servedSong(track: Track): ServedSong =
    ServedSong(
        uri = "subsonic:song/${track.id}",
        title = track.title,
        artist = track.artist,
        album = track.album,
        track = track.trackNumber,
        durationMs = track.durationMs,
        format = track.codec,
        cover = null,
        favourite = track.favourite,
    )

@Composable
fun SongLyricsOnStage(scene: LabScene) {
    val song = requireNotNull(scene.queue?.current)
    val lyrics = requireNotNull(scene.lyrics)
    val timing =
        lyrics.sheet?.takeIf { it.detail != LyricDetail.UNSYNCED }?.timing?.copy(
            said = if (scene.language == "he") "0.0 שנ׳" else "0.0 s",
        )
    SongLyricsPage(SongLyricsState(song, lyrics, timing, saveBeside = true, saveIntoTags = true), Unpressed)
}
