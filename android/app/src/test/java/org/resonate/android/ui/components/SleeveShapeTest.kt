package org.resonate.android.ui.components

import androidx.compose.ui.unit.dp
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class SleeveShapeTest {
    @Test
    fun aCoverIsWholeAboveTheFadeGoneBelowItAndNeverGainsStrengthOnTheWay() {
        assertEquals(1f, SleeveFade.strength(0f))
        assertEquals(1f, SleeveFade.strength(SleeveFade.WHOLE_UNTIL))
        assertEquals(0f, SleeveFade.strength(SleeveFade.GONE_AT))
        assertEquals(0f, SleeveFade.strength(1f))

        val strengths = SleeveFade.stops.map { it.strength }

        assertEquals(strengths.sortedDescending(), strengths)
    }

    @Test
    fun anUprightPhoneLeadsWithACoverOfItsOwnWidthAndTheWordsBeginWhereItHasGone() {
        val shape = SleeveShape.of(width = 411.dp, windowHeight = 900.dp, largeText = false)
        val cover = shape.cover(411.dp)

        assertFalse(shape.beside)
        assertEquals(411.dp, cover.width)
        assertEquals(411.dp, cover.height)
        assertEquals(411.dp * SleeveFade.GONE_AT, shape.wordsBegin(cover.height))
    }

    @Test
    fun largeTextTakesAShorterCover() {
        val cover = SleeveShape.of(411.dp, 900.dp, largeText = true).cover(400.dp)

        assertEquals(400.dp, cover.width)
        assertEquals(400.dp * SleeveShape.LARGE_TEXT_HEIGHT, cover.height)
    }

    @Test
    fun aWideOrAShortWindowPutsTheCoverBesideTheWordsWithinItsWidest() {
        val tablet = SleeveShape.of(width = 1200.dp, windowHeight = 900.dp, largeText = false)
        val sideways = SleeveShape.of(width = 560.dp, windowHeight = 400.dp, largeText = false)

        assertTrue(tablet.beside)
        assertTrue(sideways.beside)
        assertEquals(SleeveShape.besideWidest, tablet.cover(1200.dp).width)
        assertEquals(0.dp, tablet.wordsBegin(380.dp))
    }

    @Test
    fun theHeadlineStepsDownAsTheTitleGrows() {
        assertEquals(HeadlineScale.GRAND, HeadlineScale.of("Evensong"))
        assertEquals(HeadlineScale.BROAD, HeadlineScale.of("a".repeat(25)))
        assertEquals(HeadlineScale.PLAIN, HeadlineScale.of("a".repeat(49)))
    }

    @Test
    fun thePlayersCoverBleedsOnlyWhereItsControlsHaveRoomBeneath() {
        assertTrue(PlayerCover.bleeds(width = 411.dp, height = 891.dp, topInset = 24.dp))
        assertFalse(PlayerCover.bleeds(width = 411.dp, height = 700.dp, topInset = 24.dp))
        assertFalse(PlayerCover.bleeds(width = 891.dp, height = 411.dp, topInset = 24.dp))
        assertFalse(PlayerCover.bleeds(width = 0.dp, height = 891.dp, topInset = 24.dp))
    }

    @Test
    fun thePlayersCoverTakesTheHeightItsControlsLeaveUpToThreeTenthsOverItsWidth() {
        val snug = PlayerCover.height(width = 400.dp, height = 780.dp, topInset = 24.dp)

        assertEquals(520.dp, PlayerCover.height(width = 400.dp, height = 1000.dp, topInset = 24.dp))
        assertEquals(400.dp, PlayerCover.height(width = 400.dp, height = 700.dp, topInset = 24.dp))
        assertEquals(PlayerCover.controlsPacked.value, 780f - PlayerCover.room(snug, 24.dp).value, 0.01f)
    }
}
