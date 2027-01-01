package org.resonate.android.ui.player

import androidx.activity.compose.PredictiveBackHandler
import androidx.compose.animation.AnimatedContent
import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.animateColorAsState
import androidx.compose.animation.core.LinearOutSlowInEasing
import androidx.compose.animation.core.tween
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.togetherWith
import androidx.compose.foundation.background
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
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.asPaddingValues
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawing
import androidx.compose.foundation.layout.safeDrawingPadding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.wrapContentHeight
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.text.TextAutoSize
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.rounded.QueueMusic
import androidx.compose.material.icons.automirrored.rounded.VolumeDown
import androidx.compose.material.icons.automirrored.rounded.VolumeUp
import androidx.compose.material.icons.rounded.Bedtime
import androidx.compose.material.icons.rounded.Favorite
import androidx.compose.material.icons.rounded.FavoriteBorder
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
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.FilledIconButton
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.IconButtonDefaults
import androidx.compose.material3.IconToggleButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.MutableState
import androidx.compose.runtime.SideEffect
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
import androidx.compose.ui.graphics.RectangleShape
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.layout.onSizeChanged
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalWindowInfo
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.paneTitle
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import kotlin.coroutines.cancellation.CancellationException
import kotlin.math.roundToInt
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.launch
import org.resonate.android.Appearance
import org.resonate.android.LoopBand
import org.resonate.android.Looping
import org.resonate.android.R
import org.resonate.android.marksFavouritesOf
import org.resonate.android.nativecore.Track
import org.resonate.android.rowKey
import org.resonate.android.served
import org.resonate.android.ui.LocalResonate
import org.resonate.android.ui.Repeat
import org.resonate.android.ui.Resonate
import org.resonate.android.ui.clock
import org.resonate.android.ui.components.CommitSlider
import org.resonate.android.ui.components.LeftToRight
import org.resonate.android.ui.components.LiveMark
import org.resonate.android.ui.components.LocalSheets
import org.resonate.android.ui.components.OverTheCover
import org.resonate.android.ui.components.Picture
import org.resonate.android.ui.components.PlayerCover
import org.resonate.android.ui.components.Sheets
import org.resonate.android.ui.components.SleeveType
import org.resonate.android.ui.components.SuppliedText
import org.resonate.android.ui.components.dissolvingAtItsFoot
import org.resonate.android.ui.components.favourite
import org.resonate.android.ui.components.openAlbumOf
import org.resonate.android.ui.components.openArtistOf
import org.resonate.android.ui.components.rememberCover
import org.resonate.android.ui.components.rememberLargeText
import org.resonate.android.ui.components.rememberTitleMaxLines
import org.resonate.android.ui.library.ExploreDownloadButton
import org.resonate.android.ui.navigation.LocalNavigator
import org.resonate.android.ui.navigation.Navigator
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

data class NowPlayingState(
    val playing: Playing?,
    val next: Track?,
    val appearance: Appearance,
    val sleepRemainingMs: Long?,
    val zoneShown: String?,
    val favouriteAllowed: Boolean,
)

interface PlayerPresses {
    fun toggle()

    fun previous()

    fun next()

    fun seek(positionMs: Long)

    fun skipBy(deltaMs: Long, durationMs: Long)

    fun shuffle(enabled: Boolean)

    fun repeat(mode: Repeat)

    fun volume(value: Float)

    fun favourite(track: Track, enabled: Boolean)

    fun openAlbum(track: Track)

    fun openArtist(track: Track)

    fun options(track: Track)

    fun queue()

    fun zones()

    fun signalPath()

    fun sleep()
}

private class PlayerSheetsOpen(
    val queue: MutableState<Boolean>,
    val zones: MutableState<Boolean>,
    val signalPath: MutableState<Boolean>,
)

