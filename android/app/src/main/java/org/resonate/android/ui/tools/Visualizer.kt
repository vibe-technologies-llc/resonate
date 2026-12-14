package org.resonate.android.ui.tools

import androidx.compose.animation.core.LinearEasing
import androidx.compose.animation.core.RepeatMode
import androidx.compose.animation.core.animateFloat
import androidx.compose.animation.core.infiniteRepeatable
import androidx.compose.animation.core.rememberInfiniteTransition
import androidx.compose.animation.core.tween
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.Pause
import androidx.compose.material.icons.rounded.PlayArrow
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.FilledTonalButton
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.State
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.drawWithCache
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.Path
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.drawscope.DrawScope
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.graphics.drawscope.rotate
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.compose.LocalLifecycleOwner
import androidx.lifecycle.repeatOnLifecycle
import kotlin.math.PI
import kotlin.math.abs
import kotlin.math.max
import kotlin.math.cos
import kotlin.math.min
import kotlin.math.sin
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.FlowPreview
import kotlinx.coroutines.flow.sample
import kotlinx.coroutines.withContext
import org.resonate.android.R
import org.resonate.android.nativecore.Track
import org.resonate.android.nativecore.Transport
import org.resonate.android.ui.LocalResonate
import org.resonate.android.ui.library.snapshotPart
import org.resonate.android.ui.components.Page
import org.resonate.android.ui.components.rememberCalm
import org.resonate.android.ui.components.Sizes
import org.resonate.android.ui.shownArtist
import org.resonate.android.ui.shownTitle

private const val BAND_COUNT = 40
private const val WINDOW = 256
private const val CALM_EVERY_MS = 250L
private const val TURN_MS = 60_000
private const val SCOPE_FLOOR = 0.1f

class VisualizerFrame(val levels: List<Float>, val wave: List<Float>, val loudness: Float)

data class VisualizerState(
    val song: Track?,
    val frame: State<VisualizerFrame>,
    val turn: State<Float>?,
    val paused: Boolean,
    val stopped: Boolean,
    val reduced: Boolean,
    val spoken: Boolean,
)

interface VisualizerPresses {
    fun toggleVisualizer()
}

private class ModelVisualizerPresses(private val toggle: () -> Unit) : VisualizerPresses {
    override fun toggleVisualizer() = toggle()
}

@OptIn(FlowPreview::class)
@Composable
fun VisualizerScreen() {
    val resonate = LocalResonate.current
    val current by resonate.snapshotPart { it?.current }
    val features = resonate.features
    val playing by resonate.snapshotPart { it?.transport == Transport.PLAYING }
    val calm = rememberCalm()
    var paused by rememberSaveable { mutableStateOf(false) }
    val stopped = paused || calm.spoken || !playing
    val lifecycle = LocalLifecycleOwner.current.lifecycle
    val heard = remember { mutableStateOf(VisualizerFrame(List(BAND_COUNT) { 0f }, emptyList(), 0f)) }
    LaunchedEffect(lifecycle, calm.reduced, stopped) {
        if (stopped) return@LaunchedEffect
        val bands = Bands(BAND_COUNT, WINDOW)
        lifecycle.repeatOnLifecycle(Lifecycle.State.STARTED) {
            features.visualize(true)
            try {
                val stream = if (calm.reduced) features.samples.sample(CALM_EVERY_MS) else features.samples
                stream.collect { samples ->
                    val (next, loudness) =
                        withContext(Dispatchers.Default) {
                            bands.levels(samples) to loudnessOf(samples)
                        }
                    val levels = if (calm.reduced) next else eased(heard.value.levels, next)
                    heard.value = VisualizerFrame(levels, samples, loudness)
                }
            } finally {
                features.visualize(false)
            }
        }
    }
    val turn: State<Float>? =
        if (calm.reduced || stopped) null
        else
            rememberInfiniteTransition(label = "visualizer")
                .animateFloat(
                    0f,
                    360f,
                    infiniteRepeatable(tween(TURN_MS, easing = LinearEasing), RepeatMode.Restart),
                    label = "visualizer-turn",
                )
    VisualizerPage(
        VisualizerState(current, heard, turn, paused, stopped, calm.reduced, calm.spoken),
        ModelVisualizerPresses { paused = !paused },
    )
}

