package org.resonate.android.ui.settings

import org.resonate.android.ui.navigation.Navigator
import androidx.compose.runtime.remember
import androidx.compose.ui.Modifier
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.Add
import androidx.compose.material.icons.rounded.Cloud
import androidx.compose.material.icons.rounded.CloudDownload
import androidx.compose.material.icons.rounded.PlayCircle
import androidx.compose.material.icons.rounded.SignalCellularAlt
import androidx.compose.material3.Switch
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.res.stringResource
import androidx.lifecycle.ViewModel
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import org.resonate.android.ProviderAccountBook
import org.resonate.android.R
import org.resonate.android.ServiceRole
import org.resonate.android.leavesOn
import org.resonate.android.nativecore.ServiceBackend
import org.resonate.android.offers
import org.resonate.android.ui.Resonate
import org.resonate.android.ui.components.Page
import org.resonate.android.ui.components.SectionHeader
import org.resonate.android.ui.navigation.LocalNavigator
import org.resonate.android.ui.navigation.Screen
import org.resonate.android.ui.resonateViewModel
import org.resonate.android.words

class ProvidersViewModel(resonate: Resonate) : ViewModel() {
    private val features = resonate.features

    val book = features.providerAccounts
    val hostedServices = features.hostedServices
    val downloadOnMetered = features.downloadOnMetered
    val online = features.online
    val backends = features.served.backends

    fun turn(id: Long, on: Boolean) = features.turnProviderAccount(id, on)

    fun setHostedServices(enabled: Boolean) = features.setHostedServices(enabled)

    fun setDownloadOnMetered(enabled: Boolean) = features.setDownloadOnMetered(enabled)

    fun turnService(scheme: String, role: ServiceRole, on: Boolean) =
        features.turnService(scheme, role, on)
}

data class ProvidersState(
    val book: ProviderAccountBook?,
    val hostedServices: Boolean,
    val downloadOnMetered: Boolean,
    val online: Boolean,
    val backends: List<ServiceBackend>,
)

interface ProvidersPresses {
    fun open(screen: Screen)

    fun turnAccount(id: Long, on: Boolean)

    fun setHostedServices(enabled: Boolean)

    fun setDownloadOnMetered(enabled: Boolean)

    fun turnService(scheme: String, role: ServiceRole, on: Boolean)
}

private class ModelProvidersPresses(
    private val model: ProvidersViewModel,
    private val navigator: Navigator,
) : ProvidersPresses {
    override fun open(screen: Screen) = navigator.open(screen)

    override fun turnAccount(id: Long, on: Boolean) = model.turn(id, on)

    override fun setHostedServices(enabled: Boolean) = model.setHostedServices(enabled)

    override fun setDownloadOnMetered(enabled: Boolean) = model.setDownloadOnMetered(enabled)

    override fun turnService(scheme: String, role: ServiceRole, on: Boolean) =
        model.turnService(scheme, role, on)
}

@Composable
fun ProvidersScreen() {
    val model = resonateViewModel { ProvidersViewModel(it) }
    val navigator = LocalNavigator.current
    val book by model.book.collectAsStateWithLifecycle()
    val hostedServices by model.hostedServices.collectAsStateWithLifecycle()
    val downloadOnMetered by model.downloadOnMetered.collectAsStateWithLifecycle()
    val online by model.online.collectAsStateWithLifecycle()
    val backends by model.backends.collectAsStateWithLifecycle()
    val presses = remember(model, navigator) { ModelProvidersPresses(model, navigator) }
    ProvidersPage(ProvidersState(book, hostedServices, downloadOnMetered, online, backends), presses)
}

@Composable
fun ProvidersPage(state: ProvidersState, presses: ProvidersPresses) {
    val words = words()
    Page(stringResource(R.string.providers_title)) { padding ->
        val all = state.book
        if (all == null) {
            Loading(padding)
            return@Page
        }
        SettingsList(padding, Modifier.testTag("providers-list")) {
            item(key = "intro") {
                Note(
                    stringResource(R.string.providers_intro, accountsLead(words, all.asked.size))
                )
            }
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
            item(key = "sources-header") { SectionHeader(stringResource(R.string.providers_yours)) }
            if (all.kept.isEmpty()) {
                item(key = "none") { Note(stringResource(R.string.providers_none)) }
            }
            all.kept.forEach { kept ->
                item(key = "account-${kept.id}") {
                    SettingRow(
                        title = providerName(kept.account.provider),
                        icon = iconFor(kept.account.provider),
                        supporting = accountSummary(words, kept.account, kept.on),
                        trailing = {
                            Switch(
                                checked = kept.on,
                                onCheckedChange = { presses.turnAccount(kept.id, it) },
                                modifier = Modifier.testTag("provider-on-${kept.id}"),
                            )
                        },
                        onClick = {
                            presses.open(
                                Screen.ProviderAccount(kept.id, kept.account.provider.name)
                            )
                        },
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
                            presses.open(
                                Screen.ProviderAccount(ProviderAccountBook.UNSAVED, provider.name)
                            )
                        },
                        modifier = Modifier.testTag("add-${provider.name.lowercase()}"),
                    )
                }
            }
            item(key = "roles-header") { SectionHeader(stringResource(R.string.providers_roles)) }
            if (state.backends.isEmpty()) {
                item(key = "roles-none") {
                    Note(
                        stringResource(
                            if (state.online) R.string.providers_roles_none
                            else R.string.providers_roles_offline
                        )
                    )
                }
            }
            state.backends.forEach { service ->
                ServiceRole.entries.filter(service::offers).forEach { role ->
                    item(key = "role-${service.scheme}-${role.kept}") {
                        ServiceRoleRow(service, role) { presses.turnService(service.scheme, role, it) }
                    }
                }
            }
            item(key = "keystore") {
                Footnote(stringResource(R.string.provider_keystore))
            }
        }
    }
}

@Composable
private fun ServiceRoleRow(service: ServiceBackend, role: ServiceRole, onTurn: (Boolean) -> Unit) {
    SwitchRow(
        title =
            stringResource(
                when (role) {
                    ServiceRole.STREAM -> R.string.providers_stream_from
                    ServiceRole.DOWNLOAD -> R.string.providers_download_from
                },
                service.title,
            ),
        icon =
            when (role) {
                ServiceRole.STREAM -> Icons.Rounded.PlayCircle
                ServiceRole.DOWNLOAD -> Icons.Rounded.CloudDownload
            },
        supporting =
            stringResource(
                when (role) {
                    ServiceRole.STREAM -> R.string.providers_stream_from_detail
                    ServiceRole.DOWNLOAD -> R.string.providers_download_from_detail
                }
            ),
        checked = service.leavesOn(role),
        onCheckedChange = onTurn,
        modifier = Modifier.testTag("service-${service.scheme}-${role.kept}"),
    )
}
