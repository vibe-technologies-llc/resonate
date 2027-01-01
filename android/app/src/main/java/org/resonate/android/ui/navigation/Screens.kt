package org.resonate.android.ui.navigation

import androidx.navigation3.runtime.NavKey
import kotlinx.serialization.Serializable

@Serializable
sealed interface Screen : NavKey {
    @Serializable data object Home : Screen

    @Serializable data object Library : Screen

    @Serializable data object Search : Screen

    @Serializable data object Settings : Screen

    @Serializable
    data class Album(
        val key: String,
        val title: String,
        val artist: String,
        val artworkTrack: ULong? = null,
    ) : Screen

    @Serializable data class Artist(val name: String, val artworkTrack: ULong? = null) : Screen

    @Serializable data class Playlist(val id: ULong, val name: String) : Screen

    @Serializable data object Favourites : Screen

    @Serializable data class Mix(val mix: org.resonate.android.ui.Mix) : Screen

    @Serializable
    data class Suggested(
        val name: String,
        val detail: String,
        val search: org.resonate.android.ui.SuggestedSearch,
    ) : Screen

    @Serializable data class Lyrics(val track: ULong) : Screen

    @Serializable data class Analysis(val track: ULong) : Screen

    @Serializable data class Details(val track: ULong) : Screen

    @Serializable data object Visualizer : Screen

    @Serializable data object Equaliser : Screen

    @Serializable data object HeadphoneCorrection : Screen

    @Serializable data object Measurement : Screen

    @Serializable data object RoomCorrection : Screen

    @Serializable data object ListeningTest : Screen

    @Serializable data object OutputCurves : Screen

    @Serializable data object Processing : Screen

    @Serializable data object Output : Screen

    @Serializable data object Playback : Screen

    @Serializable data object Folders : Screen

    @Serializable data class Organise(val folder: String) : Screen

    @Serializable data object LibraryTools : Screen

    @Serializable data object Statistics : Screen

    @Serializable data object Suggestions : Screen

    @Serializable data class ExplorePlaylist(val id: String, val name: String) : Screen

    @Serializable data object IdenticalSongs : Screen

    @Serializable data object Wanted : Screen

    @Serializable data object Storage : Screen

    @Serializable data object MusicbrainzCopy : Screen

    @Serializable data object Providers : Screen

    @Serializable data class ProviderAccount(val id: Long, val provider: String) : Screen

    @Serializable data object Searching : Screen

    @Serializable data object Scrobbling : Screen

    @Serializable data object Spotify : Screen

    @Serializable data object Sync : Screen

    @Serializable data class SyncDevice(val id: String) : Screen

    @Serializable data object Party : Screen

    @Serializable data object Server : Screen

    @Serializable
    data class ServedArtist(val uri: String, val name: String, val cover: String? = null) : Screen

    @Serializable
    data class ServedAlbum(
        val uri: String,
        val name: String,
        val artist: String = "",
        val cover: String? = null,
    ) : Screen

    @Serializable data class Radio(val service: String, val title: String) : Screen

    @Serializable
    data class Station(val uri: String, val name: String, val tagline: String? = null) : Screen

    @Serializable data object Appearance : Screen

    @Serializable data object Welcome : Screen
}

val rootScreens = listOf(Screen.Home, Screen.Library, Screen.Search)

val Screen.isServed: Boolean
    get() =
        when (this) {
            Screen.Server,
            is Screen.ServedArtist,
            is Screen.ServedAlbum,
            is Screen.Radio,
            is Screen.Station -> true
            else -> false
        }
