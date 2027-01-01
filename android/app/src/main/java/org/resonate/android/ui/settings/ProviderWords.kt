package org.resonate.android.ui.settings

import org.resonate.android.ProviderAccountBook
import org.resonate.android.R
import org.resonate.android.Readiness
import org.resonate.android.ServiceUse
import org.resonate.android.Words
import org.resonate.android.nativecore.DownloadAccount
import org.resonate.android.nativecore.MusicProvider
import org.resonate.android.nativecore.ServiceBackend
import org.resonate.android.use

enum class ProviderField {
    SERVER,
    USER,
    PASSWORD,
    CLIENT_ID,
    CLIENT_SECRET,
    REFRESH_TOKEN,
}

val providersShown =
    listOf(
        MusicProvider.MONOCHROME,
        MusicProvider.HIFI_API,
        MusicProvider.SUBSONIC,
        MusicProvider.JELLYFIN,
        MusicProvider.TIDAL,
        MusicProvider.APPLE_MUSIC,
    )

fun providerName(provider: MusicProvider): String =
    when (provider) {
        MusicProvider.MONOCHROME -> "Monochrome"
        MusicProvider.HIFI_API -> "hifi-api"
        MusicProvider.SUBSONIC -> "Subsonic"
        MusicProvider.JELLYFIN -> "Jellyfin"
        MusicProvider.TIDAL -> "TIDAL"
        MusicProvider.APPLE_MUSIC -> "Apple Music"
    }

fun providerDetail(words: Words, provider: MusicProvider): String =
    words.string(
        when (provider) {
            MusicProvider.MONOCHROME -> R.string.provider_detail_monochrome
            MusicProvider.HIFI_API -> R.string.provider_detail_hifi_api
            MusicProvider.SUBSONIC -> R.string.provider_detail_subsonic
            MusicProvider.JELLYFIN -> R.string.provider_detail_jellyfin
            MusicProvider.TIDAL -> R.string.provider_detail_tidal
            MusicProvider.APPLE_MUSIC -> R.string.provider_detail_apple_music
        }
    )

fun providerFields(provider: MusicProvider): List<ProviderField> =
    when (provider) {
        MusicProvider.MONOCHROME -> listOf(ProviderField.SERVER)
        MusicProvider.HIFI_API -> listOf(ProviderField.SERVER, ProviderField.PASSWORD)
        MusicProvider.SUBSONIC,
        MusicProvider.JELLYFIN ->
            listOf(ProviderField.SERVER, ProviderField.USER, ProviderField.PASSWORD)
        MusicProvider.TIDAL ->
            listOf(ProviderField.CLIENT_ID, ProviderField.CLIENT_SECRET, ProviderField.REFRESH_TOKEN)
        MusicProvider.APPLE_MUSIC -> emptyList()
    }

fun accountIdentity(account: DownloadAccount): String =
    "${account.provider.name}:${account.refreshToken}:${account.token}:${account.device}"

fun DownloadAccount.valueOf(field: ProviderField): String =
    when (field) {
        ProviderField.SERVER -> server
        ProviderField.USER -> user
        ProviderField.PASSWORD -> password
        ProviderField.CLIENT_ID -> clientId
        ProviderField.CLIENT_SECRET -> clientSecret
        ProviderField.REFRESH_TOKEN -> refreshToken
    }

fun DownloadAccount.with(field: ProviderField, value: String): DownloadAccount =
    when (field) {
        ProviderField.SERVER -> copy(server = value)
        ProviderField.USER -> copy(user = value)
        ProviderField.PASSWORD -> copy(password = value)
        ProviderField.CLIENT_ID -> copy(clientId = value)
        ProviderField.CLIENT_SECRET -> copy(clientSecret = value)
        ProviderField.REFRESH_TOKEN -> copy(refreshToken = value)
    }

fun DownloadAccount.trimmed(): DownloadAccount =
    copy(server = server.trim(), user = user.trim(), clientId = clientId.trim())

fun readinessWords(words: Words, readiness: Readiness): String =
    words.string(
        when (readiness) {
            Readiness.READY -> R.string.provider_ready
            Readiness.MISSING_SERVER -> R.string.provider_missing_server
            Readiness.MISSING_LOGIN -> R.string.provider_missing_login
            Readiness.MISSING_CLIENT -> R.string.provider_missing_client
            Readiness.NEEDS_SIGN_IN -> R.string.provider_needs_sign_in
            Readiness.SIGNED_OUT -> R.string.provider_signed_out
        }
    )

fun accountLocation(words: Words, account: DownloadAccount): String {
    val server = account.server.trim().substringAfter("://").trimEnd('/')
    return when {
        server.isNotEmpty() -> server
        account.provider == MusicProvider.TIDAL || account.provider == MusicProvider.APPLE_MUSIC ->
            words.string(R.string.provider_location_subscription)
        account.provider == MusicProvider.HIFI_API && account.password.isNotBlank() ->
            words.string(R.string.provider_location_own_server)
        account.provider == MusicProvider.SUBSONIC ||
            account.provider == MusicProvider.JELLYFIN ->
            words.string(R.string.provider_location_no_server)
        else -> words.string(R.string.provider_location_hosted)
    }
}

fun accountSummary(words: Words, account: DownloadAccount, on: Boolean, readiness: Readiness): String {
    val status = if (on) readinessWords(words, readiness) else words.string(R.string.provider_off)
    return "${accountLocation(words, account)} · $status"
}

fun useLabel(words: Words, use: ServiceUse): String =
    words.string(
        when (use) {
            ServiceUse.STREAM_AND_DOWNLOAD -> R.string.service_use_both
            ServiceUse.STREAM -> R.string.service_use_stream
            ServiceUse.DOWNLOAD -> R.string.service_use_download
            ServiceUse.NOTHING -> R.string.service_use_nothing
        }
    )

fun useDetail(words: Words, use: ServiceUse): String =
    words.string(
        when (use) {
            ServiceUse.STREAM_AND_DOWNLOAD -> R.string.service_use_both_detail
            ServiceUse.STREAM -> R.string.service_use_stream_detail
            ServiceUse.DOWNLOAD -> R.string.service_use_download_detail
            ServiceUse.NOTHING -> R.string.service_use_nothing_detail
        }
    )

fun serviceStanding(words: Words, service: ServiceBackend, book: ProviderAccountBook): String {
    if (service.setUp) return useLabel(words, service.use)
    val provider = providerOf(service.scheme) ?: return words.string(R.string.service_hosted_off)
    val kept = book.kept.firstOrNull { it.account.provider == provider }
    return when {
        kept == null -> words.string(R.string.service_not_set_up)
        !kept.on -> words.string(R.string.service_account_off)
        else -> readinessWords(words, book.readiness(kept))
    }
}

fun accountsLead(words: Words, count: Int): String =
    if (count == 0) words.string(R.string.providers_lead_none)
    else words.plural(R.plurals.providers_lead, count, count)
