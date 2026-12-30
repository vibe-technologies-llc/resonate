package org.resonate.android.ui.settings

import android.media.AudioDeviceCallback
import android.media.AudioDeviceInfo
import android.media.AudioManager
import android.os.Handler
import android.os.Looper
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyListScope
import androidx.compose.foundation.selection.selectableGroup
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.BluetoothAudio
import androidx.compose.material.icons.rounded.ContentCut
import androidx.compose.material.icons.rounded.DeleteOutline
import androidx.compose.material.icons.rounded.Dns
import androidx.compose.material.icons.rounded.GraphicEq
import androidx.compose.material.icons.rounded.Headphones
import androidx.compose.material.icons.rounded.Hearing
import androidx.compose.material.icons.rounded.Refresh
import androidx.compose.material.icons.rounded.Speaker
import androidx.compose.material.icons.rounded.SpeakerGroup
import androidx.compose.material.icons.rounded.Speed
import androidx.compose.material.icons.rounded.SurroundSound
import androidx.compose.material.icons.rounded.SwapHoriz
import androidx.compose.material.icons.rounded.Tune
import androidx.compose.material.icons.rounded.Tv
import androidx.compose.material.icons.rounded.Usb
import androidx.compose.material3.FilledTonalButton
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import androidx.lifecycle.ViewModel
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import androidx.lifecycle.viewModelScope
import kotlinx.coroutines.flow.SharingStarted
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.distinctUntilChanged
import kotlinx.coroutines.flow.map
import kotlinx.coroutines.flow.stateIn
import org.resonate.android.AudioOutput
import org.resonate.android.BALANCE_LEAST
import org.resonate.android.BALANCE_MOST
import org.resonate.android.Bidi
import org.resonate.android.OutputRoute
import org.resonate.android.R
import org.resonate.android.nativecore.ChannelFold
import org.resonate.android.nativecore.OutputSetupsHeld
import org.resonate.android.nativecore.OutputStream
import org.resonate.android.nativecore.PlaybackPreferences
import org.resonate.android.nativecore.Polarity
import org.resonate.android.snappedBalance
import org.resonate.android.ui.Resonate
import org.resonate.android.ui.components.CommitSlider
import org.resonate.android.ui.components.LeftToRight
import org.resonate.android.ui.components.Page
import org.resonate.android.ui.components.SectionHeader
import org.resonate.android.ui.components.Sizes
import org.resonate.android.ui.components.SleeveType
import org.resonate.android.ui.components.SuppliedText
import org.resonate.android.ui.kilohertz
import org.resonate.android.ui.resonateViewModel
import org.resonate.android.words

private const val MIXER_RATE_HERTZ = 48_000u

class OutputViewModel(resonate: Resonate) : ViewModel() {
    private val features = resonate.features
    private val library = resonate.library

    val outputs = features.outputs
    val selected = features.selectedOutput
    val actual = features.actualOutput
    val stream = features.outputStream
    val followsSongRate = library.followsSongRate
    val catalogShared = features.catalogOffering.shared
    val catalogName = features.catalogOffering.name
    val route = library.route
    val setups = library.outputSetups
    val preferences = library.preferences

    val clamped: StateFlow<ULong> =
        library.snapshot
            .map { it?.overs ?: 0uL }
            .distinctUntilChanged()
            .stateIn(viewModelScope, SharingStarted.WhileSubscribed(5_000), 0uL)

    fun refresh() = features.refreshOutputs()

    fun select(id: Int) = features.selectOutput(id)

    fun followSongRate(follows: Boolean) = library.followSongRate(follows)

    fun channelFold(fold: ChannelFold) = library.updatePreferences { it.copy(channelFold = fold) }

    fun previewBalance(balance: Byte) = library.previewBalance(balance)

    fun commitBalance(balance: Byte) = library.commitBalance(balance)

    fun swapChannels(swapped: Boolean) = library.updatePreferences { it.copy(swapChannels = swapped) }

    fun invertPolarity(polarity: Polarity) = library.updatePreferences { it.copy(invertPolarity = polarity) }

    fun shareCatalog(on: Boolean) = features.catalogOffering.share(on)

    fun nameCatalog(typed: String) = features.catalogOffering.rename(typed)

    fun chooseSetup(name: String?) = library.chooseOutputSetup(name)

    fun saveSetup(name: String) = library.saveOutputSetup(name, features.room.view.value.on)

    fun renameSetup(from: String, to: String) = library.renameOutputSetup(from, to)

    fun forgetSetup(name: String) = library.forgetOutputSetup(name)
}

