package org.resonate.android.ui.settings

import org.resonate.android.ui.navigation.Navigator
import org.resonate.android.nativecore.TidalAuthorization
import androidx.compose.runtime.remember
import android.net.Uri
import androidx.annotation.StringRes
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.width
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.rounded.OpenInNew
import androidx.compose.material.icons.automirrored.rounded.QueueMusic
import androidx.compose.material.icons.rounded.CheckCircle
import androidx.compose.material.icons.rounded.Cloud
import androidx.compose.material.icons.rounded.ContentCopy
import androidx.compose.material.icons.rounded.Delete
import androidx.compose.material.icons.rounded.Dns
import androidx.compose.material.icons.rounded.Lock
import androidx.compose.material.icons.rounded.MusicNote
import androidx.compose.material.icons.rounded.Waves
import androidx.compose.material3.Button
import androidx.compose.material3.Card
import androidx.compose.material3.CardDefaults
import androidx.compose.material3.FilledTonalButton
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.unit.dp
import androidx.lifecycle.ViewModel
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import androidx.lifecycle.viewModelScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.SharingStarted
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.combine
import kotlinx.coroutines.flow.stateIn
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import org.resonate.android.ProviderAccountBook
import org.resonate.android.R
import org.resonate.android.emptyAccount
import org.resonate.android.holdsAQuickConnectSession
import org.resonate.android.nativecore.DownloadAccount
import org.resonate.android.nativecore.MusicProvider
import org.resonate.android.ui.Resonate
import org.resonate.android.ui.components.Page
import org.resonate.android.ui.components.Sizes
import org.resonate.android.ui.navigation.LocalNavigator
import org.resonate.android.ui.navigation.Screen
import org.resonate.android.ui.resonateViewModel
import org.resonate.android.withoutTheQuickConnectSession
import org.resonate.android.words

class ProviderAccountViewModel(
    private val resonate: Resonate,
    private val id: Long,
    private val provider: MusicProvider,
) : ViewModel() {
    private val features = resonate.features
    private val keptId = MutableStateFlow(id)

    val kept = keptId.asStateFlow()
    val book = features.providerAccounts
    val stored: StateFlow<DownloadAccount?> =
        combine(book, keptId) { all, key -> all?.account(key)?.account }
            .stateIn(viewModelScope, SharingStarted.Eagerly, null)
    val authorization = features.tidalAuthorization
    val busy = features.tidalBusy
    val jellyfinCode = features.jellyfinCode
    val jellyfinBusy = features.jellyfinBusy
    var draft by
        mutableStateOf<DownloadAccount?>(
            if (id == ProviderAccountBook.UNSAVED) emptyAccount(provider) else null
        )
        private set
    private var identity: String? = null
    private var followed: DownloadAccount? = null

    init {
        viewModelScope.launch {
            stored.collect { account ->
                if (account == null) return@collect
                val seen = accountIdentity(account)
                if (seen != identity) {
                    identity = seen
                    val typed = draft
                    draft =
                        when {
                            typed == null || typed == followed -> account
                            account.holdsAQuickConnectSession() ->
                                typed.copy(
                                    user = account.user,
                                    password = "",
                                    token = account.token,
                                    userId = account.userId,
                                    device = account.device,
                                )
                            else -> typed.copy(refreshToken = account.refreshToken)
                        }
                }
                followed = account
            }
        }
    }

    fun edit(change: (DownloadAccount) -> DownloadAccount) {
        draft = draft?.let(change)
    }

    fun save() {
        draft?.let { features.saveProviderAccount(keptId.value, lettingASessionGo(it.trimmed())) }
    }

    private fun lettingASessionGo(account: DownloadAccount): DownloadAccount {
        val before = stored.value
        val moved = before != null && before.server.trim() != account.server.trim()
        val typed = account.password.isNotEmpty()
        return if (account.holdsAQuickConnectSession() && (moved || typed))
            account.withoutTheQuickConnectSession()
        else account
    }

    fun quickConnect() {
        val account = draft?.trimmed()?.let { lettingASessionGo(it) } ?: return
        resonate.attempt(viewModelScope) {
            val key =
                withContext(Dispatchers.IO) { features.keepProviderAccount(keptId.value, account) }
            keptId.value = key
            features.quickConnectJellyfin(key, account)
        }
    }

    fun cancelQuickConnect() =
        resonate.attempt(viewModelScope) { native ->
            withContext(Dispatchers.IO) { native.cancelJellyfinQuickConnect() }
        }

    fun remove() = features.removeProviderAccount(keptId.value)

    fun signIn() {
        val account = draft?.trimmed() ?: return
        resonate.attempt(viewModelScope) {
            val key =
                withContext(Dispatchers.IO) { features.keepProviderAccount(keptId.value, account) }
            keptId.value = key
            features.authorizeTidal(key, account)
        }
    }

    fun cancelSignIn() =
        resonate.attempt(viewModelScope) { native ->
            withContext(Dispatchers.IO) { native.cancelTidalAuthorization() }
        }

    fun open(link: String) = resonate.host.open(Uri.parse(link))
}

