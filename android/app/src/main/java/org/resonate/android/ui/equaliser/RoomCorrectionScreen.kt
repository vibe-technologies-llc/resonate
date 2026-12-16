package org.resonate.android.ui.equaliser

import android.net.Uri
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.rounded.RotateLeft
import androidx.compose.material.icons.rounded.Add
import androidx.compose.material.icons.rounded.AudioFile
import androidx.compose.material.icons.rounded.DeleteOutline
import androidx.compose.material.icons.rounded.Headphones
import androidx.compose.material.icons.rounded.Height
import androidx.compose.material.icons.rounded.Remove
import androidx.compose.material.icons.rounded.SpeakerGroup
import androidx.compose.material.icons.rounded.SurroundSound
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.FilterChip
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.unit.dp
import androidx.lifecycle.ViewModel
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import kotlinx.coroutines.flow.StateFlow
import org.resonate.android.Bidi
import org.resonate.android.R
import org.resonate.android.RESPONSE_DOCUMENTS
import org.resonate.android.RoomView
import org.resonate.android.Words
import org.resonate.android.nativecore.SpeakerLimits
import org.resonate.android.ui.Resonate
import org.resonate.android.ui.components.Page
import org.resonate.android.ui.components.SectionHeader
import org.resonate.android.ui.components.Sizes
import org.resonate.android.ui.resonateViewModel
import org.resonate.android.ui.settings.ButtonRow
import org.resonate.android.ui.settings.ConfirmDialog
import org.resonate.android.ui.settings.Note
import org.resonate.android.ui.settings.SettingRow
import org.resonate.android.ui.settings.SettingsList
import org.resonate.android.ui.settings.SwitchRow
import org.resonate.android.words

val ANGLE_PRESETS = listOf(20, 30, 45, 60, 90)

val ELEVATION_PRESETS = listOf(0, 10, 20, 30, 45)

val YAW_PRESETS = listOf(-45, -20, 0, 20, 45)

class RoomCorrectionViewModel(private val resonate: Resonate) : ViewModel() {
    private val room = resonate.features.room

    val view: StateFlow<RoomView> = room.view

    val limits: SpeakerLimits = room.limits

    fun choose() = resonate.host.chooseRoomResponse()

    fun chooseLeft(uri: Uri) = room.chooseLeft(uri)

    fun chooseRight(uri: Uri) = room.chooseRight(uri)

    fun cancelPair() = room.cancelPair()

    fun turn(on: Boolean) = room.turn(on)

    fun forget() = room.forget()

    fun speakAt(angle: Int) = room.speakAt(angle)

    fun raiseTo(elevation: Int) = room.raiseTo(elevation)

    fun turnTo(yaw: Int) = room.turnTo(yaw)
}

data class RoomCorrectionPageState(val room: RoomView, val limits: SpeakerLimits)

interface RoomCorrectionPresses {
    fun turnRoomCorrection(on: Boolean)

    fun chooseRoomResponse()

    fun pickLeftResponse()

    fun pickRightResponse()

    fun cancelResponsePair()

    fun forgetRoomResponse()

    fun speakerAngle(degrees: Int)

    fun speakerElevation(degrees: Int)

    fun headYaw(degrees: Int)
}

@Composable
fun RoomCorrectionScreen() {
    val model = resonateViewModel { RoomCorrectionViewModel(it) }
    val room by model.view.collectAsStateWithLifecycle()
    val leftPicker =
        rememberLauncherForActivityResult(ActivityResultContracts.OpenDocument()) { uri ->
            if (uri != null) model.chooseLeft(uri)
        }
    val rightPicker =
        rememberLauncherForActivityResult(ActivityResultContracts.OpenDocument()) { uri ->
            if (uri != null) model.chooseRight(uri)
        }
    val presses =
        object : RoomCorrectionPresses {
            override fun turnRoomCorrection(on: Boolean) = model.turn(on)

            override fun chooseRoomResponse() = model.choose()

            override fun pickLeftResponse() = leftPicker.launch(RESPONSE_DOCUMENTS)

            override fun pickRightResponse() = rightPicker.launch(RESPONSE_DOCUMENTS)

            override fun cancelResponsePair() = model.cancelPair()

            override fun forgetRoomResponse() = model.forget()

            override fun speakerAngle(degrees: Int) = model.speakAt(degrees)

            override fun speakerElevation(degrees: Int) = model.raiseTo(degrees)

            override fun headYaw(degrees: Int) = model.turnTo(degrees)
        }
    RoomCorrectionPage(RoomCorrectionPageState(room, model.limits), presses)
}

