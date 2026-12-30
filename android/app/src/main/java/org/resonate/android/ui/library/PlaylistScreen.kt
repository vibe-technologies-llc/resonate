package org.resonate.android.ui.library

import android.content.ActivityNotFoundException
import android.util.Log
import androidx.activity.compose.LocalActivity
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.rounded.PlaylistAdd
import androidx.compose.material.icons.automirrored.rounded.PlaylistPlay
import androidx.compose.material.icons.automirrored.rounded.QueueMusic
import androidx.compose.material.icons.automirrored.rounded.Undo
import androidx.compose.material.icons.rounded.CloudDownload
import androidx.compose.material.icons.rounded.Delete
import androidx.compose.material.icons.rounded.DeleteOutline
import androidx.compose.material.icons.rounded.DownloadForOffline
import androidx.compose.material.icons.rounded.Edit
import androidx.compose.material.icons.rounded.HighQuality
import androidx.compose.material.icons.rounded.LinkOff
import androidx.compose.material.icons.rounded.MoreVert
import androidx.compose.material.icons.rounded.Refresh
import androidx.compose.material.icons.rounded.SaveAlt
import androidx.compose.material.icons.rounded.Share
import androidx.compose.material.icons.rounded.Sync
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Button
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.ModalBottomSheet
import androidx.compose.material3.SnackbarDuration
import androidx.compose.material3.SnackbarResult
import androidx.compose.material3.SwipeToDismissBox
import androidx.compose.material3.SwipeToDismissBoxValue
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.rememberSwipeToDismissBoxState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.RectangleShape
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import androidx.lifecycle.LifecycleOwner
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import androidx.lifecycle.lifecycleScope
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import org.resonate.android.LinkedPlaylistWords
import org.resonate.android.PlaylistFileKind
import org.resonate.android.PlaylistFiles
import org.resonate.android.R
import org.resonate.android.TogetherWords
import org.resonate.android.Words
import org.resonate.android.nativecore.MusicPlaylist
import org.resonate.android.nativecore.PlaylistLinkInfo
import org.resonate.android.nativecore.SavedSearch
import org.resonate.android.nativecore.SharedPlaylist
import org.resonate.android.nativecore.SyncedDevice
import org.resonate.android.ui.LocalResonate
import org.resonate.android.ui.Resonate
import org.resonate.android.ui.components.CollectionRow
import org.resonate.android.ui.components.Credit
import org.resonate.android.ui.components.DragHandle
import org.resonate.android.ui.components.IconTile
import org.resonate.android.ui.components.LocalSheets
import org.resonate.android.ui.components.PlaylistCover
import org.resonate.android.ui.components.RowSelection
import org.resonate.android.ui.components.SelectionRemoval
import org.resonate.android.ui.components.SheetRow
import org.resonate.android.ui.components.SheetTitle
import org.resonate.android.ui.components.Sheets
import org.resonate.android.ui.components.TrackRow
import org.resonate.android.ui.components.rememberArtwork
import org.resonate.android.ui.components.rememberReorder
import org.resonate.android.ui.components.rememberSelection
import org.resonate.android.ui.components.reorderActions
import org.resonate.android.ui.components.reorderable
import org.resonate.android.ui.navigation.LocalNavigator
import org.resonate.android.ui.navigation.Screen
import org.resonate.android.ui.resonateViewModel
import org.resonate.android.ui.shownTitle
import org.resonate.android.ui.theme.SleeveTheme
import org.resonate.android.ui.theme.rememberSeedOf
import org.resonate.android.ui.together.SharingSheet
import org.resonate.android.words

data class PlaylistScreenState(
    val name: String,
    val playlist: MusicPlaylist?,
    val rows: Loaded<List<PlaylistEntry>>,
    val sync: PlaylistSyncView?,
    val shared: SharedPlaylist?,
    val playing: ULong?,
    val refreshing: Boolean,
    val online: Boolean,
)

interface PlaylistPresses : CollectionPresses {
    fun retryPlaylist()
    fun movePlaylistSong(from: Int, to: Int, revision: ULong?)
    fun removePlaylistSongs(positions: List<Int>, revision: ULong?)
    fun removePlaylistSong(position: Int, revision: ULong?)
    fun sharePlaylist()
    fun addPlaylistSongs()
    fun renamePlaylist(name: String)
    fun editPlaylistSearch(name: String, search: SavedSearch)
    fun undoPlaylistEdit()
    fun findHigherPlaylistSongs()
    fun keepPlaylist(kept: Boolean)
    fun fetchPlaylist(device: SyncedDevice)
    fun keepPlaylistInStep(kept: Boolean)
    fun forgetPlaylistLink()
    fun deletePlaylist()
    fun refreshPlaylistLink()
    fun exportPlaylist()
}

