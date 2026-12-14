package org.resonate.android.lab

import androidx.compose.runtime.Composable
import org.resonate.android.nativecore.SearchAlbum
import org.resonate.android.nativecore.SearchArtist
import org.resonate.android.nativecore.SearchSong
import org.resonate.android.ui.search.OnlineSection
import org.resonate.android.ui.search.OnlineTop

val SEARCH_RESULT_SCENES = listOf("long-titles", "hebrew-rtl")

@Composable
fun OnlineSearchOnStage(scene: LabScene) {
    val answer = if (scene.language == "he") hebrewOnlineAnswer else englishOnlineAnswer
    SearchOnStage(scene, onlineTop = answer)
}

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

private fun onlineAnswer(artist: String, album: String, firstSong: String, secondSong: String): OnlineTop =
    OnlineTop(
        songs =
            OnlineSection.Ready(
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
                }
            ),
        albums = OnlineSection.Ready(listOf(SearchAlbum("lab-album", album, artist, "2024"))),
        artists = OnlineSection.Ready(listOf(SearchArtist("lab-artist", artist, ""))),
    )
