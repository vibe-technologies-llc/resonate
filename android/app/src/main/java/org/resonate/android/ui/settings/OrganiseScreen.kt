package org.resonate.android.ui.settings

import android.net.Uri
import android.provider.DocumentsContract
import androidx.compose.foundation.lazy.items
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.DriveFileRenameOutline
import androidx.compose.material3.LocalTextStyle
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.runtime.snapshotFlow
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.res.pluralStringResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.input.KeyboardType
import androidx.lifecycle.ViewModel
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import androidx.lifecycle.viewModelScope
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.collectLatest
import kotlinx.coroutines.launch
import org.resonate.android.Bidi
import org.resonate.android.OrganiseSentences
import org.resonate.android.R
import org.resonate.android.Words
import org.resonate.android.nativecore.FiledSong
import org.resonate.android.nativecore.OrganisePlan
import org.resonate.android.nativecore.defaultOrganiseLayout
import org.resonate.android.nativecore.organiseLayoutProblem
import org.resonate.android.ui.Resonate
import org.resonate.android.ui.components.Page
import org.resonate.android.ui.components.SectionHeader
import org.resonate.android.ui.components.leftToRight
import org.resonate.android.ui.navigation.LocalNavigator
import org.resonate.android.ui.navigation.Navigator
import org.resonate.android.words
import org.resonate.android.ui.resonateViewModel

data class Planned(val layout: String, val plan: OrganisePlan)

object OrganiseWords {
    fun explained(words: Words, folder: String): String =
        words.string(R.string.organise_explained, folder)

    fun current(planned: Planned?, layout: String): OrganisePlan? =
        planned?.takeIf { it.layout == layout }?.plan

    fun waiting(problem: String?, current: OrganisePlan?, failedFor: String?, layout: String) =
        problem == null && current == null && failedFor != layout
}

class OrganiseViewModel(private val resonate: Resonate, private val folder: Uri) : ViewModel() {
    private val organising = resonate.features.organising
    private val mutablePlanned = MutableStateFlow<Planned?>(null)
    private val mutableFailedFor = MutableStateFlow<String?>(null)
    private val mutablePlanning = MutableStateFlow(false)

    val name: String =
        resonate.features.folders.value.firstOrNull { it.uri == folder }?.name
            ?: resonate.library.words.string(R.string.organise_this_folder)
    val rootId: String = DocumentsContract.getTreeDocumentId(folder)
    var layout by mutableStateOf(organising.layout())
        private set
    val planned: StateFlow<Planned?> = mutablePlanned.asStateFlow()
    val failedFor: StateFlow<String?> = mutableFailedFor.asStateFlow()
    val planning: StateFlow<Boolean> = mutablePlanning.asStateFlow()
    val busy = organising.busy
    val newSongs = organising.newSongs

    init {
        viewModelScope.launch { snapshotFlow { layout }.collectLatest { preview(it) } }
    }

    fun type(text: String) {
        layout = text
    }

    fun organiseNewSongs(on: Boolean) {
        val kept = layout.takeIf { organiseLayoutProblem(it) == null } ?: organising.layout()
        organising.organiseNewSongs(on, kept)
    }

    fun organise(moves: List<FiledSong>) {
        organising.keepLayout(layout)
        organising.organise(folder, moves)
    }

    private suspend fun preview(asked: String) {
        if (organiseLayoutProblem(asked) != null) {
            mutablePlanned.value = null
            return
        }
        delay(PREVIEW_AFTER_MS)
        mutablePlanning.value = true
        try {
            mutablePlanned.value = Planned(asked, organising.plan(folder, asked))
            mutableFailedFor.value = null
        } catch (cancelled: CancellationException) {
            throw cancelled
        } catch (failure: Exception) {
            mutableFailedFor.value = asked
            resonate.library.report(failure)
        } finally {
            mutablePlanning.value = false
        }
    }

    companion object {
        const val PREVIEW_AFTER_MS = 300L
    }
}

data class OrganisePageState(
    val folder: String,
    val rootId: String,
    val layout: String,
    val usual: String,
    val problem: String?,
    val planned: Planned?,
    val failedFor: String?,
    val planning: Boolean,
    val busy: Boolean,
    val newSongs: Boolean,
)

interface OrganisePresses {
    fun typeOrganiseLayout(layout: String)
    fun organiseNewSongs(enabled: Boolean)
    fun organiseSongs(moves: List<FiledSong>)
}

private class ModelOrganisePresses(
    private val model: OrganiseViewModel,
    private val navigator: Navigator,
) : OrganisePresses {
    override fun typeOrganiseLayout(layout: String) = model.type(layout)

    override fun organiseNewSongs(enabled: Boolean) = model.organiseNewSongs(enabled)

    override fun organiseSongs(moves: List<FiledSong>) {
        model.organise(moves)
        navigator.back()
    }
}