private class ModelPlaylistPresses(
    resonate: Resonate,
    private val model: PlaylistViewModel,
    private val sheets: Sheets,
    private val renameTitle: String,
    private val editSearchTitle: String,
    private val share: () -> Unit,
    private val add: () -> Unit,
    private val findHigher: () -> Unit,
    private val delete: () -> Unit,
    private val export: () -> Unit,
) : PlaylistPresses, CollectionPresses by ModelCollectionPresses(resonate, sheets) {
    override fun retryPlaylist() = model.open()

    override fun movePlaylistSong(from: Int, to: Int, revision: ULong?) = model.move(from, to, revision)

    override fun removePlaylistSongs(positions: List<Int>, revision: ULong?) = model.removeAll(positions, revision)

    override fun removePlaylistSong(position: Int, revision: ULong?) = model.remove(position, revision)

    override fun sharePlaylist() = share()

    override fun addPlaylistSongs() = add()

    override fun renamePlaylist(name: String) {
        sheets.name(renameTitle, name) { model.rename(it) }
    }

    override fun editPlaylistSearch(name: String, search: SavedSearch) {
        sheets.editSearch(editSearchTitle, SavedSearchDraft.of(name, search)) { renamed, revised ->
            model.revise(renamed, revised)
        }
    }

    override fun undoPlaylistEdit() {
        model.undo()
    }

    override fun findHigherPlaylistSongs() = findHigher()

    override fun keepPlaylist(kept: Boolean) {
        model.keep(kept)
    }

    override fun fetchPlaylist(device: SyncedDevice) {
        model.fetch(device)
    }

    override fun keepPlaylistInStep(kept: Boolean) {
        model.keepInStep(kept)
    }

    override fun forgetPlaylistLink() {
        model.forgetLink()
    }

    override fun deletePlaylist() = delete()

    override fun exportPlaylist() = export()

    override fun refreshPlaylistLink() {
        model.refreshLink()
    }
}

