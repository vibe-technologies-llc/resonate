package org.resonate.android.ui.welcome

import androidx.compose.animation.animateColorAsState
import androidx.compose.animation.core.LinearEasing
import androidx.compose.animation.core.animateDpAsState
import androidx.compose.animation.core.animateFloat
import androidx.compose.animation.core.infiniteRepeatable
import androidx.compose.animation.core.rememberInfiniteTransition
import androidx.compose.animation.core.tween
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.pager.HorizontalPager
import androidx.compose.foundation.pager.PagerState
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.ColorScheme
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.Path
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.drawscope.DrawScope
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import kotlin.math.PI
import kotlin.math.abs
import kotlin.math.sin
import org.resonate.android.R
import org.resonate.android.ui.components.Calm
import org.resonate.android.ui.components.LeftToRight

@Composable
fun GuideStep(guide: PagerState, active: Boolean, calm: Calm) {
    Column(Modifier.fillMaxSize().padding(vertical = 8.dp)) {
        Arriving(active, 0, calm, Modifier.padding(horizontal = 24.dp)) {
            Text(
                stringResource(R.string.welcome_guide_title),
                style = MaterialTheme.typography.headlineMedium,
                modifier = Modifier.semantics { heading() },
            )
        }
        HorizontalPager(
            state = guide,
            key = { GuideCard.entries[it].name },
            modifier = Modifier.weight(1f).fillMaxWidth().testTag("welcome-guide"),
        ) { page ->
            val card = GuideCard.entries[page]
            Arriving(active, 1, calm, Modifier.padding(horizontal = 24.dp)) {
                GuideCardView(card, playing = active && guide.currentPage == page && !calm.still)
            }
        }
        GuideDots(guide)
    }
}

@Composable
private fun GuideCardView(card: GuideCard, playing: Boolean) {
    Column(
        Modifier.fillMaxSize().verticalScroll(rememberScrollState()).padding(top = 16.dp),
        verticalArrangement = Arrangement.spacedBy(12.dp),
    ) {
        Box(
            Modifier.fillMaxWidth()
                .aspectRatio(ILLUSTRATION_ASPECT)
                .clip(RoundedCornerShape(28.dp))
                .background(MaterialTheme.colorScheme.surfaceContainerHigh)
                .clearAndSetSemantics {}
        ) {
            Illustration(card, playing)
        }
        Text(
            stringResource(card.title),
            style = MaterialTheme.typography.titleLarge,
            modifier = Modifier.padding(top = 8.dp).semantics { heading() },
        )
        Text(stringResource(card.first), style = MaterialTheme.typography.bodyLarge)
        Text(
            stringResource(card.second),
            style = MaterialTheme.typography.bodyMedium,
            color = MaterialTheme.colorScheme.onSurfaceVariant,
        )
    }
}

@Composable
private fun GuideDots(guide: PagerState) {
    val spoken =
        stringResource(R.string.welcome_guide_card, guide.currentPage + 1, GuideCard.entries.size)
    Row(
        Modifier.fillMaxWidth().heightIn(min = 32.dp).semantics { contentDescription = spoken },
        horizontalArrangement = Arrangement.spacedBy(8.dp, Alignment.CenterHorizontally),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        GuideCard.entries.indices.forEach { index ->
            val chosen = guide.currentPage == index
            val width by animateDpAsState(if (chosen) 24.dp else 8.dp, tween(TOUR_MOVES_MS))
            val color by
                animateColorAsState(
                    if (chosen) MaterialTheme.colorScheme.primary
                    else MaterialTheme.colorScheme.outlineVariant,
                    tween(TOUR_MOVES_MS),
                )
            Box(Modifier.height(8.dp).width(width).clip(CircleShape).background(color))
        }
    }
}

@Composable
private fun Illustration(card: GuideCard, playing: Boolean) {
    val phase =
        if (!playing) RESTING_PHASE
        else {
            val transition = rememberInfiniteTransition()
            val moving by
                transition.animateFloat(
                    0f,
                    1f,
                    infiniteRepeatable(tween(card.cycleMs, easing = LinearEasing)),
                )
            moving
        }
    val scheme = MaterialTheme.colorScheme
    LeftToRight {
        Canvas(Modifier.fillMaxSize()) {
            when (card) {
                GuideCard.HOME -> drawHome(scheme, phase)
                GuideCard.PLAYING -> drawPlaying(scheme, phase)
                GuideCard.SOUND -> drawSound(scheme, phase)
                GuideCard.LYRICS -> drawLyrics(scheme, phase)
                GuideCard.TOGETHER -> drawTogether(scheme, phase)
            }
        }
    }
}