private fun iconFor(output: AudioOutput): ImageVector =
    if (output.isSystemDefault) Icons.Rounded.SpeakerGroup
    else
        when (output.type) {
            AudioDeviceInfo.TYPE_BUILTIN_EARPIECE -> Icons.Rounded.Hearing
            AudioDeviceInfo.TYPE_WIRED_HEADPHONES,
            AudioDeviceInfo.TYPE_WIRED_HEADSET -> Icons.Rounded.Headphones
            AudioDeviceInfo.TYPE_BLUETOOTH_A2DP,
            AudioDeviceInfo.TYPE_BLUETOOTH_SCO,
            AudioDeviceInfo.TYPE_BLE_HEADSET,
            AudioDeviceInfo.TYPE_BLE_SPEAKER,
            AudioDeviceInfo.TYPE_BLE_BROADCAST -> Icons.Rounded.BluetoothAudio
            AudioDeviceInfo.TYPE_USB_DEVICE,
            AudioDeviceInfo.TYPE_USB_HEADSET,
            AudioDeviceInfo.TYPE_USB_ACCESSORY -> Icons.Rounded.Usb
            AudioDeviceInfo.TYPE_HDMI,
            AudioDeviceInfo.TYPE_HDMI_ARC,
            AudioDeviceInfo.TYPE_HDMI_EARC -> Icons.Rounded.Tv
            else -> Icons.Rounded.Speaker
        }

@Composable
private fun FollowDevices(refresh: () -> Unit) {
    val context = LocalContext.current
    DisposableEffect(context) {
        val manager = context.getSystemService(AudioManager::class.java)
        val callback =
            object : AudioDeviceCallback() {
                override fun onAudioDevicesAdded(addedDevices: Array<out AudioDeviceInfo>) =
                    refresh()

                override fun onAudioDevicesRemoved(removedDevices: Array<out AudioDeviceInfo>) =
                    refresh()
            }
        manager?.registerAudioDeviceCallback(callback, Handler(Looper.getMainLooper()))
        refresh()
        onDispose { manager?.unregisterAudioDeviceCallback(callback) }
    }
}

data class OutputState(
    val outputs: List<AudioOutput>,
    val selected: Int,
    val actual: Int,
    val clamped: ULong,
    val stream: OutputStream?,
    val followsSongRate: Boolean,
    val catalogShared: Boolean,
    val catalogName: String,
    val route: OutputRoute?,
    val setups: OutputSetupsHeld,
    val preferences: PlaybackPreferences?,
)

interface OutputPresses {
    fun refreshOutputs()

    fun selectOutput(id: Int)

    fun followSongRate(follows: Boolean)

    fun chooseChannelFold(fold: ChannelFold)

    fun previewBalance(balance: Byte)

    fun commitBalance(balance: Byte)

    fun swapChannels(swapped: Boolean)

    fun choosePolarity(polarity: Polarity)

    fun shareCatalog(on: Boolean)

    fun nameCatalog(typed: String)

    fun chooseOutputSetup(name: String?)

    fun saveOutputSetup(name: String)

    fun renameOutputSetup(from: String, to: String)

    fun forgetOutputSetup(name: String)
}

private class ModelOutputPresses(private val model: OutputViewModel) : OutputPresses {
    override fun refreshOutputs() = model.refresh()

    override fun selectOutput(id: Int) = model.select(id)

    override fun followSongRate(follows: Boolean) = model.followSongRate(follows)

    override fun chooseChannelFold(fold: ChannelFold) = model.channelFold(fold)

    override fun previewBalance(balance: Byte) = model.previewBalance(balance)

    override fun commitBalance(balance: Byte) = model.commitBalance(balance)

    override fun swapChannels(swapped: Boolean) = model.swapChannels(swapped)

    override fun choosePolarity(polarity: Polarity) = model.invertPolarity(polarity)

    override fun shareCatalog(on: Boolean) = model.shareCatalog(on)

    override fun nameCatalog(typed: String) = model.nameCatalog(typed)

    override fun chooseOutputSetup(name: String?) = model.chooseSetup(name)

    override fun saveOutputSetup(name: String) = model.saveSetup(name)

    override fun renameOutputSetup(from: String, to: String) = model.renameSetup(from, to)

    override fun forgetOutputSetup(name: String) = model.forgetSetup(name)
}

