package org.resonate.android

import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test

class KeptLayoutTest {
    private val upgrade: (String) -> String = { "$it upgraded" }

    @Test
    fun aLayoutKeptBeforeOptionalPartsIsUpgraded() {
        assertEquals("{album} [live] upgraded", KeptLayout.read(null, "{album} [live]", upgrade))
    }

    @Test
    fun aLayoutKeptSinceIsReadAsItStands() {
        assertEquals("{album}[ ({label})]", KeptLayout.read("{album}[ ({label})]", "older", upgrade))
    }

    @Test
    fun nothingKeptReadsAsNothing() {
        assertNull(KeptLayout.read(null, null, upgrade))
    }
}