private val GuideCard.cycleMs: Int
    get() =
        when (this) {
            GuideCard.HOME -> 3600
            GuideCard.PLAYING -> 6000
            GuideCard.SOUND -> 4000
            GuideCard.LYRICS -> 6400
            GuideCard.TOGETHER -> 2800
        }

private fun pulse(phase: Float, at: Float): Float {
    val distance = ((phase - at) % 1f + 1f) % 1f
    return if (distance < PULSE_SPAN) wave(distance / PULSE_SPAN - 0.25f) else 0f
}

private fun DrawScope.drawHome(scheme: ColorScheme, phase: Float) {
    val w = size.width
    val h = size.height
    val margin = w * 0.08f
    drawRoundRect(
        scheme.onSurface.copy(alpha = 0.8f),
        Offset(margin, h * 0.1f),
        Size(w * 0.34f, h * 0.06f),
        CornerRadius(h * 0.03f),
    )
    val columns = 3
    val gap = w * 0.035f
    val tile = (w - 2 * margin - (columns - 1) * gap) / columns
    val tileHeight = (h * 0.72f - gap) / 2
    val colors =
        listOf(
            scheme.primaryContainer,
            scheme.secondaryContainer,
            scheme.tertiaryContainer,
            scheme.surfaceContainerHighest,
            scheme.primary.copy(alpha = 0.55f),
            scheme.secondaryContainer,
        )
    colors.forEachIndexed { index, color ->
        val column = index % columns
        val row = index / columns
        val lift = pulse(phase, index / colors.size.toFloat())
        val grow = 1f + lift * 0.08f
        val width = tile * grow
        val height = tileHeight * grow
        val left = margin + column * (tile + gap) - (width - tile) / 2
        val top = h * 0.22f + row * (tileHeight + gap) - (height - tileHeight) / 2
        drawRoundRect(color, Offset(left, top), Size(width, height), CornerRadius(w * 0.03f))
        val art = height * 0.42f
        drawCircle(
            scheme.onSurface.copy(alpha = 0.12f + lift * 0.2f),
            radius = art / 2,
            center = Offset(left + width / 2, top + height / 2),
        )
    }
}

