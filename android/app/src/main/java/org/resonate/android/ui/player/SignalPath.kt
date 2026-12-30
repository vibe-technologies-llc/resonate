package org.resonate.android.ui.player

import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.Bluetooth
import androidx.compose.material.icons.rounded.Cast
import androidx.compose.material.icons.rounded.DirectionsCar
import androidx.compose.material.icons.rounded.GraphicEq
import androidx.compose.material.icons.rounded.Headphones
import androidx.compose.material.icons.rounded.PhoneAndroid
import androidx.compose.material.icons.rounded.Speaker
import androidx.compose.material.icons.rounded.SpeakerGroup
import androidx.compose.material.icons.rounded.Tv
import androidx.compose.material.icons.rounded.Usb
import androidx.compose.material3.Icon
import androidx.compose.material3.ListItem
import androidx.compose.material3.ListItemDefaults
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.ModalBottomSheet
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import kotlin.math.abs
import org.resonate.android.Bidi
import org.resonate.android.R
import org.resonate.android.Words
import org.resonate.android.nativecore.OutputPath
import org.resonate.android.nativecore.Polarity
import org.resonate.android.nativecore.RouteKind
import org.resonate.android.nativecore.SignalBalance
import org.resonate.android.nativecore.SignalFormat
import org.resonate.android.nativecore.SignalMode
import org.resonate.android.nativecore.SignalPath
import org.resonate.android.nativecore.SignalRoute
import org.resonate.android.nativecore.SignalSource
import org.resonate.android.nativecore.SignalStage
import org.resonate.android.ui.components.SheetSection
import org.resonate.android.ui.components.SheetTitle
import org.resonate.android.ui.components.Sizes
import org.resonate.android.ui.kilohertz
import org.resonate.android.ui.settings.outputPathWords
import org.resonate.android.words

object SignalWords {
    fun mode(words: Words, mode: SignalMode): String =
        words.string(
            when (mode) {
                SignalMode.BIT_PERFECT -> R.string.signal_mode_bit_perfect
                SignalMode.REPACKED -> R.string.signal_mode_repacked
                SignalMode.DITHERED -> R.string.signal_mode_dithered
                SignalMode.CONVERTED -> R.string.signal_mode_converted
                SignalMode.MIXED -> R.string.signal_mode_mixed
            }
        )

    fun shortMode(words: Words, mode: SignalMode): String =
        if (mode == SignalMode.MIXED) words.string(R.string.signal_mode_mixed_short)
        else mode(words, mode)

    fun modeDetail(words: Words, mode: SignalMode): String =
        words.string(
            when (mode) {
                SignalMode.BIT_PERFECT -> R.string.signal_mode_bit_perfect_detail
                SignalMode.REPACKED -> R.string.signal_mode_repacked_detail
                SignalMode.DITHERED -> R.string.signal_mode_dithered_detail
                SignalMode.CONVERTED -> R.string.signal_mode_converted_detail
                SignalMode.MIXED -> R.string.signal_mode_mixed_detail
            }
        )

    fun stage(words: Words, stage: SignalStage): String =
        words.string(
            when (stage) {
                SignalStage.REMIX -> R.string.signal_stage_remix
                SignalStage.SPEED -> R.string.signal_stage_speed
                SignalStage.RESTORATION -> R.string.signal_stage_restoration
                SignalStage.SING_ALONG -> R.string.signal_stage_sing_along
                SignalStage.RESAMPLE -> R.string.signal_stage_resample
                SignalStage.ROOM_CORRECTION -> R.string.signal_stage_room_correction
                SignalStage.CROSSFEED -> R.string.signal_stage_crossfeed
                SignalStage.EQUALISER -> R.string.signal_stage_equaliser
                SignalStage.REPLAY_GAIN -> R.string.signal_stage_replay_gain
                SignalStage.VOLUME -> R.string.signal_stage_volume
                SignalStage.BALANCE -> R.string.signal_stage_balance
                SignalStage.PEAK_GUARD -> R.string.signal_stage_peak_guard
                SignalStage.DITHER -> R.string.signal_stage_dither
                SignalStage.ROUNDING -> R.string.signal_stage_rounding
            }
        )

