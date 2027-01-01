package org.resonate.android.lab

import androidx.compose.runtime.Composable
import androidx.compose.runtime.remember
import org.resonate.android.nativecore.SearchAlbum
import org.resonate.android.nativecore.SearchArtist
import org.resonate.android.nativecore.SearchFound
import org.resonate.android.nativecore.SearchFrom
import org.resonate.android.nativecore.SearchSong
import org.resonate.android.nativecore.SearchStanding
import org.resonate.android.ui.search.Beyond
import org.resonate.android.ui.search.OnlineAnswer
import org.resonate.android.ui.search.OnlineKind
import org.resonate.android.ui.search.OnlineResults
import org.resonate.android.ui.search.OnlineResultsState
import org.resonate.android.ui.search.OnlineScroll
import org.resonate.android.ui.search.OnlineShown
import org.resonate.android.ui.search.OnlineTrail
import org.resonate.android.ui.search.OnlineView

val SEARCH_RESULT_SCENES = listOf("long-titles", "hebrew-rtl")

@Composable
fun OnlineSearchOnStage(scene: LabScene) {
    SearchOnStage(scene, beyond = Beyond.Found(stagedOnlineAnswer(scene)))
}

@Composable
fun OnlineResultsOnStage(scene: LabScene) {
    val songs = stagedOnlineAnswer(scene).songs
    val scroll = remember { OnlineScroll() }
    SearchOnStage(
        scene,
        onlineContent = { padding ->
            OnlineResults(
                OnlineResultsState(
                    trail = OnlineTrail().opened(OnlineView.Found(OnlineKind.SONGS)),
                    shown = OnlineShown.Ready(OnlineAnswer.Songs(songs), more = false),
                    online = true,
                    following = emptySet(),
                    profileService = null,
                    playlistService = null,
                ),
                Unpressed,
                scroll,
                padding,
            )
        },
    )
}

private fun stagedOnlineAnswer(scene: LabScene): SearchFound =
    if (scene.language == "he") hebrewOnlineAnswer else englishOnlineAnswer

private val englishOnlineAnswer =
    onlineAnswer(
        artist = "Mira Vale",
        album = "Letters to the Tide",
        firstSong = "Paper Kites",
        secondSong = "Harbour Lights",
    )

private val hebrewOnlineAnswer =
    onlineAnswer(
        artist = "אור סער",
        album = "מכתבים לים",
        firstSong = "עפיפוני נייר",
        secondSong = "Harbour Lights",
    )

private fun onlineAnswer(artist: String, album: String, firstSong: String, secondSong: String): SearchFound =
    SearchFound(
        answeredBy = SearchFrom("musicbrainz", "MusicBrainz"),
        standing = SearchStanding.WHOLE,
        songs =
                listOf(firstSong, secondSong).mapIndexed { index, title ->
                    SearchSong(
                        recording = "lab-song-$index",
                        title = title,
                        artist = artist,
                        album = album,
                        durationMs = 192_000uL,
                        isrcs = emptyList(),
                        releaseGroup = "lab-album",
                        artistId = "lab-artist",
                    )
                },
        albums = listOf(SearchAlbum("lab-album", album, artist, "2024")),
        artists = listOf(SearchArtist("lab-artist", artist, "")),
        offeredSongs = emptyList(),
        offeredAlbums = emptyList(),
        offeredArtists = emptyList(),
        unreached = emptyList(),
        refusal = null,
        asking = null,
    )
