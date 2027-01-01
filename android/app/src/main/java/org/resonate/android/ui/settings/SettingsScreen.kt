package org.resonate.android.ui.settings

import android.content.Context
import android.net.Uri
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.rounded.ManageSearch
import androidx.compose.material.icons.automirrored.rounded.QueueMusic
import androidx.compose.material.icons.rounded.BarChart
import androidx.compose.material.icons.rounded.BookmarkBorder
import androidx.compose.material.icons.rounded.Clear
import androidx.compose.material.icons.rounded.Cloud
import androidx.compose.material.icons.rounded.CloudDownload
import androidx.compose.material.icons.rounded.Dataset
import androidx.compose.material.icons.rounded.Devices
import androidx.compose.material.icons.rounded.Equalizer
import androidx.compose.material.icons.rounded.Explore
import androidx.compose.material.icons.rounded.FolderOpen
import androidx.compose.material.icons.rounded.GraphicEq
import androidx.compose.material.icons.rounded.Headphones
import androidx.compose.material.icons.rounded.Hearing
import androidx.compose.material.icons.rounded.History
import androidx.compose.material.icons.rounded.Info
import androidx.compose.material.icons.rounded.LibraryMusic
import androidx.compose.material.icons.rounded.Link
import androidx.compose.material.icons.rounded.Mic
import androidx.compose.material.icons.rounded.NewReleases
import androidx.compose.material.icons.rounded.Notifications
import androidx.compose.material.icons.rounded.Palette
import androidx.compose.material.icons.rounded.PlayCircle
import androidx.compose.material.icons.rounded.Public
import androidx.compose.material.icons.rounded.Recommend
import androidx.compose.material.icons.rounded.Search
import androidx.compose.material.icons.rounded.SearchOff
import androidx.compose.material.icons.rounded.Speaker
import androidx.compose.material.icons.rounded.SpeakerGroup
import androidx.compose.material.icons.rounded.Storage
import androidx.compose.material.icons.rounded.SurroundSound
import androidx.compose.material.icons.rounded.SystemUpdate
import androidx.compose.material.icons.rounded.Tour
import androidx.compose.material3.FilledTonalButton
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.material3.TextField
import androidx.compose.material3.TextFieldDefaults
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.unit.dp
import androidx.core.app.NotificationManagerCompat
import androidx.lifecycle.ViewModel
import androidx.lifecycle.compose.LifecycleResumeEffect
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import kotlinx.coroutines.flow.distinctUntilChanged
import kotlinx.coroutines.flow.map
import org.resonate.android.Appearance
import org.resonate.android.OutputRoute
import org.resonate.android.R
import org.resonate.android.Words
import org.resonate.android.nativecore.NewerRelease
import org.resonate.android.nativecore.PlaybackPreferences
import org.resonate.android.nativecore.SignalPath
import org.resonate.android.nativecore.SuggestedBy
import org.resonate.android.ui.Resonate
import org.resonate.android.ui.components.EmptyState
import org.resonate.android.ui.components.OpensChevron
import org.resonate.android.ui.components.Page
import org.resonate.android.ui.components.SectionHeader
import org.resonate.android.ui.components.Sizes
import org.resonate.android.ui.components.SleeveType
import org.resonate.android.ui.components.SpecText
import org.resonate.android.ui.components.SuppliedText
import org.resonate.android.ui.components.TitleSize
import org.resonate.android.ui.equaliser.keptForOthers
import org.resonate.android.ui.equaliser.shownName
import org.resonate.android.ui.navigation.LocalNavigator
import org.resonate.android.ui.navigation.Navigator
import org.resonate.android.ui.navigation.Screen
import org.resonate.android.ui.player.SignalWords
import org.resonate.android.ui.resonateViewModel
import org.resonate.android.words