@Composable
fun RoomCorrectionPage(state: RoomCorrectionPageState, presses: RoomCorrectionPresses) {
    var forgetting by rememberSaveable { mutableStateOf(false) }
    val room = state.room
    val limits = state.limits
    val named = room.name != null
    val left = room.left
    val words = words()
    Page(stringResource(R.string.equaliser_room_correction)) { padding ->
        SettingsList(padding, Modifier.testTag("room-list")) {
            item(key = "switch") {
                SwitchRow(
                    title = stringResource(R.string.equaliser_room_switch),
                    checked = room.on,
                    onCheckedChange = presses::turnRoomCorrection,
                    enabled = named,
                    icon = Icons.Rounded.SurroundSound,
                    supporting =
                        if (named) {
                            listOfNotNull(
                                    room.name,
                                    describeRoom(words, room.kept).ifEmpty { null },
                                )
                                .joinToString(" · ")
                        } else stringResource(R.string.equaliser_room_choose_first),
                    modifier = Modifier.testTag("room-switch"),
                )
            }
            item(key = "response") {
                SectionHeader(stringResource(R.string.equaliser_room_response))
                Note(stringResource(R.string.equaliser_room_response_note))
                if (left != null) {
                    SettingRow(
                        title = stringResource(R.string.equaliser_room_left),
                        icon = Icons.Rounded.Headphones,
                        supporting = left.name,
                        modifier = Modifier.testTag("room-pair-left"),
                    )
                    SettingRow(
                        title =
                            stringResource(
                                if (room.reading) R.string.equaliser_room_reading
                                else R.string.equaliser_room_choose_right
                            ),
                        icon = Icons.Rounded.AudioFile,
                        onClick = presses::pickRightResponse,
                        enabled = !room.reading,
                        modifier = Modifier.testTag("room-pair-right"),
                    )
                    ButtonRow {
                        TextButton(onClick = presses::cancelResponsePair, enabled = !room.reading) {
                            Text(stringResource(R.string.equaliser_cancel))
                        }
                    }
                } else {
                    SettingRow(
                        title =
                            stringResource(
                                when {
                                    room.reading -> R.string.equaliser_room_reading
                                    named -> R.string.equaliser_room_choose_another
                                    else -> R.string.equaliser_room_choose
                                }
                            ),
                        icon = Icons.Rounded.AudioFile,
                        onClick = presses::chooseRoomResponse,
                        enabled = !room.reading,
                        modifier = Modifier.testTag("room-choose"),
                    )
                    SettingRow(
                        title = stringResource(R.string.equaliser_room_choose_pair),
                        icon = Icons.Rounded.Headphones,
                        onClick = presses::pickLeftResponse,
                        enabled = !room.reading,
                        modifier = Modifier.testTag("room-choose-pair"),
                    )
                    Note(stringResource(R.string.equaliser_room_four_channels_note))
                    if (named) {
                        ButtonRow {
                            TextButton(
                                onClick = { forgetting = true },
                                contentPadding = ButtonDefaults.TextButtonWithIconContentPadding,
                                colors =
                                    ButtonDefaults.textButtonColors(
                                        contentColor = MaterialTheme.colorScheme.error
                                    ),
                                modifier = Modifier.testTag("room-forget"),
                            ) {
                                Icon(
                                    Icons.Rounded.DeleteOutline,
                                    null,
                                    Modifier.size(ButtonDefaults.IconSize),
                                )
                                Spacer(Modifier.width(ButtonDefaults.IconSpacing))
                                Text(stringResource(R.string.equaliser_forget))
                            }
                        }
                    }
                }
            }
            if (named) {
                item(key = "speakers") {
                    SectionHeader(stringResource(R.string.equaliser_room_speakers))
                    Note(stringResource(R.string.equaliser_room_speakers_note))
                    SpeakerSetting(
                        title = stringResource(R.string.equaliser_room_angle),
                        icon = Icons.Rounded.SpeakerGroup,
                        value = room.angle,
                        least = limits.angleLeastDegrees.toInt(),
                        most = limits.angleMostDegrees.toInt(),
                        presets = ANGLE_PRESETS,
                        lessSaying = stringResource(R.string.equaliser_room_angle_less),
                        moreSaying = stringResource(R.string.equaliser_room_angle_more),
                        tag = "speaker-angle",
                        onChange = presses::speakerAngle,
                    )
                    SpeakerSetting(
                        title = stringResource(R.string.equaliser_room_elevation),
                        icon = Icons.Rounded.Height,
                        value = room.elevation,
                        least = limits.elevationLeastDegrees.toInt(),
                        most = limits.elevationMostDegrees.toInt(),
                        presets = ELEVATION_PRESETS,
                        lessSaying = stringResource(R.string.equaliser_room_elevation_less),
                        moreSaying = stringResource(R.string.equaliser_room_elevation_more),
                        tag = "speaker-elevation",
                        onChange = presses::speakerElevation,
                    )
                    SpeakerSetting(
                        title = stringResource(R.string.equaliser_room_yaw),
                        icon = Icons.AutoMirrored.Rounded.RotateLeft,
                        value = room.yaw,
                        least = limits.yawLeastDegrees.toInt(),
                        most = limits.yawMostDegrees.toInt(),
                        presets = YAW_PRESETS,
                        lessSaying = stringResource(R.string.equaliser_room_yaw_less),
                        moreSaying = stringResource(R.string.equaliser_room_yaw_more),
                        tag = "head-yaw",
                        onChange = presses::headYaw,
                    )
                }
            }
        }
    }
    if (forgetting) {
        ConfirmDialog(
            title = stringResource(R.string.equaliser_room_forget_title),
            text = stringResource(R.string.equaliser_room_forget_text),
            confirm = stringResource(R.string.equaliser_forget),
            onConfirm = presses::forgetRoomResponse,
            onDismiss = { forgetting = false },
            icon = Icons.Rounded.DeleteOutline,
            destructive = true,
        )
    }
}