private class ModelPresses(
    private val model: PlayerViewModel,
    private val resonate: Resonate,
    private val navigator: Navigator,
    private val sheets: Sheets,
    private val scope: CoroutineScope,
    private val expansion: PlayerExpansion,
    private val open: PlayerSheetsOpen,
) : PlayerPresses {
    override fun toggle() = model.toggle()

    override fun previous() = model.previous()

    override fun next() = model.next()

    override fun seek(positionMs: Long) = model.seek(positionMs)

    override fun skipBy(deltaMs: Long, durationMs: Long) = model.skipBy(deltaMs, durationMs)

    override fun shuffle(enabled: Boolean) = model.shuffle(enabled)

    override fun repeat(mode: Repeat) = model.repeat(mode)

    override fun volume(value: Float) = model.volume(value)

    override fun favourite(track: Track, enabled: Boolean) =
        resonate.favourite(track, enabled, sheets, scope)

    override fun openAlbum(track: Track) {
        expansion.collapse()
        navigator.openAlbumOf(track)
    }

    override fun openArtist(track: Track) {
        expansion.collapse()
        navigator.openArtistOf(track)
    }

    override fun options(track: Track) = sheets.song(track, inPlayer = true)

    override fun queue() {
        open.queue.value = true
    }

    override fun zones() {
        open.zones.value = true
    }

    override fun signalPath() {
        open.signalPath.value = true
    }

    override fun sleep() {
        sheets.sleeping = true
    }
}

@Composable
fun NowPlaying(model: PlayerViewModel, expansion: PlayerExpansion) {
    val resonate = LocalResonate.current
    val navigator = LocalNavigator.current
    val sheets = LocalSheets.current
    val scope = rememberCoroutineScope()
    val playing by model.playing.collectAsStateWithLifecycle()
    val next by model.nextTrack.collectAsStateWithLifecycle()
    val remaining by model.sleepRemaining.collectAsStateWithLifecycle()
    val position = model.position.collectAsStateWithLifecycle()
    val appearance by resonate.features.appearance.appearance.collectAsStateWithLifecycle()
    val services by resonate.features.served.services.collectAsStateWithLifecycle()
    val zones by resonate.features.zones.listed.collectAsStateWithLifecycle()
    val open =
        PlayerSheetsOpen(
            queue = rememberSaveable { mutableStateOf(false) },
            zones = rememberSaveable { mutableStateOf(false) },
            signalPath = rememberSaveable { mutableStateOf(false) },
        )
    val presses =
        remember(model, resonate, navigator, sheets, scope, expansion) {
            ModelPresses(model, resonate, navigator, sheets, scope, expansion, open)
        }
    val track = playing?.track
    val keyboard = remember { FocusRequester() }
    LaunchedEffect(Unit) { runCatching { keyboard.requestFocus() } }
    NowPlayingScreen(
        NowPlayingState(
            playing = playing,
            next = next,
            appearance = appearance,
            sleepRemainingMs = remaining,
            zoneShown = zones.firstOrNull { it.shown }?.name?.takeIf { zones.size > 1 },
            favouriteAllowed =
                track != null && (!track.served || services.marksFavouritesOf(track)),
        ),
        position = position,
        presses = presses,
        expansion = expansion,
        modifier =
            Modifier.focusRequester(keyboard)
                .playerKeys(model) { playing?.seekableMs ?: 0L }
                .focusable(),
        lyrics = { shown, slot -> LyricsPane(shown, slot) },
        servedDownload = { uri -> ExploreDownloadButton(uri) },
    ) {
        if (open.queue.value) QueueSheet(model, onDismiss = { open.queue.value = false })
        if (open.zones.value) ZonesSheet(onDismiss = { open.zones.value = false })
        if (sheets.sleeping) SleepTimerSheet(model, onDismiss = { sheets.sleeping = false })
        if (sheets.pacing) SpeedSheet(model, onDismiss = { sheets.pacing = false })
        if (sheets.marking) MarksSheet(model, onDismiss = { sheets.marking = false })
        if (open.signalPath.value) {
            SignalPathSheet(model, onDismiss = { open.signalPath.value = false })
        }
    }
}