    fun stageDetail(words: Words, stage: SignalStage, path: SignalPath): String? =
        when (stage) {
            SignalStage.RESAMPLE ->
                words.string(
                    R.string.signal_from_to,
                    kilohertz(words, path.source.rate),
                    kilohertz(words, path.route.format.rate),
                )
            SignalStage.REMIX -> {
                val from = channels(words, path.source.channels)
                val to = channels(words, path.route.format.channels)
                when (val folded = path.foldedThrough) {
                    null -> words.string(R.string.signal_from_to, from, to)
                    else -> words.string(R.string.signal_from_through_to, from, channels(words, folded), to)
                }
            }
            SignalStage.BALANCE -> path.balance?.let { balanceDetail(words, it) }
            SignalStage.DITHER,
            SignalStage.ROUNDING -> words.string(R.string.signal_to, depth(words, path.route.format))
            else -> null
        }

    fun balanceDetail(words: Words, balance: SignalBalance): String? {
        val parts = buildList {
            val hundredths = balance.balance.toInt()
            if (hundredths < 0) add(words.string(R.string.signal_balanced_left, abs(hundredths)))
            else if (hundredths > 0) add(words.string(R.string.signal_balanced_right, hundredths))
            if (balance.swapChannels) add(words.string(R.string.signal_channels_swapped))
            when (balance.invertPolarity) {
                Polarity.NORMAL -> Unit
                Polarity.INVERT_LEFT -> add(words.string(R.string.signal_polarity_left))
                Polarity.INVERT_RIGHT -> add(words.string(R.string.signal_polarity_right))
                Polarity.INVERT_BOTH -> add(words.string(R.string.signal_polarity_both))
            }
        }
        return Bidi.joined(parts).takeIf { it.isNotEmpty() }
    }

    fun depth(words: Words, format: SignalFormat): String =
        if (format.float) words.string(R.string.output_depth_32_float)
        else words.string(R.string.output_depth_bits, format.bits.toString())

    fun channels(words: Words, count: UInt): String =
        when (count) {
            1u -> words.string(R.string.output_mono)
            2u -> words.string(R.string.output_stereo)
            else -> words.plural(R.plurals.output_channels, count.toInt(), count.toInt())
        }

    fun format(words: Words, format: SignalFormat): String =
        Bidi.joined(
            listOf(
                kilohertz(words, format.rate),
                depth(words, format),
                channels(words, format.channels),
            )
        )

    fun quality(words: Words, source: SignalSource): String =
        Bidi.joined(
            listOfNotNull(
                source.codec.takeIf { it.isNotBlank() },
                source.rate.takeIf { it > 0u }?.let { kilohertz(words, it) },
                source.bits?.let { words.string(R.string.unit_bits, it.toInt()) },
            )
        )

    fun source(words: Words, source: SignalSource): String =
        Bidi.joined(
            listOfNotNull(
                source.rate.takeIf { it > 0u }?.let { kilohertz(words, it) },
                source.bits?.let { words.string(R.string.unit_bits, it.toInt()) },
                channels(words, source.channels),
            )
        )

    fun kind(words: Words, route: SignalRoute): String =
        words.string(
            when (route.kind) {
                null -> R.string.signal_route_this_phone
                RouteKind.BUILT_IN -> R.string.device_kind_speaker
                RouteKind.WIRED -> R.string.device_kind_wired_headphones
                RouteKind.USB -> R.string.device_kind_usb
                RouteKind.BLUETOOTH -> R.string.device_kind_bluetooth
                RouteKind.HDMI -> R.string.device_kind_hdmi
                RouteKind.AIR_PLAY -> R.string.signal_route_air_play
                RouteKind.CAR -> R.string.signal_route_car
                RouteKind.RENDERER -> R.string.signal_route_renderer
                RouteKind.CAST_RECEIVER -> R.string.signal_route_cast_receiver
                RouteKind.OTHER -> R.string.device_kind_other
            }
        )

    fun route(words: Words, route: SignalRoute): String =
        route.name?.takeIf { it.isNotBlank() } ?: kind(words, route)

    fun kindAbove(words: Words, route: SignalRoute): String? =
        kind(words, route).takeIf { it != route(words, route) }

