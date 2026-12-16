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
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.res.stringResource
import androidx.lifecycle.ViewModel
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import org.resonate.android.ProviderAccountBook
import org.resonate.android.R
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

    fun turn(id: Long, on: Boolean) = features.turnProviderAccount(id, on)

    fun setHostedServices(enabled: Boolean) = features.setHostedServices(enabled)

    fun setDownloadOnMetered(enabled: Boolean) = features.setDownloadOnMetered(enabled)
}

data class ProvidersState(
    val book: ProviderAccountBook?,
    val hostedServices: Boolean,
    val downloadOnMetered: Boolean,
)

interface ProvidersPresses {
    fun open(screen: Screen)

    fun turnAccount(id: Long, on: Boolean)

    fun setHostedServices(enabled: Boolean)

    fun setDownloadOnMetered(enabled: Boolean)
}

private class ModelProvidersPresses(
    private val model: ProvidersViewModel,
    private val navigator: Navigator,
) : ProvidersPresses {
    override fun open(screen: Screen) = navigator.open(screen)

    override fun turnAccount(id: Long, on: Boolean) = model.turn(id, on)

    override fun setHostedServices(enabled: Boolean) = model.setHostedServices(enabled)

    override fun setDownloadOnMetered(enabled: Boolean) = model.setDownloadOnMetered(enabled)
}

@Composable
fun ProvidersScreen() {
    val model = resonateViewModel { ProvidersViewModel(it) }
    val navigator = LocalNavigator.current
    val book by model.book.collectAsStateWithLifecycle()
    val hostedServices by model.hostedServices.collectAsStateWithLifecycle()
    val downloadOnMetered by model.downloadOnMetered.collectAsStateWithLifecycle()
    val presses = remember(model, navigator) { ModelProvidersPresses(model, navigator) }
    ProvidersPage(ProvidersState(book, hostedServices, downloadOnMetered), presses)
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
            item(key = "keystore") {
                Footnote(stringResource(R.string.provider_keystore))
            }
        }
    }
}
