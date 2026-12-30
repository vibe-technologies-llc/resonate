package org.resonate.android.ui.settings

import org.junit.Assert.assertEquals
import org.junit.Test
import org.resonate.android.English
import org.resonate.android.nativecore.GainMode

class ProcessingChoicesTest {
    @Test
    fun everyReplayGainModeIsOffered() {
        assertEquals(GainMode.entries.toList(), gainChoices(English).map { it.value })
    }
}
