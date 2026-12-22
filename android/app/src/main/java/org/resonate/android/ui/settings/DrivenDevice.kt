package org.resonate.android.ui.settings

import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.rounded.VolumeDown
import androidx.compose.material.icons.automirrored.rounded.VolumeUp
import androidx.compose.material.icons.rounded.KeyboardArrowDown
import androidx.compose.material.icons.rounded.KeyboardArrowUp
import androidx.compose.material.icons.rounded.Pause
import androidx.compose.material.icons.rounded.PlayArrow
import androidx.compose.material.icons.rounded.RemoveCircleOutline
import androidx.compose.material.icons.rounded.SkipNext
import androidx.compose.material.icons.rounded.SkipPrevious
import androidx.compose.material3.FilledIconButton
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.IconButtonDefaults
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.State
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.produceState
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.compose.LocalLifecycleOwner
import androidx.lifecycle.repeatOnLifecycle
import kotlin.math.roundToInt
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.NonCancellable
import kotlinx.coroutines.delay
import kotlinx.coroutines.withContext
import org.resonate.android.R
import org.resonate.android.Words
import org.resonate.android.nativecore.Exception as NativeFailure
import org.resonate.android.nativecore.RemoteAnswer
import org.resonate.android.nativecore.RemoteControl
import org.resonate.android.nativecore.RemoteDevice
import org.resonate.android.nativecore.RemotePlaying
import org.resonate.android.nativecore.RemoteSong
import org.resonate.android.nativecore.RemoteStanding
import org.resonate.android.nativecore.RemoteZoneState
import org.resonate.android.ui.Resonate
import org.resonate.android.ui.components.CommitSlider
import org.resonate.android.ui.components.LeftToRight
import org.resonate.android.ui.components.Sizes
import org.resonate.android.ui.components.SleeveType
import org.resonate.android.ui.library.MenuEntry
import org.resonate.android.ui.library.OverflowMenu
import org.resonate.android.words

const val DRIVEN_READ_EVERY_MS = 500L
const val VOLUME_STEP: UShort = 100u
const val WHOLE_VOLUME: UShort = 1000u
const val DRIVEN_ROWS_AT_FIRST = 12
const val DRIVEN_ROWS_MORE = 50
const val DRIVEN_ROWS_BEFORE_THE_ONE_PLAYING = 2

private val SKIP_KEY = 56.dp
private val PLAY_KEY = 72.dp

data class DrivenRow(val row: UInt, val song: RemoteSong, val playing: Boolean)

enum class DrivenEnd {
    SYNC_OFF,
    DEVICE_GONE,
}

sealed interface DrivenWatch {
    data object Asking : DrivenWatch

    data class Heard(val device: RemoteDevice) : DrivenWatch

    data class Ended(val end: DrivenEnd) : DrivenWatch
}

object DrivenWords {
    fun clock(millis: ULong): String {
        val seconds = (millis / 1000u).toLong()
        val hours = seconds / 3600
        val minutes = seconds / 60 % 60
        val rest = seconds % 60
        val twoDigits = { figure: Long -> figure.toString().padStart(2, '0') }
        return if (hours > 0) "$hours:${twoDigits(minutes)}:${twoDigits(rest)}"
        else "$minutes:${twoDigits(rest)}"
    }

    fun louder(zone: RemoteZoneState): UShort =
        minOf(WHOLE_VOLUME.toInt(), zone.volumePermille.toInt() + VOLUME_STEP.toInt()).toUShort()

    fun quieter(zone: RemoteZoneState): UShort =
        maxOf(0, zone.volumePermille.toInt() - VOLUME_STEP.toInt()).toUShort()

    fun volumeTo(share: Float): RemoteControl =
        RemoteControl.Volume((WHOLE_VOLUME.toFloat() * share.coerceIn(0f, 1f)).roundToInt().toUShort())

    fun playing(zone: RemoteZoneState): RemoteSong? {
        val playing = zone.playingRow ?: return null
        return zone.rows.getOrNull((playing.toLong() - zone.firstRow.toLong()).toInt())
    }

    fun rowsShown(zone: RemoteZoneState, most: Int): List<DrivenRow> {
        val playing = zone.playingRow?.toLong() ?: zone.firstRow.toLong()
        val from =
            maxOf(playing - DRIVEN_ROWS_BEFORE_THE_ONE_PLAYING, zone.firstRow.toLong())
        return zone.rows
            .mapIndexed { offset, song ->
                val row = zone.firstRow + offset.toUInt()
                DrivenRow(row, song, row == zone.playingRow)
            }
            .filter { it.row.toLong() >= from }
            .take(most)
    }

