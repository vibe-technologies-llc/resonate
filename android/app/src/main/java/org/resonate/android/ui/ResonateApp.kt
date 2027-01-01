package org.resonate.android.ui

import androidx.annotation.StringRes
import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.animateColorAsState
import androidx.compose.animation.core.tween
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.slideInHorizontally
import androidx.compose.animation.slideOutHorizontally
import androidx.compose.animation.togetherWith
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.WindowInsetsSides
import androidx.compose.foundation.layout.consumeWindowInsets
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.navigationBars
import androidx.compose.foundation.layout.only
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawing
import androidx.compose.foundation.layout.safeDrawingPadding
import androidx.compose.foundation.layout.windowInsetsPadding
import androidx.compose.foundation.selection.selectable
import androidx.compose.foundation.selection.selectableGroup
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.Home
import androidx.compose.material.icons.outlined.LibraryMusic
import androidx.compose.material.icons.outlined.Search
import androidx.compose.material.icons.rounded.GroupAdd
import androidx.compose.material.icons.rounded.Headphones
import androidx.compose.material.icons.rounded.Home
import androidx.compose.material.icons.rounded.LibraryMusic
import androidx.compose.material.icons.rounded.Search
import androidx.compose.material.icons.rounded.Share
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.SnackbarHost
import androidx.compose.material3.SnackbarHostState
import androidx.compose.material3.Text
import androidx.compose.material3.adaptive.currentWindowAdaptiveInfo
import androidx.compose.material3.adaptive.navigationsuite.NavigationSuiteDefaults
import androidx.compose.material3.adaptive.navigationsuite.NavigationSuiteItem
import androidx.compose.material3.adaptive.navigationsuite.NavigationSuiteScaffold
import androidx.compose.material3.adaptive.navigationsuite.NavigationSuiteScaffoldDefaults
import androidx.compose.material3.adaptive.navigationsuite.NavigationSuiteType
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.draw.drawWithCache
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.layout.onSizeChanged
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.hideFromAccessibility
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.testTagsAsResourceId
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import androidx.navigation3.ui.NavDisplay
import org.resonate.android.ArrivalPage
import org.resonate.android.R
import org.resonate.android.Welcoming
import org.resonate.android.ui.components.ArtworkClock
import org.resonate.android.ui.components.Banners
import org.resonate.android.ui.components.FollowArtworkChanges
import org.resonate.android.ui.components.FooterGround
import org.resonate.android.ui.components.LocalArtworkClock
import org.resonate.android.ui.components.LocalFooterGround
import org.resonate.android.ui.components.LocalPageBottomPadding
import org.resonate.android.ui.components.LocalSheets
import org.resonate.android.ui.components.SheetHost
import org.resonate.android.ui.components.Sheets
import org.resonate.android.ui.components.StatusNotice
import org.resonate.android.ui.library.LibraryOpening
import org.resonate.android.ui.library.showLibrary
import org.resonate.android.ui.navigation.LocalNavigator
import org.resonate.android.ui.navigation.Navigator
import org.resonate.android.ui.navigation.Screen
import org.resonate.android.ui.navigation.ScreenContent
import org.resonate.android.ui.navigation.isServed
import org.resonate.android.ui.navigation.rememberNavigator
import org.resonate.android.ui.navigation.rootScreens
import org.resonate.android.ui.player.QueueUndoOffer
import org.resonate.android.ui.player.LocalPlayerExpansion
import org.resonate.android.ui.player.MiniPlayer
import org.resonate.android.ui.player.NowPlaying
import org.resonate.android.ui.player.PlayerViewModel
import org.resonate.android.ui.player.rememberPlayerExpansion
import org.resonate.android.ui.settings.ConfirmDialog
import org.resonate.android.ui.theme.ResonateTheme
import org.resonate.android.ui.welcome.WelcomeHost
import org.resonate.android.ui.wrapped.WrappedReminded

private class Destination(
    @StringRes val label: Int,
    val tag: String,
    val selected: ImageVector,
    val unselected: ImageVector,
)

