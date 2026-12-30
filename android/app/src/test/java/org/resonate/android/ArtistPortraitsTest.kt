package org.resonate.android

import org.junit.Assert.assertEquals
import org.junit.Assert.assertNotEquals
import org.junit.Assert.assertNull
import org.junit.Test

class ArtistPortraitsTest {
    @Test
    fun theFetchedPortraitIsDrawnAndTheSongsCoverWhereThereIsNone() {
        assertEquals("portrait", ArtistPortraits.drawn("portrait", "cover"))
        assertEquals("cover", ArtistPortraits.drawn(null, "cover"))
        assertNull(ArtistPortraits.drawn<String>(null, null))
    }

    @Test
    fun portraitsThatArriveAreReadAgain() {
        assertNotEquals(ArtistPortraits.keyOf("a", 0), ArtistPortraits.keyOf("a", 1))
    }

    @Test
    fun aSongNoArtistIsNamedForHasNoPortrait() {
        assertNull(ArtistPortraits.mbidOf(null))
    }
}