    fun rowsBefore(zone: RemoteZoneState): Int {
        val playing = zone.playingRow?.toLong() ?: zone.firstRow.toLong()
        return (playing - DRIVEN_ROWS_BEFORE_THE_ONE_PLAYING - zone.firstRow.toLong())
            .coerceIn(0L, zone.rows.size.toLong())
            .toInt()
    }

    fun moveUp(row: UInt): RemoteControl? =
        if (row == 0u) null else RemoteControl.Move(row, row - 1u)

    fun moveDown(row: UInt, queueLength: UInt): RemoteControl? =
        if (row + 1u < queueLength) RemoteControl.Move(row, row + 1u) else null

    fun share(zone: RemoteZoneState): Float {
        val length = zone.lengthMillis ?: return 0f
        if (length == 0uL) return 0f
        return (zone.positionMillis.toDouble() / length.toDouble()).toFloat().coerceIn(0f, 1f)
    }

    fun seekTo(zone: RemoteZoneState, share: Float): RemoteControl? {
        val length = zone.lengthMillis ?: return null
        return RemoteControl.Seek((length.toDouble() * share.coerceIn(0f, 1f)).toULong())
    }

    fun controllable(device: RemoteDevice): Boolean = device.standing == RemoteStanding.MIRRORED

    fun watched(outcome: Result<RemoteDevice>): DrivenWatch =
        outcome.fold(
            onSuccess = { DrivenWatch.Heard(it) },
            onFailure = { failure ->
                when (failure) {
                    is NativeFailure.SyncOff -> DrivenWatch.Ended(DrivenEnd.SYNC_OFF)
                    is NativeFailure.UnknownSyncDevice -> DrivenWatch.Ended(DrivenEnd.DEVICE_GONE)
                    else -> DrivenWatch.Asking
                }
            },
        )

    fun ending(end: DrivenEnd): Int =
        when (end) {
            DrivenEnd.SYNC_OFF -> R.string.driven_sync_off
            DrivenEnd.DEVICE_GONE -> R.string.driven_device_gone
        }

    fun refusal(words: Words, answer: RemoteAnswer): String? =
        when (answer) {
            RemoteAnswer.DONE -> null
            RemoteAnswer.UNTRUSTED -> words.string(R.string.driven_refused_untrusted)
            RemoteAnswer.UNCONTROLLABLE -> words.string(R.string.driven_refused_uncontrollable)
            RemoteAnswer.NO_SUCH_ZONE -> words.string(R.string.driven_refused_no_zone)
            RemoteAnswer.NO_SUCH_ROW -> words.string(R.string.driven_refused_no_row)
            RemoteAnswer.FAILED -> words.string(R.string.driven_refused_failed)
            RemoteAnswer.UNANSWERED -> words.string(R.string.driven_refused_unanswered)
        }
}

fun interface DrivenPresses {
    fun control(zone: UInt, control: RemoteControl, queueRevision: ULong?)
}

@Composable
fun DrivenDevice(resonate: Resonate, device: String, presses: DrivenPresses) {
    DrivenDeviceContent(rememberDrivenWatch(resonate, device).value, presses)
}

@Composable
internal fun rememberDrivenWatch(resonate: Resonate, device: String): State<DrivenWatch> {
    val lifecycle = LocalLifecycleOwner.current.lifecycle
    return produceState<DrivenWatch>(DrivenWatch.Asking, device, lifecycle) {
        lifecycle.repeatOnLifecycle(Lifecycle.State.STARTED) {
            if (value is DrivenWatch.Ended) return@repeatOnLifecycle
            try {
                while (true) {
                    value =
                        DrivenWords.watched(
                            resonate.read { native -> withContext(Dispatchers.IO) { native.syncWatch(device) } }
                        )
                    if (value is DrivenWatch.Ended) break
                    delay(DRIVEN_READ_EVERY_MS)
                }
            } finally {
                withContext(NonCancellable + Dispatchers.IO) {
                    resonate.read { native -> native.syncUnwatch(device) }
                }
            }
        }
    }
}

@Composable
internal fun DrivenDeviceContent(watch: DrivenWatch, presses: DrivenPresses) {
    Column(
        Modifier.fillMaxWidth().padding(horizontal = Sizes.gutter, vertical = 4.dp).testTag("driven-device"),
        verticalArrangement = Arrangement.spacedBy(8.dp),
    ) {
        val now = (watch as? DrivenWatch.Heard)?.device
        when {
            watch is DrivenWatch.Ended -> Note(stringResource(DrivenWords.ending(watch.end)))
            now == null || now.standing == RemoteStanding.WAITING ->
                Note(stringResource(R.string.driven_asking))
            now.standing == RemoteStanding.REFUSED ->
                Note(stringResource(R.string.driven_refused_device))
            now.standing == RemoteStanding.EXPIRED -> {
                Note(stringResource(R.string.driven_expired))
                now.zones.forEach { zone -> DrivenZone(zone, enabled = false) {} }
            }
            now.zones.isEmpty() -> Note(stringResource(R.string.driven_asking))
            else -> {
                val enabled = DrivenWords.controllable(now)
                now.zones.forEach { zone ->
                    DrivenZone(zone, enabled) { control -> presses.control(zone.zone, control, zone.queueRevision) }
                }
            }
        }
    }
}