@Composable
fun OutputScreen() {
    val model = resonateViewModel { OutputViewModel(it) }
    val outputs by model.outputs.collectAsStateWithLifecycle()
    val selected by model.selected.collectAsStateWithLifecycle()
    val actual by model.actual.collectAsStateWithLifecycle()
    val clamped by model.clamped.collectAsStateWithLifecycle()
    val stream by model.stream.collectAsStateWithLifecycle()
    val followsSongRate by model.followsSongRate.collectAsStateWithLifecycle()
    val catalogShared by model.catalogShared.collectAsStateWithLifecycle()
    val catalogName by model.catalogName.collectAsStateWithLifecycle()
    val route by model.route.collectAsStateWithLifecycle()
    val setups by model.setups.collectAsStateWithLifecycle()
    val preferences by model.preferences.collectAsStateWithLifecycle()
    FollowDevices(model::refresh)
    val presses = remember(model) { ModelOutputPresses(model) }
    OutputPage(
        OutputState(
            outputs = outputs,
            selected = selected,
            actual = actual,
            clamped = clamped,
            stream = stream,
            followsSongRate = followsSongRate,
            catalogShared = catalogShared,
            catalogName = catalogName,
            route = route,
            setups = setups,
            preferences = preferences,
        ),
        presses,
    )
}

@Composable
fun OutputPage(state: OutputState, presses: OutputPresses) {
    var forgetting by rememberSaveable { mutableStateOf<String?>(null) }
    val words = words()
    val outputs = state.outputs
    val selected = state.selected
    val actual = state.actual
    val catalogName = state.catalogName
    val choices = offeredOutputs(outputs)
    val playing = withSystemDefault(outputs).firstOrNull { it.id == actual }
    Page(
        stringResource(R.string.settings_output_title),
        actions = {
            IconButton(onClick = presses::refreshOutputs) {
                Icon(
                    Icons.Rounded.Refresh,
                    contentDescription = stringResource(R.string.output_refresh),
                )
            }
        },
    ) { padding ->
        SettingsList(padding, Modifier.testTag("output-list")) {
            item(key = "status") {
                RouteCard(
                    playing = playing,
                    playingName = outputNamed(words, outputs, actual),
                    pending =
                        pendingOutput(selected, actual)?.let { outputNamed(words, outputs, it) },
                )
            }
            state.stream?.let { open ->
                item(key = "stream") {
                    SettingRow(
                        title = stringResource(R.string.output_current_stream),
                        icon = Icons.Rounded.GraphicEq,
                        supporting = outputStreamWords(words, open) + "\n" + outputPathWords(words, open.path),
                        modifier = Modifier.testTag("output-stream"),
                    )
                }
            }
            playing?.let { outputTakes(words, it) }?.let { takes ->
                item(key = "takes") {
                    SettingRow(
                        title = stringResource(R.string.output_takes),
                        icon = Icons.Rounded.Tune,
                        supporting = takes,
                        modifier = Modifier.testTag("output-takes"),
                    )
                }
            }
            item(key = "follow") {
                SwitchRow(
                    title = stringResource(R.string.output_follow_song_rate),
                    icon = Icons.Rounded.Speed,
                    checked = state.followsSongRate,
                    onCheckedChange = presses::followSongRate,
                    supporting =
                        stringResource(
                            R.string.output_follow_song_rate_note,
                            kilohertz(MIXER_RATE_HERTZ),
                        ),
                    modifier = Modifier.testTag("follow-song-rate"),
                )
            }
            state.preferences?.let { current ->
                channels(current.channelFold, presses)
                balanceControls(current, presses)
            }
            clampedSamplesWords(state.clamped)?.let { count ->
                item(key = "clamped") {
                    SettingRow(
                        title = stringResource(R.string.output_clamped),
                        icon = Icons.Rounded.ContentCut,
                        supporting = stringResource(R.string.output_clamped_note),
                        trailing = { Text(count) },
                        modifier = Modifier.testTag("clamped-samples"),
                    )
                }
            }
            item(key = "choose") { SectionHeader(stringResource(R.string.output_play_through)) }
            item(key = "choices") {
                Column(Modifier.selectableGroup()) {
                    choices.forEach { output ->
                        RadioRow(
                            title = outputTitle(words, output),
                            supporting =
                                Bidi.joined(
                                    listOfNotNull(
                                        outputSubtitle(words, output),
                                        outputRates(words, output),
                                    )
                                ),
                            icon = iconFor(output),
                            selected = standsFor(output, selected, outputs),
                            onClick = { presses.selectOutput(output.id) },
                            modifier = Modifier.testTag("output-${output.id}"),
                        )
                    }
                }
            }
            item(key = "note") {
                Footnote(stringResource(R.string.output_note))
            }
            state.route?.let { shown ->
                outputSetups(shown, state.setups, presses, ask = { forgetting = it })
            }
            item(key = "catalog") {
                SectionHeader(stringResource(R.string.output_catalog_on_the_network))
            }
            item(key = "share-catalog") {
                SwitchRow(
                    title = stringResource(R.string.output_share_catalog),
                    icon = Icons.Rounded.Dns,
                    checked = state.catalogShared,
                    onCheckedChange = presses::shareCatalog,
                    supporting = stringResource(R.string.output_share_catalog_note),
                    modifier = Modifier.testTag("share-catalog"),
                )
            }
            item(key = "catalog-name") {
                var typed by rememberSaveable(catalogName) { mutableStateOf(catalogName) }
                Field(
                    value = typed,
                    onValueChange = { typed = it },
                    label = stringResource(R.string.output_catalog_name),
                    supporting = stringResource(R.string.output_catalog_name_note),
                    modifier = Modifier.testTag("catalog-name"),
                )
                ButtonRow {
                    FilledTonalButton(
                        onClick = { presses.nameCatalog(typed) },
                        enabled = typed.trim() != catalogName,
                        modifier = Modifier.testTag("rename-catalog"),
                    ) {
                        Text(stringResource(R.string.output_rename_catalog))
                    }
                }
            }
        }
    }
    forgetting?.let { asked ->
        ConfirmDialog(
            title = stringResource(R.string.output_setup_remove_title, asked),
            text = stringResource(R.string.output_setup_remove_text),
            confirm = stringResource(R.string.output_setup_remove),
            onConfirm = {
                presses.forgetOutputSetup(asked)
                forgetting = null
            },
            onDismiss = { forgetting = null },
            icon = Icons.Rounded.DeleteOutline,
            destructive = true,
        )
    }
}

