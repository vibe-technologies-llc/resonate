package org.resonate.android.ui.player

import androidx.activity.compose.PredictiveBackHandler
import androidx.compose.animation.AnimatedContent
import androidx.compose.animation.animateColorAsState
import androidx.compose.animation.core.LinearOutSlowInEasing
import androidx.compose.animation.core.animateDpAsState
import androidx.compose.animation.core.tween
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.togetherWith
import androidx.compose.foundation.basicMarquee
import androidx.compose.foundation.clickable
import androidx.compose.foundation.focusable
import androidx.compose.foundation.gestures.Orientation
import androidx.compose.foundation.gestures.draggable
import androidx.compose.foundation.gestures.rememberDraggableState
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawingPadding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.rounded.QueueMusic
import androidx.compose.material.icons.automirrored.rounded.VolumeDown
import androidx.compose.material.icons.automirrored.rounded.VolumeUp
import androidx.compose.material.icons.rounded.Bedtime
import androidx.compose.material.icons.rounded.Favorite
import androidx.compose.material.icons.rounded.FavoriteBorder
import androidx.compose.material.icons.rounded.GraphicEq
import androidx.compose.material.icons.rounded.KeyboardArrowDown
import androidx.compose.material.icons.rounded.Lyrics
import androidx.compose.material.icons.rounded.MoreVert
import androidx.compose.material.icons.rounded.Pause
import androidx.compose.material.icons.rounded.PlayArrow
import androidx.compose.material.icons.rounded.Repeat
import androidx.compose.material.icons.rounded.RepeatOne
import androidx.compose.material.icons.rounded.Shuffle
import androidx.compose.material.icons.rounded.SkipNext
import androidx.compose.material.icons.rounded.SkipPrevious
import androidx.compose.material.icons.rounded.Speaker
import androidx.compose.material.icons.rounded.Bookmarks
import androidx.compose.material.icons.rounded.Speed
import androidx.compose.material3.FilledIconButton
import androidx.compose.material3.FilledTonalToggleButtonDefaults
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.IconButtonDefaults
import androidx.compose.material3.IconToggleButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.material3.ToggleButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.State
import androidx.compose.runtime.derivedStateOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.layout.onSizeChanged
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.paneTitle
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import kotlin.coroutines.cancellation.CancellationException
import kotlin.math.roundToInt
import kotlinx.coroutines.launch
import org.resonate.android.LoopBand
import org.resonate.android.Looping
import org.resonate.android.Pace
import org.resonate.android.Pacing
import org.resonate.android.R
import org.resonate.android.marksFavouritesOf
import org.resonate.android.nativecore.Track
import org.resonate.android.rowKey
import org.resonate.android.served
import org.resonate.android.ui.LocalResonate
import org.resonate.android.ui.Repeat
import org.resonate.android.ui.clock
import org.resonate.android.ui.components.CommitSlider
import org.resonate.android.ui.components.LeftToRight
import org.resonate.android.ui.components.LocalSheets
import org.resonate.android.ui.components.Picture
import org.resonate.android.ui.components.SuppliedText
import org.resonate.android.ui.components.favourite
import org.resonate.android.ui.components.openAlbumOf
import org.resonate.android.ui.components.openArtistOf
import org.resonate.android.ui.components.rememberCover
import org.resonate.android.ui.components.rememberLargeText
import org.resonate.android.ui.components.rememberTitleMaxLines
import org.resonate.android.ui.library.ExploreDownloadButton
import org.resonate.android.ui.navigation.LocalNavigator
import org.resonate.android.ui.quality
import org.resonate.android.ui.shownArtist
import org.resonate.android.ui.shownTitle
import org.resonate.android.ui.theme.ArtworkTheme
import org.resonate.android.ui.theme.HIGH_CONTRAST
import org.resonate.android.ui.theme.LocalContrastLevel
import org.resonate.android.ui.theme.LocalDarkTheme
import org.resonate.android.ui.theme.LocalPitchBlack
import org.resonate.android.ui.theme.PlayerTone
import org.resonate.android.ui.theme.rememberSchemeOf
import org.resonate.android.ui.theme.rememberSeedOf
import org.resonate.android.ui.tools.LyricsPane
import org.resonate.android.words

private enum class Pane {
    ARTWORK,
    LYRICS,
}