@Composable
fun PlaylistScreen(screen: Screen.Playlist) {
    val model = resonateViewModel(key = "playlist:${screen.id}") { PlaylistViewModel(it, screen.id) }
    val resonate = LocalResonate.current
    val navigator = LocalNavigator.current
    val sheets = LocalSheets.current
    val scope = rememberCoroutineScope()
    val lasting = (LocalActivity.current as? LifecycleOwner)?.lifecycleScope ?: scope
    val playlist by model.playlist.collectAsStateWithLifecycle()
    val loaded by model.rows.collectAsStateWithLifecycle()
    val sync by model.sync.collectAsStateWithLifecycle()
    val playing by model.playing.collectAsStateWithLifecycle()
    val refreshing by model.refreshing.collectAsStateWithLifecycle()
    val online by model.online.collectAsStateWithLifecycle()
    var adding by rememberSaveable { mutableStateOf(false) }
    var deleting by rememberSaveable { mutableStateOf(false) }
    var sharing by rememberSaveable { mutableStateOf(false) }
    var findingHigher by rememberSaveable { mutableStateOf(false) }
    var exporting by rememberSaveable { mutableStateOf(false) }
    val export by model.export.collectAsStateWithLifecycle()
    val saving =
        rememberLauncherForActivityResult(ActivityResultContracts.CreateDocument(PlaylistFiles.EXPORTED_TYPE)) {
            model.exportTo(it)
        }
    LaunchedEffect(export) {
        val ready = export?.takeUnless { it.asked } ?: return@LaunchedEffect
        ready.asked = true
        try {
            saving.launch(ready.suggestedName)
        } catch (refused: ActivityNotFoundException) {
            Log.w("Resonate", "No document picker answered", refused)
            model.exportTo(null)
        }
    }
    val shared by model.shared.collectAsStateWithLifecycle()
    LaunchedEffect(screen.id) { model.open() }
    val name = playlist?.name ?: screen.name
    PlaylistScreen(
        PlaylistScreenState(name, playlist, loaded, sync, shared, playing, refreshing, online),
        ModelPlaylistPresses(
            resonate,
            model,
            sheets,
            renameTitle = stringResource(R.string.library_playlist_rename),
            editSearchTitle = stringResource(R.string.library_playlist_edit_search_title),
            share = { sharing = true },
            add = { adding = true },
            findHigher = { findingHigher = true },
            delete = { deleting = true },
            export = { exporting = true },
        ),
    )
    val deleted = stringResource(R.string.library_playlist_deleted, name)
    val undo = stringResource(R.string.library_undo)
    if (exporting) {
        ModalBottomSheet(onDismissRequest = { exporting = false }) {
            SheetTitle(stringResource(R.string.playlist_file_export))
            Column(Modifier.navigationBarsPadding().padding(bottom = 16.dp)) {
                PlaylistFileKind.entries.forEach { kind ->
                    SheetRow(Icons.Rounded.SaveAlt, kind.title) {
                        exporting = false
                        model.export(kind, name)
                    }
                }
            }
        }
    }
    if (findingHigher) HigherVersionsSheet(screen.id, name) { findingHigher = false }
    if (sharing) SharingSheet(screen.id, name, sharedHere = playlist?.shared == true) { sharing = false }
    if (adding) {
        AddSongsSheet(
            catalog = model.catalog,
            already = loaded.valueOrNull().orEmpty().map { it.track.id }.toSet(),
            onAdd = model::add,
            onDismiss = { adding = false },
        )
    }
    if (deleting) {
        AlertDialog(
            onDismissRequest = { deleting = false },
            icon = { Icon(Icons.Rounded.DeleteOutline, contentDescription = null) },
            title = { Text(stringResource(R.string.library_playlist_delete_title, name)) },
            text = { Text(stringResource(R.string.library_playlist_delete_detail)) },
            confirmButton = {
                TextButton(
                    onClick = {
                        deleting = false
                        model.delete()
                        navigator.back()
                        lasting.launch {
                            val answer =
                                sheets.snackbar.showSnackbar(
                                    deleted,
                                    actionLabel = undo,
                                    duration = SnackbarDuration.Long,
                                )
                            if (answer == SnackbarResult.ActionPerformed) model.undoDeletion()
                        }
                    }
                ) {
                    Text(stringResource(R.string.library_delete), color = MaterialTheme.colorScheme.error)
                }
            },
            dismissButton = {
                TextButton(onClick = { deleting = false }) { Text(stringResource(R.string.library_cancel)) }
            },
        )
    }
}

