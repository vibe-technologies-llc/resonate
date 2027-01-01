package org.resonate.android

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import org.resonate.android.nativecore.DownloadAccount
import org.resonate.android.nativecore.MintedJellyfinDevice
import org.resonate.android.nativecore.MusicProvider

class ProviderAccountBookTest {
    private fun subsonic(server: String, user: String = "me", password: String = "pw") =
        DownloadAccount(MusicProvider.SUBSONIC, server, user, password, "", "", "")

    private val appleMusic = emptyAccount(MusicProvider.APPLE_MUSIC)

    private val tidal = DownloadAccount(MusicProvider.TIDAL, "", "", "", "client", "", "token")

    @Test
    fun severalAccountsOfOneKindAreKeptInTheOrderTheyWereAdded() {
        val book =
            ProviderAccountBook()
                .saved(1, subsonic("https://a"))
                .saved(2, subsonic("https://b"))
                .saved(3, emptyAccount(MusicProvider.MONOCHROME))

        assertEquals(listOf(1L, 2L, 3L), book.kept.map { it.id })
        assertEquals(listOf("https://a", "https://b", ""), book.asked.map { it.server })
        assertEquals(4L, book.nextId())
    }

    @Test
    fun savingAnExistingIdReplacesTheAccountAndKeepsItsSwitch() {
        val book =
            ProviderAccountBook()
                .saved(1, subsonic("https://a"))
                .turned(1, false)
                .saved(1, subsonic("https://changed"))

        assertEquals(1, book.kept.size)
        assertEquals("https://changed", book.account(1)?.account?.server)
        assertFalse(book.account(1)?.on == true)
    }

    @Test
    fun anAccountSwitchedOffOrNotReadyIsNotAsked() {
        val book =
            ProviderAccountBook()
                .saved(1, subsonic("https://a"))
                .saved(2, subsonic("https://b"))
                .saved(3, subsonic(""))
                .saved(4, subsonic("https://d", password = ""))
                .turned(2, false)

        assertEquals(listOf("https://a"), book.asked.map { it.server })
        assertTrue(book.ready)
        assertFalse(book.turned(1, false).ready)
    }

    @Test
    fun readinessFollowsWhatEachKindNeeds() {
        assertEquals(Readiness.READY, emptyAccount(MusicProvider.MONOCHROME).readiness(appleMusicSignedIn = false))
        assertEquals(Readiness.READY, emptyAccount(MusicProvider.HIFI_API).readiness(appleMusicSignedIn = false))
        assertEquals(Readiness.MISSING_SERVER, emptyAccount(MusicProvider.SUBSONIC).readiness(appleMusicSignedIn = false))
        assertEquals(Readiness.MISSING_LOGIN, subsonic("https://a", user = " ").readiness(appleMusicSignedIn = false))
        assertEquals(Readiness.MISSING_CLIENT, emptyAccount(MusicProvider.TIDAL).readiness(appleMusicSignedIn = false))
        assertEquals(
            Readiness.NEEDS_SIGN_IN,
            emptyAccount(MusicProvider.TIDAL).copy(clientId = "client").readiness(appleMusicSignedIn = false),
        )
        assertEquals(Readiness.READY, tidal.readiness(appleMusicSignedIn = false))
    }

    @Test
    fun anAppleMusicAccountIsReadyOnlyWhileThePlayerHoldsItsSession() {
        val book = ProviderAccountBook().saved(1, appleMusic).saved(2, subsonic("https://a"))
        val signedIn = book.copy(appleMusicSignedIn = true)

        assertEquals(Readiness.SIGNED_OUT, book.readiness(book.kept.first()))
        assertEquals(listOf("https://a"), book.asked.map { it.server })

        assertEquals(Readiness.READY, signedIn.readiness(signedIn.kept.first()))
        assertEquals(listOf(appleMusic, subsonic("https://a")), signedIn.asked)
    }

    @Test
    fun signingInToAppleMusicAddsItOnceAndSigningOutTakesItAway() {
        val book = ProviderAccountBook().saved(1, subsonic("https://a"))

        val signedIn = book.appleMusicSettled(true)
        val again = signedIn.turned(2, false).appleMusicSettled(true)
        val signedOut = again.appleMusicSettled(false)

        assertEquals(listOf(1L, 2L), signedIn.kept.map { it.id })
        assertEquals(appleMusic, signedIn.account(2)?.account)
        assertFalse(signedIn.accepts(MusicProvider.APPLE_MUSIC))
        assertEquals(signedIn.turned(2, false), again)
        assertEquals(book, signedOut)
    }

