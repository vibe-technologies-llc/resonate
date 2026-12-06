package org.resonate.android

import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.style.TextDirection
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test
import org.resonate.android.ui.components.leftToRight
import org.resonate.android.ui.components.supplied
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
    fun suppliedTextTakesItsDirectionFromItsFirstStrongLetter() {
        assertEquals(TextDirection.Content, TextStyle.Default.supplied().textDirection)
        assertEquals(TextDirection.Ltr, TextStyle.Default.leftToRight().textDirection)
    }
}
