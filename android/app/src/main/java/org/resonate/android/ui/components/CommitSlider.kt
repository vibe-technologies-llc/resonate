package org.resonate.android.ui.components

import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Slider
import androidx.compose.material3.SliderDefaults
import androidx.compose.material3.SliderState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.SideEffect
import androidx.compose.runtime.State
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.runtime.snapshotFlow
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.drawscope.scale
import androidx.compose.ui.semantics.CustomAccessibilityAction
import androidx.compose.ui.semantics.customActions
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.DpSize
import androidx.compose.ui.unit.LayoutDirection
import androidx.compose.ui.unit.dp
import org.resonate.android.LoopBand

@Composable
fun CommitSlider(
    value: Float,
    onCommit: (Float) -> Unit,
    modifier: Modifier = Modifier,
    range: ClosedFloatingPointRange<Float> = 0f..1f,
    enabled: Boolean = true,
    onDraft: (Float?) -> Unit = {},
    trackHeight: Dp? = null,
    stateText: ((Float) -> String)? = null,
    skips: List<CustomAccessibilityAction> = emptyList(),
    centred: Boolean = false,
    band: LoopBand? = null,
) {
    var dragging by remember { mutableStateOf(false) }
    val state = remember(range) { SliderState(value.coerceIn(range), 0, range) }
    SideEffect { if (!dragging) state.value = value.coerceIn(range) }
    CommitSliderBody(
        state = state,
        range = range,
        enabled = enabled,
        modifier = modifier,
        trackHeight = trackHeight,
        stateText = stateText,
        skips = skips,
        centred = centred,
        band = band,
        onDrag = { moved ->
            dragging = true
            state.value = moved
            onDraft(moved)
        },
        onEnd = {
            onCommit(state.value)
            dragging = false
            onDraft(null)
        },
    )
}

@Composable
fun CommitSlider(
    value: State<Float>,
    onCommit: (Float) -> Unit,
    modifier: Modifier = Modifier,
    range: ClosedFloatingPointRange<Float> = 0f..1f,
    enabled: Boolean = true,
    onDraft: (Float?) -> Unit = {},
    trackHeight: Dp? = null,
    stateText: ((Float) -> String)? = null,
    skips: List<CustomAccessibilityAction> = emptyList(),
    centred: Boolean = false,
    band: LoopBand? = null,
) {
    var dragging by remember { mutableStateOf(false) }
    val state = remember(range) { SliderState(value.value.coerceIn(range), 0, range) }
    LaunchedEffect(state, value, range) {
        snapshotFlow { if (dragging) null else value.value }.collect { moved ->
            if (moved != null) state.value = moved.coerceIn(range)
        }
    }
    CommitSliderBody(
        state = state,
        range = range,
        enabled = enabled,
        modifier = modifier,
        trackHeight = trackHeight,
        stateText = stateText,
        skips = skips,
        centred = centred,
        band = band,
        onDrag = { moved ->
            dragging = true
            state.value = moved
            onDraft(moved)
        },
        onEnd = {
            onCommit(state.value)
            dragging = false
            onDraft(null)
        },
    )
}

@Composable
private fun CommitSliderBody(
    state: SliderState,
    range: ClosedFloatingPointRange<Float>,
    enabled: Boolean,
    modifier: Modifier,
    trackHeight: Dp?,
    stateText: ((Float) -> String)?,
    skips: List<CustomAccessibilityAction>,
    centred: Boolean,
    band: LoopBand?,
    onDrag: (Float) -> Unit,
    onEnd: () -> Unit,
) {
    val track: @Composable (SliderState) -> Unit =
        if (trackHeight == null) {
            val outlinedColors = outlinedTrackColors()
            ({
                SliderDefaults.Track(
                    it,
                    enabled = enabled,
                    colors = outlinedColors,
                )
            })
        } else ({ slider -> ThinTrack(slider, range, trackHeight, enabled, centred, band) })
    val interaction = remember { MutableInteractionSource() }
    val thumb: @Composable (SliderState) -> Unit =
        if (trackHeight == null) ({ SliderDefaults.Thumb(interaction, enabled = enabled) })
        else ({ SliderDefaults.Thumb(interaction, enabled = enabled, thumbSize = DpSize(THUMB_WIDTH, THUMB_HEIGHT)) })
    Slider(
        state = state,
        enabled = enabled,
        modifier =
            modifier.semantics {
                if (stateText != null) stateDescription = stateText(state.value)
                if (skips.isNotEmpty()) customActions = skips
            },
        interactionSource = interaction,
        thumb = thumb,
        track = track,
        onValueChange = onDrag,
        onValueChangeFinished = onEnd,
    )
}

@Composable
private fun ThinTrack(
    slider: SliderState,
    range: ClosedFloatingPointRange<Float>,
    height: Dp,
    enabled: Boolean,
    centred: Boolean,
    band: LoopBand?,
) {
    val scheme = MaterialTheme.colorScheme
    val looped = scheme.tertiary
    val anchor = if (centred) fractionOf(0f, range) else 0f
    val active = if (enabled) scheme.primary else scheme.onSurface.copy(alpha = 0.38f)
    val inactive: Color = if (enabled) scheme.outline else scheme.onSurface.copy(alpha = 0.12f)
    Box(
        Modifier.fillMaxWidth().height(height).clip(CircleShape).drawBehind {
            val fraction = fractionOf(slider.value, range)
            val from = minOf(anchor, fraction) * size.width
            val to = maxOf(anchor, fraction) * size.width
            val mirrored = if (layoutDirection == LayoutDirection.Rtl) -1f else 1f
            scale(scaleX = mirrored, scaleY = 1f) {
                drawRect(inactive)
                drawRect(active, topLeft = Offset(from, 0f), size = Size(to - from, size.height))
                if (band != null && enabled) {
                    val start = band.from * size.width
                    val end = (band.to ?: band.from) * size.width
                    val edge = LOOP_EDGE.toPx()
                    drawRect(
                        looped.copy(alpha = LOOP_BAND_SEEN_THROUGH),
                        topLeft = Offset(start, 0f),
                        size = Size(end - start, size.height),
                    )
                    drawRect(looped, topLeft = Offset(start, 0f), size = Size(edge, size.height))
                    if (band.to != null) {
                        val right = Offset(end - edge, 0f)
                        drawRect(looped, topLeft = right, size = Size(edge, size.height))
                    }
                }
            }
        }
    )
}

private fun fractionOf(value: Float, range: ClosedFloatingPointRange<Float>): Float {
    val span = range.endInclusive - range.start
    return if (span > 0f) ((value - range.start) / span).coerceIn(0f, 1f) else 0f
}

private val THUMB_WIDTH = 4.dp

private val LOOP_EDGE = 3.dp

private const val LOOP_BAND_SEEN_THROUGH = 0.55f
private val THUMB_HEIGHT = 20.dp
