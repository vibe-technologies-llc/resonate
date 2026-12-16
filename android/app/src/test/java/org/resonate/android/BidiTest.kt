package org.resonate.android

import android.media.AudioFormat
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.style.TextDirection
import java.io.File
import java.util.Locale
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test
import org.resonate.android.nativecore.EqualiserCurve
import org.resonate.android.nativecore.EqualiserImport
import org.resonate.android.nativecore.MeasurementFit
import org.resonate.android.nativecore.MusicbrainzCopy
import org.resonate.android.nativecore.MusicbrainzCopyStanding
import org.resonate.android.nativecore.OutputEncoding
import org.resonate.android.nativecore.OutputFormat
import org.resonate.android.nativecore.OutputPath
import org.resonate.android.nativecore.OutputStream
import org.resonate.android.nativecore.PartyClockApart
import org.resonate.android.nativecore.RoomCorrection
import org.resonate.android.nativecore.SyncTransfer
import org.resonate.android.nativecore.SyncTransferState
import org.resonate.android.nativecore.TestArm
import org.resonate.android.nativecore.TestLevels
import org.resonate.android.ui.components.leftToRight
import org.resonate.android.ui.components.supplied
import org.resonate.android.ui.equaliser.Testing
import org.resonate.android.ui.equaliser.degreesReading
import org.resonate.android.ui.equaliser.describeRoom
import org.resonate.android.ui.equaliser.fitSentence
import org.resonate.android.ui.equaliser.howWords
import org.resonate.android.ui.equaliser.levelsWords
import org.resonate.android.ui.kilohertz
import org.resonate.android.ui.player.speedReading
import org.resonate.android.ui.search.megabytes
import org.resonate.android.ui.settings.MusicbrainzCopyState
import org.resonate.android.ui.settings.bufferReading
import org.resonate.android.ui.settings.crossfeedChoices
import org.resonate.android.ui.settings.musicbrainzCopyEffect
import org.resonate.android.ui.settings.musicbrainzCopyHeadline
import org.resonate.android.ui.settings.musicbrainzCopyLine
import org.resonate.android.ui.settings.musicbrainzCopyProgress
import org.resonate.android.ui.settings.outputRates
import org.resonate.android.ui.settings.outputStreamWords
import org.resonate.android.ui.settings.outputTakes
import org.resonate.android.ui.settings.percentReading
import org.resonate.android.ui.settings.transferLine
import org.resonate.android.ui.tools.signed

class BidiTest {
    private val isolateOpen = '⁦'
    private val isolateFirstStrong = '⁨'
    private val isolateClose = '⁩'

    @Test
    fun aFigureIsKeptWholeInsideALeftToRightIsolate() {
        assertEquals("$isolateOpen+15 dB$isolateClose", Bidi.leftToRight("+15 dB"))
        assertEquals("$isolateOpen-15 dB$isolateClose", Bidi.leftToRight("-15 dB"))
    }

    @Test
    fun aSignedReadingKeepsItsSignWithItsNumberAndItsUnit() {
        assertEquals(Bidi.leftToRight("+1.23 dBFS"), signed(1.234f, 2, "dBFS"))
        assertEquals(Bidi.leftToRight("-6.00 dBTP"), signed(-6f, 2, "dBTP"))
        assertEquals(Bidi.leftToRight("0.00 dBFS"), signed(-0.001f, 2, "dBFS"))
    }

    @Test
    fun aLineOfOneScriptIsJoinedAsItWas() {
        assertEquals("Ivy Cole · Small Hours", Bidi.joined(listOf("Ivy Cole", "Small Hours")))
        assertEquals("עידן · מוזיקה", Bidi.joined(listOf("עידן", "מוזיקה")))
        assertEquals("Ivy Cole", Bidi.joined(listOf("Ivy Cole")))
    }

    @Test
    fun aLineMixingScriptsIsolatesEachPartSoItsOrderIsTheParagraphs() {
        val joined = Bidi.joined(listOf("FLAC", "44.1 kHz", "16 סיביות"))

        assertEquals(
            "${isolateFirstStrong}FLAC$isolateClose · ${isolateFirstStrong}44.1 kHz$isolateClose · " +
                "${isolateFirstStrong}16 סיביות$isolateClose",
            joined,
        )
    }

    @Test
    fun aHebrewTitleBesideALatinAlbumIsIsolatedToo() {
        val joined = Bidi.joined(listOf("שלמה ארצי", "Greatest Hits"))

        assertTrue(joined.startsWith(isolateFirstStrong))
        assertTrue(joined.endsWith(isolateClose))
    }

