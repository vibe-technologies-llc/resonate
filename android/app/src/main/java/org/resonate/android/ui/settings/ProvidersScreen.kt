package org.resonate.android.ui.settings

import org.resonate.android.ui.navigation.Navigator
import androidx.compose.runtime.remember
import androidx.compose.ui.Modifier
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.Add
import androidx.compose.material.icons.rounded.Cloud
import androidx.compose.material.icons.rounded.SignalCellularAlt
import androidx.compose.material3.Switch
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.res.stringResource
import androidx.lifecycle.ViewModel
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import org.resonate.android.ProviderAccountBook
import org.resonate.android.R
import org.resonate.android.ServiceUse
import org.resonate.android.nativecore.ServiceBackend
import org.resonate.android.use
import org.resonate.android.uses
import org.resonate.android.ui.Resonate
import org.resonate.android.ui.components.Page
import org.resonate.android.ui.components.SectionHeader
import org.resonate.android.ui.components.rememberReorder
import org.resonate.android.ui.navigation.LocalNavigator
import org.resonate.android.ui.navigation.Screen
import org.resonate.android.ui.resonateViewModel
import org.resonate.android.words

class ProvidersViewModel(resonate: Resonate) : ViewModel() {
    private val features = resonate.features

    val book = features.providerAccounts
    val hostedServices = features.hostedServices
    val downloadOnMetered = features.downloadOnMetered
    val ranked = features.served.ranked

    fun turn(id: Long, on: Boolean) = features.turnProviderAccount(id, on)

    fun setHostedServices(enabled: Boolean) = features.setHostedServices(enabled)

    fun setDownloadOnMetered(enabled: Boolean) = features.setDownloadOnMetered(enabled)

    fun useService(service: ServiceBackend, use: ServiceUse) = features.useService(service, use)

    fun moveProvider(scheme: String, onto: Int) = features.moveProvider(scheme, onto)
}

data class ProvidersState(
    val book: ProviderAccountBook?,
    val hostedServices: Boolean,
    val downloadOnMetered: Boolean,
    val ranked: List<ServiceBackend>,
)

interface ProvidersPresses {
    fun open(screen: Screen)

    fun turnAccount(id: Long, on: Boolean)

    fun setHostedServices(enabled: Boolean)

    fun setDownloadOnMetered(enabled: Boolean)

    fun useService(service: ServiceBackend, use: ServiceUse)

    fun moveProvider(scheme: String, onto: Int)
}

private class ModelProvidersPresses(
    private val model: ProvidersViewModel,
    private val navigator: Navigator,
) : ProvidersPresses {
    override fun open(screen: Screen) = navigator.open(screen)

    override fun turnAccount(id: Long, on: Boolean) = model.turn(id, on)

    override fun setHostedServices(enabled: Boolean) = model.setHostedServices(enabled)

    override fun setDownloadOnMetered(enabled: Boolean) = model.setDownloadOnMetered(enabled)

    override fun useService(service: ServiceBackend, use: ServiceUse) = model.useService(service, use)

    override fun moveProvider(scheme: String, onto: Int) = model.moveProvider(scheme, onto)
}

@Composable
fun ProvidersScreen() {
    val model = resonateViewModel { ProvidersViewModel(it) }
    val navigator = LocalNavigator.current
    val book by model.book.collectAsStateWithLifecycle()
    val hostedServices by model.hostedServices.collectAsStateWithLifecycle()
    val downloadOnMetered by model.downloadOnMetered.collectAsStateWithLifecycle()
    val ranked by model.ranked.collectAsStateWithLifecycle()
    val presses = remember(model, navigator) { ModelProvidersPresses(model, navigator) }
    ProvidersPage(ProvidersState(book, hostedServices, downloadOnMetered, ranked.providers), presses)
}

