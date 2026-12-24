package org.resonate.android.ui.library

import androidx.annotation.StringRes
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.selection.toggleable
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.Album
import androidx.compose.material.icons.rounded.AutoAwesome
import androidx.compose.material.icons.rounded.Category
import androidx.compose.material.icons.rounded.Check
import androidx.compose.material.icons.rounded.Close
import androidx.compose.material.icons.rounded.Download
import androidx.compose.material.icons.rounded.Explore
import androidx.compose.material.icons.rounded.Favorite
import androidx.compose.material.icons.rounded.Person
import androidx.compose.material.icons.rounded.PlayArrow
import androidx.compose.material.icons.rounded.Refresh
import androidx.compose.material.icons.rounded.Shuffle
import androidx.compose.material3.Button
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.Surface
import androidx.compose.material3.Switch
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.res.pluralStringResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import java.time.ZonedDateTime
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import org.resonate.android.DownloadPlan
import org.resonate.android.R
import org.resonate.android.downloadSongsOf
import org.resonate.android.heldKey
import org.resonate.android.nativecore.ExploreFeed
import org.resonate.android.nativecore.ExplorePlaylist
import org.resonate.android.nativecore.ExplorePlaylistKind
import org.resonate.android.nativecore.ExplorePlaylistsFeed
import org.resonate.android.nativecore.ExploreScope
import org.resonate.android.nativecore.ExploreSong
import org.resonate.android.nativecore.SearchSong
import org.resonate.android.nativecore.Track
import org.resonate.android.ui.LocalResonate
import org.resonate.android.ui.components.Page
import org.resonate.android.ui.components.SuppliedText
import org.resonate.android.ui.navigation.Screen
import org.resonate.android.ui.search.DownloadCard
import org.resonate.android.ui.search.DownloadChooser
import org.resonate.android.ui.search.Downloads

internal sealed interface MixListEntry {
    data class Local(val track: Track, val localIndex: Int) : MixListEntry

    data class Suggested(val song: ExploreSong) : MixListEntry
}

internal fun weaveAndroidMix(
    tracks: List<Track>,
    suggestions: List<ExploreSong>,
): List<MixListEntry> {
    if (suggestions.isEmpty()) return tracks.mapIndexed { index, track -> MixListEntry.Local(track, index) }
    if (tracks.isEmpty()) return suggestions.map { MixListEntry.Suggested(it) }
    val cadence =
        when {
            tracks.size >= 7 -> 3
            tracks.size >= 4 -> 2
            else -> 1
        }
    val remaining = ArrayDeque(suggestions)
    val woven = ArrayList<MixListEntry>(tracks.size + suggestions.size)
    tracks.forEachIndexed { index, track ->
        woven.add(MixListEntry.Local(track, index))
        if ((index + 1) % cadence == 0 && remaining.isNotEmpty()) {
            val prevArtist = track.artist.trim().lowercase()
            val nextArtist = tracks.getOrNull(index + 1)?.artist?.trim()?.lowercase()
            val ideal =
                remaining.indexOfFirst { offer ->
                    val artist = offer.song.artist?.trim()?.lowercase().orEmpty()
                    artist != prevArtist && artist != nextArtist
                }
            val pick = if (ideal >= 0) ideal else 0
            woven.add(MixListEntry.Suggested(remaining.removeAt(pick)))
        }
    }
    return woven
}

internal fun List<ExploreSong>.downloadable(): List<SearchSong> =
    filter { it.downloads }.map { it.download }

internal val ExplorePlaylistKind.icon: ImageVector
    get() =
        when (this) {
            ExplorePlaylistKind.DISCOVER_MIX -> Icons.Rounded.AutoAwesome
            ExplorePlaylistKind.BEYOND_ARTIST -> Icons.Rounded.Person
            ExplorePlaylistKind.GENRE_DISCOVERY -> Icons.Rounded.Category
            ExplorePlaylistKind.FAVOURITES_EXPANSION -> Icons.Rounded.Favorite
            ExplorePlaylistKind.REDISCOVER_BEYOND -> Icons.Rounded.Album
        }