private val destinations =
    mapOf(
        Screen.Home to
            Destination(R.string.shell_tab_home, "home", Icons.Rounded.Home, Icons.Outlined.Home),
        Screen.Library to
            Destination(
                R.string.shell_tab_library,
                "library",
                Icons.Rounded.LibraryMusic,
                Icons.Outlined.LibraryMusic,
            ),
        Screen.Search to
            Destination(
                R.string.shell_tab_search,
                "search",
                Icons.Rounded.Search,
                Icons.Outlined.Search,
            ),
    )

@Composable
fun ResonateApp(resonate: Resonate) {
    val appearance by resonate.features.appearance.appearance.collectAsStateWithLifecycle()
    ResonateTheme(appearance) {
        val navigator = rememberNavigator()
        val snackbar = remember { SnackbarHostState() }
        val sheets = remember { Sheets(snackbar) }
        val clock = remember { ArtworkClock() }
        val expansion = rememberPlayerExpansion()
        navigator.beforeOpen = expansion::collapse
        CompositionLocalProvider(
            LocalResonate provides resonate,
            LocalNavigator provides navigator,
            LocalSheets provides sheets,
            LocalArtworkClock provides clock,
            LocalPlayerExpansion provides expansion,
        ) {
            FollowArtworkChanges(clock)
            val touring = rememberTouring(resonate.welcoming)
            val serving by resonate.features.served.serving.collectAsStateWithLifecycle()
            LaunchedEffect(serving) {
                if (!serving) navigator.leave { it.isServed }
            }
            val player = resonateViewModel { PlayerViewModel(it) }
            Box(
                Modifier.fillMaxSize().background(MaterialTheme.colorScheme.surface).semantics {
                    testTagsAsResourceId = true
                }
            ) {
                val queueSheetShown by resonate.library.queueSheetOpen.collectAsStateWithLifecycle()
                AppShell(
                    root = navigator.root,
                    select = navigator::select,
                    modifier =
                        if (expansion.shown || touring)
                            Modifier.clearAndSetSemantics { hideFromAccessibility() }
                        else Modifier,
                    aboveFooter = {
                        if (!expansion.shown) {
                            SnackbarHost(snackbar, modifier = Modifier.padding(bottom = 8.dp))
                        }
                    },
                    footer = {
                        Banners(showNotice = !expansion.shown && !queueSheetShown)
                        MiniPlayer(player, expansion)
                    },
                ) {
                    Pages(navigator)
                }
                if (expansion.shown) {
                    NowPlaying(player, expansion)
                    Column(
                        modifier =
                            Modifier.align(Alignment.BottomCenter)
                                .safeDrawingPadding()
                                .padding(bottom = 8.dp)
                    ) {
                        SnackbarHost(snackbar)
                        if (!queueSheetShown) StatusNotice()
                    }
                }
                AnimatedVisibility(touring, enter = fadeIn(tween(400)), exit = fadeOut(tween(400))) {
                    WelcomeHost()
                }
                SheetHost()
                PairingOffer()
                PartyOffer()
                ListOfferDialog()
                InvitationArrivals()
                WrappedReminded(snackbar)
                if (!queueSheetShown) QueueUndoOffer(snackbar)
            }
        }
    }
}

