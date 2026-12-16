package org.resonate.android.ui.components

import android.os.SystemClock
import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.expandVertically
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.shrinkVertically
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.Close
import androidx.compose.material.icons.rounded.Info
import androidx.compose.material.icons.rounded.LibraryMusic
import androidx.compose.material.icons.rounded.Sync
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.LinearWavyProgressIndicator
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.produceState
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.pluralStringResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.ProgressBarRangeInfo
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.progressBarRangeInfo
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import kotlinx.coroutines.delay
import org.resonate.android.LibraryRepository
import org.resonate.android.R
import org.resonate.android.ui.LocalResonate
import org.resonate.android.ui.SYNC_ASKED_SHOWS_FOR_MS
import org.resonate.android.ui.SyncActivity
import org.resonate.android.ui.syncActivity

private const val NOTICE_SHOWN_FOR_MS = 6_000L
private const val PERCENT_STEP = 10

data class BannersState(
    val scanning: Boolean,
    val activity: SyncActivity?,
    val noticeShown: Boolean,
    val notice: String?,
)

interface BannersPresses {
    fun dismissNotice()
}

private class LibraryBannersPresses(private val library: LibraryRepository) : BannersPresses {
    override fun dismissNotice() = library.dismissStatus()
}

@Composable
fun Banners(modifier: Modifier = Modifier, showNotice: Boolean = true) {
    val resonate = LocalResonate.current
    val scanning by resonate.library.scanning.collectAsStateWithLifecycle()
    val sync by resonate.features.syncStatus.collectAsStateWithLifecycle()
    val asked by resonate.syncAskedAt.collectAsStateWithLifecycle()
    val now by
        produceState(SystemClock.elapsedRealtime(), asked) {
            value = SystemClock.elapsedRealtime()
            val since = asked ?: return@produceState
            val left = since + SYNC_ASKED_SHOWS_FOR_MS - value
            if (left > 0) {
                delay(left)
                value = SystemClock.elapsedRealtime()
            }
        }
    val activity = syncActivity(sync, asked, now)
    val notice = if (showNotice) timedNotice() else null
    val presses = remember(resonate.library) { LibraryBannersPresses(resonate.library) }
    BannerStack(BannersState(scanning, activity, showNotice, notice), presses, modifier)
}

@Composable
fun BannerStack(state: BannersState, presses: BannersPresses, modifier: Modifier = Modifier) {
    val leavingActivity = heldWhileLeaving(state.activity)
    Column(modifier.fillMaxWidth()) {
        AnimatedVisibility(
            state.scanning,
            enter = expandVertically() + fadeIn(),
            exit = shrinkVertically() + fadeOut(),
        ) {
            ProgressBanner(Icons.Rounded.LibraryMusic, stringResource(R.string.banner_reading_folder), null)
        }
        AnimatedVisibility(
            state.activity != null,
            enter = expandVertically() + fadeIn(),
            exit = shrinkVertically() + fadeOut(),
        ) {
            when (val shown = leavingActivity) {
                is SyncActivity.Fetching ->
                    ProgressBanner(
                        Icons.Rounded.Sync,
                        stringResource(R.string.banner_fetching),
                        shown.fraction,
                        detail = pluralStringResource(R.plurals.count_songs, shown.songs, shown.songs),
                    )
                else -> ProgressBanner(Icons.Rounded.Sync, stringResource(R.string.banner_syncing), null)
            }
        }
        if (state.noticeShown) NoticeSlot(state.notice, presses::dismissNotice)
    }
}

@Composable
fun StatusNotice(modifier: Modifier = Modifier) {
    val library = LocalResonate.current.library
    NoticeSlot(timedNotice(), { library.dismissStatus() }, modifier)
}

@Composable
private fun timedNotice(): String? {
    val library = LocalResonate.current.library
    val status by library.status.collectAsStateWithLifecycle()
    val failed by library.statusIsFailure.collectAsStateWithLifecycle(false)
    val context = LocalContext.current
    LaunchedEffect(status, failed) {
        val shown = status?.takeUnless { failed } ?: return@LaunchedEffect
        delay(recommendedTimeoutMs(context, NOTICE_SHOWN_FOR_MS, withAction = true))
        library.dismissStatus(shown)
    }
    return status
}