@Composable
private fun DrivenZone(zone: RemoteZoneState, enabled: Boolean, press: (RemoteControl) -> Unit) {
    val words = words()
    val playing = DrivenWords.playing(zone)
    val quiet = MaterialTheme.colorScheme.onSurfaceVariant
    Column(Modifier.fillMaxWidth().padding(vertical = 8.dp), verticalArrangement = Arrangement.spacedBy(4.dp)) {
        Text(zone.name, style = MaterialTheme.typography.labelLarge, color = quiet)
        Text(
            playing?.title ?: stringResource(R.string.driven_nothing_playing),
            style = SleeveType.headline(playing?.title.orEmpty()),
            maxLines = 2,
            overflow = TextOverflow.Ellipsis,
            modifier = Modifier.semantics { liveRegion = LiveRegionMode.Polite },
        )
        playing?.artist?.takeIf { it.isNotBlank() }?.let { artist ->
            Text(artist, style = MaterialTheme.typography.titleMedium, color = quiet)
        }
        LeftToRight {
            Column(Modifier.padding(top = 8.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
                DrivenSeek(zone, enabled, words, press)
                DrivenTransport(zone, enabled, press)
                DrivenVolume(zone, enabled, press)
            }
        }
        DrivenRows(zone, enabled, press)
    }
}

@Composable
private fun DrivenSeek(zone: RemoteZoneState, enabled: Boolean, words: Words, press: (RemoteControl) -> Unit) {
    val length = zone.lengthMillis?.takeIf { it > 0uL } ?: return
    val quiet = MaterialTheme.colorScheme.onSurfaceVariant
    Column {
        CommitSlider(
            value = DrivenWords.share(zone),
            onCommit = { share -> DrivenWords.seekTo(zone, share)?.let(press) },
            enabled = enabled,
            trackHeight = 4.dp,
            stateText = { share ->
                words.string(
                    R.string.driven_seek_state,
                    DrivenWords.clock((length.toDouble() * share).toULong()),
                    DrivenWords.clock(length),
                )
            },
            modifier = Modifier.testTag("driven-seek-${zone.zone}"),
        )
        Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.SpaceBetween) {
            Text(DrivenWords.clock(zone.positionMillis), style = SleeveType.figure(), color = quiet)
            Text(DrivenWords.clock(length), style = SleeveType.figure(), color = quiet)
        }
    }
}

@Composable
private fun DrivenTransport(zone: RemoteZoneState, enabled: Boolean, press: (RemoteControl) -> Unit) {
    val sounding = zone.playing == RemotePlaying.PLAYING
    Row(
        Modifier.fillMaxWidth(),
        horizontalArrangement = Arrangement.spacedBy(24.dp, Alignment.CenterHorizontally),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        IconButton(
            onClick = { press(RemoteControl.Previous) },
            enabled = enabled,
            modifier = Modifier.size(SKIP_KEY),
        ) {
            Icon(
                Icons.Rounded.SkipPrevious,
                contentDescription = stringResource(R.string.driven_previous),
                modifier = Modifier.size(32.dp),
            )
        }
        FilledIconButton(
            onClick = { press(RemoteControl.Toggle) },
            enabled = enabled,
            shape = CircleShape,
            colors =
                IconButtonDefaults.filledIconButtonColors(
                    containerColor = MaterialTheme.colorScheme.onSurface,
                    contentColor = MaterialTheme.colorScheme.surface,
                ),
            modifier = Modifier.size(PLAY_KEY),
        ) {
            Icon(
                if (sounding) Icons.Rounded.Pause else Icons.Rounded.PlayArrow,
                contentDescription =
                    stringResource(if (sounding) R.string.driven_pause else R.string.driven_play),
                modifier = Modifier.size(36.dp),
            )
        }
        IconButton(
            onClick = { press(RemoteControl.Next) },
            enabled = enabled,
            modifier = Modifier.size(SKIP_KEY),
        ) {
            Icon(
                Icons.Rounded.SkipNext,
                contentDescription = stringResource(R.string.driven_next),
                modifier = Modifier.size(32.dp),
            )
        }
    }
}

