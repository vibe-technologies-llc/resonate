package org.resonate.android

import java.io.File
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test
import org.resonate.android.nativecore.SingAlongRefusal
import org.resonate.android.ui.tools.words

class SingAlongWordsTest {
    private val resources = File("src/main/res")

    private fun keysIn(folder: String): Set<String> =
        Regex("""<string name="(sing_along[a-z_]*)"""")
            .findAll(File(resources, "$folder/strings.xml").readText())
            .map { it.groupValues[1] }
            .toSet()

    @Test
    fun everyReasonTheEngineGivesHasItsOwnSentence() {
        val sentences = SingAlongRefusal.entries.map { it.words() }

        assertEquals(sentences.distinct(), sentences)
        assertEquals(4, sentences.size)
    }

    @Test
    fun theSwitchAndEveryReasonAreSaidInEveryLanguageTheAppSpeaks() {
        val english = keysIn("values")
        val french = keysIn("values-fr")

        assertEquals(5, english.size)
        assertTrue(french.toString(), french == english)
    }
}
