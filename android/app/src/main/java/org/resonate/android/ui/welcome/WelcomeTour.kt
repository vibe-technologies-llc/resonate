package org.resonate.android.ui.welcome

import androidx.activity.compose.BackHandler
import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.animateColorAsState
import androidx.compose.animation.core.Animatable
import androidx.compose.animation.core.tween
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.WindowInsetsSides
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.only
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawing
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.layout.windowInsetsPadding
import androidx.compose.foundation.pager.HorizontalPager
import androidx.compose.foundation.pager.PagerState
import androidx.compose.foundation.pager.rememberPagerState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.rounded.ArrowBack
import androidx.compose.material.icons.automirrored.rounded.ArrowForward
import androidx.compose.material3.Button
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.ProgressBarRangeInfo
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.paneTitle
import androidx.compose.ui.semantics.progressBarRangeInfo
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import androidx.lifecycle.ViewModel
import androidx.lifecycle.viewModelScope
import kotlinx.coroutines.flow.SharingStarted
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.combine
import kotlinx.coroutines.flow.map
import kotlinx.coroutines.flow.stateIn
import kotlinx.coroutines.launch
import org.resonate.android.Accent
import org.resonate.android.MusicDocuments
import org.resonate.android.R
import org.resonate.android.ThemeMode
import org.resonate.android.ui.Resonate
import org.resonate.android.ui.components.Calm
import org.resonate.android.ui.components.LocalPageBottomPadding
import org.resonate.android.ui.components.rememberCalm
import org.resonate.android.ui.navigation.LocalNavigator
import org.resonate.android.ui.navigation.Screen
import org.resonate.android.ui.resonateViewModel

class WelcomeViewModel(private val resonate: Resonate) : ViewModel() {
    private val features = resonate.features
    private val library = resonate.library
    private val store = features.appearance

    val appearance = store.appearance
    val folders = features.folders
    val scanning = library.scanning
    val scanRead = library.scanRead
    val online = features.online
    val songs: StateFlow<Int> =
        library.allTracks
            .map { it.size }
            .stateIn(viewModelScope, SharingStarted.Eagerly, library.allTracks.value.size)
    val downloads: StateFlow<Boolean> =
        features.folders
            .map { folders -> folders.any { it.uri == MusicDocuments.downloads } }
            .stateIn(viewModelScope, SharingStarted.Eagerly, false)
    val accounts: StateFlow<AccountsHeld> =
        combine(
                features.providerAccounts,
                features.scrobbleAccount,
                features.spotifyAccount,
                features.syncConfig,
                features.syncStatus,
            ) { book, scrobbling, spotify, sync, status ->
                AccountsHeld(
                    services = AccountsHeld.servicesBrought(book),
                    lastfm = scrobbling?.lastfmSession?.isNotEmpty() == true,
                    listenbrainz = scrobbling?.listenbrainzToken?.isNotEmpty() == true,
                    spotify = spotify?.signedIn == true,
                    devices =
                        if (sync?.enabled == true) AccountsHeld.otherDevices(status?.devices)
                        else 0,
                )
            }
            .stateIn(viewModelScope, SharingStarted.Eagerly, AccountsHeld())
    val returning: Boolean
        get() = resonate.welcoming.returning

    fun chooseMode(mode: ThemeMode) = store.chooseMode(mode)

    fun chooseAccent(accent: Accent?) = store.chooseAccent(accent)

    fun choosePitchBlack(pitchBlack: Boolean) = store.choosePitchBlack(pitchBlack)

    fun chooseFolder() = resonate.host.chooseFolder()

    fun useDownloads() = resonate.host.useDownloads()

    fun openAppSettings() = resonate.host.openAppSettings()

    fun refreshFolders() = features.refreshFolders()

    fun setOnline(enabled: Boolean) = features.setOnline(enabled)

    fun finish() = resonate.welcoming.welcomed()
}

