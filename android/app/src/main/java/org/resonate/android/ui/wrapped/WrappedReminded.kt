package org.resonate.android.ui.wrapped

import androidx.compose.material3.SnackbarDuration
import androidx.compose.material3.SnackbarHostState
import androidx.compose.material3.SnackbarResult
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.rememberCoroutineScope
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.compose.LocalLifecycleOwner
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.launch
import org.resonate.android.R
import org.resonate.android.WrappedReminders
import org.resonate.android.ui.LocalResonate

@Composable
fun WrappedReminded(snackbar: SnackbarHostState) {
    val resonate = LocalResonate.current
    val library = resonate.library
    val reminder = resonate.features.wrappedReminder
    val lifecycle = LocalLifecycleOwner.current.lifecycle
    val scope = rememberCoroutineScope()
    val deck by reminder.deck.collectAsStateWithLifecycle()
    LaunchedEffect(reminder) {
        delay(WrappedReminders.REMINDED_AFTER_MS)
        val year = reminder.due() ?: return@LaunchedEffect
        while (true) {
            if (!lifecycle.currentState.isAtLeast(Lifecycle.State.RESUMED)) {
                lifecycle.currentStateFlow.first { it.isAtLeast(Lifecycle.State.RESUMED) }
            }
            val quiet =
                WrappedReminders.quiet(
                    resumed = lifecycle.currentState.isAtLeast(Lifecycle.State.RESUMED),
                    noticeStanding = library.status.value != null,
                    snackbarStanding = snackbar.currentSnackbarData != null,
                )
            when (WrappedReminders.step(year, reminder.showing.value, quiet)) {
                WrappedReminders.Step.WAIT -> delay(WrappedReminders.QUIET_LOOKED_FOR_EVERY_MS)
                WrappedReminders.Step.KEEP_UNTOLD -> {
                    reminder.remember(year)
                    return@LaunchedEffect
                }
                WrappedReminders.Step.TELL -> break
            }
        }
        reminder.remember(year)
        val answer =
            snackbar.showSnackbar(
                WrappedReminders.ready(library.words, year),
                actionLabel = library.words.string(R.string.wrapped_reminder_open),
                withDismissAction = true,
                duration = SnackbarDuration.Long,
            )
        if (answer == SnackbarResult.ActionPerformed) reminder.open(year)
    }
    deck?.let { year ->
        WrappedDeck(year, onYear = { scope.launch { reminder.open(it) } }, onClose = reminder::close)
    }
}