    @Test
    fun digitsAndSignsAloneReachNeitherDirection() {
        assertFalse(Bidi.reachesLeftToRight("+15"))
        assertFalse(Bidi.reachesRightToLeft("+15"))
        assertTrue(Bidi.reachesLeftToRight("dB"))
        assertTrue(Bidi.reachesRightToLeft("סיביות"))
    }

    @Test
    fun aPercentageTheBufferAndASpeedAreEachKeptWhole() {
        val hebrew = Locale.forLanguageTag("he")

        assertEquals(Bidi.leftToRight("70 %"), percentReading(0.7f))
        assertEquals(Bidi.leftToRight("500 ms"), bufferReading(Hebrew, 500))
        assertEquals(Bidi.leftToRight("0.5×"), speedReading(Hebrew, 0.5, hebrew))
        assertEquals(Bidi.leftToRight("0,75×"), speedReading(English, 0.75, Locale.FRANCE))
    }

    @Test
    fun aRateAndARangeOfRatesKeepTheirUnit() {
        assertEquals(Bidi.leftToRight("44.1 kHz"), kilohertz(Hebrew, 44_100u))
        assertEquals(Bidi.leftToRight("44.1–192 kHz"), outputRates(Hebrew, dac))
        assertEquals(Bidi.leftToRight("48 kHz"), outputRates(Hebrew, speaker))
    }

    @Test
    fun theOutputLinesIsolateEachPartBesideHebrewWords() {
        val format = OutputFormat(44_100u, OutputEncoding.PCM32, 2u)
        val stream = OutputStream(format, OutputPath.BIT_PERFECT)

        val heard = outputStreamWords(Hebrew, stream)
        val takes = outputTakes(Hebrew, dac)

        assertEquals(
            listOf(Bidi.leftToRight("44.1 kHz"), "32 סיביות", "סטריאו")
                .joinToString(Bidi.SEPARATOR, transform = Bidi::ownDirection),
            heard,
        )
        assertEquals(
            listOf(Bidi.leftToRight("44.1–192 kHz"), "16, 24 סיביות", "שני ערוצים")
                .joinToString(Bidi.SEPARATOR, transform = Bidi::ownDirection),
            takes,
        )
    }

    @Test
    fun aRoomResponsesLineIsolatesEachPartBesideHebrewWords() {
        val described = describeRoom(Hebrew, RoomCorrection(2u, 48_000u, 1_500uL))

        assertEquals(
            listOf("סטריאו", Bidi.leftToRight("48 kHz"), "1.50 שנ׳")
                .joinToString(Bidi.SEPARATOR, transform = Bidi::ownDirection),
            described,
        )
    }

    @Test
    fun aMeasuredFigureWithItsUnitIsKeptWhole() {
        assertEquals(Bidi.leftToRight("-30°"), degreesReading(Hebrew, -30))
        assertEquals(Bidi.leftToRight("1.5 MB"), megabytes(Hebrew, 1_572_864uL))
    }

    @Test
    fun aPartysRoundTripAndClockGapAreKeptWholeInAHebrewSentence() {
        val roundTrip = TogetherWords.roundTrip(Hebrew, 43uL)
        val apart = TogetherWords.apart(Hebrew, PartyClockApart(-30_040_000L, false))

        assertEquals("השרת מגיב תוך ${Bidi.leftToRight("43 ms")}", roundTrip)
        assertEquals("ההפרש משעון המארח: ${Bidi.leftToRight("-30.0 ms")}", apart)
    }

    @Test
    fun aTransfersMegabytesAndTheMusicbrainzCopysGigabytesAreKeptWholeBesideHebrew() {
        val moving =
            SyncTransfer("Song", "Artist", "desk", 1_048_576uL, 4_194_304uL, SyncTransferState.MOVING)
        val receiving =
            MusicbrainzCopy(
                MusicbrainzCopyStanding.RECEIVING,
                null,
                0uL,
                null,
                null,
                2_500_000_000uL,
                10_300_000_000uL,
            )
        val size = String.format(Locale.getDefault(), "%.1f MB", 4.0)

        val transfer = transferLine(Hebrew, moving)
        val line = musicbrainzCopyLine(Hebrew, receiving, true)
        val progress = musicbrainzCopyProgress(Hebrew, receiving)?.line.orEmpty()
        val effect = musicbrainzCopyEffect(Hebrew, false)
        val noRoom = musicbrainzCopyHeadline(Hebrew, MusicbrainzCopyState.NO_ROOM)

        assertTrue(transfer.contains(Bidi.leftToRight(size)))
        assertEquals("מתקבלים 2.5 מתוך ${Bidi.leftToRight("10.3 GB")}", line)
        assertEquals("2.5 מתוך ${Bidi.leftToRight("10.3 GB")} · 24%", progress)
        assertTrue(effect.contains("כ-${Bidi.leftToRight("10 GB")}"))
        assertTrue(noRoom.endsWith("כ-${Bidi.leftToRight("12 GB")}"))
    }