@Composable
fun WelcomeTour() {
    val model = resonateViewModel { WelcomeViewModel(it) }
    val calm = rememberCalm()
    val steps = WelcomeStep.entries
    val pager = rememberPagerState { steps.size }
    val guide = rememberPagerState { GuideCard.entries.size }
    val scope = rememberCoroutineScope()
    val step = steps[pager.currentPage]
    val navigator = LocalNavigator.current
    fun move(to: TourMove) {
        when (to) {
            is TourMove.ToStep -> scope.launch { pager.travel(to.step.ordinal, calm) }
            is TourMove.ToCard -> scope.launch { guide.travel(to.card, calm) }
            TourMove.Finish -> model.finish()
            TourMove.Stay -> Unit
        }
    }
    val forward = { move(TourFlow.forward(step, guide.currentPage)) }
    val backward = { move(TourFlow.backward(step, guide.currentPage, model.returning)) }
    BackHandler(enabled = pager.currentPage > 0 || model.returning, onBack = backward)
    val title = stringResource(step.title)
    Column(
        Modifier.fillMaxSize()
            .background(MaterialTheme.colorScheme.surface)
            .windowInsetsPadding(
                WindowInsets.safeDrawing.only(WindowInsetsSides.Top + WindowInsetsSides.Horizontal)
            )
            .semantics { paneTitle = title }
            .testTag("welcome-tour")
    ) {
        TourTop(step, onSkip = model::finish)
        HorizontalPager(
            state = pager,
            userScrollEnabled = false,
            key = { steps[it].name },
            modifier = Modifier.weight(1f).fillMaxWidth(),
        ) { page ->
            val active = pager.currentPage == page
            Box(Modifier.fillMaxSize(), contentAlignment = Alignment.TopCenter) {
                Box(Modifier.widthIn(max = TOUR_WIDTH).fillMaxSize()) {
                    when (steps[page]) {
                        WelcomeStep.HELLO -> HelloStep(active, calm)
                        WelcomeStep.LOOK -> LookStep(model, active, calm)
                        WelcomeStep.LIBRARY -> LibraryStep(model, active, calm)
                        WelcomeStep.ACCOUNTS ->
                            AccountsStep(model, active, calm) { navigator.open(it.screen) }
                        WelcomeStep.GUIDE -> GuideStep(guide, active, calm)
                        WelcomeStep.DONE -> DoneStep(model, active, calm)
                    }
                }
            }
        }
        TourBottom(step, onBack = backward, onForward = forward, onSkip = model::finish)
    }
}

val AccountPage.screen: Screen
    get() =
        when (this) {
            AccountPage.SERVICES -> Screen.Providers
            AccountPage.SCROBBLING -> Screen.Scrobbling
            AccountPage.SPOTIFY -> Screen.Spotify
            AccountPage.DEVICES -> Screen.Sync
        }

suspend fun PagerState.travel(page: Int, calm: Calm) {
    val target = page.coerceIn(0, pageCount - 1)
    if (calm.reduced) scrollToPage(target) else animateScrollToPage(target)
}