class SettingsViewModel(private val resonate: Resonate) : ViewModel() {
    val online = resonate.features.online
    val explore = resonate.features.explore
    val suggestedBy = resonate.features.suggestedBy
    val appearance = resonate.features.appearance.appearance
    val serving = resonate.features.served.serving
    val preferences = resonate.library.preferences
    val route = resonate.library.route
    val snapshot = resonate.library.snapshot
    val bound = resonate.library.boundRoutes
    val checksForUpdates = resonate.features.releases.checks
    val asksForUpdates = resonate.features.releases.asksSomewhere
    val newerRelease = resonate.features.releases.newer

    fun setOnline(enabled: Boolean) = resonate.features.setOnline(enabled)

    fun setExplore(enabled: Boolean) = resonate.features.setExplore(enabled)

    fun suggestBy(algorithm: SuggestedBy) = resonate.features.suggestBy(algorithm)

    fun allowNotifications() = resonate.host.allowNotifications()

    fun checkForUpdates(on: Boolean) = resonate.features.releases.check(on)

    fun openRelease(page: String) = resonate.host.open(Uri.parse(page))

    fun dismissRelease(version: String) = resonate.features.releases.dismiss(version)

    fun openTour() = resonate.welcoming.again()
}

private val Setting.icon: ImageVector
    get() =
        when (this) {
            Setting.EQUALISER -> Icons.Rounded.Equalizer
            Setting.HEADPHONE_CORRECTION -> Icons.Rounded.Headphones
            Setting.MEASUREMENT -> Icons.Rounded.Mic
            Setting.ROOM_CORRECTION -> Icons.Rounded.SurroundSound
            Setting.LISTENING_TEST -> Icons.Rounded.Hearing
            Setting.OUTPUT_CURVES -> Icons.Rounded.SpeakerGroup
            Setting.PROCESSING -> Icons.Rounded.GraphicEq
            Setting.OUTPUT -> Icons.Rounded.Speaker
            Setting.PLAYBACK -> Icons.Rounded.PlayCircle
            Setting.FOLDERS -> Icons.Rounded.FolderOpen
            Setting.LIBRARY_TOOLS -> Icons.Rounded.LibraryMusic
            Setting.STATISTICS -> Icons.Rounded.BarChart
            Setting.SUGGESTIONS -> Icons.AutoMirrored.Rounded.QueueMusic
            Setting.WANTED -> Icons.Rounded.BookmarkBorder
            Setting.STORAGE -> Icons.Rounded.Storage
            Setting.MUSICBRAINZ_COPY -> Icons.Rounded.Dataset
            Setting.ONLINE -> Icons.Rounded.Public
            Setting.EXPLORE -> Icons.Rounded.Explore
            Setting.SUGGESTED_BY -> Icons.Rounded.Recommend
            Setting.PROVIDERS -> Icons.Rounded.CloudDownload
            Setting.SEARCHING -> Icons.AutoMirrored.Rounded.ManageSearch
            Setting.SERVER -> Icons.Rounded.Cloud
            Setting.SCROBBLING -> Icons.Rounded.History
            Setting.SPOTIFY -> Icons.Rounded.Link
            Setting.SYNC -> Icons.Rounded.Devices
            Setting.APPEARANCE -> Icons.Rounded.Palette
            Setting.NOTIFICATIONS -> Icons.Rounded.Notifications
            Setting.UPDATES -> Icons.Rounded.SystemUpdate
            Setting.WELCOME_TOUR -> Icons.Rounded.Tour
            Setting.VERSION -> Icons.Rounded.Info
        }