@Composable
fun PlaylistScreen(state: PlaylistScreenState, presses: PlaylistPresses) {
    val playlist = state.playlist
    val followed = playlist?.followed == true
    val mayEdit = TogetherWords.mayEdit(state.shared, followed)
    val name = state.name
    val search = playlist?.search
    val link = playlist?.link
    val entries = state.rows.valueOrNull().orEmpty()
    val tracks = entries.map { it.track }
    val list = rememberLazyListState()
    val selection = rememberSelection<String>()
    LaunchedEffect(entries) { selection.retain(entries) { it.key } }
    val reorder =
        rememberReorder(
            items = entries,
            list = list,
            keyOf = { it.key },
            firstIndex = { 1 },
            onMove = { from, to -> presses.movePlaylistSong(from, to, playlist?.revision) },
        )
    val words = words()
    val seed = rememberSeedOf(rememberArtwork(playlist?.covers?.firstOrNull(), 0u, 96))
    SleeveTheme(seed) {
        CollectionPage(
            name,
            state.rows,
            presses::retryPlaylist,
            tag = "playlist",
            list = list,
            selectionBar =
                if (!selection.active) null
                else {
                    {
                        presses.SelectionBar(
                            tracks = selection.picked(entries) { it.key }.map { it.track },
                            onSelectAll = { selection.selectAll(entries.map { it.key }) },
                            onClose = selection::clear,
                            removal =
                                if (search != null || !mayEdit) null
                                else
                                    SelectionRemoval(stringResource(R.string.library_playlist_remove)) {
                                        presses.removePlaylistSongs(
                                            selection.picked(entries) { it.key }.map { it.position },
                                            playlist?.revision,
                                        )
                                    },
                        )
                    }
                },
            actions = {
                OverflowMenu(
                    playlistMenu(
                        words,
                        state.sync.takeIf { search == null },
                        fills = search != null,
                        mayEdit = mayEdit,
                        onShare = if (search == null) presses::sharePlaylist else null,
                        onExport = presses::exportPlaylist,
                        inShare = TogetherWords.inShare(state.shared, playlist?.shared == true),
                        onPlayNext = { presses.playNext(tracks) },
                        onQueue = { presses.addToQueue(tracks) },
                        onAdd = presses::addPlaylistSongs,
                        onRename = { presses.renamePlaylist(name) },
                        onEditSearch = search?.let { held -> { presses.editPlaylistSearch(name, held) } },
                        onUndo = presses::undoPlaylistEdit,
                        onFindHigher = presses::findHigherPlaylistSongs,
                        onKeep = presses::keepPlaylist,
                        onFetch = presses::fetchPlaylist,
                        link = link,
                        onKeepInStep = presses::keepPlaylistInStep,
                        onForgetLink = presses::forgetPlaylistLink,
                        onDelete = presses::deletePlaylist,
                    ),
                    description = stringResource(R.string.library_playlist_options),
                )
            },
        ) { rows ->
            item("header") {
                Column {
                    CollectionHeader(
                        title = name,
                        credit =
                            when {
                                search != null -> R.string.library_saved_search
                                state.shared == null && followed -> R.string.library_overline_followed
                                state.shared == null && playlist?.shared == true -> R.string.library_overline_shared
                                state.shared == null -> null
                                mayEdit -> R.string.library_overline_shared
                                else -> R.string.library_overline_followed
                            }?.let { Credit(stringResource(it), supplied = false) },
                        spec = sharedSpec(words, rows.map { it.track }),
                        summary = collectionSummary(words, tracks = rows.map { it.track }),
                        onPlay = { presses.playInOrder(rows.map { it.track }) },
                        onShuffle = { presses.playShuffled(rows.map { it.track }) },
                        playable = rows.isNotEmpty(),
                        extra =
                            when {
                                search != null -> ({ SavedSearchLines(search.text, search.reading(words)) })
                                link != null -> ({
                                    LinkedPlaylistLine(
                                        link = link,
                                        refreshing = state.refreshing,
                                        online = state.online,
                                        onRefresh = presses::refreshPlaylistLink,
                                    )
                                })
                                else -> null
                            },
                    ) { side ->
                        PlaylistCover(playlist?.covers.orEmpty(), side, shape = RectangleShape)
                    }
                    if (search == null && mayEdit && rows.isNotEmpty()) {
                        CollectionRow(
                            title = stringResource(R.string.library_add_songs),
                            supporting = null,
                            onClick = presses::addPlaylistSongs,
                            leading = { IconTile(Icons.AutoMirrored.Rounded.PlaylistAdd) },
                            modifier = Modifier.testTag("add-songs-button"),
                        )
                    }
                }
            }
            if (search != null || !mayEdit) {
                if (rows.isEmpty()) {
                    item("empty") {
                        EmptyCollection(
                            detail =
                                if (search != null) stringResource(R.string.library_playlist_search_matches_nothing)
                                else stringResource(R.string.library_playlist_nothing_held),
                        )
                    }
                }
                items(rows.size, key = { rows[it].key }) { at ->
                    val entry = rows[at]
                    TrackRow(
                        entry.track,
                        onClick = { presses.play(tracks, entry.position) },
                        playing = entry.track.id == state.playing,
                        trailing = {
                            IconButton(onClick = { presses.songOptions(entry.track) }) {
                                Icon(Icons.Rounded.MoreVert, stringResource(R.string.library_more_options))
                            }
                        },
                        selection = selection.row(entry.key),
                    )
                }
                return@CollectionPage
            }
            if (rows.isEmpty()) {
                item("empty") {
                    EmptyCollection(
                        detail = stringResource(R.string.library_playlist_shape),
                        action = {
                            Button(onClick = presses::addPlaylistSongs, modifier = Modifier.testTag("add-songs-button")) {
                                AddSongsLabel()
                            }
                        },
                    )
                }
            }
            items(reorder.shown.size, key = { reorder.shown[it].key }) { at ->
                val entry = reorder.shown[at]
                Box(reorderable(reorder, entry.key)) {
                    PlaylistRow(
                        entry = entry,
                        last = rows.size - 1,
                        playing = entry.track.id == state.playing,
                        onPlay = { presses.play(tracks, entry.position) },
                        onMore = { presses.songOptions(entry.track) },
                        onRemove = { presses.removePlaylistSong(entry.position, playlist?.revision) },
                        onMove = { to -> presses.movePlaylistSong(entry.position, to, playlist?.revision) },
                        selection = selection.row(entry.key),
                        handle = { DragHandle(reorder, entry.key, entry.track.shownTitle) },
                    )
                }
            }
        }
    }
}