@Composable
private fun TourTop(step: WelcomeStep, onSkip: () -> Unit) {
    val total = WelcomeStep.entries.size
    val spoken =
        stringResource(
            R.string.welcome_progress,
            step.ordinal + 1,
            total,
            stringResource(step.title),
        )
    Row(
        Modifier.fillMaxWidth().heightIn(min = 56.dp).padding(start = 24.dp, end = 8.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Row(
            Modifier.weight(1f)
                .semantics(mergeDescendants = true) {
                    contentDescription = spoken
                    progressBarRangeInfo =
                        ProgressBarRangeInfo(
                            (step.ordinal + 1).toFloat(),
                            1f..total.toFloat(),
                            total,
                        )
                }
                .testTag("welcome-progress"),
            horizontalArrangement = Arrangement.spacedBy(6.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            WelcomeStep.entries.forEach { each ->
                val reached by
                    animateColorAsState(
                        if (each.ordinal <= step.ordinal) MaterialTheme.colorScheme.primary
                        else MaterialTheme.colorScheme.surfaceContainerHighest,
                        tween(TOUR_MOVES_MS),
                    )
                Box(
                    Modifier.weight(if (each == step) 2f else 1f)
                        .height(4.dp)
                        .clip(CircleShape)
                        .background(reached)
                )
            }
        }
        Spacer(Modifier.width(8.dp))
        Box(Modifier.widthIn(min = 48.dp), contentAlignment = Alignment.CenterEnd) {
            Skip(TourFlow.skips(step), onSkip)
        }
    }
}

@Composable
private fun Skip(shown: Boolean, onSkip: () -> Unit) {
    AnimatedVisibility(shown, enter = fadeIn(), exit = fadeOut()) {
        TextButton(onClick = onSkip, modifier = Modifier.testTag("welcome-skip")) {
            Text(stringResource(R.string.welcome_skip))
        }
    }
}

@Composable
private fun TourBottom(
    step: WelcomeStep,
    onBack: () -> Unit,
    onForward: () -> Unit,
    onSkip: () -> Unit,
) {
    Row(
        Modifier.fillMaxWidth()
            .padding(bottom = LocalPageBottomPadding.current)
            .padding(horizontal = 16.dp, vertical = 12.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Box(Modifier.weight(1f), contentAlignment = Alignment.CenterStart) {
            when (step) {
                WelcomeStep.HELLO ->
                    TextButton(
                        onClick = onSkip,
                        modifier = Modifier.testTag("welcome-skip-setup"),
                    ) {
                        Text(stringResource(R.string.welcome_skip))
                    }
                else ->
                    TextButton(onClick = onBack, modifier = Modifier.testTag("welcome-back")) {
                        Icon(
                            Icons.AutoMirrored.Rounded.ArrowBack,
                            contentDescription = null,
                            modifier = Modifier.size(ButtonDefaults.IconSize),
                        )
                        Spacer(Modifier.width(ButtonDefaults.IconSpacing))
                        Text(stringResource(R.string.welcome_back))
                    }
            }
        }
        Spacer(Modifier.width(12.dp))
        Button(
            onClick = onForward,
            modifier = Modifier.heightIn(min = 56.dp).testTag("welcome-next"),
            contentPadding = ButtonDefaults.ButtonWithIconContentPadding,
        ) {
            Text(
                stringResource(
                    when (step) {
                        WelcomeStep.HELLO -> R.string.welcome_get_started
                        WelcomeStep.DONE -> R.string.welcome_start_listening
                        else -> R.string.welcome_next
                    }
                )
            )
            Spacer(Modifier.width(ButtonDefaults.IconSpacing))
            Icon(
                Icons.AutoMirrored.Rounded.ArrowForward,
                contentDescription = null,
                modifier = Modifier.size(ButtonDefaults.IconSize),
            )
        }
    }
}

@Composable
fun Arriving(
    active: Boolean,
    order: Int,
    calm: Calm,
    modifier: Modifier = Modifier,
    content: @Composable () -> Unit,
) {
    val shown = remember { Animatable(if (calm.reduced) 1f else 0f) }
    val rise = with(LocalDensity.current) { ARRIVAL_RISE.toPx() }
    LaunchedEffect(active, calm.reduced) {
        when {
            calm.reduced -> shown.snapTo(1f)
            active ->
                shown.animateTo(1f, tween(ARRIVAL_MS, delayMillis = order * ARRIVAL_STAGGER_MS))
        }
    }
    Box(
        modifier.graphicsLayer {
            alpha = shown.value
            translationY = (1f - shown.value) * rise
        }
    ) {
        content()
    }
}

val TOUR_WIDTH = 600.dp
const val TOUR_MOVES_MS = 300
private const val ARRIVAL_MS = 420
private const val ARRIVAL_STAGGER_MS = 70
private val ARRIVAL_RISE = 24.dp