@Composable
fun NowPlaying(model: PlayerViewModel, expansion: PlayerExpansion) {
    val playing by model.playing.collectAsStateWithLifecycle()
    val track = playing?.track
    val appearance by
        LocalResonate.current.features.appearance.appearance.collectAsStateWithLifecycle()
    val chosenStrength = appearance.backgroundStrength
    val strength = if (LocalContrastLevel.current >= HIGH_CONTRAST) 0f else chosenStrength
    val scope = rememberCoroutineScope()
    var height by remember { mutableFloatStateOf(1f) }
    var dragged by remember { mutableFloatStateOf(0f) }
    var queueOpen by rememberSaveable { mutableStateOf(false) }
    var zonesOpen by rememberSaveable { mutableStateOf(false) }
    val sheets = LocalSheets.current
    var pane by rememberSaveable { mutableStateOf(Pane.ARTWORK) }
    PredictiveBackHandler(enabled = expansion.expanded) { events ->
        try {
            events.collect { event -> expansion.follow(1f - event.progress * BACK_PEEK) }
            expansion.collapse()
        } catch (cancelled: CancellationException) {
            expansion.expand()
            throw cancelled
        }
    }
    val scheme = rememberSchemeOf(rememberSeedOf(rememberCover(track, SEED_SAMPLE_EDGE)))
    val next by model.nextTrack.collectAsStateWithLifecycle()
    rememberSchemeOf(rememberSeedOf(rememberCover(next, SEED_SAMPLE_EDGE)))
    val keyboard = remember { FocusRequester() }
    LaunchedEffect(Unit) { runCatching { keyboard.requestFocus() } }
    val dragState = rememberDraggableState { delta ->
        dragged += delta
        scope.launch { expansion.follow(1f - dragged / height) }
    }
    DisposableEffect(sheets, scheme) {
        sheets.worn = scheme
        onDispose { sheets.worn = null }
    }
    ArtworkTheme(scheme) {
        val dark = LocalDarkTheme.current
        val base = if (LocalPitchBlack.current) Color.Black else scheme.surfaceContainerLow
        val top =
            remember(scheme.primaryContainer, appearance.nowPlayingIntensity, dark) {
                PlayerTone.top(scheme.primaryContainer, appearance.nowPlayingIntensity, dark)
            }
        val ground = animateColorAsState(scheme.surface, GROUND_GLIDES, label = "playerGround")
        val wash = animateColorAsState(top, GROUND_GLIDES, label = "playerWash")
        val foot = animateColorAsState(base, GROUND_GLIDES, label = "playerFoot")
        val nowPlaying = stringResource(R.string.player_now_playing)
        Surface(
            color = Color.Transparent,
            contentColor = scheme.onSurface,
            modifier =
                Modifier.fillMaxSize()
                    .onSizeChanged { height = it.height.toFloat().coerceAtLeast(1f) }
                    .graphicsLayer {
                        val shown = expansion.progress.value
                        translationY = (1f - shown) * size.height
                        alpha = (shown * 3f).coerceAtMost(1f)
                    }
                    .semantics { paneTitle = nowPlaying }
                    .focusRequester(keyboard)
                    .playerKeys(model) { playing?.durationMs ?: 0L }
                    .focusable()
                    .testTag("now-playing"),
        ) {
            val backdrop = remember { BackdropWash() }
            Box(
                Modifier.fillMaxSize().drawBehind {
                    drawRect(ground.value)
                    drawRect(backdrop.brush(wash.value, foot.value, strength, size.height))
                }
            ) {
                BoxWithConstraints(Modifier.fillMaxSize().safeDrawingPadding()) {
                    val wide = maxWidth > maxHeight
                    val drag =
                        Modifier.draggable(
                            orientation = Orientation.Vertical,
                            state = dragState,
                            onDragStarted = { dragged = 0f },
                            onDragStopped = { velocity ->
                                if (dragged > height * 0.18f || velocity > 1200f)
                                    expansion.collapse()
                                else expansion.expand()
                            },
                        )
                    val artwork: @Composable (Modifier) -> Unit = { slot ->
                        AnimatedContent(
                            pane,
                            transitionSpec = { fadeIn() togetherWith fadeOut() },
                            modifier = slot,
                            label = "playerPane",
                        ) { shown ->
                            when {
                                shown == Pane.LYRICS && track != null && !track.served ->
                                    LyricsPane(track, Modifier.fillMaxSize())
                                else -> Cover(track, next, Modifier.fillMaxSize())
                            }
                        }
                    }
                    val header: @Composable () -> Unit = {
                        PlayerHeader(
                            track,
                            onClose = expansion::collapse,
                            modifier = drag,
                        )
                    }
                    val controls: @Composable ColumnScope.() -> Unit = {
                        Controls(
                            model,
                            playing,
                            pane = pane,
                            onLyrics = {
                                pane = if (pane == Pane.LYRICS) Pane.ARTWORK else Pane.LYRICS
                            },
                            onQueue = { queueOpen = true },
                            onZones = { zonesOpen = true },
                        )
                    }
                    if (wide) {
                        Row(Modifier.fillMaxSize().padding(horizontal = 24.dp)) {
                            Column(Modifier.weight(1f).fillMaxSize()) {
                                header()
                                artwork(
                                    Modifier.weight(1f)
                                        .fillMaxWidth()
                                        .padding(vertical = 12.dp)
                                        .then(drag)
                                )
                            }
                            Spacer(Modifier.width(32.dp))
                            Column(
                                Modifier.weight(1f).fillMaxSize(),
                                verticalArrangement = Arrangement.Center,
                            ) {
                                controls()
                            }
                        }
                    } else {
                        Column(Modifier.fillMaxSize().padding(horizontal = 24.dp)) {
                            header()
                            artwork(
                                Modifier.weight(1f)
                                    .fillMaxWidth()
                                    .padding(vertical = 16.dp)
                                    .then(if (pane == Pane.ARTWORK) drag else Modifier)
                            )
                            controls()
                        }
                    }
                }
            }
        }
        if (queueOpen) QueueSheet(model, onDismiss = { queueOpen = false })
        if (zonesOpen) ZonesSheet(onDismiss = { zonesOpen = false })
        if (sheets.sleeping) SleepTimerSheet(model, onDismiss = { sheets.sleeping = false })
    }
}