internal fun iconFor(provider: MusicProvider): ImageVector =
    when (provider) {
        MusicProvider.MONOCHROME -> Icons.Rounded.MusicNote
        MusicProvider.HIFI_API -> Icons.Rounded.Waves
        MusicProvider.SUBSONIC,
        MusicProvider.JELLYFIN -> Icons.Rounded.Dns
        MusicProvider.TIDAL -> Icons.Rounded.Cloud
        MusicProvider.APPLE_MUSIC -> Icons.AutoMirrored.Rounded.QueueMusic
    }

private fun needsAServer(provider: MusicProvider): Boolean =
    provider == MusicProvider.SUBSONIC || provider == MusicProvider.JELLYFIN

@StringRes
private fun fieldLabel(field: ProviderField, provider: MusicProvider): Int =
    when (field) {
        ProviderField.SERVER ->
            if (needsAServer(provider)) R.string.provider_field_server
            else R.string.provider_field_server_optional
        ProviderField.USER -> R.string.provider_field_user
        ProviderField.PASSWORD ->
            if (provider == MusicProvider.HIFI_API) R.string.provider_field_key
            else R.string.provider_field_password
        ProviderField.CLIENT_ID -> R.string.provider_field_client_id
        ProviderField.CLIENT_SECRET -> R.string.provider_field_client_secret
        ProviderField.REFRESH_TOKEN -> R.string.provider_field_refresh_token
    }

@StringRes
private fun supportOf(field: ProviderField, provider: MusicProvider): Int? =
    when (field) {
        ProviderField.SERVER ->
            when (provider) {
                MusicProvider.SUBSONIC -> R.string.provider_field_server_subsonic
                MusicProvider.JELLYFIN -> R.string.provider_field_server_jellyfin
                else -> R.string.provider_field_server_hosted
            }
        ProviderField.REFRESH_TOKEN -> R.string.provider_field_refresh_token_detail
        else -> null
    }

private val secretFields =
    setOf(ProviderField.PASSWORD, ProviderField.CLIENT_SECRET, ProviderField.REFRESH_TOKEN)

data class ProviderAccountState(
    val provider: MusicProvider,
    val openedUnsaved: Boolean,
    val adding: Boolean,
    val draft: DownloadAccount?,
    val stored: DownloadAccount?,
    val authorization: TidalAuthorization?,
    val busy: Boolean,
    val jellyfinCode: String?,
    val jellyfinBusy: Boolean,
)

interface ProviderAccountPresses {
    fun editAccount(field: ProviderField, value: String)

    fun saveAccount()

    fun removeAccount()

    fun signInToTidal()

    fun openVerification()

    fun copyVerificationCode()

    fun cancelTidalSignIn()

    fun quickConnect()

    fun cancelQuickConnect()
}

private class ModelProviderAccountPresses(
    private val model: ProviderAccountViewModel,
    private val navigator: Navigator,
    private val copy: (String) -> Unit,
) : ProviderAccountPresses {
    override fun editAccount(field: ProviderField, value: String) =
        model.edit { it.with(field, value) }

    override fun saveAccount() {
        model.save()
        navigator.back()
    }

    override fun removeAccount() {
        model.remove()
        navigator.back()
    }

    override fun signInToTidal() = model.signIn()

    override fun openVerification() {
        model.authorization.value?.verifyAt?.let(model::open)
    }

    override fun copyVerificationCode() {
        model.authorization.value?.userCode?.let(copy)
    }

    override fun cancelTidalSignIn() {
        model.cancelSignIn()
    }

    override fun quickConnect() = model.quickConnect()

    override fun cancelQuickConnect() {
        model.cancelQuickConnect()
    }
}