@Composable
private fun SavedSearchLines(text: String, reading: String) {
    Column(Modifier.fillMaxWidth()) {
        Text(
            text.ifBlank { stringResource(R.string.library_playlist_every_song) },
            style = MaterialTheme.typography.bodyMedium,
            color = MaterialTheme.colorScheme.onSurfaceVariant,
            modifier = Modifier.fillMaxWidth().testTag("saved-search-text"),
        )
        Text(
            reading,
            style = MaterialTheme.typography.bodySmall,
            color = MaterialTheme.colorScheme.onSurfaceVariant,
            modifier = Modifier.fillMaxWidth().testTag("saved-search-reading"),
        )
    }
}

@Composable
private fun LinkedPlaylistLine(
    link: PlaylistLinkInfo,
    refreshing: Boolean,
    online: Boolean,
    onRefresh: () -> Unit,
) {
    val refreshingFrom = stringResource(R.string.library_playlist_refreshing_from, link.service)
    Row(verticalAlignment = Alignment.CenterVertically) {
        Text(
            LinkedPlaylistWords.line(words(), link),
            style = MaterialTheme.typography.bodyMedium,
            color = MaterialTheme.colorScheme.onSurfaceVariant,
            modifier = Modifier.weight(1f, fill = false).testTag("playlist-link-line"),
        )
        Spacer(Modifier.width(8.dp))
        Box(Modifier.size(48.dp), contentAlignment = Alignment.Center) {
            if (refreshing) {
                CircularProgressIndicator(
                    Modifier.size(24.dp).semantics { contentDescription = refreshingFrom }
                )
            } else {
                IconButton(
                    onClick = onRefresh,
                    enabled = online,
                    modifier = Modifier.testTag("playlist-link-refresh"),
                ) {
                    Icon(
                        Icons.Rounded.Refresh,
                        contentDescription = stringResource(R.string.library_playlist_refresh_from, link.service),
                    )
                }
            }
        }
    }
}

@Composable
private fun AddSongsLabel() {
    Icon(Icons.AutoMirrored.Rounded.PlaylistAdd, null, Modifier.size(ButtonDefaults.IconSize))
    Spacer(Modifier.width(ButtonDefaults.IconSpacing))
    Text(stringResource(R.string.library_add_songs))
}

