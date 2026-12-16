package org.resonate.android

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class WrappedRemindersTest {
    @Test
    fun theYearIsToldOnlyAtAQuietMomentWithNoDeckInFront() {
        assertEquals(WrappedReminders.Step.TELL, WrappedReminders.step(2026, deckShowing = null, quiet = true))
        assertEquals(WrappedReminders.Step.WAIT, WrappedReminders.step(2026, deckShowing = null, quiet = false))
        assertEquals(WrappedReminders.Step.WAIT, WrappedReminders.step(2026, deckShowing = 2025, quiet = true))
    }

    @Test
    fun aDeckAlreadyOpenOnTheYearKeepsItRemindedAndTellsNothing() {
        assertEquals(
            WrappedReminders.Step.KEEP_UNTOLD,
            WrappedReminders.step(2026, deckShowing = 2026, quiet = true),
        )
        assertEquals(
            WrappedReminders.Step.KEEP_UNTOLD,
            WrappedReminders.step(2026, deckShowing = 2026, quiet = false),
        )
    }

    @Test
    fun aMomentIsQuietOnlyInFrontWithNoNoticeOrSnackbarStanding() {
        assertTrue(WrappedReminders.quiet(resumed = true, noticeStanding = false, snackbarStanding = false))
        assertFalse(WrappedReminders.quiet(resumed = false, noticeStanding = false, snackbarStanding = false))
        assertFalse(WrappedReminders.quiet(resumed = true, noticeStanding = true, snackbarStanding = false))
        assertFalse(WrappedReminders.quiet(resumed = true, noticeStanding = false, snackbarStanding = true))
    }

    @Test
    fun theYearRemindedIsReadFromItsOwnKeyAndNoneKeptIsNone() {
        assertNull(StoredChoices.wrappedReminded(mapOf<String, Long>()::get))
        assertEquals(2025L, StoredChoices.wrappedReminded(mapOf("wrapped-reminded" to 2025L)::get))
        assertNull(StoredChoices.wrappedReminded(mapOf("update-dismissed" to 2025L)::get))
    }

    @Test
    fun theNoticeNamesTheYearUngrouped() {
        assertEquals("Your 2026 in Resonate Wrapped is ready", WrappedReminders.ready(English, 2026))
        assertEquals("Open Wrapped", English.string(R.string.wrapped_reminder_open))
    }
}