@Composable
internal fun rememberExplorePlaylists(
    retry: Int,
): Loaded<ExplorePlaylistsFeed> {
    val resonate = LocalResonate.current
    val features = resonate.features
    val online by features.online.collectAsStateWithLifecycle()
    val from by features.served.from.collectAsStateWithLifecycle()
    val algorithm by features.suggestedBy.collectAsStateWithLifecycle()
    val catalog by resonate.snapshotPart { it?.catalogRevision }
    val now = ZonedDateTime.now()
    val day = now.toLocalDate()
    var retried by remember(from, algorithm, day, online) { mutableIntStateOf(0) }
    var page by remember(from, algorithm, day, online) { mutableStateOf<Loaded<ExplorePlaylistsFeed>>(Loaded.Loading) }
    LaunchedEffect(from, algorithm, day, online, retry, catalog) {
        if (!online) return@LaunchedEffect
        val refresh = retry != retried
        retried = retry
        if (refresh) page = Loaded.Loading
        page =
            try {
                val found =
                    withContext(Dispatchers.IO) {
                        resonate.library.holding { native ->
                            features.served.serve(native)
                            native.explorePlaylists(now.zone.id, now.offset.totalSeconds, refresh)
                        }
                    }
                Loaded.Ready(found)
            } catch (cancelled: CancellationException) {
                throw cancelled
            } catch (_: Exception) {
                Loaded.Failed
            }
    }
    return page
}

@Composable
internal fun rememberMixExplore(
    scope: ExploreScope?,
    enabled: Boolean,
    retry: Int,
): Loaded<ExploreFeed> {
    val resonate = LocalResonate.current
    val features = resonate.features
    val online by features.online.collectAsStateWithLifecycle()
    val from by features.served.from.collectAsStateWithLifecycle()
    val algorithm by features.suggestedBy.collectAsStateWithLifecycle()
    val catalog by resonate.snapshotPart { it?.catalogRevision }
    val now = ZonedDateTime.now()
    val day = now.toLocalDate()
    var retried by remember(scope, from, algorithm, day, online) { mutableIntStateOf(0) }
    var page by remember(scope, from, algorithm, day, online) { mutableStateOf<Loaded<ExploreFeed>>(Loaded.Loading) }
    LaunchedEffect(scope, enabled, from, algorithm, day, online, retry, catalog) {
        if (!enabled || scope == null || !online) return@LaunchedEffect
        val refresh = retry != retried
        retried = retry
        if (refresh) page = Loaded.Loading
        page =
            try {
                val found =
                    withContext(Dispatchers.IO) {
                        resonate.library.holding { native ->
                            features.served.serve(native)
                            native.explore(scope, now.zone.id, now.offset.totalSeconds, refresh)
                        }
                    }
                Loaded.Ready(found)
            } catch (cancelled: CancellationException) {
                throw cancelled
            } catch (_: Exception) {
                Loaded.Failed
            }
    }
    return page
}

@StringRes
internal fun exploreNote(
    mixing: Boolean,
    online: Boolean,
    feed: Loaded<ExploreFeed>,
    suggested: List<ExploreSong>,
): Int? =
    when {
        !mixing -> null
        !online -> R.string.explore_offline
        feed is Loaded.Loading -> R.string.explore_loading
        feed is Loaded.Failed -> R.string.explore_failed
        feed.valueOrNull()?.services == 0u -> R.string.explore_services
        suggested.isEmpty() -> R.string.explore_empty
        else -> null
    }

