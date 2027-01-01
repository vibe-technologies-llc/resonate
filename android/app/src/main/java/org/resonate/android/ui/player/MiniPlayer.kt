package org.resonate.android.ui.player

import androidx.compose.animation.AnimatedContent
import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.animateColorAsState
import androidx.compose.animation.expandVertically
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.shrinkVertically
import androidx.compose.animation.togetherWith
import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.Orientation
import androidx.compose.foundation.gestures.draggable
import androidx.compose.foundation.gestures.rememberDraggableState
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.Pause
import androidx.compose.material.icons.rounded.PlayArrow
import androidx.compose.material.icons.rounded.SkipNext
import androidx.compose.material.icons.rounded.SkipPrevious
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.State
import androidx.compose.runtime.derivedStateOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.compositeOver
import androidx.compose.ui.platform.LocalConfiguration
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.res.pluralStringResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.ProgressBarRangeInfo
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.onClick
import androidx.compose.ui.semantics.progressBarRangeInfo
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import kotlinx.coroutines.launch
import org.resonate.android.R
import org.resonate.android.nativecore.Track
import org.resonate.android.rowKey
import org.resonate.android.ui.components.Artwork
import org.resonate.android.ui.components.LeftToRight
import org.resonate.android.ui.components.LocalFooterGround
import org.resonate.android.ui.components.SuppliedText
import org.resonate.android.ui.performed
import org.resonate.android.ui.shownTitle

data class MiniPlayerState(
    val track: Track?,
    val active: Boolean,
    val durationMs: Long,
    val showProgress: Boolean,
)

interface MiniPlayerPresses {
    fun toggle()

    fun previous()

    fun next()

    fun openPlayer()

    suspend fun followExpansion(fraction: Float)

    fun settleExpansion(velocity: Float, dragged: Float)
}

private class ModelMiniPlayerPresses(
    private val model: PlayerViewModel,
    private val expansion: PlayerExpansion,
) : MiniPlayerPresses {
    override fun toggle() = model.toggle()

    override fun previous() = model.previous()

    override fun next() = model.next()

    override fun openPlayer() = expansion.expand()

    override suspend fun followExpansion(fraction: Float) = expansion.follow(fraction)

    override fun settleExpansion(velocity: Float, dragged: Float) = expansion.settle(velocity, dragged)
}

@Composable
fun MiniPlayer(model: PlayerViewModel, expansion: PlayerExpansion, modifier: Modifier = Modifier) {
    val shown by model.playing.collectAsStateWithLifecycle()
    val position = model.position.collectAsStateWithLifecycle()
    val presses = remember(model, expansion) { ModelMiniPlayerPresses(model, expansion) }
    MiniPlayerCapsule(
        MiniPlayerState(
            shown?.track,
            shown?.active == true,
            shown?.durationMs ?: 0L,
            showProgress = !expansion.expanded && shown?.live != true,
        ),
        position,
        presses,
        modifier,
    )
}

@Composable
fun MiniPlayerCapsule(
    state: MiniPlayerState,
    position: State<Long>,
    presses: MiniPlayerPresses,
    modifier: Modifier = Modifier,
) {
    val track = state.track
    AnimatedVisibility(
        track != null,
        modifier = modifier,
        enter = expandVertically() + fadeIn(),
        exit = shrinkVertically() + fadeOut(),
    ) {
        val scope = rememberCoroutineScope()
        val windowHeight = LocalConfiguration.current.screenHeightDp.dp
        val short = windowHeight < SHORT_WINDOW_BELOW
        val travel = with(LocalDensity.current) { windowHeight.toPx() }
        var dragged by remember { mutableFloatStateOf(0f) }
        val scheme = MaterialTheme.colorScheme
        val ground by
            animateColorAsState(LocalFooterGround.current?.color ?: scheme.surface, label = "miniGround")
        val openPlayer = stringResource(R.string.player_open)
        Surface(
            color = scheme.onSurface.copy(alpha = LIFT_OVER_THE_GROUND).compositeOver(ground),
            contentColor = scheme.onSurface,
            shape = CircleShape,
            shadowElevation = CAPSULE_RISE,
            border =
                BorderStroke(
                    1.dp,
                    Brush.verticalGradient(
                        listOf(
                            Color.White.copy(alpha = LIT_EDGE_ALPHA),
                            scheme.onSurface.copy(alpha = FAR_EDGE_ALPHA),
                        )
                    ),
                ),
            modifier =
                Modifier.fillMaxWidth()
                    .padding(start = 12.dp, top = 4.dp, end = 12.dp, bottom = CLEAR_OF_THE_ROOT_BAR)
                    .testTag("mini-player")
                    .draggable(
                        orientation = Orientation.Vertical,
                        state =
                            rememberDraggableState { delta ->
                                dragged -= delta
                                scope.launch { presses.followExpansion(dragged / travel) }
                            },
                        onDragStarted = { dragged = 0f },
                        onDragStopped = { velocity -> presses.settleExpansion(velocity, dragged) },
                    )
                    .clickable(
                        role = Role.Button,
                        onClickLabel = openPlayer,
                        onClick = presses::openPlayer,
                    ),
        ) {
            Row(
                Modifier.padding(
                    start = if (short) SHORT_ARTWORK_INSET else ARTWORK_INSET,
                    end = 4.dp,
                    top = if (short) 0.dp else 4.dp,
                    bottom = if (short) 0.dp else 4.dp,
                ),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Artwork(
                    track,
                    DISC_SIZE,
                    shape = CircleShape,
                )
                Spacer(Modifier.width(12.dp))
                AnimatedContent(
                    track,
                    transitionSpec = { fadeIn() togetherWith fadeOut() },
                    contentKey = { it?.rowKey },
                    modifier = Modifier.weight(1f),
                    label = "miniTitles",
                ) { shown ->
                    Column(Modifier.fillMaxWidth()) {
                        SuppliedText(
                            shown?.shownTitle.orEmpty(),
                            modifier = Modifier.fillMaxWidth(),
                            style = MaterialTheme.typography.titleSmall,
                            maxLines = 1,
                            overflow = TextOverflow.Ellipsis,
                        )
                        SuppliedText(
                            shown?.performed.orEmpty(),
                            modifier = Modifier.fillMaxWidth(),
                            style = MaterialTheme.typography.bodySmall,
                            color = MaterialTheme.colorScheme.onSurfaceVariant,
                            maxLines = 1,
                            overflow = TextOverflow.Ellipsis,
                        )
                    }
                }
                LeftToRight { MiniTransport(presses, state, position) }
            }
        }
    }
}

