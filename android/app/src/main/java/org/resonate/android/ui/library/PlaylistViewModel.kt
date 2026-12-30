package org.resonate.android.ui.library

import android.net.Uri
import androidx.lifecycle.ViewModel
import androidx.lifecycle.viewModelScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.SharingStarted
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.combine
import kotlinx.coroutines.flow.map
import kotlinx.coroutines.flow.stateIn
import kotlinx.coroutines.withContext
import org.resonate.android.PlaylistFileKind
import org.resonate.android.PlaylistFiles
import org.resonate.android.R
import org.resonate.android.nativecore.MusicPlaylist
import org.resonate.android.nativecore.SavedSearch
import org.resonate.android.nativecore.SharedPlaylist
import org.resonate.android.nativecore.SyncedDevice
import org.resonate.android.nativecore.Track
import org.resonate.android.runs
import org.resonate.android.ui.Resonate

data class PlaylistSyncView(val kept: Boolean, val missing: UInt, val devices: List<SyncedDevice>)

fun reachableDevices(devices: List<SyncedDevice>): List<SyncedDevice> =
    devices.filter { !it.thisDevice && (it.online || it.nearby) }

class PlaylistExport(val suggestedName: String, val text: String) {
    var asked = false
}

class PlaylistViewModel(private val resonate: Resonate, private val id: ULong) : ViewModel() {
    private val features = resonate.features
    private val whileWatched = SharingStarted.WhileSubscribed(5_000)

    val playlist: StateFlow<MusicPlaylist?> =
        features.playlists
            .map { all -> all.firstOrNull { it.id == id } }
            .stateIn(viewModelScope, whileWatched, features.playlists.value.firstOrNull { it.id == id })

    val rows: StateFlow<Loaded<List<PlaylistEntry>>> =
        combine(
                features.openPlaylist,
                features.playlistRows,
                features.playlistLoading,
                features.playlistUnread,
            ) { open, rows, loading, unread ->
                when {
                    open != id || loading -> Loaded.Loading
                    unread == id -> Loaded.Failed
                    else -> Loaded.Ready(playlistEntries(rows))
                }
            }
            .stateIn(viewModelScope, whileWatched, Loaded.Loading)

    val sync: StateFlow<PlaylistSyncView?> =
        combine(features.playlistSync, features.syncStatus) { held, status ->
                if (status == null || !status.standing.runs) null
                else
                    PlaylistSyncView(
                        kept = held?.takeIf { it.playlist == id }?.kept ?: false,
                        missing = held?.takeIf { it.playlist == id }?.missing ?: 0u,
                        devices = reachableDevices(status.devices),
                    )
            }
            .stateIn(viewModelScope, whileWatched, null)

    val shared: StateFlow<SharedPlaylist?> =
        features.together.lists
            .map { all -> all.firstOrNull { it.playlist == id } }
            .stateIn(
                viewModelScope,
                whileWatched,
                features.together.lists.value.firstOrNull { it.playlist == id },
            )

    val refreshing: StateFlow<Boolean> =
        features.refreshingPlaylists
            .map { id in it }
            .stateIn(viewModelScope, whileWatched, id in features.refreshingPlaylists.value)

    val online: StateFlow<Boolean> = features.online

    val playing: StateFlow<ULong?> = resonate.playingId().stateIn(viewModelScope, whileWatched, null)

    val catalog: StateFlow<List<Track>> = resonate.library.allTracks

    fun open() {
        if (features.openPlaylist.value != id || features.playlistUnread.value == id) features.selectPlaylist(id)
        features.loadPlaylistSync(id)
        features.together.readLists()
    }

    private fun edit(revision: ULong?, change: (org.resonate.android.nativecore.MobilePlayer, ULong) -> Unit) {
        val at = revision ?: features.playlists.value.firstOrNull { it.id == id }?.revision ?: return
        features.editPlaylist { change(it, at) }
    }

    fun move(from: Int, to: Int, revision: ULong?) {
        if (from == to) return
        edit(revision) { native, at -> native.moveInPlaylist(id, at, from.toUInt(), to.toUInt()) }
    }

    fun remove(position: Int, revision: ULong?) =
        edit(revision) { native, at -> native.removeFromPlaylist(id, at, position.toUInt()) }

    fun removeAll(positions: List<Int>, revision: ULong?) =
        edit(revision) { native, at ->
            positions.sortedDescending().forEachIndexed { step, position ->
                native.removeFromPlaylist(id, at + step.toULong(), position.toUInt())
            }
        }

    fun rename(name: String) = edit(null) { native, at -> native.renamePlaylist(id, at, name) }

    fun revise(name: String, search: SavedSearch) =
        edit(null) { native, at -> native.reviseSearch(id, at, name, search) }

    fun delete() = edit(null) { native, at -> native.deletePlaylist(id, at) }

    fun undo() =
        features.editPlaylist { native ->
            if (!native.undoPlaylist()) resonate.library.notice(R.string.library_playlist_nothing_to_undo)
        }

    private val mutableExport = MutableStateFlow<PlaylistExport?>(null)
    val export: StateFlow<PlaylistExport?> = mutableExport.asStateFlow()

    fun export(kind: PlaylistFileKind, name: String) =
        resonate.attempt(viewModelScope) { native ->
            val text = withContext(Dispatchers.IO) { native.exportPlaylist(id, kind.format) }
            mutableExport.value = PlaylistExport(PlaylistFiles.suggestedName(name, kind), text)
        }

    fun exportTo(uri: Uri?) {
        val written = mutableExport.value ?: return
        mutableExport.value = null
        if (uri != null) features.writePlaylistFile(uri, written.text)
    }

    fun undoDeletion() = features.editPlaylist { it.undoPlaylist() }

    fun add(tracks: List<Track>) {
        if (tracks.isNotEmpty()) features.addToPlaylist(id, tracks)
    }

    fun keep(kept: Boolean) = features.keepSongs(id, kept)

    fun fetch(device: SyncedDevice) = features.fetchMissing(id, device)

    fun refreshLink() = features.refreshLinkedPlaylist(id)

    fun keepInStep(kept: Boolean) = features.keepPlaylistInStep(id, kept)

    fun forgetLink() = features.forgetPlaylistLink(id)
}
