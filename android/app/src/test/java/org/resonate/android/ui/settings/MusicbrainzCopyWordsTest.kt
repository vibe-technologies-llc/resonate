package org.resonate.android.ui.settings

import java.time.ZoneOffset
import java.util.Locale
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import org.resonate.android.Bidi
import org.resonate.android.English
import org.resonate.android.nativecore.MusicbrainzCopy
import org.resonate.android.nativecore.MusicbrainzCopyStanding

class MusicbrainzCopyWordsTest {
    private val dump = "20261111-002335"

    private fun copy(
        standing: MusicbrainzCopyStanding,
        dump: String? = null,
        bytes: ULong = 10_300_000_000uL,
        amendedTo: ULong? = null,
        amendedAt: ULong? = null,
        received: ULong = 0uL,
        of: ULong = 0uL,
    ) = MusicbrainzCopy(standing, dump, bytes, amendedTo, amendedAt, received, of)

    private fun said(text: String) = text.replace(' ', ' ').replace(' ', ' ')

    @Test
    fun theStateIsWhyNoneIsHeldOrThatOneIs() {
        fun stateOf(copy: MusicbrainzCopy?, keeping: Boolean = true) = musicbrainzCopyState(copy, keeping)

        assertEquals(MusicbrainzCopyState.OFF, stateOf(copy(MusicbrainzCopyStanding.OFF), keeping = false))
        assertEquals(MusicbrainzCopyState.LOOKING, stateOf(null))
        assertEquals(MusicbrainzCopyState.LOOKING, stateOf(copy(MusicbrainzCopyStanding.LOOKING)))
        assertEquals(MusicbrainzCopyState.NO_DEVICE, stateOf(copy(MusicbrainzCopyStanding.NO_DEVICE_HOLDS_ONE)))
        assertEquals(MusicbrainzCopyState.WAITING, stateOf(copy(MusicbrainzCopyStanding.WAITING_FOR_TRANSFERS)))
        assertEquals(MusicbrainzCopyState.NO_ROOM, stateOf(copy(MusicbrainzCopyStanding.NO_ROOM)))
        assertEquals(MusicbrainzCopyState.RECEIVING, stateOf(copy(MusicbrainzCopyStanding.RECEIVING)))
        assertEquals(MusicbrainzCopyState.HELD, stateOf(copy(MusicbrainzCopyStanding.HELD, dump)))
        assertEquals(
            MusicbrainzCopyState.HELD,
            stateOf(copy(MusicbrainzCopyStanding.WAITING_FOR_TRANSFERS, dump)),
        )
        assertEquals(MusicbrainzCopyState.HELD, stateOf(copy(MusicbrainzCopyStanding.OFF, dump), keeping = false))
    }

    @Test
    fun eachStateHasItsOwnHeadline() {
        val headlines =
            MusicbrainzCopyState.entries.map { musicbrainzCopyHeadline(English, it) }

        assertEquals(headlines.size, headlines.toSet().size)
        assertEquals(
            "Receiving a copy from another device",
            musicbrainzCopyHeadline(English, MusicbrainzCopyState.RECEIVING),
        )
        assertEquals(
            "A copy is held on this phone",
            musicbrainzCopyHeadline(English, MusicbrainzCopyState.HELD),
        )
    }

    @Test
    fun theProgressIsTheBytesReceivedOverTheBytesOfTheCopy() {
        val received =
            copy(MusicbrainzCopyStanding.RECEIVING, received = 2_575_000_000uL, of = 10_300_000_000uL)

        val progress = musicbrainzCopyProgress(English, received)

        assertEquals(0.25f, progress?.fraction ?: -1f, 0.0001f)
        assertEquals(25, progress?.percent)
        assertEquals("2.6 of ${Bidi.leftToRight("10.3 GB")} · 25%", progress?.line)
    }

    @Test
    fun theProgressStaysWithinTheBarAndIsNoneBeforeTheSizeIsKnown() {
        val over = copy(MusicbrainzCopyStanding.RECEIVING, received = 11_000_000_000uL, of = 10_300_000_000uL)
        val unsized = copy(MusicbrainzCopyStanding.RECEIVING, received = 5uL, of = 0uL)

        assertEquals(1f, musicbrainzCopyProgress(English, over)?.fraction ?: -1f, 0.0001f)
        assertEquals(100, musicbrainzCopyProgress(English, over)?.percent)
        assertNull(musicbrainzCopyProgress(English, unsized))
        assertNull(musicbrainzCopyProgress(English, null))
    }

