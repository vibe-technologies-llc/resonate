package org.resonate.android

import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.util.Log
import android.util.LruCache
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.SharingStarted
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.combine
import kotlinx.coroutines.flow.distinctUntilChanged
import kotlinx.coroutines.flow.map
import kotlinx.coroutines.flow.stateIn
import kotlinx.coroutines.launch
import kotlinx.coroutines.sync.Semaphore
import kotlinx.coroutines.sync.withPermit
import kotlinx.coroutines.withContext
import org.resonate.android.nativecore.DownloadAccount
import org.resonate.android.nativecore.MintedJellyfinDevice
import org.resonate.android.nativecore.MobilePlayer
import org.resonate.android.nativecore.MobilePlayerInterface
import org.resonate.android.nativecore.MusicProvider
import org.resonate.android.nativecore.SearchPlace
import org.resonate.android.nativecore.ServedService
import org.resonate.android.nativecore.ServiceBackend
import org.resonate.android.nativecore.ServiceRoles
import org.resonate.android.nativecore.Track

val SERVED_SCHEMES =
    listOf("resonate", "subsonic", "jellyfin", "tidal", "apple-music", "hifi-api", "monochrome")
private const val COVERS_AT_ONCE = 4
private const val COVER_BYTES_AT_MOST = 24 * 1024 * 1024
private const val MISSING_COVERS_AT_MOST = 2048
private const val LARGEST_SIDE = 32768
private const val STREAMED_PREFIX = "party:"
private const val STREAMED_LYRICS_KEY = 0x8000_0000_0000_0000uL

fun isServedUri(uri: String): Boolean = uri.substringBefore(':', "") in SERVED_SCHEMES

val Track.served: Boolean
    get() = id == 0uL && isServedUri(uri)

val Track.streamed: Boolean
    get() = id == 0uL && uri.startsWith(STREAMED_PREFIX)

val Track.pictureKey: String
    get() = if (served || streamed) uri else id.toString()

val Track.rowKey: ULong
    get() = if (served || streamed) queueId ?: 0uL else id

val Track.lyricsKey: ULong
    get() = if (streamed) STREAMED_LYRICS_KEY or artRevision else id

fun List<ServedService>.marksFavouritesOf(track: Track): Boolean =
    any { it.scheme == track.uri.substringBefore(':', "") && it.favourites }

fun servedMediaId(uri: String): String? = uri.takeIf(::isServedUri)

private val DownloadAccount.hosted: Boolean
    get() =
        server.isBlank() &&
            (provider == MusicProvider.MONOCHROME ||
                (provider == MusicProvider.HIFI_API && password.isBlank()))

fun ProviderAccountBook?.servedAccounts(online: Boolean, hostedServices: Boolean): List<DownloadAccount> =
    if (!online || this == null) emptyList() else asked.filter { hostedServices || !it.hosted }

fun chosenService(services: List<ServedService>, picked: String?): ServedService? =
    services.firstOrNull { it.scheme == picked } ?: services.firstOrNull()

data class ServedFrom(
    val accounts: List<DownloadAccount>,
    val roles: List<ServiceRoles>,
    val order: List<String> = emptyList(),
)

internal fun handOver(native: MobilePlayerInterface, from: ServedFrom) {
    native.configureServiceRoles(from.roles)
    native.configureProviderOrder(from.order)
    native.serveFrom(from.accounts)
}

data class RankedServices(
    val providers: List<ServiceBackend> = emptyList(),
    val searched: List<SearchPlace> = emptyList(),
)

