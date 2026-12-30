package org.resonate.android

import org.junit.Assert.assertEquals
import org.junit.Test
import org.resonate.android.nativecore.ImportedPlaylistFile
import org.resonate.android.nativecore.PlaylistFileFormat

class PlaylistFilesTest {
    @Test
    fun aPlaylistIsOfferedInTheThreeFormatsTheOtherPhoneOffers() {
        assertEquals(
            listOf(PlaylistFileFormat.M3U, PlaylistFileFormat.PLS, PlaylistFileFormat.XSPF),
            PlaylistFileKind.entries.map { it.format },
        )
        assertEquals(listOf("M3U8", "PLS", "XSPF"), PlaylistFileKind.entries.map { it.title })
    }

    @Test
    fun theSuggestedNameKeepsThePlaylistsAndTheFormatsEnding() {
        assertEquals("Late - night.m3u8", PlaylistFiles.suggestedName("Late - night", PlaylistFileKind.M3U))
        assertEquals("AC-DC- live.pls", PlaylistFiles.suggestedName("AC/DC: live", PlaylistFileKind.PLS))
        assertEquals("XSPF.xspf", PlaylistFiles.suggestedName("  ", PlaylistFileKind.XSPF))
    }

    @Test
    fun aWholeImportSaysItsSongsAndAPartialOneHowManyWereFound() {
        assertEquals(
            "Imported Road: 2 songs",
            PlaylistFiles.told(English, ImportedPlaylistFile(1uL, "Road", 2u, 0u)),
        )
        assertEquals(
            "Imported Road: 2 of 5 songs found in your library",
            PlaylistFiles.told(English, ImportedPlaylistFile(1uL, "Road", 2u, 3u)),
        )
    }
}