private fun DrawScope.drawPlaying(scheme: ColorScheme, phase: Float) {
    val w = size.width
    val h = size.height
    val margin = w * 0.08f
    val rowHeight = h * 0.1f
    val scroll = phase * 3
    for (index in 0 until 4) {
        val place = index - scroll % 1f
        val top = h * 0.1f + place * (rowHeight + h * 0.04f)
        if (top < h * 0.04f || top > h * 0.52f) continue
        val fade = (1f - abs(place - 1.2f) / 2.2f).coerceIn(0.15f, 1f)
        drawRoundRect(
            scheme.surfaceContainerHighest.copy(alpha = fade),
            Offset(margin, top),
            Size(rowHeight, rowHeight),
            CornerRadius(rowHeight / 4),
        )
        drawRoundRect(
            scheme.onSurface.copy(alpha = 0.6f * fade),
            Offset(margin + rowHeight * 1.4f, top + rowHeight * 0.2f),
            Size(w * (0.38f + 0.08f * (index % 2)), rowHeight * 0.22f),
            CornerRadius(rowHeight * 0.11f),
        )
        drawRoundRect(
            scheme.onSurfaceVariant.copy(alpha = 0.4f * fade),
            Offset(margin + rowHeight * 1.4f, top + rowHeight * 0.58f),
            Size(w * 0.24f, rowHeight * 0.18f),
            CornerRadius(rowHeight * 0.09f),
        )
    }
    val capsuleTop = h * 0.62f
    val capsule = Size(w - 2 * margin, h * 0.24f)
    drawRoundRect(
        scheme.surfaceContainerHighest,
        Offset(margin, capsuleTop),
        capsule,
        CornerRadius(capsule.height / 3),
    )
    val art = capsule.height * 0.7f
    val inset = capsule.height * 0.15f
    drawRoundRect(
        scheme.primary,
        Offset(margin + inset, capsuleTop + inset),
        Size(art, art),
        CornerRadius(art / 4),
    )
    drawRoundRect(
        scheme.onSurface.copy(alpha = 0.8f),
        Offset(margin + inset * 2 + art, capsuleTop + capsule.height * 0.3f),
        Size(w * 0.3f, capsule.height * 0.14f),
        CornerRadius(capsule.height * 0.07f),
    )
    drawRoundRect(
        scheme.onSurfaceVariant.copy(alpha = 0.6f),
        Offset(margin + inset * 2 + art, capsuleTop + capsule.height * 0.55f),
        Size(w * 0.2f, capsule.height * 0.12f),
        CornerRadius(capsule.height * 0.06f),
    )
    val bars = 3
    val barGap = capsule.height * 0.12f
    val barsRight = margin + capsule.width - inset * 1.6f
    for (bar in 0 until bars) {
        val height = capsule.height * (0.2f + 0.3f * wave(phase * 6 + bar * 0.3f))
        val x = barsRight - bar * barGap
        drawLine(
            scheme.primary,
            Offset(x, capsuleTop + capsule.height / 2 - height / 2),
            Offset(x, capsuleTop + capsule.height / 2 + height / 2),
            strokeWidth = capsule.height * 0.07f,
            cap = StrokeCap.Round,
        )
    }
    val trackY = capsuleTop + capsule.height - inset * 0.5f
    val trackStart = margin + inset
    val trackEnd = margin + capsule.width - inset
    drawLine(
        scheme.outlineVariant,
        Offset(trackStart, trackY),
        Offset(trackEnd, trackY),
        strokeWidth = h * 0.012f,
        cap = StrokeCap.Round,
    )
    drawLine(
        scheme.primary,
        Offset(trackStart, trackY),
        Offset(trackStart + (trackEnd - trackStart) * phase, trackY),
        strokeWidth = h * 0.012f,
        cap = StrokeCap.Round,
    )
}

private fun DrawScope.drawSound(scheme: ColorScheme, phase: Float) {
    val w = size.width
    val h = size.height
    val margin = w * 0.1f
    val bands = 8
    val step = (w - 2 * margin) / (bands - 1)
    val middle = h * 0.5f
    val reach = h * 0.26f
    val levels =
        List(bands) { band ->
            sin((phase * 2 * PI + band * 0.8)).toFloat() * (0.4f + 0.6f * wave(band / 7f + 0.1f))
        }
    for (band in 0 until bands) {
        val x = margin + band * step
        drawLine(
            scheme.outlineVariant,
            Offset(x, middle - reach),
            Offset(x, middle + reach),
            strokeWidth = w * 0.006f,
            cap = StrokeCap.Round,
        )
    }
    drawLine(
        scheme.outlineVariant.copy(alpha = 0.6f),
        Offset(margin, middle),
        Offset(w - margin, middle),
        strokeWidth = w * 0.004f,
    )
    val curve = Path()
    levels.forEachIndexed { band, level ->
        val x = margin + band * step
        val y = middle - level * reach
        if (band == 0) curve.moveTo(x, y)
        else {
            val previousX = margin + (band - 1) * step
            val previousY = middle - levels[band - 1] * reach
            curve.cubicTo(
                previousX + step / 2,
                previousY,
                x - step / 2,
                y,
                x,
                y,
            )
        }
    }
    drawPath(curve, scheme.primary, style = Stroke(width = w * 0.014f, cap = StrokeCap.Round))
    levels.forEachIndexed { band, level ->
        val center = Offset(margin + band * step, middle - level * reach)
        drawCircle(scheme.surfaceContainerHigh, radius = w * 0.026f, center = center)
        drawCircle(scheme.primary, radius = w * 0.018f, center = center)
    }
}

