package org.resonate.android.ui.library

import org.junit.Assert.assertEquals
import org.junit.Test
import org.resonate.android.nativecore.ExploreSong
import org.resonate.android.nativecore.SearchSong
import org.resonate.android.nativecore.ServedSong

class ExploreSongsTest {
    private fun offer(title: String, downloads: Boolean) =
        ExploreSong(
            song =
                ServedSong(
                    uri = "tidal:track/$title",
                    title = title,
                    artist = null,
                    album = null,
                    track = null,
                    durationMs = null,
                    format = null,
                    cover = null,
                    favourite = null,
                ),
            service = "TIDAL",
            downloads = downloads,
            download =
                SearchSong(
                    recording = "",
                    title = title,
                    artist = "",
                    album = "",
                    durationMs = null,
                    isrcs = emptyList(),
                ),
        )

    @Test
    fun downloadingAllTakesOnlyTheSongsWhoseServiceMayDownload() {
        val offers = listOf(offer("one", true), offer("two", false), offer("three", true))

        assertEquals(listOf("one", "three"), offers.downloadable().map { it.title })
        assertEquals(emptyList<SearchSong>(), listOf(offer("two", false)).downloadable())
    }
}
