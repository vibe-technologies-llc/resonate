package org.resonate.android.ui.home

import java.time.LocalDate
import java.time.ZonedDateTime
import org.resonate.android.nativecore.Track
import org.resonate.android.nativecore.TrackFilter
import org.resonate.android.nativecore.TrackOrder
import org.resonate.android.nativecore.albumKey
import org.resonate.android.ui.albumOwner
import org.resonate.android.ui.navigation.Screen

data class HeardAlbum(val key: String, val title: String, val artist: String, val cover: ULong)

val HeardAlbum.screen: Screen
    get() = Screen.Album(key, title, artist, cover)

sealed interface HomeLead {
    data class Loaded(val track: Track, val sounding: Boolean) : HomeLead

    data class HeardLast(val album: HeardAlbum) : HomeLead

    companion object {
        fun of(loaded: Track?, sounding: Boolean, heard: List<HeardAlbum>): HomeLead? =
            loaded?.let { Loaded(it, sounding) } ?: heard.firstOrNull()?.let(::HeardLast)
    }
}

object JumpBackIn {
    const val SONGS_READ = 100u
    const val ALBUMS_KEPT = 8

    fun heardLately(base: TrackFilter): TrackFilter =
        base.copy(played = true, order = TrackOrder.PLAYED, descending = true)

    fun albums(
        heard: List<Track>,
        keeping: Int = ALBUMS_KEPT,
        keyOf: (Track) -> String? = { albumKey(it.album, it.artist, it.albumArtist) },
    ): List<HeardAlbum> {
        val seen = mutableSetOf<String>()
        val tiles = mutableListOf<HeardAlbum>()
        for (song in heard) {
            if (tiles.size >= keeping) break
            if (song.album.isEmpty()) continue
            val key = keyOf(song) ?: continue
            if (!seen.add(key)) continue
            tiles += HeardAlbum(key, song.album, song.albumOwner, song.id)
        }
        return tiles
    }
}

data class HomeMoment(val catalogRevision: ULong, val day: LocalDate) {
    companion object {
        fun of(catalogRevision: ULong, now: ZonedDateTime = ZonedDateTime.now()): HomeMoment =
            HomeMoment(catalogRevision, now.toLocalDate())
    }
}