private fun LazyListScope.channels(fold: ChannelFold, presses: OutputPresses) {
    item(key = "channels") {
        ChoiceRow(
            title = stringResource(R.string.output_channels),
            icon = Icons.Rounded.SurroundSound,
            choices = channelFoldChoices,
            selected = fold,
            onChoose = presses::chooseChannelFold,
            modifier = Modifier.testTag("channel-fold"),
        )
    }
    item(key = "channels-note") { Footnote(stringResource(R.string.output_channels_note)) }
}

private fun LazyListScope.balanceControls(
    preferences: PlaybackPreferences,
    presses: OutputPresses,
) {
    item(key = "balance") {
        val words = words()
        var draft by remember { mutableStateOf<Byte?>(null) }
        val shown = draft ?: preferences.balance
        Column(
            Modifier.fillMaxWidth()
                .padding(horizontal = Sizes.gutter, vertical = 8.dp)
                .testTag("balance-section")
        ) {
            Row(
                Modifier.fillMaxWidth(),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Column(Modifier.weight(1f)) {
                    Text(
                        stringResource(R.string.output_balance),
                        style = MaterialTheme.typography.bodyLarge,
                    )
                    Text(
                        balanceWords(words, shown),
                        style = MaterialTheme.typography.bodyMedium,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                        modifier = Modifier.testTag("balance-reading"),
                    )
                }
                TextButton(
                    onClick = {
                        draft = null
                        presses.commitBalance(0)
                    },
                    enabled = shown != 0.toByte(),
                    modifier = Modifier.testTag("balance-centre"),
                ) {
                    Text(stringResource(R.string.output_balance_centre))
                }
            }
            LeftToRight {
                Row(
                    Modifier.fillMaxWidth(),
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    Text(
                        stringResource(R.string.output_balance_left_mark),
                        style = MaterialTheme.typography.labelMedium,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                    )
                    CommitSlider(
                        value = shown.toFloat(),
                        onCommit = { moved ->
                            val settled = snappedBalance(moved)
                            draft = null
                            presses.commitBalance(settled)
                        },
                        onDraft = { moved ->
                            val snapped = moved?.let(::snappedBalance)
                            draft = snapped
                            if (snapped != null) presses.previewBalance(snapped)
                        },
                        range = BALANCE_LEAST.toFloat()..BALANCE_MOST.toFloat(),
                        centred = true,
                        trackHeight = 4.dp,
                        stateText = { balanceWords(words, snappedBalance(it)) },
                        modifier = Modifier.weight(1f).padding(horizontal = 8.dp).testTag("balance-slider"),
                    )
                    Text(
                        stringResource(R.string.output_balance_right_mark),
                        style = MaterialTheme.typography.labelMedium,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                    )
                }
            }
        }
    }
    item(key = "swap-channels") {
        SwitchRow(
            title = stringResource(R.string.output_swap_channels),
            icon = Icons.Rounded.SwapHoriz,
            checked = preferences.swapChannels,
            onCheckedChange = presses::swapChannels,
            supporting = stringResource(R.string.output_swap_channels_detail),
            modifier = Modifier.testTag("swap-channels"),
        )
    }
    item(key = "invert-polarity") {
        ChoiceRow(
            title = stringResource(R.string.output_polarity),
            icon = Icons.Rounded.Tune,
            choices = polarityChoices,
            selected = preferences.invertPolarity,
            onChoose = presses::choosePolarity,
            modifier = Modifier.testTag("invert-polarity"),
        )
    }
    item(key = "balance-note") { Footnote(stringResource(R.string.output_balance_note)) }
}