@Composable
fun ProvidersPage(state: ProvidersState, presses: ProvidersPresses) {
    val words = words()
    val list = rememberLazyListState()
    val reorder =
        rememberReorder(
            items = state.ranked,
            list = list,
            keyOf = { it.scheme },
            firstIndex = { ROWS_ABOVE_THE_RANKED },
            onMove = { from, to -> state.ranked.getOrNull(from)?.let { presses.moveProvider(it.scheme, to) } },
        )
    var choosing by rememberSaveable { mutableStateOf<String?>(null) }
    Page(stringResource(R.string.providers_title)) { padding ->
        val all = state.book
        if (all == null) {
            Loading(padding)
            return@Page
        }
        SettingsList(padding, Modifier.testTag("providers-list"), list) {
            item(key = "intro") { Note(stringResource(R.string.providers_intro, accountsLead(words, all.asked.size))) }
            item(key = "ranked-header") { SectionHeader(stringResource(R.string.providers_ranked)) }
            item(key = "ranked-note") { Note(stringResource(R.string.providers_ranked_note)) }
            itemsIndexed(reorder.shown, key = { _, service -> service.scheme }) { place, service ->
                RankedRow(
                    reorder = reorder,
                    key = service.scheme,
                    title = service.title,
                    supporting = serviceStanding(words, service, all),
                    icon = iconOf(service.scheme),
                    place = place,
                    last = reorder.shown.lastIndex,
                    onMove = { presses.moveProvider(service.scheme, it) },
                    modifier = Modifier.testTag("ranked-${service.scheme}"),
                    onClick = {
                        val signIn = all.signInOf(service.scheme)
                        when {
                            service.setUp -> choosing = service.scheme
                            signIn != null -> presses.open(signIn)
                            else -> presses.setHostedServices(true)
                        }
                    },
                )
            }
            item(key = "sources-header") { SectionHeader(stringResource(R.string.providers_yours)) }
            if (all.kept.isEmpty()) {
                item(key = "none") { Note(stringResource(R.string.providers_none)) }
            }
            all.kept.forEach { kept ->
                item(key = "account-${kept.id}") {
                    SettingRow(
                        title = providerName(kept.account.provider),
                        icon = iconFor(kept.account.provider),
                        supporting = accountSummary(words, kept.account, kept.on, all.readiness(kept)),
                        trailing = {
                            Switch(
                                checked = kept.on,
                                onCheckedChange = { presses.turnAccount(kept.id, it) },
                                modifier = Modifier.testTag("provider-on-${kept.id}"),
                            )
                        },
                        onClick = { presses.open(Screen.ProviderAccount(kept.id, kept.account.provider.name)) },
                        modifier = Modifier.testTag("provider-account-${kept.id}"),
                    )
                }
            }
            item(key = "add-header") { SectionHeader(stringResource(R.string.providers_add)) }
            providersShown.filter(all::accepts).forEach { provider ->
                item(key = "add-${provider.name}") {
                    SettingRow(
                        title = providerName(provider),
                        icon = Icons.Rounded.Add,
                        supporting = providerDetail(words, provider),
                        onClick = {
                            presses.open(Screen.ProviderAccount(ProviderAccountBook.UNSAVED, provider.name))
                        },
                        modifier = Modifier.testTag("add-${provider.name.lowercase()}"),
                    )
                }
            }
            item(key = "asking-header") { SectionHeader(stringResource(R.string.providers_asking)) }
            item(key = "hosted-services") {
                SwitchRow(
                    title = stringResource(R.string.providers_hosted_services),
                    icon = Icons.Rounded.Cloud,
                    supporting = stringResource(R.string.providers_hosted_services_detail),
                    checked = state.hostedServices,
                    onCheckedChange = presses::setHostedServices,
                    modifier = Modifier.testTag("setting-hosted-services"),
                )
            }
            item(key = "download-on-metered") {
                SwitchRow(
                    title = stringResource(R.string.providers_download_on_metered),
                    icon = Icons.Rounded.SignalCellularAlt,
                    supporting = stringResource(R.string.providers_download_on_metered_detail),
                    checked = state.downloadOnMetered,
                    onCheckedChange = presses::setDownloadOnMetered,
                    modifier = Modifier.testTag("setting-download-on-metered"),
                )
            }
            item(key = "keystore") { Footnote(stringResource(R.string.provider_keystore)) }
        }
    }
    state.ranked
        .firstOrNull { it.scheme == choosing }
        ?.let { service ->
            ChoiceDialog(
                title = service.title,
                choices = service.uses.map { Choice(it, useLabel(words, it), useDetail(words, it)) },
                selected = service.use,
                onChoose = { presses.useService(service, it) },
                onDismiss = { choosing = null },
            )
        }
}

private const val ROWS_ABOVE_THE_RANKED = 3