private val Setting.destination: Screen?
    get() =
        when (this) {
            Setting.EQUALISER -> Screen.Equaliser
            Setting.HEADPHONE_CORRECTION -> Screen.HeadphoneCorrection
            Setting.MEASUREMENT -> Screen.Measurement
            Setting.ROOM_CORRECTION -> Screen.RoomCorrection
            Setting.LISTENING_TEST -> Screen.ListeningTest
            Setting.OUTPUT_CURVES -> Screen.OutputCurves
            Setting.PROCESSING -> Screen.Processing
            Setting.OUTPUT -> Screen.Output
            Setting.PLAYBACK -> Screen.Playback
            Setting.FOLDERS -> Screen.Folders
            Setting.LIBRARY_TOOLS -> Screen.LibraryTools
            Setting.STATISTICS -> Screen.Statistics
            Setting.SUGGESTIONS -> Screen.Suggestions
            Setting.WANTED -> Screen.Wanted
            Setting.STORAGE -> Screen.Storage
            Setting.MUSICBRAINZ_COPY -> Screen.MusicbrainzCopy
            Setting.PROVIDERS -> Screen.Providers
            Setting.SEARCHING -> Screen.Searching
            Setting.SERVER -> Screen.Server
            Setting.SCROBBLING -> Screen.Scrobbling
            Setting.SPOTIFY -> Screen.Spotify
            Setting.SYNC -> Screen.Sync
            Setting.APPEARANCE -> Screen.Appearance
            Setting.ONLINE,
            Setting.EXPLORE,
            Setting.SUGGESTED_BY,
            Setting.NOTIFICATIONS,
            Setting.UPDATES,
            Setting.WELCOME_TOUR,
            Setting.VERSION -> null
        }

fun suggestedByChoices(words: Words): List<Choice<SuggestedBy>> =
    SuggestedBy.entries.map { algorithm ->
        when (algorithm) {
            SuggestedBy.RESONATE ->
                Choice(algorithm, "Resonate", words.string(R.string.suggested_by_resonate))
            SuggestedBy.TIDAL ->
                Choice(algorithm, "TIDAL", words.string(R.string.suggested_by_tidal))
            SuggestedBy.YOUTUBE_MUSIC ->
                Choice(algorithm, "YouTube Music", words.string(R.string.suggested_by_youtube_music))
        }
    }

fun equaliserStatus(words: Words, preferences: PlaybackPreferences?): String =
    when {
        preferences == null -> words.string(Setting.EQUALISER.detail)
        preferences.equaliserEnabled ->
            words.string(R.string.settings_equaliser_on, shownName(words, preferences.equaliser))
        else -> words.string(R.string.settings_equaliser_off)
    }

private fun notificationsAllowed(context: Context) =
    NotificationManagerCompat.from(context).areNotificationsEnabled()

private fun versionOf(context: Context): String =
    try {
        context.packageManager.getPackageInfo(context.packageName, 0).versionName
            ?: context.getString(R.string.settings_version_unknown)
    } catch (failure: Exception) {
        context.getString(R.string.settings_version_unknown)
    }

data class SettingsState(
    val online: Boolean,
    val explore: Boolean,
    val suggestedBy: SuggestedBy,
    val appearance: Appearance,
    val serving: Boolean,
    val preferences: PlaybackPreferences?,
    val route: OutputRoute?,
    val bound: List<OutputRoute>,
    val checksForUpdates: Boolean,
    val asksForUpdates: Boolean,
    val newerRelease: NewerRelease?,
    val notifications: Boolean,
    val version: String,
    val sounding: SignalPath? = null,
) {
    fun soundingThrough(words: Words): String? = sounding?.let { SignalWords.route(words, it.route) } ?: route?.name
}

interface SettingsPresses {
    fun openSetting(screen: Screen)

    fun setOnline(enabled: Boolean)

    fun setExplore(enabled: Boolean)

    fun suggestBy(algorithm: SuggestedBy)

    fun allowNotifications()

    fun checkForUpdates(on: Boolean)

    fun openRelease(page: String)

    fun dismissRelease(version: String)

    fun openTour()
}

private class ModelSettingsPresses(
    private val model: SettingsViewModel,
    private val navigator: Navigator,
) : SettingsPresses {
    override fun openSetting(screen: Screen) = navigator.open(screen)

    override fun setOnline(enabled: Boolean) = model.setOnline(enabled)

    override fun setExplore(enabled: Boolean) = model.setExplore(enabled)

    override fun suggestBy(algorithm: SuggestedBy) = model.suggestBy(algorithm)

    override fun allowNotifications() = model.allowNotifications()

    override fun checkForUpdates(on: Boolean) = model.checkForUpdates(on)

    override fun openRelease(page: String) = model.openRelease(page)

    override fun dismissRelease(version: String) = model.dismissRelease(version)

    override fun openTour() = model.openTour()
}