    @Test
    fun theExportsDateIsReadFromTheDumpName() {
        assertEquals("Nov 11, 2026", musicbrainzCopyDumpDate(dump, Locale.US))
        assertEquals("11 Nov 2026", musicbrainzCopyDumpDate(dump, Locale.UK))
        assertNull(musicbrainzCopyDumpDate("latest", Locale.US))
        assertNull(musicbrainzCopyDumpDate("20269999-000000", Locale.US))
    }

    @Test
    fun aHeldCopySaysItsExportItsSizeAndWhereItsChangesFollowTo() {
        val held =
            copy(
                MusicbrainzCopyStanding.HELD,
                dump,
                amendedTo = 196_412uL,
                amendedAt = 1_794_000_000uL,
            )

        val facts = musicbrainzCopyFacts(English, held, Locale.US, ZoneOffset.UTC)

        assertEquals(listOf("Export", "Size", "Changes followed"), facts.map { it.label })
        assertEquals("Nov 11, 2026", facts[0].value)
        assertEquals(Bidi.leftToRight("10.3 GB"), facts[1].value)
        assertEquals("Up to packet 196412, applied Nov 6, 2026, 9:20 PM", said(facts[2].value))
    }

    @Test
    fun aCopyNotYetFollowedOrWithAnUnreadableNameSaysLess() {
        val plain = copy(MusicbrainzCopyStanding.HELD, dump)
        val unnamed = copy(MusicbrainzCopyStanding.HELD, "latest", amendedTo = 7uL)

        val facts = musicbrainzCopyFacts(English, plain, Locale.US, ZoneOffset.UTC)
        val named = musicbrainzCopyFacts(English, unnamed, Locale.US, ZoneOffset.UTC)

        assertEquals(listOf("Export", "Size"), facts.map { it.label })
        assertEquals("latest", named[0].value)
        assertEquals("Up to packet 7", named[2].value)
        assertTrue(musicbrainzCopyFacts(English, copy(MusicbrainzCopyStanding.LOOKING), Locale.US, ZoneOffset.UTC).isEmpty())
        assertTrue(musicbrainzCopyFacts(English, null, Locale.US, ZoneOffset.UTC).isEmpty())
    }

    @Test
    fun theSwitchSaysWhereACopyIsFetchedFromAndOverWhat() {
        assertEquals(
            "Lookups are answered on this phone, with no internet. A copy takes about ${Bidi.leftToRight("10 GB")} here and is fetched only over Wi-Fi, from a desktop that keeps one.",
            musicbrainzCopyEffect(English, false),
        )
        assertTrue(musicbrainzCopyEffect(English, true).contains("mobile data"))
    }

    @Test
    fun aCopyCanBeRemovedWhileOneIsHeldOrBeingReceived() {
        assertTrue(musicbrainzCopyRemovable(copy(MusicbrainzCopyStanding.HELD, dump)))
        assertTrue(musicbrainzCopyRemovable(copy(MusicbrainzCopyStanding.RECEIVING, received = 1uL, of = 2uL)))
        assertFalse(musicbrainzCopyRemovable(copy(MusicbrainzCopyStanding.LOOKING)))
        assertFalse(musicbrainzCopyRemovable(copy(MusicbrainzCopyStanding.OFF)))
        assertFalse(musicbrainzCopyRemovable(null))
    }

    @Test
    fun theReadingQuickensOnlyWhileACopyIsReceived() {
        assertTrue(musicbrainzCopyReceiving(copy(MusicbrainzCopyStanding.RECEIVING)))
        assertFalse(musicbrainzCopyReceiving(copy(MusicbrainzCopyStanding.HELD, dump)))
        assertFalse(musicbrainzCopyReceiving(null))
    }

    @Test
    fun theSettingIsFoundUnderMusicbrainzCopyAndOfflineLookups() {
        fun found(query: String) = matchingSettings(English, query).map { it.setting }

        assertTrue(found("musicbrainz").contains(Setting.MUSICBRAINZ_COPY))
        assertTrue(found("copy").contains(Setting.MUSICBRAINZ_COPY))
        assertEquals(listOf(Setting.MUSICBRAINZ_COPY), found("offline lookups"))
        assertEquals(SettingsGroup.LIBRARY, Setting.MUSICBRAINZ_COPY.group)
        assertFalse(found("musicbrainz").contains(Setting.SYNC))
    }
}
