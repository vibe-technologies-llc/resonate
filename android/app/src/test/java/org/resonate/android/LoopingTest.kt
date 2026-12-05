package org.resonate.android

import java.io.File
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test
import org.resonate.android.nativecore.Bookmark
import org.resonate.android.nativecore.LoopedPassage

class LoopingTest {
    private val resources = File("src/main/res")

    private fun keysIn(folder: String): Set<String> =
        Regex("""<string name="((?:loop|bookmark|marks|player_marks)[a-z_]*)"""")
            .findAll(File(resources, "$folder/strings.xml").readText())
            .map { it.groupValues[1] }
            .toSet()

    @Test
    fun aLoopIsDrawnAsSharesOfTheSongAndAnOpenOneByItsStartAlone() {
        val closed = Looping.band(LoopedPassage(30_000uL, 90_000uL), 120_000L)
        val open = Looping.band(LoopedPassage(60_000uL, null), 120_000L)
        val beyond = Looping.band(LoopedPassage(60_000uL, 200_000uL), 120_000L)
        val noLength = Looping.band(LoopedPassage(1_000uL, 2_000uL), 0L)
        val none = Looping.band(null, 120_000L)

        assertEquals(LoopBand(0.25f, 0.75f), closed)
        assertEquals(LoopBand(0.5f, null), open)
        assertEquals(LoopBand(0.5f, 1f), beyond)
        assertNull(noLength)
        assertNull(none)
    }

    @Test
    fun aLoopReadsByItsEndsAndOneWithNoEndSaysSo() {
        val closed = Looping.reading(LoopedPassage(12_000uL, 30_500uL), English)
        val open = Looping.reading(LoopedPassage(72_000uL, null), English)
        val span = Looping.span(LoopedPassage(12_000uL, 30_500uL), English)
        val openSpan = Looping.span(LoopedPassage(72_000uL, null), English)

        assertEquals("Looping from 0:12 to 0:30", closed)
        assertEquals("Looping from 1:12, its end not set", open)
        assertEquals("0:12–0:30", span)
        assertEquals("1:12–", openSpan)
    }

    @Test
    fun aBookmarkIsNamedByItsTimeAndTheNameGivenItAndABlankNameClearsIt() {
        val plain = Bookmark(1uL, 7uL, 83_000uL, null)
        val chorus = Bookmark(2uL, 7uL, 3_723_000uL, "Chorus")

        assertEquals("1:23", Looping.named(plain, English))
        assertEquals("1:02:03 · Chorus", Looping.named(chorus, English))
        assertEquals("", Looping.nameField(plain))
        assertEquals("Chorus", Looping.nameField(chorus))
        assertEquals("Bridge", Looping.nameKept("  Bridge "))
        assertNull(Looping.nameKept("   "))
    }

    @Test
    fun theLoopAndTheBookmarksAreSaidInEveryLanguageTheAppSpeaks() {
        val english = keysIn("values")
        val french = keysIn("values-fr")

        assertEquals(english, french)
        assertEquals(32, english.size)
    }
}
