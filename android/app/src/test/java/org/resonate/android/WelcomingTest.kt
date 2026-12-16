package org.resonate.android

import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class WelcomingTest {
    private fun unasked(): EarlierInstall = throw AssertionError("A stored marker is read alone")

    @Test
    fun aFreshInstallIsWelcomedOnce() {
        assertFalse(Welcomes.welcomed(null) { EarlierInstall.NONE })
        assertTrue(Welcomes.settles(null))
    }

    @Test
    fun anInstallFromBeforeTheMarkerCountsAsWelcomedByWhatItAlreadyKeeps() {
        val catalog = EarlierInstall(catalog = true, choices = false, folders = false)
        val choices = EarlierInstall(catalog = false, choices = true, folders = false)
        val folders = EarlierInstall(catalog = false, choices = false, folders = true)

        assertTrue(Welcomes.welcomed(null) { catalog })
        assertTrue(Welcomes.welcomed(null) { choices })
        assertTrue(Welcomes.welcomed(null) { folders })
        assertTrue(
            Welcomes.welcomed(null) {
                EarlierInstall(catalog = true, choices = true, folders = true)
            }
        )
    }

    @Test
    fun aTourLeftMidwayIsShownAgainThoughTheCatalogNowExists() {
        assertFalse(Welcomes.welcomed(false, ::unasked))
        assertFalse(Welcomes.settles(false))
    }

    @Test
    fun aTourFinishedOrSkippedIsNeverShownByItselfAgain() {
        assertTrue(Welcomes.welcomed(true, ::unasked))
        assertFalse(Welcomes.settles(true))
    }

    @Test
    fun theSignsOfAnEarlierInstallAreTheCatalogTheStoredChoicesAndTheGrantedFolders() {
        assertTrue(EarlierInstall.CATALOG == "documents.sqlite")
        assertTrue(EarlierInstall.CHOICES == listOf("appearance", "library-features", "playback"))
        assertFalse(EarlierInstall.NONE.any)
    }
}
