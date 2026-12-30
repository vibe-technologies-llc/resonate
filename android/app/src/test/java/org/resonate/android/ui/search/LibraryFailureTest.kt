package org.resonate.android.ui.search

import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test

class LibraryFailureTest {
    @Test
    fun aFailureIsForgottenOnceTheTextChangesSoTheSameWordsTypedAgainAreAskedAfresh() {
        val failure = LibraryFailure()

        failure.failed("nina", typed = "nina")
        assertEquals("nina", failure.query.value)

        failure.forget()
        assertNull(failure.query.value)
    }

    @Test
    fun anAnswerForOlderWordsFailingLateSetsNothingForThem() {
        val failure = LibraryFailure()

        failure.failed("nina", typed = "ninas")

        assertNull(failure.query.value)
    }
}