@Composable
fun AppShell(
    root: Screen,
    select: (Screen) -> Unit,
    modifier: Modifier = Modifier,
    aboveFooter: @Composable () -> Unit = {},
    footer: @Composable () -> Unit,
    pages: @Composable () -> Unit,
) {
    val adaptive = currentWindowAdaptiveInfo()
    val fitted = NavigationSuiteScaffoldDefaults.navigationSuiteType(adaptive)
    val short = !adaptive.windowSizeClass.isHeightAtLeastBreakpoint(SHORT_WINDOW_BELOW_DP)
    val suite =
        if (short && fitted != NavigationSuiteType.WideNavigationRailCollapsed)
            NavigationSuiteType.NavigationRail
        else fitted
    val alongTheFoot =
        suite != NavigationSuiteType.WideNavigationRailCollapsed && suite != NavigationSuiteType.NavigationRail
    val footerGround = remember { FooterGround() }
    val surface = MaterialTheme.colorScheme.surface
    val ground by animateColorAsState(footerGround.color ?: surface, label = "footerGround")
    NavigationSuiteScaffold(
        modifier = modifier,
        navigationSuiteType = if (alongTheFoot) NavigationSuiteType.None else suite,
        containerColor = MaterialTheme.colorScheme.surface,
        navigationSuiteColors =
            NavigationSuiteDefaults.colors(
                navigationRailContainerColor = ground,
            ),
        navigationItems = {
            rootScreens.forEach { screen ->
                val destination = destinations.getValue(screen)
                val selected = root == screen
                NavigationSuiteItem(
                    selected = selected,
                    onClick = { select(screen) },
                    icon = {
                        Icon(
                            if (selected) destination.selected else destination.unselected,
                            contentDescription = null,
                        )
                    },
                    label = {
                        Text(
                            stringResource(destination.label),
                            modifier = Modifier.padding(horizontal = 6.dp),
                            maxLines = 1,
                            overflow = TextOverflow.Ellipsis,
                        )
                    },
                    navigationSuiteType = suite,
                    modifier = Modifier.testTag("tab-${destination.tag}"),
                )
            }
        },
    ) {
        val bottom =
            WindowInsets.navigationBars.only(WindowInsetsSides.Bottom).let { inset ->
                if (alongTheFoot) Modifier.consumeWindowInsets(inset) else Modifier.windowInsetsPadding(inset)
            }
        var footerHeight by remember { mutableIntStateOf(0) }
        val footerPadding = with(LocalDensity.current) { footerHeight.toDp() }
        var rootBarHeight by remember { mutableIntStateOf(0) }
        Column(
            Modifier.fillMaxSize().drawBehind {
                drawRect(ground, topLeft = Offset(0f, size.height - rootBarHeight))
            }
        ) {
            Box(Modifier.weight(1f).fillMaxWidth().then(bottom)) {
                CompositionLocalProvider(
                    LocalPageBottomPadding provides footerPadding,
                    LocalFooterGround provides footerGround,
                ) {
                    pages()
                }
                Column(
                    Modifier.align(Alignment.BottomCenter),
                    horizontalAlignment = Alignment.CenterHorizontally,
                ) {
                    aboveFooter()
                    Column(
                        Modifier.onSizeChanged { footerHeight = it.height }.drawWithCache {
                            val brush =
                                Brush.verticalGradient(
                                    0f to ground.copy(alpha = 0f),
                                    GROUND_WHOLE_FROM to ground,
                                    1f to ground,
                                )
                            onDrawBehind { drawRect(brush) }
                        }
                    ) {
                        CompositionLocalProvider(LocalFooterGround provides footerGround) { footer() }
                    }
                }
            }
            if (alongTheFoot) {
                RootBar(root, select, Modifier.onSizeChanged { rootBarHeight = it.height })
            }
        }
    }
}

@Composable
private fun RootBar(root: Screen, select: (Screen) -> Unit, modifier: Modifier = Modifier) {
    val scheme = MaterialTheme.colorScheme
    Row(
        modifier
            .fillMaxWidth()
            .windowInsetsPadding(
                WindowInsets.safeDrawing.only(WindowInsetsSides.Bottom + WindowInsetsSides.Horizontal)
            )
            .selectableGroup()
    ) {
        rootScreens.forEach { screen ->
            val destination = destinations.getValue(screen)
            val selected = root == screen
            val ink = if (selected) scheme.primary else scheme.onSurfaceVariant
            Column(
                Modifier.weight(1f)
                    .heightIn(min = ROOT_BAR_HEIGHT)
                    .selectable(selected = selected, role = Role.Tab) { select(screen) }
                    .testTag("tab-${destination.tag}"),
                horizontalAlignment = Alignment.CenterHorizontally,
                verticalArrangement = Arrangement.Center,
            ) {
                Icon(
                    if (selected) destination.selected else destination.unselected,
                    contentDescription = null,
                    tint = ink,
                )
                Text(
                    stringResource(destination.label),
                    modifier = Modifier.padding(horizontal = 6.dp),
                    style = MaterialTheme.typography.labelSmall,
                    color = ink,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                )
            }
        }
    }
}