internal fun degreesReading(words: Words, degrees: Int): String =
    Bidi.leftToRight(words.string(R.string.equaliser_degrees, degrees))

@Composable
private fun SpeakerSetting(
    title: String,
    icon: ImageVector,
    value: Int,
    least: Int,
    most: Int,
    presets: List<Int>,
    lessSaying: String,
    moreSaying: String,
    tag: String,
    onChange: (Int) -> Unit,
) {
    SettingRow(
        title = title,
        icon = icon,
        supporting = degreesReading(words(), value),
        trailing = {
            Row {
                IconButton(
                    onClick = { onChange(value - 1) },
                    enabled = value > least,
                    modifier = Modifier.testTag("$tag-less"),
                ) {
                    Icon(Icons.Rounded.Remove, lessSaying)
                }
                IconButton(
                    onClick = { onChange(value + 1) },
                    enabled = value < most,
                    modifier = Modifier.testTag("$tag-more"),
                ) {
                    Icon(Icons.Rounded.Add, moreSaying)
                }
            }
        },
        modifier = Modifier.testTag(tag),
    )
    FlowRow(
        Modifier.fillMaxWidth().padding(start = Sizes.gutter, end = Sizes.gutter, bottom = 8.dp),
        horizontalArrangement = Arrangement.spacedBy(8.dp),
    ) {
        presets.forEach { preset ->
            FilterChip(
                selected = value == preset,
                onClick = { onChange(preset) },
                label = { Text(degreesReading(words(), preset)) },
                modifier = Modifier.testTag("$tag-$preset"),
            )
        }
    }
}
