package org.resonate.android.lab

import android.app.Application
import android.content.Intent
import org.junit.Assert.assertEquals
import org.junit.Test
import org.junit.runner.RunWith
import org.resonate.android.StageRequest
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config

@RunWith(RobolectricTestRunner::class)
@Config(sdk = [36], application = Application::class)
class LabStageTest {
    @Test
    fun anIntentWithoutTheLabExtraIsOrdinary() {
        assertEquals(StageRequest.Ordinary, LabStage.asked(Intent()))
    }

    @Test
    fun anIntentWithTheLabExtraCarriesItsSceneName() {
        val intent = Intent().putExtra(LabLaunch.EXTRA, "hebrew-rtl")

        assertEquals(StageRequest.Asked("hebrew-rtl"), LabStage.asked(intent))
    }

    @Test
    fun anIntentWithABlankOrNonStringLabExtraIsStillAsked() {
        val blank = Intent().putExtra(LabLaunch.EXTRA, "")
        val wrongType = Intent().putExtra(LabLaunch.EXTRA, true)

        assertEquals(StageRequest.Asked(""), LabStage.asked(blank))
        assertEquals(StageRequest.Asked(null), LabStage.asked(wrongType))
    }
}