@Composable
private fun NoticeSlot(notice: String?, onDismiss: () -> Unit, modifier: Modifier = Modifier) {
    val leaving = heldWhileLeaving(notice)
    AnimatedVisibility(
        notice != null,
        modifier = modifier,
        enter = expandVertically() + fadeIn(),
        exit = shrinkVertically() + fadeOut(),
    ) {
        NoticeBanner(leaving.orEmpty(), onDismiss = onDismiss)
    }
}

private class Held<T : Any> {
    var value: T? = null
}

@Composable
private fun <T : Any> heldWhileLeaving(value: T?): T? {
    val held = remember { Held<T>() }
    if (value != null) held.value = value
    return held.value
}

@Composable
private fun ProgressBanner(
    icon: ImageVector,
    label: String,
    fraction: Float?,
    detail: String? = null,
) {
    val spoken =
        listOfNotNull(
                detail,
                fraction?.let {
                    val percent = (it * 100).toInt() / PERCENT_STEP * PERCENT_STEP
                    pluralStringResource(R.plurals.banner_percent, percent, percent)
                },
            )
            .joinToString(", ")
    Surface(
        color = MaterialTheme.colorScheme.secondaryContainer,
        contentColor = MaterialTheme.colorScheme.onSecondaryContainer,
        shape = MaterialTheme.shapes.large,
        modifier =
            Modifier.fillMaxWidth().padding(start = 12.dp, top = 8.dp, end = 12.dp).semantics(
                mergeDescendants = true
            ) {
                liveRegion = LiveRegionMode.Polite
                contentDescription = label
                if (spoken.isNotEmpty()) stateDescription = spoken
                progressBarRangeInfo =
                    fraction?.let { ProgressBarRangeInfo(it.coerceIn(0f, 1f), 0f..1f) }
                        ?: ProgressBarRangeInfo.Indeterminate
            },
    ) {
        Column(Modifier.padding(horizontal = 16.dp, vertical = 12.dp)) {
            Row(verticalAlignment = Alignment.CenterVertically) {
                Icon(icon, null, modifier = Modifier.size(20.dp))
                Spacer(Modifier.width(12.dp))
                Text(
                    label,
                    style = MaterialTheme.typography.labelLarge,
                    modifier = Modifier.weight(1f).clearAndSetSemantics {},
                )
                if (detail != null) {
                    Text(
                        detail,
                        style = MaterialTheme.typography.labelMedium,
                        modifier = Modifier.clearAndSetSemantics {},
                    )
                }
            }
            Spacer(Modifier.size(8.dp))
            if (fraction == null) {
                LinearWavyProgressIndicator(
                    Modifier.fillMaxWidth().clearAndSetSemantics {},
                    trackColor = bannerTrackOf(MaterialTheme.colorScheme),
                )
            } else {
                LinearWavyProgressIndicator(
                    progress = { fraction },
                    modifier = Modifier.fillMaxWidth().clearAndSetSemantics {},
                    trackColor = bannerTrackOf(MaterialTheme.colorScheme),
                )
            }
        }
    }
}

@Composable
private fun NoticeBanner(message: String, onDismiss: () -> Unit) {
    Surface(
        color = MaterialTheme.colorScheme.inverseSurface,
        contentColor = MaterialTheme.colorScheme.inverseOnSurface,
        shape = MaterialTheme.shapes.large,
        modifier =
            Modifier.fillMaxWidth().padding(start = 12.dp, top = 8.dp, end = 12.dp).semantics {
                liveRegion = LiveRegionMode.Polite
            },
    ) {
        Row(
            Modifier.padding(start = 16.dp, end = 4.dp, top = 4.dp, bottom = 4.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Icon(Icons.Rounded.Info, null, modifier = Modifier.size(20.dp))
            Spacer(Modifier.width(12.dp))
            Text(
                message,
                style = MaterialTheme.typography.bodyMedium,
                modifier = Modifier.weight(1f).padding(vertical = 10.dp),
            )
            IconButton(onClick = onDismiss) {
                Icon(Icons.Rounded.Close, contentDescription = stringResource(R.string.banner_dismiss))
            }
        }
    }
}