@Composable
fun OrganiseScreen(folder: String) {
    val uri = remember(folder) { Uri.parse(folder) }
    val model = resonateViewModel(key = "organise:$folder") { OrganiseViewModel(it, uri) }
    val navigator = LocalNavigator.current
    val layout = model.layout
    val planned by model.planned.collectAsStateWithLifecycle()
    val failedFor by model.failedFor.collectAsStateWithLifecycle()
    val planning by model.planning.collectAsStateWithLifecycle()
    val busy by model.busy.collectAsStateWithLifecycle()
    val newSongs by model.newSongs.collectAsStateWithLifecycle()
    val problem = remember(layout) { organiseLayoutProblem(layout) }
    val usual = remember { defaultOrganiseLayout() }
    OrganisePage(
        OrganisePageState(model.name, model.rootId, layout, usual, problem, planned, failedFor, planning, busy, newSongs),
        ModelOrganisePresses(model, navigator),
    )
}

@Composable
fun OrganisePage(state: OrganisePageState, presses: OrganisePresses) {
    var confirming by rememberSaveable { mutableStateOf(false) }
    val layout = state.layout
    val usual = state.usual
    val problem = state.problem
    val current = OrganiseWords.current(state.planned, layout)
    val waiting = OrganiseWords.waiting(problem, current, state.failedFor, layout)
    val moves = current?.moves.orEmpty()
    val words = words()
    Page(
        stringResource(R.string.organise_title, state.folder),
        actions = {
            TextButton(
                onClick = { confirming = true },
                enabled = problem == null && !state.planning && moves.isNotEmpty() && !state.busy,
                modifier = Modifier.testTag("organise"),
            ) {
                Text(stringResource(R.string.organise_action))
            }
        },
    ) { padding ->
        SettingsList(padding, Modifier.testTag("organise-list")) {
            item(key = "layout") {
                Field(
                    value = layout,
                    onValueChange = presses::typeOrganiseLayout,
                    label = stringResource(R.string.organise_layout),
                    supporting = problem ?: stringResource(R.string.organise_fields),
                    error = problem != null,
                    keyboardType = KeyboardType.Uri,
                    textStyle = LocalTextStyle.current.leftToRight(),
                    modifier = Modifier.testTag("organise-layout"),
                )
            }
            if (layout != usual) {
                item(key = "usual") {
                    ButtonRow {
                        OutlinedButton(onClick = { presses.typeOrganiseLayout(usual) }) {
                            Text(stringResource(R.string.organise_usual_layout))
                        }
                    }
                }
            }
            item(key = "new-songs") {
                SwitchRow(
                    stringResource(R.string.organise_new_songs),
                    checked = state.newSongs,
                    onCheckedChange = presses::organiseNewSongs,
                    supporting = stringResource(R.string.organise_new_songs_explained),
                    modifier = Modifier.testTag("organise-new-songs"),
                )
            }
            if (state.planning || waiting) {
                item(key = "planning") { ListLoading() }
            } else if (current != null) {
                item(key = "preview") { SectionHeader(stringResource(R.string.organise_preview)) }
                item(key = "to-move") {
                    SettingRow(
                        stringResource(R.string.organise_to_move),
                        supporting =
                            pluralStringResource(R.plurals.count_songs, moves.size, moves.size),
                        modifier = Modifier.testTag("organise-to-move"),
                    )
                }
                item(key = "in-place") {
                    val unchanged = current.unchanged.toInt()
                    SettingRow(
                        stringResource(R.string.organise_in_place),
                        supporting =
                            pluralStringResource(R.plurals.count_songs, unchanged, unchanged),
                    )
                }
                if (current.taken > 0u) {
                    item(key = "taken") {
                        val taken = current.taken.toInt()
                        SettingRow(
                            stringResource(R.string.organise_taken),
                            supporting = pluralStringResource(R.plurals.count_songs, taken, taken),
                        )
                    }
                }
                if (current.unplaced > 0u) {
                    item(key = "unplaced") {
                        val unplaced = current.unplaced.toInt()
                        SettingRow(
                            stringResource(R.string.organise_unplaced),
                            supporting =
                                pluralStringResource(R.plurals.count_songs, unplaced, unplaced),
                        )
                    }
                }
                item(key = "kept") { Footnote(stringResource(R.string.organise_kept_in_place)) }
                if (moves.isNotEmpty()) {
                    item(key = "moves") { SectionHeader(stringResource(R.string.organise_moves)) }
                    items(moves.take(OrganiseSentences.LISTED_AT_MOST), key = { "move-${it.id}" }) {
                        move ->
                        SettingRow(
                            Bidi.path(move.to),
                            supporting = OrganiseSentences.shown(words, move.from, state.rootId),
                        )
                    }
                    if (moves.size > OrganiseSentences.LISTED_AT_MOST) {
                        item(key = "more") {
                            val more = moves.size - OrganiseSentences.LISTED_AT_MOST
                            Note(pluralStringResource(R.plurals.organise_more, more, more))
                        }
                    }
                }
            }
        }
    }
    if (confirming) {
        ConfirmDialog(
            title = OrganiseSentences.confirmTitle(words, moves.size),
            text = OrganiseWords.explained(words, state.folder),
            confirm = stringResource(R.string.organise_action),
            icon = Icons.Rounded.DriveFileRenameOutline,
            onConfirm = {
                presses.organiseSongs(moves)
            },
            onDismiss = { confirming = false },
        )
    }
}