class Served(
    private val library: LibraryRepository,
    private val scope: CoroutineScope,
    online: StateFlow<Boolean>,
    private val book: StateFlow<ProviderAccountBook?>,
    private val hostedServices: StateFlow<Boolean>,
    private val roles: StateFlow<List<ServiceRoles>>,
    private val order: StateFlow<List<String>>,
    private val deviceMinted: (List<MintedJellyfinDevice>) -> Unit,
) {
    val from: StateFlow<ServedFrom> =
        combine(online, book, hostedServices, roles, order) { on, kept, hosted, chosen, ranked ->
                ServedFrom(kept.servedAccounts(on, hosted), chosen, ranked)
            }
            .distinctUntilChanged()
            .stateIn(scope, SharingStarted.Eagerly, ServedFrom(emptyList(), roles.value, order.value))

    private val given = MutableStateFlow<List<ServedService>>(emptyList())
    val services: StateFlow<List<ServedService>> = given

    private val ranking = MutableStateFlow(RankedServices())
    val ranked: StateFlow<RankedServices> = ranking

    val serving: StateFlow<Boolean> =
        services.map { it.isNotEmpty() }.stateIn(scope, SharingStarted.Eagerly, false)

    private class Bound(val native: MobilePlayer, val from: ServedFrom)

    private val handing = Any()
    @Volatile private var bound: Bound? = null
    private var applying: Job? = null
    private val slots = Semaphore(COVERS_AT_ONCE)
    private val pictures =
        object : LruCache<String, Bitmap>(COVER_BYTES_AT_MOST) {
            override fun sizeOf(key: String, value: Bitmap) = value.allocationByteCount
        }
    private val missing =
        object : LinkedHashMap<String, Unit>() {
            override fun removeEldestEntry(eldest: MutableMap.MutableEntry<String, Unit>) =
                size > MISSING_COVERS_AT_MOST
        }

    fun trimMemory() {
        pictures.evictAll()
    }

    fun begin(native: MobilePlayer) {
        applying?.cancel()
        bound = null
        applying =
            scope.launch {
                launch { combine(book, hostedServices) { _, _ -> }.collect { withContext(Dispatchers.IO) { rank(native) } } }
                from.collect {
                    forgetCovers()
                    bound = null
                    given.value =
                        withContext(Dispatchers.IO) {
                            bound = Bound(native, serve(native))
                            native.servedServices()
                        }
                }
            }
    }

    suspend fun bind(native: MobilePlayer) {
        val current = bound
        if (current != null && current.native === native && current.from == from.value) return
        withContext(Dispatchers.IO) { bound = Bound(native, serve(native)) }
    }

    fun serve(native: MobilePlayer): ServedFrom =
        synchronized(handing) {
            val latest = from.value.copy(roles = roles.value, order = order.value)
            handOver(native, latest)
            rank(native)
            latest
        }
            .also { keepMintedDevices(native) }

    fun rank(native: MobilePlayerInterface) {
        val held = book.value?.asked.orEmpty()
        ranking.value = RankedServices(native.serviceBackends(held), native.searchPlaces(held))
    }

    private fun keepMintedDevices(native: MobilePlayer) {
        val minted = native.mintedJellyfinDevices()
        if (minted.isNotEmpty()) deviceMinted(minted)
    }

    fun cached(uri: String, edge: Int, revision: ULong = 0u): Bitmap? =
        pictures.get(coverKey(uri, edge, revision))

    suspend fun bitmap(uri: String, cover: String?, edge: Int, revision: ULong = 0u): Bitmap? {
        val key = coverKey(uri, edge, revision)
        pictures.get(key)?.let {
            return it
        }
        if (uri.startsWith(STREAMED_PREFIX)) return streamedBitmap(uri, key, edge)
        if (isMissing(key)) return null
        return slots.withPermit {
            withContext(Dispatchers.IO) {
                try {
                    library.holding { native ->
                        bind(native)
                        val bytes = native.servedCover(uri, cover, edge.toUInt())
                        val picture = decoded(bytes, edge)
                        if (picture == null) noteMissing(key) else pictures.put(key, picture)
                        picture
                    }
                } catch (cancelled: CancellationException) {
                    throw cancelled
                } catch (failure: Exception) {
                    Log.w("Resonate", "A served cover could not be drawn", failure)
                    noteMissing(key)
                    null
                }
            }
        }
    }

    private suspend fun streamedBitmap(uri: String, key: String, edge: Int): Bitmap? =
        slots.withPermit {
            withContext(Dispatchers.IO) {
                try {
                    library.holding { native ->
                        native.streamedCover(uri)?.let { decoded(it, edge) }?.also {
                            pictures.put(key, it)
                        }
                    }
                } catch (cancelled: CancellationException) {
                    throw cancelled
                } catch (failure: Exception) {
                    Log.w("Resonate", "A streamed cover could not be drawn", failure)
                    null
                }
            }
        }

    private fun coverKey(uri: String, edge: Int, revision: ULong) = "$uri@$edge#$revision"

    private fun isMissing(key: String) = synchronized(missing) { missing.containsKey(key) }

    private fun noteMissing(key: String) = synchronized(missing) { missing[key] = Unit }

    private fun forgetCovers() {
        pictures.evictAll()
        synchronized(missing) { missing.clear() }
    }
}

internal fun decoded(bytes: ByteArray, edge: Int): Bitmap? {
    val bounds = BitmapFactory.Options().apply { inJustDecodeBounds = true }
    BitmapFactory.decodeByteArray(bytes, 0, bytes.size, bounds)
    if (
        bounds.outWidth <= 0 ||
            bounds.outHeight <= 0 ||
            bounds.outWidth > LARGEST_SIDE ||
            bounds.outHeight > LARGEST_SIDE
    )
        return null
    val options =
        BitmapFactory.Options().apply {
            inSampleSize = ArtworkSizes.sampleFor(bounds.outWidth, bounds.outHeight, edge)
        }
    return BitmapFactory.decodeByteArray(bytes, 0, bytes.size, options)
}