private fun LazyListScope.outputSetups(
    route: OutputRoute,
    setups: OutputSetupsHeld,
    presses: OutputPresses,
    ask: (String) -> Unit,
) {
    item(key = "setups") {
        SectionHeader(stringResource(R.string.output_setups, route.name))
    }
    item(key = "setup-choices") {
        Column(Modifier.selectableGroup()) {
            RadioRow(
                title = stringResource(R.string.output_setup_standard),
                supporting = stringResource(R.string.output_setup_standard_note),
                icon = Icons.Rounded.Tune,
                selected = setups.chosen == null,
                onClick = { presses.chooseOutputSetup(null) },
                modifier = Modifier.testTag("setup-standard"),
            )
            setups.names.forEach { name ->
                RadioRow(
                    title = name,
                    icon = Icons.Rounded.Tune,
                    selected = setups.chosen == name,
                    onClick = { presses.chooseOutputSetup(name) },
                    modifier = Modifier.testTag("setup-$name"),
                    titleSupplied = true,
                )
            }
        }
    }
    item(key = "setup-name") {
        var typed by rememberSaveable(route.id) { mutableStateOf("") }
        val chosen = setups.chosen
        Field(
            value = typed,
            onValueChange = { typed = it },
            label = stringResource(R.string.output_setup_name),
            modifier = Modifier.testTag("setup-name"),
        )
        ButtonRow {
            if (chosen != null) {
                TextButton(
                    onClick = { ask(chosen) },
                    modifier = Modifier.testTag("remove-setup"),
                ) {
                    Text(stringResource(R.string.output_setup_remove))
                }
                TextButton(
                    onClick = {
                        presses.renameOutputSetup(chosen, typed)
                        typed = ""
                    },
                    enabled = typed.isNotBlank(),
                    modifier = Modifier.testTag("rename-setup"),
                ) {
                    Text(stringResource(R.string.output_setup_rename))
                }
            }
            FilledTonalButton(
                onClick = {
                    presses.saveOutputSetup(typed)
                    typed = ""
                },
                enabled = typed.isNotBlank(),
                modifier = Modifier.testTag("save-setup"),
            ) {
                Text(stringResource(R.string.output_setup_save))
            }
        }
    }
    item(key = "setups-note") { Footnote(stringResource(R.string.output_setups_note)) }
}

@Composable
private fun RouteCard(playing: AudioOutput?, playingName: String, pending: String?) {
    val scheme = MaterialTheme.colorScheme
    val words = words()
    Column(
        Modifier.fillMaxWidth()
            .padding(horizontal = Sizes.gutter, vertical = 8.dp)
            .semantics { liveRegion = LiveRegionMode.Polite }
            .testTag("route")
    ) {
        Text(
            stringResource(R.string.output_playing_through),
            style = MaterialTheme.typography.labelLarge,
            color = scheme.onSurfaceVariant,
        )
        SuppliedText(playingName, style = SleeveType.headline(playingName))
        playing?.let { outputSubtitle(words, it) }?.takeIf { it != playingName }?.let {
            Text(it, style = MaterialTheme.typography.bodyMedium, color = scheme.onSurfaceVariant)
        }
        if (pending != null) {
            Row(
                Modifier.padding(top = 8.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Icon(
                    Icons.Rounded.SwapHoriz,
                    contentDescription = null,
                    modifier = Modifier.size(20.dp),
                )
                Spacer(Modifier.width(8.dp))
                Text(
                    stringResource(R.string.output_pending, pending),
                    style = MaterialTheme.typography.bodyMedium,
                )
            }
        }
    }
}