@Composable
private fun MiniTransport(presses: MiniPlayerPresses, state: MiniPlayerState, position: State<Long>) {
    Row(verticalAlignment = Alignment.CenterVertically) {
        IconButton(onClick = presses::previous) {
            Icon(
                Icons.Rounded.SkipPrevious,
                contentDescription = stringResource(R.string.player_previous),
            )
        }
        if (state.showProgress) {
            RingedByProgress(position, state.durationMs) { ToggleButton(presses, state.active) }
        } else ToggleButton(presses, state.active)
        IconButton(onClick = presses::next) {
            Icon(
                Icons.Rounded.SkipNext,
                contentDescription = stringResource(R.string.player_next),
            )
        }
    }
}

@Composable
private fun ToggleButton(presses: MiniPlayerPresses, active: Boolean) {
    IconButton(onClick = presses::toggle) {
        Icon(
            if (active) Icons.Rounded.Pause else Icons.Rounded.PlayArrow,
            contentDescription = stringResource(if (active) R.string.player_pause else R.string.player_play),
        )
    }
}

@Composable
private fun RingedByProgress(position: State<Long>, durationMs: Long, ringed: @Composable () -> Unit) {
    val hundredths by
        remember(position, durationMs) {
            derivedStateOf { (playedFraction(position.value, durationMs) * 100).toInt() }
        }
    val progress = stringResource(R.string.player_song_progress)
    val percent = pluralStringResource(R.plurals.player_percent, hundredths, hundredths)
    Box(
        Modifier.semantics {
            contentDescription = progress
            stateDescription = percent
            progressBarRangeInfo = ProgressBarRangeInfo(hundredths / 100f, 0f..1f)
        },
        contentAlignment = Alignment.Center,
    ) {
        CircularProgressIndicator(
            progress = { playedFraction(position.value, durationMs) },
            modifier = Modifier.size(DISC_SIZE).clearAndSetSemantics {},
            color = MaterialTheme.colorScheme.onSurface,
            strokeWidth = RING_STROKE,
            trackColor = MaterialTheme.colorScheme.onSurface.copy(alpha = RING_TRACK_ALPHA),
            gapSize = 0.dp,
        )
        ringed()
    }
}

private fun playedFraction(positionMs: Long, durationMs: Long): Float =
    if (durationMs > 0) (positionMs.toFloat() / durationMs).coerceIn(0f, 1f) else 0f

private val SHORT_WINDOW_BELOW = 480.dp
private val DISC_SIZE = 36.dp
private val ARTWORK_INSET = 10.dp
private val SHORT_ARTWORK_INSET = 6.dp
private val CLEAR_OF_THE_ROOT_BAR = 12.dp
private val CAPSULE_RISE = 8.dp
private const val LIT_EDGE_ALPHA = 0.26f
private const val FAR_EDGE_ALPHA = 0.08f
private val RING_STROKE = 2.dp
private const val RING_TRACK_ALPHA = 0.18f
private const val LIFT_OVER_THE_GROUND = 0.12f