    @Test
    fun removingAnAccountLeavesTheOthers() {
        val book =
            ProviderAccountBook().saved(1, subsonic("https://a")).saved(2, subsonic("https://b"))
        val removed = book.removed(1)

        assertNull(removed.account(1))
        assertEquals(listOf(2L), removed.kept.map { it.id })
        assertTrue(removed.removed(2).kept.isEmpty())
        assertFalse(removed.removed(2).ready)
    }

    @Test
    fun onlyOneTidalAccountIsKeptSinceARenewedTokenCannotSayWhichItBelongsTo() {
        val book = ProviderAccountBook().saved(1, tidal)

        assertFalse(book.accepts(MusicProvider.TIDAL))
        assertTrue(book.accepts(MusicProvider.SUBSONIC))
        assertEquals(book, book.saved(2, tidal.copy(refreshToken = "other")))
        assertTrue(book.removed(1).accepts(MusicProvider.TIDAL))
    }

    @Test
    fun aRenewedTokenReachesTheTidalAccountAlone() {
        val book = ProviderAccountBook().saved(1, subsonic("https://a")).saved(2, tidal)
        val renewed = book.renewed("fresh")

        assertEquals("fresh", renewed.account(2)?.account?.refreshToken)
        assertEquals(book.account(1), renewed.account(1))
    }

    private fun jellyfin(
        server: String,
        user: String = "me",
        token: String = "",
        userId: String = "",
        device: String = "",
    ) = DownloadAccount(MusicProvider.JELLYFIN, server, user, "pw", "", "", "", token, userId, device)

    @Test
    fun aMintedDeviceIsKeptOnTheJellyfinAccountThatSignedInUnderIt() {
        val book =
            ProviderAccountBook()
                .saved(1, jellyfin("https://a"))
                .saved(2, jellyfin("https://b", user = "you"))
                .saved(3, subsonic("https://a"))
        val kept = book.deviceMinted(listOf(MintedJellyfinDevice("https://a", "me", "install-1")))

        assertEquals("install-1", kept.account(1)?.account?.device)
        assertEquals(book.account(2), kept.account(2))
        assertEquals(book.account(3), kept.account(3))
        assertEquals(kept, kept.deviceMinted(listOf(MintedJellyfinDevice("https://a", "me", "install-2"))))
    }

    @Test
    fun aSecondSignInIsSentUnderTheDeviceTheFirstWasKept() {
        val kept =
            ProviderAccountBook()
                .saved(1, jellyfin("https://a"))
                .deviceMinted(listOf(MintedJellyfinDevice("https://a", "me", "install-1")))
        val sent = kept.asked.map { it.device }
        val typedAgain = kept.saved(1, jellyfin("https://a", user = "me"))

        assertEquals(listOf("install-1"), sent)
        assertEquals("install-1", typedAgain.account(1)?.account?.device)
        assertEquals(listOf("install-1"), typedAgain.asked.map { it.device })
        assertFalse(typedAgain.account(1)!!.account.holdsAQuickConnectSession())
    }

    @Test
    fun aQuickConnectSessionLetGoTakesItsDeviceWithIt() {
        val session = jellyfin("https://a", token = "t", userId = "u", device = "issued")
        val book = ProviderAccountBook().saved(1, session)
        val letGo = book.saved(1, session.withoutTheQuickConnectSession())

        assertEquals("", letGo.account(1)?.account?.device)
        assertEquals(
            "install-1",
            letGo
                .deviceMinted(listOf(MintedJellyfinDevice("https://a", "me", "install-1")))
                .account(1)
                ?.account
                ?.device,
        )
    }

    @Test
    fun aSessionKeepsTheDeviceItWasIssuedTo() {
        val session = jellyfin("https://a", token = "t", userId = "u", device = "issued")
        val book = ProviderAccountBook().saved(1, session)

        assertEquals(
            book,
            book.deviceMinted(listOf(MintedJellyfinDevice("https://a", "me", "install-1"))),
        )
    }
}