private fun playlistMenu(
    words: Words,
    sync: PlaylistSyncView?,
    fills: Boolean,
    mayEdit: Boolean,
    onShare: (() -> Unit)?,
    onExport: () -> Unit,
    inShare: Boolean,
    onPlayNext: () -> Unit,
    onQueue: () -> Unit,
    onAdd: () -> Unit,
    onRename: () -> Unit,
    onEditSearch: (() -> Unit)?,
    onUndo: () -> Unit,
    onFindHigher: () -> Unit,
    onKeep: (Boolean) -> Unit,
    onFetch: (SyncedDevice) -> Unit,
    link: PlaylistLinkInfo?,
    onKeepInStep: (Boolean) -> Unit,
    onForgetLink: () -> Unit,
    onDelete: () -> Unit,
): List<List<MenuEntry>> =
    listOf(
        listOf(
            MenuEntry.Action(
                words.string(R.string.library_play_next),
                Icons.AutoMirrored.Rounded.PlaylistPlay,
                run = onPlayNext,
            ),
            MenuEntry.Action(
                words.string(R.string.library_add_to_queue),
                Icons.AutoMirrored.Rounded.QueueMusic,
                run = onQueue,
            ),
        ),
        listOfNotNull(
            onShare?.let { MenuEntry.Action(words.string(R.string.library_share), Icons.Rounded.Share, run = it) },
            MenuEntry.Action(words.string(R.string.playlist_file_export), Icons.Rounded.SaveAlt, run = onExport),
        ),
        if (!mayEdit) emptyList()
        else
            listOfNotNull(
                if (fills) null
                else
                    MenuEntry.Action(
                        words.string(R.string.library_add_songs),
                        Icons.AutoMirrored.Rounded.PlaylistAdd,
                        run = onAdd,
                    ),
                onEditSearch?.let {
                    MenuEntry.Action(words.string(R.string.library_playlist_edit_search), Icons.Rounded.Edit, run = it)
                },
                MenuEntry.Action(
                    words.string(R.string.library_playlist_rename_short),
                    Icons.Rounded.Edit,
                    run = onRename,
                ),
                MenuEntry.Action(
                    words.string(R.string.library_playlist_undo_edit),
                    Icons.AutoMirrored.Rounded.Undo,
                    run = onUndo,
                ),
                if (fills) null
                else
                    MenuEntry.Action(
                        words.string(R.string.higher_menu),
                        Icons.Rounded.HighQuality,
                        run = onFindHigher,
                    ),
            ),
        if (sync == null) emptyList()
        else
            listOf<MenuEntry>(
                MenuEntry.Toggle(
                    words.string(R.string.library_playlist_keep_on_device),
                    Icons.Rounded.DownloadForOffline,
                    sync.kept,
                    onKeep,
                )
            ) +
                if (sync.missing > 0u)
                    sync.devices.map { device ->
                        MenuEntry.Action(
                            words.plural(
                                R.plurals.library_playlist_fetch,
                                sync.missing.toInt(),
                                sync.missing.toInt(),
                                device.name,
                            ),
                            Icons.Rounded.CloudDownload,
                        ) {
                            onFetch(device)
                        }
                    }
                else emptyList(),
        if (link == null) emptyList()
        else
            listOf(
                MenuEntry.Toggle(
                    words.string(R.string.library_playlist_keep_in_step, link.service),
                    Icons.Rounded.Sync,
                    link.keptInStep,
                    onKeepInStep,
                ),
                MenuEntry.Action(
                    words.string(R.string.library_playlist_forget_link),
                    Icons.Rounded.LinkOff,
                    run = onForgetLink,
                ),
            ),
        if (inShare) emptyList()
        else
            listOf(
                MenuEntry.Action(
                    words.string(R.string.library_playlist_delete),
                    Icons.Rounded.Delete,
                    destructive = true,
                    run = onDelete,
                )
            ),
    )

@Composable
private fun PlaylistRow(
    entry: PlaylistEntry,
    last: Int,
    playing: Boolean,
    onPlay: () -> Unit,
    onMore: () -> Unit,
    onRemove: () -> Unit,
    onMove: (Int) -> Unit,
    selection: RowSelection,
    handle: @Composable () -> Unit,
) {
    val dismiss = rememberSwipeToDismissBoxState()
    LaunchedEffect(dismiss.currentValue) {
        if (dismiss.currentValue == SwipeToDismissBoxValue.EndToStart) {
            onRemove()
            delay(UNREMOVED_AFTER_MS)
            dismiss.reset()
        }
    }
    val title = entry.track.shownTitle
    val words = words()
    SwipeToDismissBox(
        state = dismiss,
        enableDismissFromStartToEnd = false,
        backgroundContent = {
            Box(
                Modifier.fillMaxSize().background(MaterialTheme.colorScheme.errorContainer).padding(horizontal = 24.dp),
                contentAlignment = Alignment.CenterEnd,
            ) {
                Icon(
                    Icons.Rounded.Delete,
                    stringResource(R.string.library_playlist_remove),
                    tint = MaterialTheme.colorScheme.onErrorContainer,
                )
            }
        },
        modifier =
            Modifier.reorderActions(
                words = words,
                title = title,
                removal = R.string.reorder_remove_from_playlist,
                onRemove = onRemove,
                onMoveUp = if (entry.position > 0) ({ onMove(entry.position - 1) }) else null,
                onMoveDown = if (entry.position < last) ({ onMove(entry.position + 1) }) else null,
            ),
    ) {
        Box(Modifier.background(MaterialTheme.colorScheme.surface)) {
            TrackRow(
                entry.track,
                onClick = onPlay,
                playing = playing,
                trailing = {
                    Row(verticalAlignment = Alignment.CenterVertically) {
                        IconButton(onClick = onMore) {
                            Icon(Icons.Rounded.MoreVert, stringResource(R.string.library_more_options))
                        }
                        handle()
                    }
                },
                selection = selection,
            )
        }
    }
}

private const val UNREMOVED_AFTER_MS = 2_000L