    fun way(words: Words, route: SignalRoute): String? =
        route.path?.takeIf { it != OutputPath.MIXED }?.let { outputPathWords(words, it) }

    fun compact(words: Words, path: SignalPath): String =
        Bidi.joined(listOf(quality(words, path.source), shortMode(words, path.mode)))

    fun described(words: Words, path: SignalPath): String =
        words.string(
            R.string.signal_path_described,
            Bidi.joined(listOf(compact(words, path), route(words, path.route))),
        )

    fun icon(route: SignalRoute): ImageVector =
        when (route.kind) {
            null -> Icons.Rounded.GraphicEq
            RouteKind.BUILT_IN -> Icons.Rounded.PhoneAndroid
            RouteKind.WIRED -> Icons.Rounded.Headphones
            RouteKind.USB -> Icons.Rounded.Usb
            RouteKind.BLUETOOTH -> Icons.Rounded.Bluetooth
            RouteKind.HDMI -> Icons.Rounded.Tv
            RouteKind.AIR_PLAY,
            RouteKind.CAST_RECEIVER -> Icons.Rounded.Cast
            RouteKind.CAR -> Icons.Rounded.DirectionsCar
            RouteKind.RENDERER -> Icons.Rounded.SpeakerGroup
            RouteKind.OTHER -> Icons.Rounded.Speaker
        }
}

data class SignalPathState(val path: SignalPath?)

@Composable
internal fun SignalPathSheet(model: PlayerViewModel, onDismiss: () -> Unit) {
    val playing by model.playing.collectAsStateWithLifecycle()
    ModalBottomSheet(onDismissRequest = onDismiss, modifier = Modifier.testTag("signal-path-sheet")) {
        SignalPathContent(SignalPathState(playing?.signalPath))
    }
}

@Composable
fun SignalPathContent(state: SignalPathState, modifier: Modifier = Modifier) {
    val path = state.path
    Column(
        modifier
            .navigationBarsPadding()
            .padding(bottom = 16.dp)
            .verticalScroll(rememberScrollState())
    ) {
        SheetTitle(stringResource(R.string.signal_path_title))
        if (path == null) {
            Text(
                stringResource(R.string.signal_path_closed),
                style = MaterialTheme.typography.bodyMedium,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
                modifier = Modifier.padding(horizontal = Sizes.gutter),
            )
        } else {
            SignalPathStages(path)
        }
    }
}

@Composable
private fun SignalPathStages(path: SignalPath) {
    val words = words()
    val unfilled = ListItemDefaults.colors(containerColor = Color.Transparent)
    SheetSection(stringResource(R.string.signal_source))
    ListItem(
        headlineContent = { Text(path.source.codec) },
        supportingContent = { Text(SignalWords.source(words, path.source)) },
        colors = unfilled,
    )
    SheetSection(stringResource(R.string.signal_processing))
    if (path.stages.isEmpty()) {
        ListItem(
            headlineContent = { Text(stringResource(R.string.signal_untouched)) },
            colors = unfilled,
        )
    }
    path.stages.forEach { stage ->
        val detail = SignalWords.stageDetail(words, stage, path)
        ListItem(
            headlineContent = { Text(SignalWords.stage(words, stage)) },
            supportingContent = detail?.let { { Text(it) } },
            colors = unfilled,
        )
    }
    SheetSection(stringResource(R.string.signal_output))
    ListItem(
        overlineContent = SignalWords.kindAbove(words, path.route)?.let { { Text(it) } },
        headlineContent = { Text(SignalWords.route(words, path.route)) },
        supportingContent = { Text(SignalWords.format(words, path.route.format)) },
        trailingContent = { Icon(SignalWords.icon(path.route), contentDescription = null) },
        colors = unfilled,
    )
    SignalWords.way(words, path.route)?.let { way ->
        ListItem(
            headlineContent = { Text(way) },
            colors = unfilled,
        )
    }
    ListItem(
        headlineContent = {
            Text(
                SignalWords.mode(words, path.mode),
                color =
                    if (path.mode == SignalMode.BIT_PERFECT) MaterialTheme.colorScheme.primary
                    else MaterialTheme.colorScheme.onSurface,
            )
        },
        supportingContent = { Text(SignalWords.modeDetail(words, path.mode)) },
        colors = unfilled,
    )
}