@Composable
fun NowPlayingScreen(
    state: NowPlayingState,
    position: State<Long>,
    presses: PlayerPresses,
    expansion: PlayerExpansion,
    lyrics: @Composable (Track, Modifier) -> Unit,
    servedDownload: @Composable (String) -> Unit,
    modifier: Modifier = Modifier,
    showLyricsInitially: Boolean = false,
    sheetsOver: @Composable () -> Unit,
) {
    val playing = state.playing
    val track = playing?.track
    val chosenStrength = state.appearance.backgroundStrength
    val strength = if (LocalContrastLevel.current >= HIGH_CONTRAST) 0f else chosenStrength
    val scope = rememberCoroutineScope()
    var height by remember { mutableFloatStateOf(1f) }
    var dragged by remember { mutableFloatStateOf(0f) }
    val sheets = LocalSheets.current
    var pane by rememberSaveable { mutableStateOf(if (showLyricsInitially) Pane.LYRICS else Pane.ARTWORK) }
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
    val next = state.next
    rememberSchemeOf(rememberSeedOf(rememberCover(next, SEED_SAMPLE_EDGE)))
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
        val intensity = state.appearance.nowPlayingIntensity
        val top =
            remember(scheme.primaryContainer, intensity, dark) {
                PlayerTone.top(scheme.primaryContainer, intensity, dark)
            }
        val ground = animateColorAsState(scheme.surface, GROUND_GLIDES, label = "playerGround")
        val wash = animateColorAsState(top, GROUND_GLIDES, label = "playerWash")
        val foot = animateColorAsState(base, GROUND_GLIDES, label = "playerFoot")
        val nowPlaying = stringResource(R.string.player_now_playing)
        Surface(
            color = Color.Transparent,
            contentColor = scheme.onSurface,
            modifier =
                modifier
                    .fillMaxSize()
                    .onSizeChanged { height = it.height.toFloat().coerceAtLeast(1f) }
                    .graphicsLayer {
                        val shown = expansion.progress.value
                        translationY = (1f - shown) * size.height
                        alpha = (shown * 3f).coerceAtMost(1f)
                    }
                    .semantics { paneTitle = nowPlaying }
                    .testTag("now-playing"),
        ) {
            val backdrop = remember { BackdropWash() }
            Box(
                Modifier.fillMaxSize().drawBehind {
                    drawRect(ground.value)
                    drawRect(backdrop.brush(wash.value, foot.value, strength, size.height))
                }
            ) {
                val screen = with(LocalDensity.current) { LocalWindowInfo.current.containerSize.width.toDp() }
                val topInset = WindowInsets.safeDrawing.asPaddingValues().calculateTopPadding()
                val largeText = rememberLargeText()
                var room by remember { mutableStateOf(0.dp) }
                val bleeds =
                    !largeText && pane == Pane.ARTWORK && PlayerCover.bleeds(screen, room, topInset)
                val bledHeight = PlayerCover.height(screen, room, topInset)
                AnimatedVisibility(bleeds, enter = fadeIn(), exit = fadeOut()) {
                    BledCover(track, next, screen, bledHeight, ground.value)
                }
                BoxWithConstraints(Modifier.fillMaxSize().safeDrawingPadding()) {
                    SideEffect { room = maxHeight }
                    val wide = maxWidth > maxHeight && maxWidth >= TWO_PANES_FROM
                    val short = maxHeight < SHORT_PLAYER_BELOW
                    val controlsHeight = maxHeight * CONTROLS_SHARE
                    val controlsScroll = rememberScrollState()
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
                                    lyrics(track, Modifier.fillMaxSize())
                                else -> Cover(track, next, Modifier.fillMaxSize())
                            }
                        }
                    }
                    val header: @Composable () -> Unit = {
                        PlayerHeader(
                            track,
                            onClose = expansion::collapse,
                            onOptions = presses::options,
                            modifier = drag,
                            overCover = bleeds,
                        )
                    }
                    val roomForLyrics = !wide && pane == Pane.LYRICS
                    val controls: @Composable ColumnScope.(Boolean) -> Unit = { spread ->
                        Controls(
                            state,
                            position,
                            presses,
                            pane = pane,
                            short = short,
                            roomForLyrics = roomForLyrics,
                            spread = spread,
                            onLyrics = {
                                pane = if (pane == Pane.LYRICS) Pane.ARTWORK else Pane.LYRICS
                            },
                            servedDownload = servedDownload,
                        )
                    }
                    if (wide) {
                        Row(Modifier.fillMaxSize().padding(horizontal = 24.dp)) {
                            Column(Modifier.weight(if (short) 2f else 1f).fillMaxSize()) {
                                header()
                                artwork(
                                    Modifier.weight(1f)
                                        .fillMaxWidth()
                                        .padding(vertical = 12.dp)
                                        .then(if (pane == Pane.ARTWORK) drag else Modifier)
                                )
                            }
                            Spacer(Modifier.width(32.dp))
                            Column(
                                Modifier.weight(if (short) 3f else 1f)
                                    .fillMaxSize()
                                    .wrapContentHeight()
                                    .verticalScroll(controlsScroll)
                            ) {
                                controls(false)
                            }
                        }
                    } else if (bleeds) {
                        Box(Modifier.fillMaxSize()) {
                            Spacer(Modifier.fillMaxWidth().height(PlayerCover.room(bledHeight, topInset)).then(drag))
                            Column(
                                Modifier.fillMaxSize()
                                    .padding(top = PlayerCover.room(bledHeight, topInset))
                                    .padding(horizontal = 24.dp)
                            ) {
                                controls(true)
                            }
                            header()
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
                            Column(
                                Modifier.fillMaxWidth()
                                    .heightIn(max = controlsHeight)
                                    .verticalScroll(controlsScroll)
                            ) {
                                controls(false)
                            }
                        }
                    }
                }
            }
        }
        sheetsOver()
    }
}