@Composable
fun Pages(navigator: Navigator) {
    NavDisplay(
        entries = navigator.entries { ScreenContent(it) },
        onBack = navigator::back,
        transitionSpec = {
            (slideInHorizontally(tween(300)) { it / 6 } + fadeIn(tween(300))) togetherWith
                fadeOut(tween(150))
        },
        popTransitionSpec = {
            fadeIn(tween(300)) togetherWith
                (slideOutHorizontally(tween(300)) { it / 6 } + fadeOut(tween(200)))
        },
        predictivePopTransitionSpec = {
            slideInHorizontally(tween(300)) { -it / 6 } togetherWith
                slideOutHorizontally(tween(300)) { it }
        },
    )
}

@Composable
private fun rememberTouring(welcoming: Welcoming): Boolean {
    val shown by welcoming.shown.collectAsStateWithLifecycle()
    var touring by rememberSaveable { mutableStateOf(shown) }
    LaunchedEffect(welcoming) {
        if (touring) welcoming.again()
        welcoming.shown.collect { touring = it }
    }
    return shown
}

@Composable
private fun PairingOffer() {
    val resonate = LocalResonate.current
    val navigator = LocalNavigator.current
    val features = resonate.features
    val code by features.pairingOffered.collectAsStateWithLifecycle()
    val config by features.syncConfig.collectAsStateWithLifecycle()
    val offered = code ?: return
    val leaving = config?.key?.isNotEmpty() == true
    ConfirmDialog(
        title = stringResource(R.string.shell_join_devices_asks),
        text =
            if (leaving) stringResource(R.string.shell_join_devices_leaving, offered)
            else stringResource(R.string.shell_join_devices_says, offered),
        confirm = stringResource(R.string.shell_join),
        icon = Icons.Rounded.GroupAdd,
        onConfirm = {
            features.joinSync(offered)
            navigator.open(Screen.Sync)
        },
        onDismiss = { features.pairingOffered.value = null },
    )
}

@Composable
private fun PartyOffer() {
    val together = LocalResonate.current.features.together
    val link by together.partyOffered.collectAsStateWithLifecycle()
    val offered = link ?: return
    ConfirmDialog(
        title = stringResource(R.string.together_join_party_asks),
        text = stringResource(R.string.together_join_party_says),
        confirm = stringResource(R.string.shell_join),
        icon = Icons.Rounded.Headphones,
        onConfirm = { together.arrive(offered) },
        onDismiss = { together.partyOffered.value = null },
    )
}

@Composable
private fun ListOfferDialog() {
    val together = LocalResonate.current.features.together
    val offer by together.listOffered.collectAsStateWithLifecycle()
    val offered = offer ?: return
    ConfirmDialog(
        title = stringResource(R.string.together_join_list_asks),
        text = stringResource(R.string.together_join_list_says, offered.server),
        confirm = stringResource(R.string.shell_join),
        icon = Icons.Rounded.Share,
        onConfirm = { together.arrive(offered.link) },
        onDismiss = { together.listOffered.value = null },
    )
}

@Composable
private fun InvitationArrivals() {
    val features = LocalResonate.current.features
    val together = features.together
    val navigator = LocalNavigator.current
    val arrived by together.arrived.collectAsStateWithLifecycle()
    LaunchedEffect(arrived) {
        when (arrived) {
            ArrivalPage.PARTY -> navigator.open(Screen.Party)
            ArrivalPage.PLAYLISTS -> navigator.showLibrary(features, LibraryOpening.playlists)
            null -> return@LaunchedEffect
        }
        together.arrived.value = null
    }
}

private val ROOT_BAR_HEIGHT = 48.dp
private const val SHORT_WINDOW_BELOW_DP = 480
private const val GROUND_WHOLE_FROM = 0.7f