@Composable
fun SettingsScreen() {
    val model = resonateViewModel { SettingsViewModel(it) }
    val navigator = LocalNavigator.current
    val context = LocalContext.current
    val online by model.online.collectAsStateWithLifecycle()
    val explore by model.explore.collectAsStateWithLifecycle()
    val suggestedBy by model.suggestedBy.collectAsStateWithLifecycle()
    val appearance by model.appearance.collectAsStateWithLifecycle()
    val serving by model.serving.collectAsStateWithLifecycle()
    val preferences by model.preferences.collectAsStateWithLifecycle()
    val route by model.route.collectAsStateWithLifecycle()
    val bound by model.bound.collectAsStateWithLifecycle()
    val checksForUpdates by model.checksForUpdates.collectAsStateWithLifecycle()
    val asksForUpdates by model.asksForUpdates.collectAsStateWithLifecycle()
    val newerRelease by model.newerRelease.collectAsStateWithLifecycle()
    val sounding by remember(model) { model.snapshot.map { it?.signalPath }.distinctUntilChanged() }
        .collectAsStateWithLifecycle(null)
    var notifications by remember { mutableStateOf(notificationsAllowed(context)) }
    val version = remember { versionOf(context) }
    LifecycleResumeEffect(Unit) {
        notifications = notificationsAllowed(context)
        onPauseOrDispose {}
    }
    val presses = remember(model, navigator) { ModelSettingsPresses(model, navigator) }
    SettingsPage(
        SettingsState(
            online = online,
            explore = explore,
            suggestedBy = suggestedBy,
            appearance = appearance,
            serving = serving,
            preferences = preferences,
            route = route,
            bound = bound,
            checksForUpdates = checksForUpdates,
            asksForUpdates = asksForUpdates,
            newerRelease = newerRelease,
            notifications = notifications,
            version = version,
            sounding = sounding,
        ),
        presses,
    )
}

