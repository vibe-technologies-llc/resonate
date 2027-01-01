package org.resonate.android.ui.settings

import org.junit.Assert.assertEquals
import org.junit.Test
import org.resonate.android.English
import org.resonate.android.Readiness
import org.resonate.android.emptyAccount
import org.resonate.android.nativecore.DownloadAccount
import org.resonate.android.nativecore.MusicProvider

class ProviderWordsTest {
    @Test
    fun anAccountIsSummarisedByWhereItIsAskedAndWhetherItIsReady() {
        val subsonic =
            DownloadAccount(MusicProvider.SUBSONIC, " https://music.example/ ", "me", "pw", "", "", "")
        val hifi = emptyAccount(MusicProvider.HIFI_API).copy(password = "key")

        assertEquals("music.example · Ready", accountSummary(English, subsonic, true, Readiness.READY))
        assertEquals("music.example · Off", accountSummary(English, subsonic, false, Readiness.READY))
        assertEquals(
            "Hosted service · Ready",
            accountSummary(English, emptyAccount(MusicProvider.MONOCHROME), true, Readiness.READY),
        )
        assertEquals(
            "No server yet · Needs a server address",
            accountSummary(English, emptyAccount(MusicProvider.SUBSONIC), true, Readiness.MISSING_SERVER),
        )
        assertEquals("Your own server · Ready", accountSummary(English, hifi, true, Readiness.READY))
        assertEquals(
            "jelly.example · Ready",
            accountSummary(
                English,
                DownloadAccount(
                    MusicProvider.JELLYFIN,
                    "https://jelly.example/",
                    "me",
                    "pw",
                    "",
                    "",
                    "",
                ),
                true,
                Readiness.READY,
            ),
        )
        assertEquals(
            "No server yet · Needs a server address",
            accountSummary(English, emptyAccount(MusicProvider.JELLYFIN), true, Readiness.MISSING_SERVER),
        )
        assertEquals(
            "Your subscription · Needs a TIDAL client ID",
            accountSummary(English, emptyAccount(MusicProvider.TIDAL), true, Readiness.MISSING_CLIENT),
        )
    }

    @Test
    fun theLeadSaysHowManySourcesAreAsked() {
        assertEquals("No source is set up yet.", accountsLead(English, 0))
        assertEquals("One source is asked for each song.", accountsLead(English, 1))
        assertEquals(
            "3 sources are asked for each song, and the highest one that has it delivers it.",
            accountsLead(English, 3),
        )
    }
}
