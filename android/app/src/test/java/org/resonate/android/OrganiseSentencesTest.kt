package org.resonate.android

import org.junit.Assert.assertEquals
import org.junit.Test

class OrganiseSentencesTest {
    @Test
    fun theConfirmationCountsTheSongsItMoves() {
        assertEquals("Move 1 song?", OrganiseSentences.confirmTitle(English, 1))
        assertEquals("Move 12 songs?", OrganiseSentences.confirmTitle(English, 12))
    }

    @Test
    fun theOutcomeCountsWhatMovedAndWhatCouldNot() {
        assertEquals("Filed 3 songs", OrganiseSentences.told(English, 3, 0, undoing = false))
        assertEquals(
            "Filed 1 song; 2 songs could not be moved",
            OrganiseSentences.told(English, 1, 2, undoing = false),
        )
        assertEquals(
            "Put 2 songs back where they were",
            OrganiseSentences.told(English, 2, 0, undoing = true),
        )
        assertEquals(
            "Put 0 songs back where they were; 1 song could not be moved",
            OrganiseSentences.told(English, 0, 1, undoing = true),
        )
    }

    @Test
    fun aSourceIsShownBeneathItsRootWithItsEscapingUndone() {
        val uri =
            "content://com.android.externalstorage.documents/tree/primary%3AMusic/document/" +
                "primary%3AMusic%2FDownloads%2F100%25%20Sure.flac"

        assertEquals(
            "from ${Bidi.leftToRight("Downloads / 100% Sure.flac")}",
            OrganiseSentences.shown(English, uri, "primary:Music"),
        )
        assertEquals(
            "from ${Bidi.leftToRight("primary:Other/x.flac")}",
            OrganiseSentences.shown(
                English,
                "tree/a/document/primary%3AOther%2Fx.flac",
                "primary:Music",
            ),
        )
    }

    @Test
    fun aMixedScriptSourceKeepsItsSeparatorsAndExtensionOutsideTheNames() {
        val uri = "tree/a/document/Music%2Fשירים%2FAlbum%2F01%20-%20שיר.flac"
        val folder = Bidi.leftToRight("שירים")
        val stem = Bidi.leftToRight("01 - שיר")
        val extension = Bidi.leftToRight("flac")
        val path = Bidi.leftToRight("$folder / Album / $stem.$extension")

        assertEquals("מתוך $path", OrganiseSentences.shown(Hebrew, uri, "Music"))
    }
}