@Composable
fun SettingsPage(state: SettingsState, presses: SettingsPresses) {
    val words = words()
    val othersKept = keptForOthers(state.route, state.bound).isNotEmpty()
    var query by rememberSaveable { mutableStateOf("") }
    val matches =
        remember(query, state.serving, state.explore, othersKept, words) {
            matchingSettings(words, query).filter { match ->
                when (match.setting) {
                    Setting.SERVER -> state.serving
                    Setting.SUGGESTED_BY -> state.explore
                    Setting.OUTPUT_CURVES -> othersKept
                    else -> true
                }
            }
        }
    val through = state.soundingThrough(words).takeIf { query.isBlank() }
    Page(stringResource(R.string.settings_title), size = TitleSize.LARGE) { padding ->
        SettingsList(padding, Modifier.testTag("settings-list")) {
            item(key = "search") { SettingsSearch(query, { query = it }) }
            if (through != null) {
                item(key = "sounding-through") {
                    SoundingThrough(through, state.sounding?.let { SignalWords.format(words, it.route.format) }) {
                        presses.openSetting(Screen.Output)
                    }
                }
            }
            if (matches.isEmpty()) {
                item(key = "nothing") {
                    EmptyState(
                        Icons.Rounded.SearchOff,
                        stringResource(R.string.settings_search_nothing),
                        detail = stringResource(R.string.settings_search_nothing_detail),
                        modifier = Modifier.padding(top = 32.dp),
                    )
                }
            }
            SettingsGroup.entries.forEach { group ->
                val shown = matches.filter { it.setting.group == group && (through == null || it.setting != Setting.OUTPUT) }
                if (shown.isEmpty()) return@forEach
                item(key = "group-${group.name}") { SectionHeader(stringResource(group.title)) }
                items(shown, key = { it.setting.name }) { match ->
                    val setting = match.setting
                    val detail = match.shownDetail.takeIf { query.isNotBlank() }
                    val title = stringResource(setting.title)
                    val ownDetail = stringResource(setting.detail)
                    val equaliser = stringResource(Setting.EQUALISER.title)
                    when (setting) {
                        Setting.ONLINE ->
                            SwitchRow(
                                title = title,
                                icon = setting.icon,
                                supporting =
                                    detail
                                        ?: if (state.online) stringResource(R.string.settings_online_on)
                                        else stringResource(R.string.settings_online_off),
                                checked = state.online,
                                onCheckedChange = presses::setOnline,
                                modifier = Modifier.testTag("setting-online"),
                            )
                        Setting.EXPLORE ->
                            SwitchRow(
                                title = title,
                                icon = setting.icon,
                                supporting = detail ?: ownDetail,
                                checked = state.explore,
                                onCheckedChange = presses::setExplore,
                                modifier = Modifier.testTag("setting-explore"),
                            )
                        Setting.SUGGESTED_BY ->
                            ChoiceRow(
                                title = title,
                                choices = suggestedByChoices(words),
                                selected = state.suggestedBy,
                                onChoose = presses::suggestBy,
                                icon = setting.icon,
                                supporting = detail,
                                modifier = Modifier.testTag("setting-suggested-by"),
                            )
                        Setting.APPEARANCE ->
                            SettingRow(
                                title = title,
                                icon = setting.icon,
                                supporting =
                                    detail
                                        ?: listOf(
                                                stringResource(state.appearance.mode.label),
                                                stringResource(state.appearance.accentLabel),
                                            )
                                            .joinToString(" · "),
                                modifier = Modifier.testTag("setting-appearance"),
                                onClick = { setting.destination?.let(presses::openSetting) },
                            )
                        Setting.NOTIFICATIONS ->
                            SettingRow(
                                title = title,
                                icon = setting.icon,
                                supporting =
                                    if (state.notifications) {
                                        stringResource(R.string.settings_notifications_allowed)
                                    } else {
                                        stringResource(R.string.settings_notifications_not_allowed)
                                    },
                                trailing =
                                    if (state.notifications) null
                                    else {
                                        {
                                            FilledTonalButton(
                                                onClick = presses::allowNotifications,
                                                modifier = Modifier.testTag("allow-notifications"),
                                            ) {
                                                Text(
                                                    stringResource(
                                                        R.string.settings_notifications_allow
                                                    )
                                                )
                                            }
                                        }
                                    },
                            )
                        Setting.UPDATES ->
                            SwitchRow(
                                title = title,
                                icon = setting.icon,
                                supporting =
                                    detail
                                        ?: when {
                                            !state.asksForUpdates ->
                                                stringResource(R.string.settings_updates_nowhere)
                                            state.checksForUpdates -> ownDetail
                                            else -> stringResource(R.string.settings_updates_off)
                                        },
                                checked = state.checksForUpdates,
                                onCheckedChange = presses::checkForUpdates,
                                modifier = Modifier.testTag("setting-updates"),
                            )
                        Setting.WELCOME_TOUR ->
                            SettingRow(
                                title = title,
                                icon = setting.icon,
                                supporting = detail ?: ownDetail,
                                modifier = Modifier.testTag("setting-welcome-tour"),
                                onClick = presses::openTour,
                            )
                        Setting.VERSION ->
                            Column {
                                SettingRow(
                                    title = stringResource(R.string.app_name),
                                    icon = setting.icon,
                                    supporting = stringResource(R.string.settings_version, state.version),
                                )
                                state.newerRelease?.let { newer ->
                                    NewerReleaseRow(
                                        newer,
                                        state.version,
                                        onOpen = { presses.openRelease(newer.page) },
                                        onDismiss = { presses.dismissRelease(newer.version) },
                                    )
                                }
                            }
                        Setting.EQUALISER ->
                            SettingRow(
                                title = title,
                                icon = setting.icon,
                                supporting = detail ?: equaliserStatus(words, state.preferences),
                                modifier = Modifier.testTag("setting-equaliser"),
                                onClick = { setting.destination?.let(presses::openSetting) },
                            )
                        Setting.OUTPUT ->
                            SettingRow(
                                title = title,
                                icon = setting.icon,
                                supporting = detail ?: state.route?.name ?: ownDetail,
                                modifier = Modifier.testTag("setting-output"),
                                onClick = { setting.destination?.let(presses::openSetting) },
                            )
                        else ->
                            SettingRow(
                                title = title,
                                icon = setting.icon,
                                supporting =
                                    (detail ?: ownDetail).let {
                                        if (setting.onRoot) it else "$equaliser · $it"
                                    },
                                modifier = Modifier.testTag("setting-${setting.name.lowercase()}"),
                                onClick = { setting.destination?.let(presses::openSetting) },
                            )
                    }
                }
            }
        }
    }
}