@Composable
private fun BledCover(track: Track?, next: Track?, width: Dp, height: Dp, veil: Color) {
    val edge = with(LocalDensity.current) { height.roundToPx() }
    rememberCover(next, edge)
    Box(Modifier.size(width, height).dissolvingAtItsFoot(PlayerCover.WHOLE_UNTIL, 1f).testTag("bled-cover")) {
        Picture(rememberCover(track, edge), Modifier.fillMaxSize(), shape = RectangleShape)
        Box(
            Modifier.fillMaxWidth()
                .height(width * PlayerCover.VEILED_UNTIL)
                .background(
                    Brush.verticalGradient(
                        listOf(veil.copy(alpha = PlayerCover.TOP_VEIL), veil.copy(alpha = 0f))
                    )
                )
        )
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
private fun PlayerHeader(
    track: Track?,
    onClose: () -> Unit,
    onOptions: (Track) -> Unit,
    modifier: Modifier,
    overCover: Boolean,
) {
    val outset = if (overCover) 0.dp else ICON_INSET
    Row(
        modifier.fillMaxWidth().padding(top = 4.dp).then(if (overCover) Modifier.padding(horizontal = 8.dp) else Modifier),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        OverTheCover(overCover) {
            IconButton(onClick = onClose, modifier = Modifier.offset(x = -outset)) {
                Icon(
                    Icons.Rounded.KeyboardArrowDown,
                    contentDescription = stringResource(R.string.player_close),
                )
            }
        }
        if (overCover) Spacer(Modifier.weight(1f)) else HeaderWords(track, Modifier.weight(1f))
        OverTheCover(overCover) {
            IconButton(
                onClick = { track?.let(onOptions) },
                enabled = track != null,
                modifier = Modifier.offset(x = outset),
            ) {
                Icon(
                    Icons.Rounded.MoreVert,
                    contentDescription = stringResource(R.string.player_options),
                )
            }
        }
    }
}

@Composable
private fun HeaderWords(track: Track?, modifier: Modifier) {
    Column(modifier, horizontalAlignment = Alignment.CenterHorizontally) {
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
}

@Composable
private fun ColumnScope.Controls(
    state: NowPlayingState,
    position: State<Long>,
    presses: PlayerPresses,
    pane: Pane,
    short: Boolean,
    roomForLyrics: Boolean,
    spread: Boolean,
    onLyrics: () -> Unit,
    servedDownload: @Composable (String) -> Unit,
) {
    val playing = state.playing
    val track = playing?.track
    val titleLines = rememberTitleMaxLines().coerceAtMost(2)
    val compact = short || roomForLyrics || rememberLargeText()
    val goToAlbum = stringResource(R.string.player_go_to_album)
    val goToArtist = stringResource(R.string.player_go_to_artist)
    val nothingPlaying = stringResource(R.string.driven_nothing_playing)
    if (spread) Spacer(Modifier.weight(SPARE_ABOVE_THE_TITLES))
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
                    shown?.shownTitle ?: nothingPlaying,
                    style =
                        MaterialTheme.typography.headlineSmall.copy(
                            fontWeight = FontWeight.ExtraBold,
                            letterSpacing = TITLE_TRACKING,
                        ),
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
                                shown?.let(presses::openAlbum)
                            }
                            .then(if (titleLines == 1) Modifier.basicMarquee() else Modifier),
                )
                SuppliedText(
                    shown?.let { if (it.live) it.artist else it.shownArtist }.orEmpty(),
                    style = MaterialTheme.typography.titleMedium,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                    modifier =
                        Modifier.fillMaxWidth()
                            .clickable(
                                enabled = shown != null && !shown.served,
                                role = Role.Button,
                                onClickLabel = goToArtist,
                            ) {
                                shown?.let(presses::openArtist)
                            },
                )
            }
        }
        if (track != null && track.served && playing?.live != true) {
            servedDownload(track.uri)
        }
        val favourite = track?.favourite == true
        if (track != null) {
            IconToggleButton(
                checked = favourite,
                onCheckedChange = { enabled -> track?.let { presses.favourite(it, enabled) } },
                enabled = state.favouriteAllowed,
                modifier = Modifier.offset(x = ICON_INSET),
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
    }
    Between(spread, if (compact) 0.dp else 4.dp)
    if (playing?.live == true || playing?.seekable == false) Unscrubbed(presses, playing, position)
    else Scrubber(presses, playing, position)
    Between(spread, 0.dp)
    Transport(presses, playing)
    Between(spread, if (short) 0.dp else if (compact) 4.dp else 8.dp)
    if (!roomForLyrics) {
        Volume(presses, playing)
        Between(spread, 4.dp)
    }
    PlayerActions(state, presses, pane == Pane.LYRICS, onLyrics)
    Between(spread, 8.dp)
}