    @Test
    fun theEqualisersFitAndListeningTestKeepTheirDecibelsWholeInHebrew() {
        val fit =
            MeasurementFit(
                EqualiserImport(EqualiserCurve("Mine", -3f, emptyList()), 0u, 0u, 0u, false),
                7u,
                5.14f,
                1.2f,
            )

        val fitted = fitSentence(Hebrew, fit, "Flat")
        val matched = levelsWords(Hebrew, TestLevels.Matched(0.012))
        val lowered = levelsWords(Hebrew, TestLevels.Lowered(TestArm.B, 0.12))
        val how = howWords(Hebrew, Testing.Equaliser)

        assertTrue(fitted.contains("${Bidi.leftToRight("5.1 dB")} לפני"))
        assertTrue(fitted.contains("ו-${Bidi.leftToRight("1.2 dB")} אחרי"))
        assertEquals("הרמות הותאמו ל-${Bidi.leftToRight("0.012 dB")}", matched)
        assertEquals("B הונמך ב-${Bidi.leftToRight("0.12 dB")} כדי להתאים לשני", lowered)
        listOf("20 Hz", "16 kHz", "0.1 dB").forEach { assertTrue(how.contains(Bidi.leftToRight(it))) }
    }

    @Test
    fun theCrossfeedLinesKeepTheirFrequencyAndCutWhole() {
        val details = crossfeedChoices(Hebrew).drop(1).map { it.detail }

        listOf("650 Hz" to "9.5 dB", "700 Hz" to "6 dB", "700 Hz" to "4.5 dB")
            .zip(details)
            .forEach { (figures, detail) ->
                val (frequency, cut) = figures
                assertTrue(detail.orEmpty().contains("(${Bidi.leftToRight(frequency)}, ${Bidi.leftToRight(cut)} "))
            }
    }

    @Test
    fun noHebrewSentenceWritesAFigureAndALatinUnitApart() {
        val figureBesideAUnit =
            Regex("""(\d|%(\d+\$)?,?(\.\d+)?[ds])[ \u00a0]?(kHz|Hz|ms|dB|KiB|MiB|KB|MB|GB|LUFS|BPM)\b""")
        val wholeReadings =
            setOf(
                "unit_kilohertz",
                "unit_kilohertz_tenths",
                "unit_decibels_tenths",
                "unit_milliseconds",
                "unit_kibibytes",
                "unit_megabytes",
                "unit_gigabytes",
                "equaliser_hertz",
                "equaliser_decibels",
                "song_detail_hertz",
                "analysis_metric_lufs",
                "feel_beats_a_minute",
                "output_rates_range",
            )
        val written =
            File("src/main/res/values-iw/strings.xml")
                .readText()
                .let { Regex("""<(?:string|item) ([^>]*)>(.*?)</(?:string|item)>""").findAll(it) }
                .filter { it.groupValues[1].removePrefix("name=\"").removeSuffix("\"") !in wholeReadings }
                .filter { figureBesideAUnit.containsMatchIn(it.groupValues[2]) }
                .map { it.value }
                .toList()

        assertEquals(emptyList<String>(), written)
    }

    private val speaker =
        AudioOutput(
            2,
            "Phone speaker",
            "Built-in",
            listOf(48_000),
            listOf(2),
            listOf(AudioFormat.ENCODING_PCM_16BIT),
        )

    private val dac =
        AudioOutput(
            3,
            "DAC",
            "USB",
            listOf(44_100, 192_000),
            listOf(2),
            listOf(AudioFormat.ENCODING_PCM_16BIT, AudioFormat.ENCODING_PCM_24BIT_PACKED),
        )

    @Test
    fun suppliedTextTakesItsDirectionFromItsFirstStrongLetter() {
        assertEquals(TextDirection.Content, TextStyle.Default.supplied().textDirection)
        assertEquals(TextDirection.Ltr, TextStyle.Default.leftToRight().textDirection)
    }
}
