package org.resonate.android.ui.settings

import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test
import org.resonate.android.BALANCE_CENTRE_DETENT
import org.resonate.android.BalanceHold
import org.resonate.android.English
import org.resonate.android.nativecore.Polarity
import org.resonate.android.snappedBalance

class BalanceControlsTest {
    @Test
    fun balanceSnapsNearCentreAndClampsAtBothEnds() {
        assertEquals(0.toByte(), snappedBalance(0f))
        assertEquals(0.toByte(), snappedBalance(BALANCE_CENTRE_DETENT.toFloat()))
        assertEquals(0.toByte(), snappedBalance(-BALANCE_CENTRE_DETENT.toFloat()))
        assertEquals((BALANCE_CENTRE_DETENT + 1).toByte(), snappedBalance((BALANCE_CENTRE_DETENT + 1).toFloat()))
        assertEquals((-BALANCE_CENTRE_DETENT - 1).toByte(), snappedBalance((-BALANCE_CENTRE_DETENT - 1).toFloat()))
        assertEquals((-100).toByte(), snappedBalance(-150f))
        assertEquals(100.toByte(), snappedBalance(150f))
    }

    @Test
    fun balanceWordsSayCentreOrTheSideAndPercent() {
        assertEquals("Centre", balanceWords(English, 0))
        assertEquals("30% left", balanceWords(English, (-30).toByte()))
        assertEquals("45% right", balanceWords(English, 45.toByte()))
    }

    @Test
    fun polarityChoicesCoverEveryPolarity() {
        val choices = polarityChoices(English)

        assertEquals(Polarity.entries, choices.map { it.value })
    }

    @Test
    fun aBalanceStillHeldAsTheOutputOrSetupChangesIsKeptUnderThePreviousOne() {
        val hold = BalanceHold()
        val keptBySetup = mutableMapOf("standard" to 0.toByte(), "headphones" to 15.toByte())
        var active = "standard"

        hold.preview((-40).toByte())

        val flushed = hold.take()
        if (flushed != null) keptBySetup[active] = flushed
        active = "headphones"

        assertEquals((-40).toByte(), keptBySetup["standard"])
        assertEquals(15.toByte(), keptBySetup["headphones"])
        assertNull(hold.take())

        hold.preview(25.toByte())
        hold.clear()
        assertNull(hold.take())
    }
}
