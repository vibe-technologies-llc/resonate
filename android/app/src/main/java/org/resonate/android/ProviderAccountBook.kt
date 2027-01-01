package org.resonate.android

import org.resonate.android.nativecore.DownloadAccount
import org.resonate.android.nativecore.MintedJellyfinDevice
import org.resonate.android.nativecore.MusicProvider

enum class Readiness {
    READY,
    MISSING_SERVER,
    MISSING_LOGIN,
    MISSING_CLIENT,
    NEEDS_SIGN_IN,
    SIGNED_OUT,
}

private val HELD_ONCE = setOf(MusicProvider.TIDAL, MusicProvider.APPLE_MUSIC)

fun emptyAccount(provider: MusicProvider) = DownloadAccount(provider, "", "", "", "", "", "")

fun DownloadAccount.readiness(appleMusicSignedIn: Boolean): Readiness =
    when (provider) {
        MusicProvider.MONOCHROME,
        MusicProvider.HIFI_API -> Readiness.READY
        MusicProvider.SUBSONIC ->
            when {
                server.isBlank() -> Readiness.MISSING_SERVER
                user.isBlank() || password.isEmpty() -> Readiness.MISSING_LOGIN
                else -> Readiness.READY
            }
        MusicProvider.JELLYFIN ->
            when {
                server.isBlank() -> Readiness.MISSING_SERVER
                holdsAQuickConnectSession() -> Readiness.READY
                user.isBlank() || password.isEmpty() -> Readiness.MISSING_LOGIN
                else -> Readiness.READY
            }
        MusicProvider.TIDAL ->
            when {
                clientId.isBlank() -> Readiness.MISSING_CLIENT
                refreshToken.isBlank() -> Readiness.NEEDS_SIGN_IN
                else -> Readiness.READY
            }
        MusicProvider.APPLE_MUSIC ->
            if (appleMusicSignedIn) Readiness.READY else Readiness.SIGNED_OUT
    }

fun DownloadAccount.holdsAQuickConnectSession(): Boolean =
    token.isNotBlank() && userId.isNotBlank() && device.isNotBlank()

fun DownloadAccount.withoutTheQuickConnectSession(): DownloadAccount =
    copy(token = "", userId = "", device = "")

fun DownloadAccount.holdsAnInstallDevice(): Boolean =
    provider == MusicProvider.JELLYFIN && token.isBlank() && device.isNotBlank()

fun DownloadAccount.keepingTheInstallDeviceOf(stored: DownloadAccount?): DownloadAccount =
    if (
        provider == MusicProvider.JELLYFIN &&
            token.isBlank() &&
            device.isBlank() &&
            stored != null &&
            stored.holdsAnInstallDevice()
    ) {
        copy(device = stored.device)
    } else {
        this
    }

private fun DownloadAccount.awaitsADeviceFrom(minted: MintedJellyfinDevice): Boolean =
    provider == MusicProvider.JELLYFIN &&
        token.isBlank() &&
        device.isBlank() &&
        server.trim() == minted.server &&
        user.trim() == minted.user

data class KeptAccount(val id: Long, val on: Boolean, val account: DownloadAccount)

data class ProviderAccountBook(
    val kept: List<KeptAccount> = emptyList(),
    val appleMusicSignedIn: Boolean = false,
) {
    val asked: List<DownloadAccount>
        get() = kept.filter(::asks).map { it.account }

    val ready: Boolean
        get() = kept.any(::asks)

    private fun asks(kept: KeptAccount): Boolean = kept.on && readiness(kept) == Readiness.READY

    fun readiness(kept: KeptAccount): Readiness = kept.account.readiness(appleMusicSignedIn)

    fun nextId(): Long = (kept.maxOfOrNull { it.id } ?: 0L) + 1

    fun account(id: Long): KeptAccount? = kept.firstOrNull { it.id == id }

    fun accepts(provider: MusicProvider): Boolean =
        provider !in HELD_ONCE || kept.none { it.account.provider == provider }

    fun saved(id: Long, account: DownloadAccount): ProviderAccountBook =
        when {
            account(id) != null ->
                copy(
                    kept =
                        kept.map {
                            if (it.id == id) {
                                it.copy(account = account.keepingTheInstallDeviceOf(it.account))
                            } else {
                                it
                            }
                        }
                )
            accepts(account.provider) -> copy(kept = kept + KeptAccount(id, true, account))
            else -> this
        }

    fun appleMusicSettled(signedIn: Boolean): ProviderAccountBook {
        val held = copy(appleMusicSignedIn = signedIn)
        return when {
            signedIn && accepts(MusicProvider.APPLE_MUSIC) ->
                held.saved(nextId(), emptyAccount(MusicProvider.APPLE_MUSIC))
            signedIn -> held
            else -> held.copy(kept = kept.filter { it.account.provider != MusicProvider.APPLE_MUSIC })
        }
    }

    fun turned(id: Long, on: Boolean): ProviderAccountBook =
        copy(kept = kept.map { if (it.id == id) it.copy(on = on) else it })

    fun removed(id: Long): ProviderAccountBook = copy(kept = kept.filter { it.id != id })

    fun renewed(token: String): ProviderAccountBook =
        copy(
            kept =
                kept.map {
                    if (it.account.provider == MusicProvider.TIDAL) {
                        it.copy(account = it.account.copy(refreshToken = token))
                    } else {
                        it
                    }
                }
        )

    fun deviceMinted(minted: List<MintedJellyfinDevice>): ProviderAccountBook =
        copy(
            kept =
                kept.map { keptAccount ->
                    val device =
                        minted.firstOrNull { keptAccount.account.awaitsADeviceFrom(it) }?.device
                    if (device == null) {
                        keptAccount
                    } else {
                        keptAccount.copy(account = keptAccount.account.copy(device = device))
                    }
                }
        )

    companion object {
        const val UNSAVED = 0L
    }
}