@Composable
private fun ColumnScope.Between(spread: Boolean, atLeast: Dp) {
    if (atLeast > 0.dp) Spacer(Modifier.height(atLeast))
    if (spread) Spacer(Modifier.weight(1f))
}

@Composable
private fun Scrubber(presses: PlayerPresses, playing: Playing?, position: State<Long>) {
    val duration = playing?.durationMs ?: 0L
    val song = playing?.track?.queueId ?: playing?.track?.id
    val draft = remember(song) { mutableStateOf<Float?>(null) }
    val end = duration.coerceAtLeast(1L).toFloat()
    val shown =
        remember(position, draft, end) {
            derivedStateOf { (draft.value ?: position.value.toFloat()).coerceIn(0f, end) }
        }
    val band = remember(playing?.looped, duration) { Looping.band(playing?.looped, duration) }
    LeftToRight {
        ScrubberSlider(presses, song, duration, shown, band) { draft.value = it }
        ScrubberTimes(
            signalLine(playing),
            duration,
            shown,
            onOpen = playing?.signalPath?.let { presses::signalPath },
        )
    }
}

@Composable
private fun Unscrubbed(presses: PlayerPresses, playing: Playing, position: State<Long>) {
    val seconds by remember(position) { derivedStateOf { position.value / 1000 } }
    val line = signalLine(playing)
    Column(
        Modifier.fillMaxWidth().padding(top = 8.dp).testTag("unscrubbed"),
        horizontalAlignment = Alignment.CenterHorizontally,
    ) {
        if (playing.live) LiveMark()
        else
            Text(
                clock(seconds * 1000),
                style = MaterialTheme.typography.labelMedium.copy(fontFeatureSettings = "tnum"),
                color = MaterialTheme.colorScheme.onSurfaceVariant,
            )
        Spacer(Modifier.height(4.dp))
        if (line.text.isNotEmpty()) {
            SpecLine(line, rememberLargeText(), playing.signalPath?.let { presses::signalPath })
        }
    }
}

private class SignalLine(val text: String, val described: String?)

@Composable
private fun signalLine(playing: Playing?): SignalLine {
    val words = words()
    val path = playing?.signalPath
    return SignalLine(
        text = path?.let { SignalWords.compact(words, it) } ?: playing?.track?.quality.orEmpty(),
        described = path?.let { SignalWords.described(words, it) },
    )
}