@Composable
fun ProviderAccountScreen(screen: Screen.ProviderAccount) {
    val navigator = LocalNavigator.current
    val provider = MusicProvider.entries.firstOrNull { it.name == screen.provider }
    if (provider == null) {
        LaunchedEffect(Unit) { navigator.back() }
        return
    }
    if (provider == MusicProvider.APPLE_MUSIC) {
        AppleMusicScreen()
        return
    }
    val model =
        resonateViewModel(key = "provider-account-${screen.id}-${screen.provider}") {
            ProviderAccountViewModel(it, screen.id, provider)
        }
    val stored by model.stored.collectAsStateWithLifecycle()
    val kept by model.kept.collectAsStateWithLifecycle()
    val authorization by model.authorization.collectAsStateWithLifecycle()
    val busy by model.busy.collectAsStateWithLifecycle()
    val jellyfinCode by model.jellyfinCode.collectAsStateWithLifecycle()
    val jellyfinBusy by model.jellyfinBusy.collectAsStateWithLifecycle()
    val copy = rememberCopy()
    val tidalCode = stringResource(R.string.provider_tidal_code)
    val presses =
        remember(model, navigator, copy, tidalCode) {
            ModelProviderAccountPresses(model, navigator) { copy(tidalCode, it) }
        }
    ProviderAccountPage(
        ProviderAccountState(
            provider = provider,
            openedUnsaved = screen.id == ProviderAccountBook.UNSAVED,
            adding = kept == ProviderAccountBook.UNSAVED,
            draft = model.draft,
            stored = stored,
            authorization = authorization,
            busy = busy,
            jellyfinCode = jellyfinCode,
            jellyfinBusy = jellyfinBusy,
        ),
        presses,
    )
}

@Composable
fun ProviderAccountPage(state: ProviderAccountState, presses: ProviderAccountPresses) {
    val provider = state.provider
    val draft = state.draft
    val stored = state.stored
    val busy = state.busy
    val adding = state.adding
    var removing by rememberSaveable { mutableStateOf(false) }
    val words = words()
    val title =
        if (state.openedUnsaved)
            stringResource(R.string.provider_add_named, providerName(provider))
        else providerName(provider)
    Page(title, supplied = true) { padding ->
        val account = draft
        if (account == null) {
            Loading(padding)
            return@Page
        }
        val unsaved = stored?.let { it.trimmed() != account.trimmed() } ?: true
        SettingsList(padding, Modifier.testTag("provider-account-list")) {
            item(key = "about") { Note(providerDetail(words, provider)) }
            providerFields(provider).forEach { field ->
                item(key = "field-${field.name}") {
                    Field(
                        value = account.valueOf(field),
                        onValueChange = { value -> presses.editAccount(field, value) },
                        label = stringResource(fieldLabel(field, provider)),
                        supporting = supportOf(field, provider)?.let { stringResource(it) },
                        secret = field in secretFields,
                        keyboardType =
                            if (field == ProviderField.SERVER) KeyboardType.Uri else KeyboardType.Text,
                        modifier = Modifier.testTag("provider-${field.name.lowercase()}"),
                    )
                }
            }
            if (provider == MusicProvider.TIDAL) {
                item(key = "tidal") {
                    TidalSignIn(
                        signedIn = stored?.refreshToken?.isNotEmpty() == true,
                        busy = busy,
                        code = state.authorization?.userCode?.takeIf { busy },
                        onSignIn = presses::signInToTidal,
                        onOpen = presses::openVerification,
                        onCopy = presses::copyVerificationCode,
                        onCancel = presses::cancelTidalSignIn,
                    )
                }
            }
            if (provider == MusicProvider.JELLYFIN && offersQuickConnect(account.server)) {
                item(key = "jellyfin-quick-connect") {
                    JellyfinQuickConnect(
                        signedIn = stored?.holdsAQuickConnectSession() == true,
                        canAsk = account.server.isNotBlank(),
                        busy = state.jellyfinBusy,
                        code = state.jellyfinCode,
                        onSignIn = presses::quickConnect,
                        onCancel = presses::cancelQuickConnect,
                    )
                }
            }
            item(key = "save") {
                ButtonRow {
                    if (!adding) {
                        TextButton(
                            onClick = { removing = true },
                            modifier = Modifier.testTag("remove-provider"),
                        ) {
                            Text(stringResource(R.string.provider_remove))
                        }
                    }
                    Button(
                        onClick = presses::saveAccount,
                        enabled = unsaved,
                        modifier = Modifier.testTag("save-provider"),
                    ) {
                        Text(
                            stringResource(
                                if (adding) R.string.provider_add else R.string.provider_save
                            )
                        )
                    }
                }
            }
            item(key = "keystore") {
                Footnote(stringResource(R.string.provider_keystore))
            }
        }
    }
    if (removing) {
        ConfirmDialog(
            title = stringResource(R.string.provider_remove_named, providerName(provider)),
            text = stringResource(R.string.provider_remove_detail),
            confirm = stringResource(R.string.provider_remove),
            icon = Icons.Rounded.Delete,
            destructive = true,
            onConfirm = presses::removeAccount,
            onDismiss = { removing = false },
        )
    }
}