@Composable
fun VisualizerPage(state: VisualizerState, presses: VisualizerPresses) {
    Page(stringResource(R.string.visualizer_title)) { padding ->
        BoxWithConstraints(Modifier.fillMaxSize().padding(padding), contentAlignment = Alignment.Center) {
            val wide = maxWidth > maxHeight
            val titles: @Composable () -> Unit = {
                Column(horizontalAlignment = Alignment.CenterHorizontally) {
                    Text(
                        state.song?.shownTitle ?: stringResource(R.string.visualizer_idle_title),
                        style = MaterialTheme.typography.headlineSmall,
                        textAlign = TextAlign.Center,
                        maxLines = 2,
                        overflow = TextOverflow.Ellipsis,
                    )
                    Spacer(Modifier.height(4.dp))
                    Text(
                        state.song?.shownArtist ?: stringResource(R.string.visualizer_idle_detail),
                        style = MaterialTheme.typography.bodyLarge,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                        textAlign = TextAlign.Center,
                        maxLines = 2,
                        overflow = TextOverflow.Ellipsis,
                    )
                }
            }
            if (wide) {
                Row(
                    Modifier.fillMaxSize().padding(horizontal = Sizes.gutter),
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.spacedBy(24.dp),
                ) {
                    Box(Modifier.weight(1f).fillMaxSize(), contentAlignment = Alignment.Center) { VisualSignal(state, presses) }
                    Box(Modifier.weight(1f)) { titles() }
                }
            } else {
                Column(
                    Modifier.fillMaxSize().verticalScroll(rememberScrollState()).padding(horizontal = Sizes.gutter),
                    horizontalAlignment = Alignment.CenterHorizontally,
                    verticalArrangement = Arrangement.Center,
                ) {
                    Box(Modifier.widthIn(max = 520.dp).fillMaxWidth(), contentAlignment = Alignment.Center) { VisualSignal(state, presses) }
                    Spacer(Modifier.height(24.dp))
                    titles()
                }
            }
        }
    }
}

@Composable
private fun VisualSignal(state: VisualizerState, presses: VisualizerPresses) {
    val scheme = MaterialTheme.colorScheme
    val density = LocalDensity.current
    val wavePath = remember { Path() }
    val waveStroke = remember(density) { Stroke(with(density) { 2.dp.toPx() }, cap = StrokeCap.Round) }
    val described =
        stringResource(
            if (state.stopped) R.string.visualizer_paused_description
            else R.string.visualizer_playing_description
        )
    Column(horizontalAlignment = Alignment.CenterHorizontally) {
        Box(
            Modifier.fillMaxWidth()
                .aspectRatio(1f)
                .testTag("visualizer")
                .semantics { contentDescription = described }
                .drawWithCache {
                    val centre = Offset(size.width / 2, size.height / 2)
                    val sweep =
                        Brush.sweepGradient(
                            listOf(
                                scheme.primary,
                                scheme.tertiary,
                                scheme.primary,
                                scheme.tertiary,
                                scheme.primary,
                            ),
                            center = centre,
                        )
                    val bars = Brush.verticalGradient(listOf(scheme.tertiary, scheme.primary))
                    onDrawBehind {
                        if (state.reduced || state.stopped)
                            drawCalmBars(state.frame.value.levels, bars, scheme.surfaceContainerHighest)
                        else
                            drawRing(
                                state.frame.value,
                                state.turn?.value ?: 0f,
                                scheme.primary,
                                scheme.primaryContainer,
                                sweep,
                            )
                    }
                }
        )
        Spacer(Modifier.height(16.dp))
        Canvas(Modifier.fillMaxWidth().height(56.dp)) {
            drawWave(state.frame.value.wave, scheme.secondary, wavePath, waveStroke)
        }
        if (!state.spoken) {
            Spacer(Modifier.height(16.dp))
            FilledTonalButton(
                onClick = presses::toggleVisualizer,
                contentPadding = ButtonDefaults.ButtonWithIconContentPadding,
                modifier = Modifier.testTag("visualizer-pause"),
            ) {
                Icon(
                    if (state.paused) Icons.Rounded.PlayArrow else Icons.Rounded.Pause,
                    null,
                    Modifier.size(ButtonDefaults.IconSize),
                )
                Spacer(Modifier.width(ButtonDefaults.IconSpacing))
                Text(
                    stringResource(
                        if (state.paused) R.string.visualizer_resume else R.string.visualizer_pause
                    )
                )
            }
        }
    }
}