@Composable
internal fun ExploreMixToggle(
    enabled: Boolean,
    onToggle: () -> Unit,
    @StringRes note: Int?,
    onRetry: (() -> Unit)?,
) {
    val scheme = MaterialTheme.colorScheme
    Row(
        Modifier.fillMaxWidth()
            .heightIn(min = 56.dp)
            .toggleable(value = enabled, role = Role.Switch, onValueChange = { onToggle() })
            .padding(vertical = 8.dp)
            .testTag("explore-toggle"),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Icon(Icons.Rounded.Explore, contentDescription = null)
        Spacer(Modifier.width(16.dp))
        Column(Modifier.weight(1f)) {
            Text(stringResource(R.string.explore_mix_mode), style = MaterialTheme.typography.titleSmall)
            if (note != null) {
                Text(
                    stringResource(note),
                    style = MaterialTheme.typography.bodySmall,
                    color = scheme.onSurfaceVariant,
                )
            }
        }
        if (onRetry != null) {
            TextButton(onClick = onRetry) { Text(stringResource(R.string.explore_retry)) }
        }
        Spacer(Modifier.width(8.dp))
        Switch(checked = enabled, onCheckedChange = null)
    }
}

@Composable
internal fun ExploreWovenRow(
    offer: ExploreSong,
    queued: Boolean,
    onPlay: () -> Unit,
    onDownload: () -> Unit,
    onDismiss: () -> Unit,
) {
    val song = offer.song
    Row(
        Modifier.fillMaxWidth()
            .clickable(onClick = onPlay)
            .padding(horizontal = 16.dp, vertical = 10.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Surface(
            color = MaterialTheme.colorScheme.secondaryContainer,
            contentColor = MaterialTheme.colorScheme.onSecondaryContainer,
            shape = MaterialTheme.shapes.medium,
            modifier = Modifier.size(44.dp),
        ) {
            Box(contentAlignment = Alignment.Center) {
                Icon(Icons.Rounded.AutoAwesome, contentDescription = null, modifier = Modifier.size(20.dp))
            }
        }
        Column(Modifier.weight(1f).padding(horizontal = 12.dp)) {
            SuppliedText(
                song.title,
                style = MaterialTheme.typography.bodyLarge,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )
            song.artist?.let {
                SuppliedText(
                    it,
                    style = MaterialTheme.typography.bodySmall,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                )
            }
            Text(
                stringResource(R.string.explore_suggested_badge, offer.service),
                style = MaterialTheme.typography.labelSmall,
                color = MaterialTheme.colorScheme.primary,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )
        }
        if (offer.downloads) {
            IconButton(enabled = !queued, onClick = onDownload) {
                Icon(
                    if (queued) Icons.Rounded.Check else Icons.Rounded.Download,
                    contentDescription =
                        stringResource(
                            if (queued) R.string.explore_downloaded else R.string.explore_download,
                            song.title,
                        ),
                )
            }
        }
        IconButton(onClick = onDismiss) {
            Icon(
                Icons.Rounded.Close,
                contentDescription = stringResource(R.string.explore_dismiss, song.title),
            )
        }
    }
}

@Composable
internal fun ExploreDownloadButton(uri: String) {
    val resonate = LocalResonate.current
    val features = resonate.features
    val jobs by features.downloads.jobs.collectAsStateWithLifecycle()
    val services by features.served.services.collectAsStateWithLifecycle()
    val coroutineScope = rememberCoroutineScope()
    val downloads = remember(resonate, coroutineScope) { Downloads(resonate, coroutineScope) }
    var offer by remember(uri) { mutableStateOf<ExploreSong?>(null) }
    var choosing by remember(uri) { mutableStateOf<SearchSong?>(null) }
    LaunchedEffect(uri) {
        offer =
            withContext(Dispatchers.IO) {
                runCatching { resonate.library.holding { it.exploreDownloadFor(uri) } }.getOrNull()
            }
    }
    val current = offer?.takeIf { it.downloads && services.downloadSongsOf(uri) } ?: return
    val held = DownloadPlan.held(jobs)
    val queued = current.download.heldKey() in held
    IconButton(
        enabled = !queued,
        onClick = { downloads.request(listOf(current.download)) { choosing = current.download } },
    ) {
        Icon(
            if (queued) Icons.Rounded.Check else Icons.Rounded.Download,
            contentDescription =
                stringResource(
                    if (queued) R.string.explore_downloaded else R.string.explore_download,
                    current.song.title,
                ),
            tint =
                if (queued) MaterialTheme.colorScheme.primary
                else MaterialTheme.colorScheme.onSurfaceVariant,
        )
    }
    choosing?.let { songs -> DownloadChooser(songs, downloads) { choosing = null } }
}

@Composable
internal fun MixIntoQueueButton() {
    val resonate = LocalResonate.current
    val exploreEnabled by resonate.features.explore.collectAsStateWithLifecycle()
    val online by resonate.features.online.collectAsStateWithLifecycle()
    val services by resonate.features.served.services.collectAsStateWithLifecycle()
    val scope = rememberCoroutineScope()
    var working by remember { mutableStateOf(false) }
    if (!exploreEnabled || !online || services.none { it.plays }) return
    IconButton(
        enabled = !working,
        onClick = {
            working = true
            scope.launch {
                val now = ZonedDateTime.now()
                withContext(Dispatchers.IO) {
                    runCatching {
                        resonate.library.holding { native ->
                            resonate.features.served.serve(native)
                            native.mixSuggestionsIntoQueue(now.zone.id, now.offset.totalSeconds)
                        }
                    }
                }
                working = false
            }
        },
    ) {
        Icon(Icons.Rounded.AutoAwesome, stringResource(R.string.explore_mix_queue))
    }
}

data class ExplorePlaylistState(
    val name: String,
    val playlist: ExplorePlaylist?,
    val loading: Boolean,
    val held: Set<String>,
)

interface ExplorePlaylistPresses {
    fun retry()

    fun play(index: Int)

    fun shuffle()

    fun download(songs: List<SearchSong>)
}

@Composable
fun ExplorePlaylistScreen(screen: Screen.ExplorePlaylist) {
    val resonate = LocalResonate.current
    val features = resonate.features
    val jobs by features.downloads.jobs.collectAsStateWithLifecycle()
    val coroutineScope = rememberCoroutineScope()
    val downloads = remember(resonate, coroutineScope) { Downloads(resonate, coroutineScope) }
    var retry by remember(screen.id) { mutableIntStateOf(0) }
    var choosing by remember(screen.id) { mutableStateOf<List<SearchSong>?>(null) }
    val loaded = rememberExplorePlaylists(retry)
    val playlist: ExplorePlaylist? =
        loaded.valueOrNull()?.playlists?.firstOrNull { it.id == screen.id }
    val held = DownloadPlan.held(jobs)

    val presses = object : ExplorePlaylistPresses {
        override fun retry() {
            retry++
        }

        override fun play(index: Int) {
            val uris = playlist?.songs.orEmpty().map { it.song.uri }
            resonate.playback.playServed(uris, index)
        }

        override fun shuffle() {
            val uris = playlist?.songs.orEmpty().map { it.song.uri }.shuffled()
            resonate.playback.playServed(uris, 0)
        }

        override fun download(songs: List<SearchSong>) {
            if (songs.isNotEmpty()) downloads.request(songs) { choosing = songs }
        }
    }
    ExplorePlaylistPage(
        ExplorePlaylistState(screen.name, playlist, loaded is Loaded.Loading, held),
        presses,
        downloadCard = { DownloadCard(downloads) },
    )
    choosing?.let { songs -> DownloadChooser(songs, downloads) { choosing = null } }
}

@Composable
fun ExplorePlaylistPage(
    state: ExplorePlaylistState,
    presses: ExplorePlaylistPresses,
    downloadCard: @Composable () -> Unit = {},
) {
    val playlist = state.playlist
    val downloadable = playlist?.songs.orEmpty().downloadable()
    Page(playlist?.name ?: state.name, supplied = true) { padding ->
        LazyColumn(
            modifier = Modifier.fillMaxSize().testTag("explore-playlist"),
            contentPadding =
                PaddingValues(
                    top = padding.calculateTopPadding() + 8.dp,
                    bottom = padding.calculateBottomPadding() + 24.dp,
                ),
        ) {
            item("downloads") { downloadCard() }
            if (state.loading && playlist == null) {
                item("loading") {
                    Text(
                        stringResource(R.string.explore_loading),
                        modifier = Modifier.padding(24.dp),
                        style = MaterialTheme.typography.bodyMedium,
                    )
                }
            } else if (playlist == null) {
                item("gone") {
                    Column(Modifier.padding(24.dp)) {
                        Text(
                            stringResource(R.string.explore_playlist_gone),
                            style = MaterialTheme.typography.bodyMedium,
                        )
                        TextButton(onClick = presses::retry) {
                            Text(stringResource(R.string.explore_retry))
                        }
                    }
                }
            } else {
                item("header") {
                    Column(Modifier.fillMaxWidth().padding(horizontal = 20.dp, vertical = 12.dp)) {
                        Text(
                            stringResource(R.string.explore_playlist_overline),
                            style = MaterialTheme.typography.labelMedium,
                            color = MaterialTheme.colorScheme.primary,
                        )
                        Spacer(Modifier.height(4.dp))
                        SuppliedText(playlist.name, style = MaterialTheme.typography.headlineSmall)
                        Spacer(Modifier.height(4.dp))
                        Text(
                            playlist.detail,
                            style = MaterialTheme.typography.bodyMedium,
                            color = MaterialTheme.colorScheme.onSurfaceVariant,
                        )
                        Spacer(Modifier.height(4.dp))
                        Text(
                            pluralStringResource(
                                R.plurals.count_songs,
                                playlist.songs.size,
                                playlist.songs.size,
                            ),
                            style = MaterialTheme.typography.labelMedium,
                            color = MaterialTheme.colorScheme.onSurfaceVariant,
                        )
                        Spacer(Modifier.height(12.dp))
                        Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                            Button(onClick = { presses.play(0) }) {
                                Icon(Icons.Rounded.PlayArrow, null)
                                Text(stringResource(R.string.rows_play))
                            }
                            OutlinedButton(onClick = presses::shuffle) {
                                Icon(Icons.Rounded.Shuffle, null)
                                Text(stringResource(R.string.rows_shuffle))
                            }
                            if (downloadable.isNotEmpty()) {
                                IconButton(onClick = { presses.download(downloadable) }) {
                                    Icon(
                                        Icons.Rounded.Download,
                                        stringResource(R.string.explore_download_all),
                                    )
                                }
                            }
                            IconButton(onClick = presses::retry) {
                                Icon(Icons.Rounded.Refresh, stringResource(R.string.explore_refresh))
                            }
                        }
                    }
                }
                itemsIndexed(playlist.songs, key = { _, offer -> offer.song.uri }) { index, offer ->
                    val song = offer.song
                    val queued = offer.download.heldKey() in state.held
                    Row(
                        Modifier.fillMaxWidth()
                            .clickable { presses.play(index) }
                            .padding(horizontal = 16.dp, vertical = 10.dp),
                        verticalAlignment = Alignment.CenterVertically,
                    ) {
                        Column(Modifier.weight(1f)) {
                            SuppliedText(song.title, maxLines = 1, overflow = TextOverflow.Ellipsis)
                            song.artist?.let {
                                SuppliedText(
                                    it,
                                    style = MaterialTheme.typography.bodySmall,
                                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                                    maxLines = 1,
                                    overflow = TextOverflow.Ellipsis,
                                )
                            }
                            Text(
                                offer.service,
                                style = MaterialTheme.typography.labelSmall,
                                color = MaterialTheme.colorScheme.onSurfaceVariant,
                            )
                        }
                        if (offer.downloads) {
                            IconButton(
                                enabled = !queued,
                                onClick = { presses.download(listOf(offer.download)) },
                            ) {
                                Icon(
                                    if (queued) Icons.Rounded.Check else Icons.Rounded.Download,
                                    stringResource(
                                        if (queued) R.string.explore_downloaded else R.string.explore_download,
                                        song.title,
                                    ),
                                )
                            }
                        }
                    }
                }
            }
        }
    }
}