@Composable
private fun Cover(track: Track?, next: Track?, modifier: Modifier) {
    BoxWithConstraints(modifier, contentAlignment = Alignment.Center) {
        val side = minOf(maxWidth, maxHeight).coerceAtMost(COVER_AT_MOST)
        val edge = with(LocalDensity.current) { side.roundToPx() }
        rememberCover(next, edge)
        Surface(
            shape = MaterialTheme.shapes.extraLarge,
            shadowElevation = 12.dp,
            modifier = Modifier.size(side),
        ) {
            Picture(
                rememberCover(track, edge),
                Modifier.fillMaxSize(),
                shape = MaterialTheme.shapes.extraLarge,
            )
        }
    }
}

@Composable
private fun PlayerHeader(track: Track?, onClose: () -> Unit, modifier: Modifier) {
    val sheets = LocalSheets.current
    Row(
        modifier.fillMaxWidth().padding(top = 4.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        IconButton(onClick = onClose) {
            Icon(
                Icons.Rounded.KeyboardArrowDown,
                contentDescription = stringResource(R.string.player_close),
            )
        }
        Column(Modifier.weight(1f), horizontalAlignment = Alignment.CenterHorizontally) {
            Text(
                stringResource(R.string.player_now_playing),
                style = MaterialTheme.typography.labelLarge,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
            )
            if (!track?.album.isNullOrBlank()) {
                SuppliedText(
                    track.album,
                    style = MaterialTheme.typography.titleSmall,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                    textAlign = TextAlign.Center,
                )
            }
        }
        IconButton(
            onClick = { track?.let { sheets.song(it, inPlayer = true) } },
            enabled = track != null,
        ) {
            Icon(
                Icons.Rounded.MoreVert,
                contentDescription = stringResource(R.string.player_options),
            )
        }
    }
}

@Composable
private fun ColumnScope.Controls(
    model: PlayerViewModel,
    playing: Playing?,
    pane: Pane,
    onLyrics: () -> Unit,
    onQueue: () -> Unit,
    onZones: () -> Unit,
) {
    val track = playing?.track
    val resonate = LocalResonate.current
    val navigator = LocalNavigator.current
    val sheets = LocalSheets.current
    val expansion = LocalPlayerExpansion.current
    val scope = rememberCoroutineScope()
    val services by resonate.features.served.services.collectAsStateWithLifecycle()
    val titleLines = rememberTitleMaxLines()
    val goToAlbum = stringResource(R.string.player_go_to_album)
    val goToArtist = stringResource(R.string.player_go_to_artist)
    Row(verticalAlignment = Alignment.CenterVertically) {
        AnimatedContent(
            track,
            transitionSpec = { fadeIn() togetherWith fadeOut() },
            contentKey = { it?.rowKey },
            modifier = Modifier.weight(1f),
            label = "playerTitles",
        ) { shown ->
            Column(Modifier.fillMaxWidth()) {
                SuppliedText(
                    shown?.shownTitle.orEmpty(),
                    style = MaterialTheme.typography.headlineSmall,
                    maxLines = titleLines,
                    overflow = TextOverflow.Ellipsis,
                    modifier =
                        Modifier.fillMaxWidth()
                            .clickable(
                                enabled =
                                    shown != null && !shown.served && shown.album.isNotBlank(),
                                role = Role.Button,
                                onClickLabel = goToAlbum,
                            ) {
                                shown?.let {
                                    expansion.collapse()
                                    navigator.openAlbumOf(it)
                                }
                            }
                            .then(if (titleLines == 1) Modifier.basicMarquee() else Modifier),
                )
                SuppliedText(
                    shown?.shownArtist.orEmpty(),
                    style = MaterialTheme.typography.titleMedium,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                    maxLines = titleLines,
                    overflow = TextOverflow.Ellipsis,
                    modifier =
                        Modifier.fillMaxWidth()
                            .clickable(
                                enabled = shown != null && !shown.served,
                                role = Role.Button,
                                onClickLabel = goToArtist,
                            ) {
                                shown?.let {
                                    expansion.collapse()
                                    navigator.openArtistOf(it)
                                }
                            },
                )
            }
        }
        if (track != null && track.served) {
            ExploreDownloadButton(track.uri)
        }
        val favourite = track?.favourite == true
        IconToggleButton(
            checked = favourite,
            onCheckedChange = { enabled ->
                track?.let { resonate.favourite(it, enabled, sheets, scope) }
            },
            enabled = track != null && (!track.served || services.marksFavouritesOf(track)),
        ) {
            Icon(
                if (favourite) Icons.Rounded.Favorite else Icons.Rounded.FavoriteBorder,
                contentDescription =
                    stringResource(
                        if (favourite) R.string.player_favourite_remove
                        else R.string.player_favourite_add
                    ),
                tint =
                    if (favourite) MaterialTheme.colorScheme.primary
                    else MaterialTheme.colorScheme.onSurfaceVariant,
            )
        }
    }
    Spacer(Modifier.height(12.dp))
    Scrubber(model, playing)
    Spacer(Modifier.height(8.dp))
    Transport(model, playing)
    Spacer(Modifier.height(16.dp))
    Volume(model, playing)
    Spacer(Modifier.height(8.dp))
    PlayerActions(model, pane == Pane.LYRICS, playing, onLyrics, onQueue, onZones)
    Spacer(Modifier.height(8.dp))
}

@Composable
private fun Scrubber(model: PlayerViewModel, playing: Playing?) {
    val position = model.position.collectAsStateWithLifecycle()
    val duration = playing?.durationMs ?: 0L
    val song = playing?.track?.queueId ?: playing?.track?.id
    val draft = remember(song) { mutableStateOf<Float?>(null) }
    val end = duration.coerceAtLeast(1L).toFloat()
    val shown =
        remember(position, draft, end) {
            derivedStateOf { (draft.value ?: position.value.toFloat()).coerceIn(0f, end) }
        }
    val band = remember(playing?.looped, duration) { Looping.band(playing?.looped, duration) }
    val words = words()
    val path = playing?.signalPath
    val line = path?.let { SignalWords.compact(words, it) } ?: playing?.track?.quality.orEmpty()
    var tracing by rememberSaveable { mutableStateOf(false) }
    LeftToRight {
        ScrubberSlider(model, song, duration, shown, band) { draft.value = it }
        ScrubberTimes(
            SignalLine(
                text = line,
                icon = path?.let { SignalWords.icon(it.route) } ?: Icons.Rounded.GraphicEq,
                described = path?.let { SignalWords.described(words, it) },
            ),
            duration,
            shown,
            onOpen = path?.let { { tracing = true } },
        )
    }
    if (tracing) SignalPathSheet(model, onDismiss = { tracing = false })
}

private class SignalLine(val text: String, val icon: ImageVector, val described: String?)

@Composable
private fun ScrubberSlider(
    model: PlayerViewModel,
    song: ULong?,
    duration: Long,
    shown: State<Float>,
    band: LoopBand?,
    onDraft: (Float?) -> Unit,
) {
    val heard by rememberUpdatedState(song)
    val words = words()
    val progress = stringResource(R.string.player_song_progress)
    val skips = remember(model, words, duration) { model.skipActions(words, duration) }
    key(song) {
        CommitSlider(
            value = shown,
            onCommit = { if (song == heard) model.seek(it.toLong()) },
            onDraft = onDraft,
            range = 0f..duration.coerceAtLeast(1L).toFloat(),
            enabled = duration > 0,
            modifier = Modifier.fillMaxWidth().semantics { contentDescription = progress },
            trackHeight = 4.dp,
            stateText = {
                words.string(R.string.player_position_of, clock(it.toLong()), clock(duration))
            },
            skips = skips,
            band = band,
        )
    }
}

private class BackdropWash {
    private var top = Color.Unspecified
    private var bottom = Color.Unspecified
    private var alpha = -1f
    private var height = -1f
    private var cached: Brush? = null

    fun brush(wash: Color, foot: Color, strength: Float, span: Float): Brush {
        val existing = cached
        if (existing != null && top == wash && bottom == foot && alpha == strength && height == span) {
            return existing
        }
        val built =
            Brush.verticalGradient(
                0f to wash.copy(alpha = strength),
                0.55f to foot,
                1f to foot,
                endY = span,
            )
        top = wash
        bottom = foot
        alpha = strength
        height = span
        cached = built
        return built
    }
}

private data class ClockSeconds(val elapsed: Long, val remaining: Long) {
    companion object {
        fun of(shownMs: Long, durationMs: Long) =
            ClockSeconds(shownMs / 1000, (durationMs - shownMs).coerceAtLeast(0) / 1000)
    }
}

@Composable
private fun ScrubberTimes(
    line: SignalLine,
    duration: Long,
    shown: State<Float>,
    onOpen: (() -> Unit)?,
) {
    val seconds by
        remember(shown, duration) {
            derivedStateOf { ClockSeconds.of(shown.value.toLong(), duration) }
        }
    val times = MaterialTheme.typography.labelMedium
    Row(verticalAlignment = Alignment.CenterVertically) {
        Text(
            clock(seconds.elapsed * 1000),
            style = times,
            color = MaterialTheme.colorScheme.onSurfaceVariant,
        )
        Box(Modifier.weight(1f), contentAlignment = Alignment.Center) {
            if (line.text.isNotEmpty()) {
                val chip: @Composable () -> Unit = {
                    Row(
                        Modifier.padding(horizontal = 10.dp, vertical = 4.dp),
                        verticalAlignment = Alignment.CenterVertically,
                    ) {
                        Icon(line.icon, null, modifier = Modifier.size(14.dp))
                        Spacer(Modifier.width(6.dp))
                        Text(
                            line.text,
                            style = MaterialTheme.typography.labelSmall,
                            maxLines = 1,
                            overflow = TextOverflow.Ellipsis,
                        )
                    }
                }
                if (onOpen == null) {
                    Surface(
                        color = MaterialTheme.colorScheme.secondaryContainer,
                        shape = RoundedCornerShape(50),
                        content = chip,
                    )
                } else {
                    Surface(
                        onClick = onOpen,
                        color = MaterialTheme.colorScheme.secondaryContainer,
                        shape = RoundedCornerShape(50),
                        modifier =
                            Modifier.testTag("signal-path").semantics {
                                line.described?.let { contentDescription = it }
                            },
                        content = chip,
                    )
                }
            }
        }
        Text(
            "-" + clock(seconds.remaining * 1000),
            style = times,
            color = MaterialTheme.colorScheme.onSurfaceVariant,
        )
    }
}

@Composable
private fun Transport(model: PlayerViewModel, playing: Playing?) {
    val active = playing?.active == true
    val corner by animateDpAsState(if (active) 20.dp else 32.dp, label = "playShape")
    LeftToRight { TransportButtons(model, playing, active, corner) }
}

@Composable
private fun TransportButtons(
    model: PlayerViewModel,
    playing: Playing?,
    active: Boolean,
    corner: Dp,
) {
    Row(
        Modifier.fillMaxWidth(),
        horizontalArrangement = Arrangement.SpaceBetween,
        verticalAlignment = Alignment.CenterVertically,
    ) {
        IconToggleButton(
            checked = playing?.shuffle == true,
            onCheckedChange = model::shuffle,
            colors =
                IconButtonDefaults.iconToggleButtonColors(
                    checkedContentColor = MaterialTheme.colorScheme.primary
                ),
        ) {
            Icon(
                Icons.Rounded.Shuffle,
                contentDescription = stringResource(R.string.player_shuffle),
            )
        }
        IconButton(onClick = model::previous, modifier = Modifier.size(56.dp)) {
            Icon(
                Icons.Rounded.SkipPrevious,
                contentDescription = stringResource(R.string.player_previous),
                modifier = Modifier.size(32.dp),
            )
        }
        FilledIconButton(
            onClick = model::toggle,
            shape = RoundedCornerShape(corner),
            modifier = Modifier.size(width = 72.dp, height = 64.dp).testTag("play-pause"),
        ) {
            Icon(
                if (active) Icons.Rounded.Pause else Icons.Rounded.PlayArrow,
                contentDescription =
                    stringResource(if (active) R.string.player_pause else R.string.player_play),
                modifier = Modifier.size(32.dp),
            )
        }
        IconButton(onClick = model::next, modifier = Modifier.size(56.dp)) {
            Icon(
                Icons.Rounded.SkipNext,
                contentDescription = stringResource(R.string.player_next),
                modifier = Modifier.size(32.dp),
            )
        }
        val repeat = playing?.repeat ?: Repeat.OFF
        IconToggleButton(
            checked = repeat != Repeat.OFF,
            onCheckedChange = {
                model.repeat(
                    when (repeat) {
                        Repeat.OFF -> Repeat.ALL
                        Repeat.ALL -> Repeat.ONE
                        Repeat.ONE -> Repeat.OFF
                    }
                )
            },
            colors =
                IconButtonDefaults.iconToggleButtonColors(
                    checkedContentColor = MaterialTheme.colorScheme.primary
                ),
        ) {
            Icon(
                if (repeat == Repeat.ONE) Icons.Rounded.RepeatOne else Icons.Rounded.Repeat,
                contentDescription =
                    stringResource(
                        when (repeat) {
                            Repeat.OFF -> R.string.player_repeat_off
                            Repeat.ALL -> R.string.player_repeat_all
                            Repeat.ONE -> R.string.player_repeat_one
                        }
                    ),
            )
        }
    }
}

@Composable
private fun Volume(model: PlayerViewModel, playing: Playing?) {
    val words = words()
    val volume = stringResource(R.string.player_volume)
    Row(verticalAlignment = Alignment.CenterVertically) {
        Icon(
            Icons.AutoMirrored.Rounded.VolumeDown,
            null,
            tint = MaterialTheme.colorScheme.onSurfaceVariant,
            modifier = Modifier.size(20.dp),
        )
        CommitSlider(
            value = playing?.volume ?: 1f,
            onCommit = model::volume,
            modifier =
                Modifier.weight(1f).padding(horizontal = 8.dp).semantics {
                    contentDescription = volume
                },
            trackHeight = 4.dp,
            stateText = {
                val percent = (it * 100).roundToInt()
                words.plural(R.plurals.player_percent, percent, percent)
            },
        )
        Icon(
            Icons.AutoMirrored.Rounded.VolumeUp,
            null,
            tint = MaterialTheme.colorScheme.onSurfaceVariant,
            modifier = Modifier.size(20.dp),
        )
    }
}

@OptIn(ExperimentalLayoutApi::class)
@Composable
internal fun PlayerActions(
    model: PlayerViewModel,
    lyricsShown: Boolean,
    playing: Playing?,
    onLyrics: () -> Unit,
    onQueue: () -> Unit,
    onZones: () -> Unit,
) {
    val sheets = LocalSheets.current
    val remaining by model.sleepRemaining.collectAsStateWithLifecycle()
    val zones by LocalResonate.current.features.zones.listed.collectAsStateWithLifecycle()
    val zoneShown = zones.firstOrNull { it.shown }?.name?.takeIf { zones.size > 1 }
    val large = rememberLargeText()
    val zonesLabel = zoneShown ?: stringResource(R.string.player_zones)
    val sleepLabel = remaining?.let { clock(it) } ?: stringResource(R.string.player_sleep)
    val pace = playing?.pace ?: Pace.NORMAL
    val paceLabel = speedReading(pace.chosen)
    var pacing by rememberSaveable { mutableStateOf(false) }
    val words = words()
    val looped = playing?.looped
    val marksLabel = looped?.let { Looping.span(it, words) } ?: stringResource(R.string.player_marks)
    var marking by rememberSaveable { mutableStateOf(false) }
    FlowRow(
        Modifier.fillMaxWidth(),
        horizontalArrangement = Arrangement.spacedBy(8.dp, Alignment.CenterHorizontally),
        verticalArrangement = Arrangement.spacedBy(8.dp),
        maxItemsInEachRow = if (large) 2 else Int.MAX_VALUE,
    ) {
        ActionToggle(
            Icons.Rounded.Lyrics,
            stringResource(R.string.player_lyrics),
            lyricsShown,
            onLyrics,
            enabled = playing?.track?.served != true,
        )
        ActionToggle(
            Icons.AutoMirrored.Rounded.QueueMusic,
            stringResource(R.string.player_queue),
            false,
            onQueue,
        )
        ActionToggle(
            Icons.Rounded.Speaker,
            zonesLabel,
            false,
            onZones,
            description =
                zoneShown?.let { stringResource(R.string.player_zones_shown, it) }
                    ?: stringResource(R.string.player_zones),
        )
        ActionToggle(
            Icons.Rounded.Speed,
            paceLabel,
            pace.moved,
            { pacing = true },
            modifier = Modifier.testTag("player-speed"),
            description =
                pace.held?.let { stringResource(Pacing.heldBy(it)) }
                    ?: stringResource(R.string.player_speed_described, paceLabel),
        )
        ActionToggle(
            Icons.Rounded.Bookmarks,
            marksLabel,
            looped != null,
            { marking = true },
            modifier = Modifier.testTag("player-marks"),
            description =
                looped?.let { stringResource(R.string.player_marks_looped, Looping.reading(it, words())) }
                    ?: stringResource(R.string.player_marks_described),
        )
        if (playing?.sleep != null) {
            ActionToggle(
                Icons.Rounded.Bedtime,
                sleepLabel,
                true,
                { sheets.sleeping = true },
                description = stringResource(R.string.player_sleep_timer),
            )
        }
    }
    if (pacing) SpeedSheet(model, onDismiss = { pacing = false })
    if (marking) MarksSheet(model, onDismiss = { marking = false })
}

@Composable
private fun actionLabelStyle() =
    MaterialTheme.typography.labelLarge.copy(fontFeatureSettings = "tnum")

@Composable
private fun ActionToggle(
    icon: ImageVector,
    label: String,
    checked: Boolean,
    onClick: () -> Unit,
    modifier: Modifier = Modifier,
    description: String = label,
    enabled: Boolean = true,
) {
    ToggleButton(
        checked = checked,
        onCheckedChange = { onClick() },
        enabled = enabled,
        colors = FilledTonalToggleButtonDefaults.colors(),
        contentPadding = PaddingValues(horizontal = ACTION_SIDE_PADDING, vertical = 8.dp),
        modifier = modifier.widthIn(min = 48.dp).semantics { contentDescription = description },
    ) {
        Icon(icon, null, modifier = Modifier.size(ACTION_ICON))
        Spacer(Modifier.width(ACTION_ICON_GAP))
        Text(label, maxLines = 1, overflow = TextOverflow.Ellipsis, style = actionLabelStyle())
    }
}

private val ACTION_SIDE_PADDING: Dp = 16.dp

private val ACTION_ICON: Dp = 18.dp

private val ACTION_ICON_GAP: Dp = 8.dp

private val COVER_AT_MOST: Dp = 520.dp

private const val SEED_SAMPLE_EDGE = 96

private val GROUND_GLIDES = tween<Color>(durationMillis = 450, easing = LinearOutSlowInEasing)

private const val BACK_PEEK = 0.2f