@Composable
private fun ScrubberSlider(
    presses: PlayerPresses,
    song: ULong?,
    duration: Long,
    shown: State<Float>,
    band: LoopBand?,
    onDraft: (Float?) -> Unit,
) {
    val heard by rememberUpdatedState(song)
    val words = words()
    val progress = stringResource(R.string.player_song_progress)
    val skips =
        remember(presses, words, duration) {
            skipActions(words) { delta -> presses.skipBy(delta, duration) }
        }
    key(song) {
        CommitSlider(
            value = shown,
            onCommit = { if (song == heard) presses.seek(it.toLong()) },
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

private fun remainingReading(seconds: Long): String =
    if (seconds == 0L) clock(0L) else "-" + clock(seconds * 1000)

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
    val times = MaterialTheme.typography.labelMedium.copy(fontFeatureSettings = "tnum")
    val large = rememberLargeText()
    Column(
        Modifier.offset(y = -TIMES_RISE),
        horizontalAlignment = Alignment.CenterHorizontally,
    ) {
        Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.SpaceBetween) {
            Text(
                clock(seconds.elapsed * 1000),
                style = times,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
            )
            if (line.text.isNotEmpty() && !large) {
                SpecLine(line, false, onOpen, Modifier.weight(1f).padding(horizontal = 8.dp))
            }
            Text(
                remainingReading(seconds.remaining),
                style = times,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
            )
        }
        if (line.text.isNotEmpty() && large) SpecLine(line, true, onOpen)
    }
}

@Composable
private fun SpecLine(line: SignalLine, large: Boolean, onOpen: (() -> Unit)?, modifier: Modifier = Modifier) {
    val opens =
        if (onOpen == null) Modifier
        else
            Modifier.clickable(role = Role.Button, onClick = onOpen)
                .testTag("signal-path")
                .semantics { line.described?.let { contentDescription = it } }
    Box(modifier.then(opens).heightIn(min = SPEC_TOUCH), contentAlignment = Alignment.TopCenter) {
        Text(
            line.text,
            style = SleeveType.spec(),
            autoSize = if (large) null else TextAutoSize.StepBased(SPEC_AT_LEAST, SPEC_AT_MOST, SPEC_STEP),
            color = MaterialTheme.colorScheme.onSurfaceVariant,
            textAlign = TextAlign.Center,
            maxLines = if (large) 3 else 1,
            overflow = TextOverflow.Ellipsis,
        )
    }
}

@Composable
private fun Transport(presses: PlayerPresses, playing: Playing?) {
    val active = playing?.active == true
    LeftToRight { TransportButtons(presses, playing, active) }
}

@Composable
private fun TransportButtons(
    presses: PlayerPresses,
    playing: Playing?,
    active: Boolean,
) {
    Row(
        Modifier.fillMaxWidth(),
        horizontalArrangement = Arrangement.SpaceBetween,
        verticalAlignment = Alignment.CenterVertically,
    ) {
        IconToggleButton(
            checked = playing?.shuffle == true,
            onCheckedChange = presses::shuffle,
            modifier = Modifier.offset(x = -ICON_INSET),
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
        IconButton(onClick = presses::previous, modifier = Modifier.size(56.dp)) {
            Icon(
                Icons.Rounded.SkipPrevious,
                contentDescription = stringResource(R.string.player_previous),
                modifier = Modifier.size(32.dp),
            )
        }
        FilledIconButton(
            onClick = presses::toggle,
            shape = CircleShape,
            colors =
                IconButtonDefaults.filledIconButtonColors(
                    containerColor = MaterialTheme.colorScheme.onSurface,
                    contentColor = MaterialTheme.colorScheme.surface,
                ),
            modifier = Modifier.size(PLAY_CIRCLE).testTag("play-pause"),
        ) {
            Icon(
                if (active) Icons.Rounded.Pause else Icons.Rounded.PlayArrow,
                contentDescription =
                    stringResource(if (active) R.string.player_pause else R.string.player_play),
                modifier = Modifier.size(36.dp),
            )
        }
        IconButton(onClick = presses::next, modifier = Modifier.size(56.dp)) {
            Icon(
                Icons.Rounded.SkipNext,
                contentDescription = stringResource(R.string.player_next),
                modifier = Modifier.size(32.dp),
            )
        }
        val repeat = playing?.repeat ?: Repeat.OFF
        IconToggleButton(
            checked = repeat != Repeat.OFF,
            modifier = Modifier.offset(x = ICON_INSET),
            onCheckedChange = {
                presses.repeat(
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
private fun Volume(presses: PlayerPresses, playing: Playing?) {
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
            onCommit = presses::volume,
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
    state: NowPlayingState,
    presses: PlayerPresses,
    lyricsShown: Boolean,
    onLyrics: () -> Unit,
) {
    val playing = state.playing
    FlowRow(
        Modifier.fillMaxWidth(),
        horizontalArrangement = Arrangement.SpaceEvenly,
        verticalArrangement = Arrangement.spacedBy(8.dp),
    ) {
        PlayerPeer(
            Icons.Rounded.Lyrics,
            stringResource(R.string.player_lyrics),
            onLyrics,
            open = lyricsShown,
            enabled = playing?.track?.served != true,
        )
        PlayerPeer(
            Icons.Rounded.Speaker,
            state.zoneShown?.let { stringResource(R.string.player_zones_shown, it) }
                ?: stringResource(R.string.player_zones),
            presses::zones,
            modifier = Modifier.testTag("player-zones"),
        )
        if (playing?.sleep != null) SleepReading(state.sleepRemainingMs, presses::sleep)
        PlayerPeer(
            Icons.AutoMirrored.Rounded.QueueMusic,
            stringResource(R.string.player_queue),
            presses::queue,
            modifier = Modifier.testTag("player-queue"),
        )
    }
}

@Composable
private fun PlayerPeer(
    icon: ImageVector,
    description: String,
    onClick: () -> Unit,
    modifier: Modifier = Modifier,
    open: Boolean = false,
    enabled: Boolean = true,
) {
    val scheme = MaterialTheme.colorScheme
    IconToggleButton(
        checked = open,
        onCheckedChange = { onClick() },
        enabled = enabled,
        colors =
            IconButtonDefaults.iconToggleButtonColors(
                contentColor = scheme.onSurfaceVariant,
                checkedContainerColor = scheme.onSurface,
                checkedContentColor = scheme.surface,
            ),
        modifier = modifier,
    ) {
        Icon(icon, contentDescription = description)
    }
}

@Composable
private fun SleepReading(remainingMs: Long?, onClick: () -> Unit) {
    val scheme = MaterialTheme.colorScheme
    val timer = stringResource(R.string.player_sleep_timer)
    val left = remainingMs?.let { clock(it) }
    TextButton(
        onClick = onClick,
        colors = ButtonDefaults.textButtonColors(contentColor = scheme.onSurface),
        modifier = Modifier.semantics { contentDescription = listOfNotNull(timer, left).joinToString() },
    ) {
        Icon(Icons.Rounded.Bedtime, null, modifier = Modifier.size(18.dp))
        if (left != null) {
            Spacer(Modifier.width(6.dp))
            Text(left, style = MaterialTheme.typography.labelLarge.copy(fontFeatureSettings = "tnum"))
        }
    }
}

private val ICON_INSET = 12.dp
private val PLAY_CIRCLE = 76.dp
private val SPEC_TOUCH = 40.dp
private val SPEC_AT_LEAST = 9.sp
private val SPEC_AT_MOST = 12.sp
private val SPEC_STEP = 0.5.sp
private val TIMES_RISE = 6.dp
private const val SPARE_ABOVE_THE_TITLES = 2f
private val TITLE_TRACKING = (-0.4).sp

private val TWO_PANES_FROM = 640.dp
private val SHORT_PLAYER_BELOW = 480.dp
private const val CONTROLS_SHARE = 2f / 3f

private val COVER_AT_MOST: Dp = 520.dp

private const val SEED_SAMPLE_EDGE = 96

private val GROUND_GLIDES = tween<Color>(durationMillis = 450, easing = LinearOutSlowInEasing)

private const val BACK_PEEK = 0.2f
