package org.resonate.android.ui.tools

import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.MusicOff
import androidx.compose.material.icons.rounded.Refresh
import androidx.compose.material.icons.rounded.SaveAlt
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.unit.dp
import androidx.lifecycle.ViewModel
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import androidx.lifecycle.viewModelScope
import kotlinx.coroutines.flow.SharingStarted
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.combine
import kotlinx.coroutines.flow.distinctUntilChanged
import kotlinx.coroutines.flow.map
import kotlinx.coroutines.flow.stateIn
import org.resonate.android.R
import org.resonate.android.lyricsKey
import org.resonate.android.nativecore.LyricDetail
import org.resonate.android.nativecore.LyricNudge
import org.resonate.android.nativecore.LyricTiming
import org.resonate.android.nativecore.LyricsStanding
import org.resonate.android.nativecore.Track
import org.resonate.android.ui.LocalResonate
import org.resonate.android.ui.Resonate
import org.resonate.android.ui.components.EmptyState
import org.resonate.android.ui.components.Page
import org.resonate.android.ui.components.Sizes
import org.resonate.android.ui.components.TitleSize
import org.resonate.android.ui.resonateViewModel
import org.resonate.android.ui.shownArtist
import org.resonate.android.ui.shownTitle

class SongViewModel(resonate: Resonate, id: ULong) : ViewModel() {
    private val library = resonate.library

    val track: StateFlow<Track?> =
        combine(
                library.tracks,
                library.queue,
                library.snapshot
                    .map { it?.current?.takeIf { song -> song.id == id } }
                    .distinctUntilChanged(),
            ) { _, _, current ->
                library.findTrack(id) ?: current
            }
            .distinctUntilChanged()
            .stateIn(viewModelScope, SharingStarted.WhileSubscribed(5_000), library.findTrack(id))
}

@Composable
fun rememberSong(id: ULong): Track? {
    val model = resonateViewModel(key = "song-$id") { SongViewModel(it, id) }
    val track by model.track.collectAsStateWithLifecycle()
    return track
}

@Composable
fun MissingSong(padding: PaddingValues) {
    Box(Modifier.fillMaxSize().padding(padding)) {
        EmptyState(
            Icons.Rounded.MusicOff,
            stringResource(R.string.song_missing),
            detail = stringResource(R.string.song_missing_detail),
        )
    }
}

data class SongLyricsState(
    val song: Track?,
    val lyrics: LyricsState?,
    val timing: LyricTiming?,
    val saveBeside: Boolean,
    val saveIntoTags: Boolean,
)

interface SongLyricsPresses : LyricsPresses {
    fun refreshLyrics()

    fun nudgeLyrics(nudge: LyricNudge)

    fun saveLyricsBeside(standing: LyricsStanding)

    fun saveLyricsIntoTags()
}

@Composable
fun LyricsScreen(track: ULong) {
    val song = rememberSong(track)
    val resonate = LocalResonate.current
    val features = resonate.features
    val tags = features.tags
    val loaded by features.lyrics.collectAsStateWithLifecycle()
    val shown = loaded?.takeIf { it.lines.isNotEmpty() }
    val timing = shown?.takeIf { it.trackId == song?.lyricsKey && it.detail != LyricDetail.UNSYNCED }?.timing
    val savable = song?.takeIf { shown?.trackId == it.id }
    val lyrics = song?.let { rememberLyricsState(resonate, it.lyricsKey) }
    val presses = remember(resonate, track, song) {
        object : SongLyricsPresses, LyricsPresses by ModelLyricsPresses(resonate, song?.lyricsKey ?: track) {
            override fun refreshLyrics() = features.loadLyrics(track, refresh = true)

            override fun nudgeLyrics(nudge: LyricNudge) {
                if (song != null) features.nudgeLyrics(song.lyricsKey, nudge)
            }

            override fun saveLyricsBeside(standing: LyricsStanding) {
                if (song != null) tags.saveLyricsBeside(song, standing)
            }

            override fun saveLyricsIntoTags() {
                if (song != null) resonate.saveLyricsIntoTags(song)
            }
        }
    }
    SongLyricsPage(
        SongLyricsState(
            song,
            lyrics,
            timing,
            saveBeside = savable?.let(tags::savableBeside) == true,
            saveIntoTags = savable?.let(tags::writable) == true,
        ),
        presses,
    )
}

@Composable
fun SongLyricsPage(state: SongLyricsState, presses: SongLyricsPresses) {
    val song = state.song
    Page(
        title = song?.shownTitle ?: stringResource(R.string.song_lyrics),
        subtitle = song?.shownArtist,
        size = TitleSize.SMALL,
        actions = {
            IconButton(
                onClick = presses::refreshLyrics,
                enabled = song != null,
            ) {
                Icon(
                    Icons.Rounded.Refresh,
                    contentDescription = stringResource(R.string.song_refresh_lyrics),
                )
            }
            if (state.saveBeside || state.saveIntoTags) SaveLyricsMenu(state, presses)
        },
    ) { padding ->
        if (state.lyrics == null) MissingSong(padding)
        else
            Column(Modifier.fillMaxSize().padding(padding)) {
                LyricsContent(
                    state.lyrics,
                    MaterialTheme.typography.headlineMedium,
                    presses,
                    Modifier.weight(1f)
                        .fillMaxWidth()
                        .padding(horizontal = Sizes.gutter - 8.dp),
                )
                state.timing?.let { LyricTiming(it, presses::nudgeLyrics) }
            }
    }
}

@Composable
private fun SaveLyricsMenu(state: SongLyricsState, presses: SongLyricsPresses) {
    var open by remember { mutableStateOf(false) }
    Box {
        IconButton(onClick = { open = true }, modifier = Modifier.testTag("save-lyrics")) {
            Icon(Icons.Rounded.SaveAlt, contentDescription = stringResource(R.string.lyrics_save))
        }
        DropdownMenu(expanded = open, onDismissRequest = { open = false }) {
            if (state.saveBeside) {
                DropdownMenuItem(
                    text = { Text(stringResource(R.string.lyrics_save_beside)) },
                    onClick = {
                        open = false
                        presses.saveLyricsBeside(LyricsStanding.LEFT_ALONE)
                    },
                    modifier = Modifier.testTag("save-lyrics-beside"),
                )
                DropdownMenuItem(
                    text = { Text(stringResource(R.string.lyrics_save_over)) },
                    onClick = {
                        open = false
                        presses.saveLyricsBeside(LyricsStanding.REPLACED)
                    },
                    modifier = Modifier.testTag("save-lyrics-over"),
                )
            }
            if (state.saveIntoTags) {
                DropdownMenuItem(
                    text = { Text(stringResource(R.string.lyrics_save_into_tags)) },
                    onClick = {
                        open = false
                        presses.saveLyricsIntoTags()
                    },
                    modifier = Modifier.testTag("save-lyrics-into-tags"),
                )
            }
        }
    }
}
