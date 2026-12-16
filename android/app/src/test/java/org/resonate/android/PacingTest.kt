package org.resonate.android

import java.util.Locale
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import org.resonate.android.nativecore.SpeedHold

class PacingTest {
    private val steps = listOf(0.5, 0.75, 0.9, 1.0, 1.1, 1.25, 1.5, 1.75, 2.0)

    @Test
    fun aSpeedReadsWithTheDecimalMarkOfTheListenersLocaleAndNoTrailingZeros() {
        val english = Pacing.figure(1.5, Locale.UK)
        val french = Pacing.figure(0.75, Locale.FRANCE)
        val whole = Pacing.figure(2.0, Locale.UK)

        assertEquals("1.5", english)
        assertEquals("0,75", french)
        assertEquals("2", whole)
    }

    @Test
    fun aSessionsSpeedIsHeldBetweenTheSlowestAndFastestStepsAndNonsenseIsRefused() {
        val within = Pacing.asked(1.3f, steps)
        val tooFast = Pacing.asked(3f, steps)
        val tooSlow = Pacing.asked(0.25f, steps)
        val stopped = Pacing.asked(0f, steps)
        val unknown = Pacing.asked(Float.NaN, steps)
        val noSteps = Pacing.asked(1f, emptyList())

        assertEquals(1.3, within!!, 0.0001)
        assertEquals(2.0, tooFast!!, 0.0)
        assertEquals(0.5, tooSlow!!, 0.0)
        assertNull(stopped)
        assertNull(unknown)
        assertNull(noSteps)
    }

    @Test
    fun theSessionIsToldTheSpeedHeardWithThePitchOnlyMovedAsATape() {
        val kept = Pacing.parameters(Pace(1.5, false, 1.5, null))
        val tape = Pacing.parameters(Pace(0.75, true, 0.75, null))
        val held = Pacing.parameters(Pace(1.5, true, 1.0, SpeedHold.PARTY))

        assertEquals(1.5f, kept.speed)
        assertEquals(1f, kept.pitch)
        assertEquals(0.75f, tape.speed)
        assertEquals(0.75f, tape.pitch)
        assertEquals(1f, held.speed)
        assertEquals(1f, held.pitch)
    }

    @Test
    fun thePlaceMovesOnAtTheSpeedHeard() {
        val twice = Pacing.reached(10_000, 1_000, 2.0)
        val half = Pacing.reached(10_000, 1_000, 0.5)
        val normal = Pacing.reached(10_000, 1_000, Pacing.NORMAL)

        assertEquals(12_000, twice)
        assertEquals(10_500, half)
        assertEquals(11_000, normal)
    }

    @Test
    fun eachHoldIsToldByItsOwnSentenceAndOnlyAChosenSpeedCountsAsMoved() {
        val sentences = SpeedHold.entries.map(Pacing::heldBy)

        assertEquals(sentences.size, sentences.toSet().size)
        assertTrue(Pace(1.25, false, 1.0, SpeedHold.STREAM).moved)
        assertFalse(Pace(1.0, true, 1.0, SpeedHold.PARTY).moved)
    }
}
