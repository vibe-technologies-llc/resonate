package org.resonate.android.ui.library

import androidx.compose.runtime.Composable
import org.resonate.android.nativecore.Track
import org.resonate.android.ui.Resonate
import org.resonate.android.ui.components.SelectionRemoval
import org.resonate.android.ui.components.Sheets
import org.resonate.android.ui.components.SongSelectionBar

interface CollectionPresses {
    fun play(songs: List<Track>, index: Int)
    fun playInOrder(songs: List<Track>)
    fun playShuffled(songs: List<Track>)
    fun playNext(songs: List<Track>)
    fun addToQueue(songs: List<Track>)
    fun songOptions(song: Track)

    @Composable
    fun SelectionBar(
        tracks: List<Track>,
        onSelectAll: () -> Unit,
        onClose: () -> Unit,
        removal: SelectionRemoval? = null,
    )
}

internal class ModelCollectionPresses(private val resonate: Resonate, private val sheets: Sheets) :
    CollectionPresses {
    override fun play(songs: List<Track>, index: Int) = resonate.playback.play(songs, index)

    override fun playInOrder(songs: List<Track>) = resonate.playInOrder(songs)

    override fun playShuffled(songs: List<Track>) = resonate.playShuffled(songs)

    override fun playNext(songs: List<Track>) = resonate.playNext(songs)

    override fun addToQueue(songs: List<Track>) = resonate.addToQueue(songs)

    override fun songOptions(song: Track) = sheets.song(song)

    @Composable
    override fun SelectionBar(
        tracks: List<Track>,
        onSelectAll: () -> Unit,
        onClose: () -> Unit,
        removal: SelectionRemoval?,
    ) {
        SongSelectionBar(tracks, onSelectAll, onClose, removal = removal)
    }
}