@Composable
private fun NewerReleaseRow(
    newer: NewerRelease,
    thisBuild: String,
    onOpen: () -> Unit,
    onDismiss: () -> Unit,
) {
    SettingRow(
        title = stringResource(R.string.settings_newer_release, newer.version),
        icon = Icons.Rounded.NewReleases,
        supporting = stringResource(R.string.settings_newer_release_this_build, thisBuild),
        modifier = Modifier.testTag("newer-release"),
        onClick = onOpen,
        trailing = {
            IconButton(onClick = onDismiss, modifier = Modifier.testTag("dismiss-the-release")) {
                Icon(
                    Icons.Rounded.Clear,
                    contentDescription = stringResource(R.string.settings_newer_release_dismiss),
                )
            }
        },
    )
}

@Composable
private fun SettingsSearch(query: String, onQuery: (String) -> Unit) {
    TextField(
        value = query,
        onValueChange = onQuery,
        placeholder = { Text(stringResource(R.string.settings_search)) },
        leadingIcon = { Icon(Icons.Rounded.Search, contentDescription = null) },
        trailingIcon =
            if (query.isEmpty()) null
            else {
                {
                    IconButton(onClick = { onQuery("") }) {
                        Icon(
                            Icons.Rounded.Clear,
                            contentDescription = stringResource(R.string.settings_search_clear),
                        )
                    }
                }
            },
        singleLine = true,
        shape = CircleShape,
        colors =
            TextFieldDefaults.colors(
                focusedContainerColor = MaterialTheme.colorScheme.surfaceContainerHigh,
                unfocusedContainerColor = MaterialTheme.colorScheme.surfaceContainerHigh,
                focusedIndicatorColor = Color.Transparent,
                unfocusedIndicatorColor = Color.Transparent,
            ),
        modifier =
            Modifier.fillMaxWidth()
                .padding(horizontal = Sizes.gutter, vertical = 8.dp)
                .testTag("settings-search"),
    )
}

@Composable
private fun SoundingThrough(name: String, format: String?, onOpen: () -> Unit) {
    val scheme = MaterialTheme.colorScheme
    val opens = stringResource(Setting.OUTPUT.title)
    Column(
        Modifier.fillMaxWidth()
            .clickable(onClickLabel = opens, role = Role.Button, onClick = onOpen)
            .padding(horizontal = Sizes.gutter, vertical = 12.dp)
            .testTag("setting-output")
    ) {
        Text(
            stringResource(R.string.settings_sounding_through),
            style = MaterialTheme.typography.labelLarge,
            color = scheme.onSurfaceVariant,
        )
        Row(verticalAlignment = Alignment.CenterVertically) {
            SuppliedText(name, style = SleeveType.headline(name), modifier = Modifier.weight(1f, fill = false))
            OpensChevron()
        }
        if (format != null) SpecText(format)
    }
}