private fun DrawScope.drawLyrics(scheme: ColorScheme, phase: Float) {
    val w = size.width
    val h = size.height
    val margin = w * 0.1f
    val lines = listOf(0.62f, 0.78f, 0.5f, 0.7f, 0.56f)
    val lit = (phase * lines.size).toInt().coerceIn(0, lines.lastIndex)
    val within = phase * lines.size - lit
    val lineHeight = h * 0.075f
    val spacing = h * 0.13f
    lines.forEachIndexed { index, length ->
        val top = h * 0.12f + index * spacing
        val width = (w - 2 * margin) * length
        val color =
            when {
                index == lit -> scheme.primary
                index < lit -> scheme.onSurface.copy(alpha = 0.35f)
                else -> scheme.onSurfaceVariant.copy(alpha = 0.35f)
            }
        drawRoundRect(
            color,
            Offset(margin, top),
            Size(width, lineHeight),
            CornerRadius(lineHeight / 2),
        )
        if (index == lit) {
            drawRoundRect(
                scheme.onPrimary.copy(alpha = 0.35f),
                Offset(margin, top),
                Size(width * within, lineHeight),
                CornerRadius(lineHeight / 2),
            )
        }
    }
    val bars = 16
    val barWidth = (w - 2 * margin) / (bars * 1.6f)
    for (bar in 0 until bars) {
        val height =
            h * 0.06f * (0.4f + 1.2f * wave(phase * 4 + bar * 0.13f) * (1f - bar / (bars * 1.4f)))
        val x = margin + bar * barWidth * 1.6f
        drawRoundRect(
            scheme.tertiary.copy(alpha = 0.7f),
            Offset(x, h * 0.92f - height),
            Size(barWidth, height),
            CornerRadius(barWidth / 2),
        )
    }
}

private fun DrawScope.drawTogether(scheme: ColorScheme, phase: Float) {
    val w = size.width
    val h = size.height
    val radius = h * 0.13f
    val places =
        listOf(
            Offset(w * 0.5f, h * 0.27f),
            Offset(w * 0.25f, h * 0.7f),
            Offset(w * 0.75f, h * 0.7f),
        )
    val links = listOf(0 to 1, 1 to 2, 2 to 0)
    links.forEach { (from, to) ->
        drawLine(
            scheme.outlineVariant,
            places[from],
            places[to],
            strokeWidth = h * 0.012f,
            cap = StrokeCap.Round,
        )
    }
    links.forEachIndexed { index, (from, to) ->
        val travelled = ((phase + index / links.size.toFloat()) % 1f)
        val at =
            Offset(
                places[from].x + (places[to].x - places[from].x) * travelled,
                places[from].y + (places[to].y - places[from].y) * travelled,
            )
        drawCircle(scheme.primary, radius = h * 0.03f, center = at)
    }
    places.forEachIndexed { index, place ->
        val ring = pulse(phase, index / places.size.toFloat())
        if (ring > 0f) {
            drawCircle(
                scheme.primary.copy(alpha = 0.3f * ring),
                radius = radius * (1f + 0.5f * ring),
                center = place,
            )
        }
        drawCircle(
            listOf(scheme.primaryContainer, scheme.secondaryContainer, scheme.tertiaryContainer)[
                index],
            radius = radius,
            center = place,
        )
        drawDevice(index, place, radius, scheme.onSurface)
    }
}

private fun DrawScope.drawDevice(kind: Int, center: Offset, radius: Float, ink: Color) {
    val stroke = Stroke(width = radius * 0.1f, cap = StrokeCap.Round)
    when (kind) {
        1 -> {
            val width = radius * 0.9f
            val height = radius * 0.58f
            drawRoundRect(
                ink,
                Offset(center.x - width / 2, center.y - height * 0.7f),
                Size(width, height),
                CornerRadius(radius * 0.08f),
                style = stroke,
            )
            drawLine(
                ink,
                Offset(center.x - width * 0.65f, center.y + height * 0.45f),
                Offset(center.x + width * 0.65f, center.y + height * 0.45f),
                strokeWidth = radius * 0.1f,
                cap = StrokeCap.Round,
            )
        }
        else -> {
            val width = radius * 0.55f
            val height = radius * 0.95f
            drawRoundRect(
                ink,
                Offset(center.x - width / 2, center.y - height / 2),
                Size(width, height),
                CornerRadius(radius * 0.12f),
                style = stroke,
            )
            drawCircle(
                ink,
                radius = radius * 0.06f,
                center = Offset(center.x, center.y + height * 0.32f),
            )
        }
    }
}

private const val ILLUSTRATION_ASPECT = 1.6f
private const val RESTING_PHASE = 0.3f
private const val PULSE_SPAN = 0.3f