@Composable
private fun TidalSignIn(
    signedIn: Boolean,
    busy: Boolean,
    code: String?,
    onSignIn: () -> Unit,
    onOpen: () -> Unit,
    onCopy: () -> Unit,
    onCancel: () -> Unit,
) {
    SettingRow(
        title =
            stringResource(
                if (signedIn) R.string.provider_tidal_signed_in
                else R.string.provider_tidal_signed_out
            ),
        icon = if (signedIn) Icons.Rounded.CheckCircle else Icons.Rounded.Lock,
        supporting =
            stringResource(
                if (signedIn) R.string.provider_tidal_signed_in_detail
                else R.string.provider_tidal_signed_out_detail
            ),
        trailing = if (busy && code == null) ({ SmallLoading() }) else null,
    )
    if (!busy) {
        ButtonRow {
            FilledTonalButton(onClick = onSignIn, modifier = Modifier.testTag("tidal-sign-in")) {
                Text(
                    stringResource(
                        if (signedIn) R.string.provider_tidal_sign_in_again
                        else R.string.provider_tidal_sign_in
                    )
                )
            }
        }
    }
    if (code != null) {
        Card(
            modifier =
                Modifier.fillMaxWidth()
                    .padding(horizontal = Sizes.gutter, vertical = 8.dp)
                    .semantics { liveRegion = LiveRegionMode.Polite },
            shape = MaterialTheme.shapes.extraLarge,
            colors =
                CardDefaults.cardColors(
                    containerColor = MaterialTheme.colorScheme.secondaryContainer,
                    contentColor = MaterialTheme.colorScheme.onSecondaryContainer,
                ),
        ) {
            Column(Modifier.padding(vertical = 16.dp)) {
                Row(
                    Modifier.padding(horizontal = 16.dp),
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    SmallLoading()
                    Spacer(Modifier.width(12.dp))
                    Text(
                        stringResource(R.string.provider_tidal_enter_code),
                        style = MaterialTheme.typography.bodyMedium,
                    )
                }
                CodeText(code)
                ButtonRow {
                    TextButton(onClick = onCancel) {
                        Text(stringResource(R.string.provider_tidal_cancel))
                    }
                    OutlinedButton(onClick = onCopy) {
                        Icon(Icons.Rounded.ContentCopy, contentDescription = null)
                        Spacer(Modifier.width(8.dp))
                        Text(stringResource(R.string.provider_tidal_copy))
                    }
                    Button(onClick = onOpen) {
                        Icon(Icons.AutoMirrored.Rounded.OpenInNew, contentDescription = null)
                        Spacer(Modifier.width(8.dp))
                        Text(stringResource(R.string.provider_tidal_open))
                    }
                }
            }
        }
    }
}

private fun offersQuickConnect(server: String): Boolean =
    !server.trim().trimEnd('/').endsWith("/emby", ignoreCase = true)

@Composable
private fun JellyfinQuickConnect(
    signedIn: Boolean,
    canAsk: Boolean,
    busy: Boolean,
    code: String?,
    onSignIn: () -> Unit,
    onCancel: () -> Unit,
) {
    SettingRow(
        title = if (signedIn) stringResource(R.string.provider_jellyfin_signed_in) else stringResource(R.string.provider_jellyfin_quick_connect),
        icon = if (signedIn) Icons.Rounded.CheckCircle else Icons.Rounded.Lock,
        supporting =
            if (signedIn) stringResource(R.string.provider_jellyfin_signed_in_detail)
            else stringResource(R.string.provider_jellyfin_signed_out_detail),
        trailing = if (busy && code == null) ({ SmallLoading() }) else null,
    )
    if (!busy) {
        ButtonRow {
            FilledTonalButton(
                onClick = onSignIn,
                enabled = canAsk,
                modifier = Modifier.testTag("jellyfin-quick-connect"),
            ) {
                Text(
                    stringResource(
                        if (signedIn) R.string.provider_jellyfin_sign_in_again
                        else R.string.provider_jellyfin_sign_in
                    )
                )
            }
        }
    }
    if (code != null) {
        Card(
            modifier =
                Modifier.fillMaxWidth()
                    .padding(horizontal = Sizes.gutter, vertical = 8.dp)
                    .semantics { liveRegion = LiveRegionMode.Polite },
            shape = MaterialTheme.shapes.extraLarge,
            colors =
                CardDefaults.cardColors(
                    containerColor = MaterialTheme.colorScheme.secondaryContainer,
                    contentColor = MaterialTheme.colorScheme.onSecondaryContainer,
                ),
        ) {
            Column(Modifier.padding(vertical = 16.dp)) {
                Row(
                    Modifier.padding(horizontal = 16.dp),
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    SmallLoading()
                    Spacer(Modifier.width(12.dp))
                    Text(
                        stringResource(R.string.provider_jellyfin_approve_code),
                        style = MaterialTheme.typography.bodyMedium,
                    )
                }
                CodeText(code)
                ButtonRow {
                    TextButton(
                        onClick = onCancel,
                        modifier = Modifier.testTag("jellyfin-quick-connect-cancel"),
                    ) {
                        Text(stringResource(R.string.provider_jellyfin_cancel))
                    }
                }
            }
        }
    }
}