@Composable
private fun DrivenVolume(zone: RemoteZoneState, enabled: Boolean, press: (RemoteControl) -> Unit) {
    Row(verticalAlignment = Alignment.CenterVertically) {
        IconButton(onClick = { press(RemoteControl.Volume(DrivenWords.quieter(zone))) }, enabled = enabled) {
            Icon(
                Icons.AutoMirrored.Rounded.VolumeDown,
                contentDescription = stringResource(R.string.driven_quieter),
            )
        }
        CommitSlider(
            value = zone.volumePermille.toFloat() / WHOLE_VOLUME.toFloat(),
            onCommit = { share -> press(DrivenWords.volumeTo(share)) },
            enabled = enabled,
            trackHeight = 4.dp,
            stateText = { share -> "${(share * 100).roundToInt()}%" },
            modifier = Modifier.weight(1f).testTag("driven-volume-${zone.zone}"),
        )
        IconButton(onClick = { press(RemoteControl.Volume(DrivenWords.louder(zone))) }, enabled = enabled) {
            Icon(
                Icons.AutoMirrored.Rounded.VolumeUp,
                contentDescription = stringResource(R.string.driven_louder),
            )
        }
    }
}

@Composable
private fun DrivenRows(zone: RemoteZoneState, enabled: Boolean, press: (RemoteControl) -> Unit) {
    var most by remember(zone.zone) { mutableIntStateOf(DRIVEN_ROWS_AT_FIRST) }
    val shown = DrivenWords.rowsShown(zone, most)
    if (shown.isNotEmpty()) {
        Text(
            stringResource(R.string.queue_title),
            style = SleeveType.section(),
            modifier = Modifier.padding(top = 16.dp, bottom = 4.dp).semantics { heading() },
        )
    }
    shown.forEach { row -> DrivenQueueRow(zone, row, enabled, press) }
    if (zone.rows.size > shown.size + DrivenWords.rowsBefore(zone)) {
        TextButton(onClick = { most += DRIVEN_ROWS_MORE }) {
            Text(stringResource(R.string.driven_show_more))
        }
    }
}

@Composable
private fun DrivenQueueRow(zone: RemoteZoneState, row: DrivenRow, enabled: Boolean, press: (RemoteControl) -> Unit) {
    val playingWord = stringResource(R.string.driven_playing)
    val quiet = MaterialTheme.colorScheme.onSurfaceVariant
    Row(verticalAlignment = Alignment.CenterVertically) {
        Column(
            Modifier.weight(1f)
                .clickable(
                    enabled = enabled,
                    role = Role.Button,
                    onClickLabel = stringResource(R.string.driven_play_this),
                ) {
                    press(RemoteControl.Jump(row.row))
                }
                .padding(vertical = 8.dp)
                .semantics { if (row.playing) stateDescription = playingWord }
                .testTag("driven-row-${zone.zone}-${row.row}")
        ) {
            Text(
                row.song.title,
                style = MaterialTheme.typography.bodyLarge,
                fontWeight = if (row.playing) FontWeight.SemiBold else null,
                color =
                    if (row.playing) MaterialTheme.colorScheme.primary
                    else MaterialTheme.colorScheme.onSurface,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )
            if (row.song.artist.isNotBlank()) {
                Text(
                    row.song.artist,
                    style = MaterialTheme.typography.bodyMedium,
                    color = quiet,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                )
            }
        }
        row.song.lengthMillis?.let { length ->
            Text(
                DrivenWords.clock(length),
                style = SleeveType.figure(),
                color = quiet,
                modifier = Modifier.padding(start = 8.dp),
            )
        }
        if (enabled) OverflowMenu(groups = drivenRowMenu(zone, row, press), tag = "driven-more-${zone.zone}-${row.row}")
    }
}

@Composable
private fun drivenRowMenu(
    zone: RemoteZoneState,
    row: DrivenRow,
    press: (RemoteControl) -> Unit,
): List<List<MenuEntry>> {
    val title = row.song.title
    val up = stringResource(R.string.driven_move_up, title)
    val down = stringResource(R.string.driven_move_down, title)
    val remove = stringResource(R.string.driven_remove, title)
    return listOf(
        listOfNotNull(
            DrivenWords.moveUp(row.row)?.let { move ->
                MenuEntry.Action(up, Icons.Rounded.KeyboardArrowUp) { press(move) }
            },
            DrivenWords.moveDown(row.row, zone.queueLength)?.let { move ->
                MenuEntry.Action(down, Icons.Rounded.KeyboardArrowDown) { press(move) }
            },
        ),
        listOf(
            MenuEntry.Action(remove, Icons.Rounded.RemoveCircleOutline, destructive = true) {
                press(RemoteControl.Remove(row.row))
            }
        ),
    )
}
