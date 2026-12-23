package org.resonate.android.ui.welcome

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test
import org.resonate.android.Accent
import org.resonate.android.Appearance
import org.resonate.android.English
import org.resonate.android.KeptAccount
import org.resonate.android.ProviderAccountBook
import org.resonate.android.ThemeMode
import org.resonate.android.emptyAccount
import org.resonate.android.nativecore.DevicePlatform
import org.resonate.android.nativecore.DownloadAccount
import org.resonate.android.nativecore.MusicProvider
import org.resonate.android.nativecore.SyncedDevice

class TourWordsTest {
    @Test
    fun forwardWalksTheStepsThenTheGuidesCardsAndFinishesFromTheLast() {
        assertEquals(TourMove.ToStep(WelcomeStep.LOOK), TourFlow.forward(WelcomeStep.HELLO, 0))
        assertEquals(TourMove.ToCard(1), TourFlow.forward(WelcomeStep.GUIDE, 0))
        assertEquals(
            TourMove.ToStep(WelcomeStep.DONE),
            TourFlow.forward(WelcomeStep.GUIDE, GuideCard.entries.lastIndex),
        )
        assertEquals(TourMove.Finish, TourFlow.forward(WelcomeStep.DONE, 0))
    }

    @Test
    fun backwardReturnsACardThenAStepAndLeavesOnlyAReturnVisitFromTheFirst() {
        assertEquals(TourMove.ToCard(2), TourFlow.backward(WelcomeStep.GUIDE, 3, returning = false))
        assertEquals(
            TourMove.ToStep(WelcomeStep.ACCOUNTS),
            TourFlow.backward(WelcomeStep.GUIDE, 0, returning = false),
        )
        assertEquals(TourMove.Stay, TourFlow.backward(WelcomeStep.HELLO, 0, returning = false))
        assertEquals(TourMove.Finish, TourFlow.backward(WelcomeStep.HELLO, 0, returning = true))
    }

    @Test
    fun skippingIsOfferedBetweenTheWelcomeAndTheEnd() {
        assertFalse(TourFlow.skips(WelcomeStep.HELLO))
        assertTrue(TourFlow.skips(WelcomeStep.LOOK))
        assertTrue(TourFlow.skips(WelcomeStep.GUIDE))
        assertFalse(TourFlow.skips(WelcomeStep.DONE))
    }

    @Test
    fun eachAccountSaysWhetherItIsSetUp() {
        val none = AccountsHeld()
        val some =
            AccountsHeld(
                services = 2,
                lastfm = true,
                listenbrainz = true,
                spotify = true,
                devices = 1,
            )

        assertEquals("Not set up", TourWords.services(English, none))
        assertEquals("2 services set up", TourWords.services(English, some))
        assertEquals("Last.fm signed in", TourWords.scrobbling(English, none.copy(lastfm = true)))
        assertEquals(
            "ListenBrainz connected",
            TourWords.scrobbling(English, none.copy(listenbrainz = true)),
        )
        assertEquals("Last.fm and ListenBrainz connected", TourWords.scrobbling(English, some))
        assertEquals("Signed in", TourWords.spotify(English, some))
        assertEquals("Paired with 1 device", TourWords.devices(English, some))
        assertEquals(6, some.count)
        assertEquals("6 set up", TourWords.accounts(English, some))
        assertEquals("Not set up", TourWords.accounts(English, none))
    }

    @Test
    fun onlyAServiceSignedInAndAnotherDeviceCountAsBroughtIn() {
        val monochrome = KeptAccount(1, true, emptyAccount(MusicProvider.MONOCHROME))
        val subsonic =
            KeptAccount(
                2,
                true,
                DownloadAccount(
                    MusicProvider.SUBSONIC,
                    "https://music.example",
                    "me",
                    "pw",
                    "",
                    "",
                    "",
                ),
            )
        val here = SyncedDevice("01", "Phone", DevicePlatform.ANDROID, true, true, true)
        val desk = SyncedDevice("02", "Desk", DevicePlatform.LINUX, false, false, false)

        assertEquals(0, AccountsHeld.servicesBrought(null))
        assertEquals(0, AccountsHeld.servicesBrought(ProviderAccountBook(listOf(monochrome))))
        assertEquals(
            1,
            AccountsHeld.servicesBrought(ProviderAccountBook(listOf(monochrome, subsonic))),
        )
        assertEquals(0, AccountsHeld.otherDevices(listOf(here)))
        assertEquals(1, AccountsHeld.otherDevices(listOf(here, desk)))
        assertFalse(AccountsHeld(devices = 0).paired)
    }

    @Test
    fun theSummarySaysTheLookAndWhatTheLibraryHolds() {
        assertEquals(
            "Dark · Teal",
            TourWords.look(English, Appearance(ThemeMode.DARK, Accent.TEAL)),
        )
        assertEquals("System · Mauve", TourWords.look(English, Appearance()))
        assertEquals("System · Wallpaper", TourWords.look(English, Appearance(accent = null)))
        assertEquals("No music yet", TourWords.library(English, LibraryHeld()))
        assertEquals("1 source chosen", TourWords.library(English, LibraryHeld(sources = 1)))
        assertEquals(
            "Still reading your music",
            TourWords.library(English, LibraryHeld(1, true, 3, 0)),
        )
        assertEquals(
            "26 songs in your library",
            TourWords.library(English, LibraryHeld(1, false, 26, 26)),
        )
    }
}