private fun DrawScope.drawRing(heard: VisualizerFrame, turn: Float, primary: Color, glow: Color, brush: Brush) {
    val centre = Offset(size.width / 2, size.height / 2)
    val outer = min(size.width, size.height) / 2
    val inner = outer * 0.42f
    val swell = 1f + (heard.loudness * 2.2f).coerceAtMost(0.35f)
    drawCircle(
        Brush.radialGradient(
            listOf(glow.copy(alpha = 0.9f), glow.copy(alpha = 0.35f), Color.Transparent),
            center = centre,
            radius = inner * 1.6f * swell,
        ),
        radius = inner * 1.6f * swell,
        center = centre,
    )
    drawCircle(primary.copy(alpha = 0.18f), inner * swell * 0.92f, centre)
    val spokes = heard.levels.size * 2
    val directions =
        if (spokes == RING_SPOKES.size) RING_SPOKES
        else spokeDirections(spokes)
    val stroke = (2 * PI * inner / spokes * 0.55f).toFloat()
    rotate(turn, centre) {
        repeat(spokes) { spoke ->
            val band = if (spoke < heard.levels.size) spoke else spokes - 1 - spoke
            val level = heard.levels[band]
            val start = inner + stroke
            val end = start + (outer - start) * (0.04f + 0.96f * level)
            val direction = directions[spoke]
            drawLine(brush, centre + direction * start, centre + direction * end, stroke, StrokeCap.Round)
        }
    }
}

private fun spokeDirections(spokes: Int): Array<Offset> =
    Array(spokes) { spoke ->
        val angle = 2 * PI * spoke / spokes - PI / 2
        Offset(cos(angle).toFloat(), sin(angle).toFloat())
    }

private val RING_SPOKES: Array<Offset> = spokeDirections(BAND_COUNT * 2)

private fun DrawScope.drawCalmBars(levels: List<Float>, brush: Brush, track: Color) {
    if (levels.isEmpty()) return
    val step = size.width / levels.size
    val bar = step * 0.6f
    levels.forEachIndexed { index, level ->
        val x = index * step + step / 2
        drawLine(track, Offset(x, size.height - bar / 2), Offset(x, bar / 2), bar, StrokeCap.Round)
        val top = size.height - bar / 2 - (size.height - bar) * level
        drawLine(brush, Offset(x, size.height - bar / 2), Offset(x, top), bar, StrokeCap.Round)
    }
}

private fun DrawScope.drawWave(wave: List<Float>, line: Color, path: Path, stroke: Stroke) {
    val middle = size.height / 2
    if (wave.size < 2) {
        drawLine(line.copy(alpha = 0.4f), Offset(0f, middle), Offset(size.width, middle), 2.dp.toPx(), StrokeCap.Round)
        return
    }
    path.reset()
    val gain = 1f / max(wave.maxOf { abs(it) }, SCOPE_FLOOR)
    wave.forEachIndexed { index, sample ->
        val x = index.toFloat() / (wave.size - 1) * size.width
        val y = middle - (sample * gain).coerceIn(-1f, 1f) * middle
        if (index == 0) path.moveTo(x, y) else path.lineTo(x, y)
    }
    drawPath(path, line, style = stroke)
}
