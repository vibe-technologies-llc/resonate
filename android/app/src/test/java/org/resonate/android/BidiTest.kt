package org.resonate.android

import android.media.AudioFormat
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.style.TextDirection
import java.util.Locale
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test
import org.resonate.android.nativecore.OutputEncoding
import org.resonate.android.nativecore.OutputFormat
import org.resonate.android.nativecore.OutputPath
import org.resonate.android.nativecore.OutputStream
import org.resonate.android.nativecore.RoomCorrection
import org.resonate.android.ui.components.leftToRight
import org.resonate.android.ui.components.supplied
import org.resonate.android.ui.equaliser.degreesReading
import org.resonate.android.ui.equaliser.describeRoom
import org.resonate.android.ui.kilohertz
import org.resonate.android.ui.player.speedReading
import org.resonate.android.ui.search.megabytes
import org.resonate.android.ui.settings.bufferReading
import org.resonate.android.ui.settings.outputRates
import org.resonate.android.ui.settings.outputStreamWords
import org.resonate.android.ui.settings.outputTakes
import org.resonate.android.ui.settings.percentReading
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
