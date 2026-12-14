package org.resonate.android.ui.settings

import org.resonate.android.nativecore.MusicbrainzCopy
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.CalendarMonth
import androidx.compose.material.icons.rounded.DeleteOutline
import androidx.compose.material.icons.rounded.Download
import androidx.compose.material.icons.rounded.Storage
import androidx.compose.material.icons.rounded.Update
import androidx.compose.material3.LinearProgressIndicator
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalConfiguration
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.unit.dp
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.ViewModel
import androidx.lifecycle.compose.LocalLifecycleOwner
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import androidx.lifecycle.repeatOnLifecycle
import java.time.ZoneId
import kotlinx.coroutines.delay
import org.resonate.android.R
import org.resonate.android.nativecore.SyncConfig
import org.resonate.android.ui.Resonate
import org.resonate.android.ui.components.Page
import org.resonate.android.ui.components.SectionHeader
import org.resonate.android.ui.components.Sizes
import org.resonate.android.ui.resonateViewModel
import org.resonate.android.words

class MusicbrainzCopyViewModel(resonate: Resonate) : ViewModel() {
    private val features = resonate.features

    val config = features.syncConfig
    val copy = features.musicbrainzCopy

    suspend fun refresh() = features.refreshMusicbrainzCopy()

    fun change(edit: (SyncConfig) -> SyncConfig) = features.changeSync(edit)

    fun remove() = features.removeMusicbrainzCopy()
}

data class MusicbrainzCopyPageState(
    val config: SyncConfig?,
    val copy: MusicbrainzCopy?,
    val zone: ZoneId,
)

interface MusicbrainzCopyPresses {
    fun keepMusicbrainzCopy(keep: Boolean)

    fun removeMusicbrainzCopy()
}

private class ModelMusicbrainzCopyPresses(private val model: MusicbrainzCopyViewModel) :
    MusicbrainzCopyPresses {
    override fun keepMusicbrainzCopy(keep: Boolean) {
        model.change { it.copy(musicbrainzCopy = keep) }
    }

    override fun removeMusicbrainzCopy() {
        model.remove()
    }
}

@Composable
fun MusicbrainzCopyScreen() {
    val model = resonateViewModel { MusicbrainzCopyViewModel(it) }
    val config by model.config.collectAsStateWithLifecycle()
    val copy by model.copy.collectAsStateWithLifecycle()
    val lifecycle = LocalLifecycleOwner.current.lifecycle
    val receiving = musicbrainzCopyReceiving(copy)
    LaunchedEffect(lifecycle, receiving) {
        lifecycle.repeatOnLifecycle(Lifecycle.State.STARTED) {
            model.refresh()
            while (receiving) {
                delay(MUSICBRAINZ_COPY_READ_EVERY_MS)
                model.refresh()
            }
        }
    }
    val presses = remember(model) { ModelMusicbrainzCopyPresses(model) }
    MusicbrainzCopyPage(MusicbrainzCopyPageState(config, copy, ZoneId.systemDefault()), presses)
}

@Composable
fun MusicbrainzCopyPage(state: MusicbrainzCopyPageState, presses: MusicbrainzCopyPresses) {
    val config = state.config
    val copy = state.copy
    var removing by rememberSaveable { mutableStateOf(false) }
    val words = words()
    val receiving = musicbrainzCopyReceiving(copy)
    Page(stringResource(R.string.musicbrainz_copy_title)) { padding ->
        val keeping = config?.musicbrainzCopy ?: true
        val standing = musicbrainzCopyState(copy, keeping)
        val locale = LocalConfiguration.current.locales[0]
        val progress = if (receiving) musicbrainzCopyProgress(words, copy) else null
        val facts = remember(copy, locale) { musicbrainzCopyFacts(words, copy, locale, state.zone) }
        SettingsList(padding, Modifier.testTag("musicbrainz-copy-list")) {
            item(key = "state-header") { SectionHeader(stringResource(R.string.musicbrainz_copy_state_header)) }
            item(key = "state") {
                SettingRow(
                    title = musicbrainzCopyHeadline(words, standing),
                    icon = if (receiving) Icons.Rounded.Download else Icons.Rounded.Storage,
                    modifier = Modifier.testTag("musicbrainz-copy-state"),
                )
            }
            if (progress != null) {
                item(key = "progress") {
                    val description = stringResource(R.string.musicbrainz_copy_progress_description)
                    SettingRow(title = progress.line, modifier = Modifier.testTag("musicbrainz-copy-received"))
                    Box(Modifier.fillMaxWidth().padding(horizontal = Sizes.gutter, vertical = 8.dp)) {
                        LinearProgressIndicator(
                            progress = { progress.fraction },
                            modifier =
                                Modifier.fillMaxWidth().testTag("musicbrainz-copy-progress").semantics {
                                    contentDescription = description
                                    stateDescription = progress.line
                                },
                        )
                    }
                }
            }
            facts.forEachIndexed { index, fact ->
                item(key = "fact-$index") {
                    SettingRow(
                        title = fact.label,
                        supporting = fact.value,
                        icon = if (index == 0) Icons.Rounded.CalendarMonth else null,
                    )
                }
            }
            item(key = "fetch-header") { SectionHeader(stringResource(R.string.musicbrainz_copy_fetch_header)) }
            item(key = "fetch") {
                val stored = config
                SwitchRow(
                    title = stringResource(R.string.musicbrainz_copy_fetch),
                    icon = Icons.Rounded.Update,
                    supporting = musicbrainzCopyEffect(words, stored?.meteredAllowed ?: false),
                    checked = keeping,
                    enabled = stored != null,
                    onCheckedChange = presses::keepMusicbrainzCopy,
                    modifier = Modifier.testTag("musicbrainz-copy-switch"),
                )
            }
            if (musicbrainzCopyRemovable(copy)) {
                item(key = "remove") {
                    ButtonRow {
                        TextButton(
                            onClick = { removing = true },
                            modifier = Modifier.testTag("remove-musicbrainz-copy"),
                        ) {
                            Text(stringResource(R.string.sync_musicbrainz_copy_remove))
                        }
                    }
                }
            }
        }
    }
    if (removing) {
        ConfirmDialog(
            title = stringResource(R.string.sync_musicbrainz_copy_remove_asked),
            text = stringResource(R.string.sync_musicbrainz_copy_remove_told),
            confirm = stringResource(R.string.sync_musicbrainz_copy_remove),
            icon = Icons.Rounded.DeleteOutline,
            destructive = true,
            onConfirm = presses::removeMusicbrainzCopy,
            onDismiss = { removing = false },
        )
    }
}
