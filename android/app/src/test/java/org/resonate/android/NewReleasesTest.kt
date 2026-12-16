package org.resonate.android

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test
import org.resonate.android.nativecore.EnrichmentStop
import org.resonate.android.nativecore.NewReleaseFound
import org.resonate.android.nativecore.NewReleasesLooked

class NewReleasesTest {
    private val tidal =
        NewReleaseFound(
            group = "55555555-5555-4555-8555-555555555555",
            artist = "The band",
            title = "Tidal",
            kind = "Album",
            released = "Nov 20, 2026",
            covered = false,
        )

    @Test
    fun theLookRunsOnlyWhileChosenOnlineAndInFront() {
        assertTrue(NewReleases.mayLook(chosen = true, online = true, foreground = true))
        assertFalse(NewReleases.mayLook(chosen = false, online = true, foreground = true))
        assertFalse(NewReleases.mayLook(chosen = true, online = false, foreground = true))
        assertFalse(NewReleases.mayLook(chosen = true, online = true, foreground = false))
    }

    @Test
    fun aLookGoesOnUntilTheBoundarySaysWhyItStopped() {
        assertTrue(NewReleases.goesOn(NewReleasesLooked(8u, 1u, null)))
        assertFalse(NewReleases.goesOn(NewReleasesLooked(3u, 0u, EnrichmentStop.FINISHED)))
        assertFalse(NewReleases.goesOn(NewReleasesLooked(0u, 0u, EnrichmentStop.METERED)))
    }

    @Test
    fun aFirstLookWaitsTwoMinutesAndLaterLooksWaitAnHourFromTheLast() {
        assertEquals(NewReleases.FIRST_LOOK_MS, NewReleases.waitUntil(lookedAtMs = null, nowMs = 1_000L))
        assertEquals(
            NewReleases.LOOKED_AT_EVERY_MS,
            NewReleases.waitUntil(lookedAtMs = 10_000L, nowMs = 10_000L),
        )
        assertEquals(
            NewReleases.LOOKED_AT_EVERY_MS - 15_000L,
            NewReleases.waitUntil(lookedAtMs = 10_000L, nowMs = 25_000L),
        )
        assertEquals(
            0L,
            NewReleases.waitUntil(lookedAtMs = 10_000L, nowMs = 10_000L + NewReleases.LOOKED_AT_EVERY_MS + 5_000L),
        )
    }

    @Test
    fun aReleaseIsToldByItsArtistItsTitleItsKindAndItsDay() {
        assertEquals("New from The band", NewReleases.toldTitle(English, tidal))
        assertEquals("Tidal · Album · Nov 20, 2026", NewReleases.toldText(tidal))
        assertEquals("The band · Album · Nov 20, 2026", NewReleases.line(tidal))
        assertEquals("Tidal", NewReleases.toldText(tidal.copy(kind = "", released = "")))
        assertEquals("1 new release from the artists you hold", NewReleases.toldInTheApp(English, listOf(tidal)))
        assertEquals(
            "2 new releases from the artists you hold",
            NewReleases.toldInTheApp(English, listOf(tidal, tidal)),
        )
    }

    @Test
    fun aCardsDetailHasRoomForTheDayAfterTheArtistAndTheKindAtEveryTextSize() {
        assertEquals(3, NewReleases.detailLinesAt(1f))
        assertEquals(3, NewReleases.detailLinesAt(1.3f))
        assertEquals(3, NewReleases.detailLinesAt(2f))
    }
}
