package org.resonate.android.ui.player

import androidx.compose.material3.SnackbarDuration
import androidx.compose.material3.SnackbarHostState
import androidx.compose.material3.SnackbarResult
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.ui.res.stringResource
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import org.resonate.android.R
import org.resonate.android.ui.LocalResonate

@Composable
fun QueueUndoOffer(snackbar: SnackbarHostState) {
    val library = LocalResonate.current.library
    val removal by library.queueRemoval.collectAsStateWithLifecycle()
    val removed = stringResource(R.string.queue_removed)
    val undo = stringResource(R.string.library_undo)

    LaunchedEffect(removal) {
        val offered = removal ?: return@LaunchedEffect
        val answer = snackbar.showSnackbar(removed, actionLabel = undo, duration = SnackbarDuration.Long)
        library.queueRemovalAnswered(offered, answer == SnackbarResult.ActionPerformed)
    }
}
