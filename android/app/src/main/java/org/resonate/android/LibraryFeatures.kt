package org.resonate.android

import android.content.Context
import android.content.Intent
import android.graphics.Bitmap
import android.media.AudioDeviceInfo
import android.net.ConnectivityManager
import android.net.Network
import android.net.NetworkCapabilities
import android.net.Uri
import android.os.Build
import android.os.SystemClock
import android.provider.DocumentsContract
import android.provider.Settings
import android.util.LruCache
import java.io.IOException
import java.util.TimeZone
import java.util.concurrent.atomic.AtomicInteger
import java.util.concurrent.atomic.AtomicLong
import org.json.JSONArray
import org.json.JSONException
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.CoroutineExceptionHandler
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.cancelChildren
import kotlinx.coroutines.channels.Channel
import kotlinx.coroutines.currentCoroutineContext
import kotlinx.coroutines.delay
import kotlinx.coroutines.ensureActive
import kotlinx.coroutines.flow.MutableSharedFlow
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.SharedFlow
import kotlinx.coroutines.flow.SharingStarted
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asSharedFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.collectLatest
import kotlinx.coroutines.flow.combine
import kotlinx.coroutines.flow.distinctUntilChanged
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.flow.map
import kotlinx.coroutines.flow.stateIn
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.flow.updateAndGet
import kotlinx.coroutines.isActive
import kotlinx.coroutines.launch
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock
import kotlinx.coroutines.withContext
import kotlinx.coroutines.withTimeoutOrNull
import org.resonate.android.nativecore.HigherVersionPicked
import org.resonate.android.nativecore.SavedSearch
import org.resonate.android.nativecore.ProfileFollowed
import org.resonate.android.nativecore.playlistLinkService
import org.resonate.android.nativecore.AnalysisReport
import org.resonate.android.nativecore.ArtistInformation
import org.resonate.android.nativecore.AutoEqDevice
import org.resonate.android.nativecore.ConnectionMeter
import org.resonate.android.nativecore.DownloadAccount
import org.resonate.android.nativecore.HandedOff
import org.resonate.android.nativecore.HistoryBroughtIn
import org.resonate.android.nativecore.KeptHistory
import org.resonate.android.nativecore.LabScene
import org.resonate.android.nativecore.LibraryStatistics
import org.resonate.android.nativecore.LyricFrame
import org.resonate.android.nativecore.LyricNudge
import org.resonate.android.nativecore.LyricSheet
import org.resonate.android.nativecore.MissingSongs
import org.resonate.android.nativecore.IdenticalSongs
import org.resonate.android.nativecore.MobilePlayer
import org.resonate.android.nativecore.MusicPlaylist
import org.resonate.android.nativecore.MusicbrainzCopy
import org.resonate.android.nativecore.ReceivedSong
import org.resonate.android.nativecore.ScrobbleAccount
import org.resonate.android.nativecore.ScrobbleService
import org.resonate.android.nativecore.SearchAlbum
import org.resonate.android.nativecore.SearchArtist
import org.resonate.android.nativecore.ServiceBackend
import org.resonate.android.nativecore.defaultSearchOrder
import org.resonate.android.nativecore.providerOrderMoved
import org.resonate.android.nativecore.searchOrderLedBy
import org.resonate.android.nativecore.searchOrderMoved
import org.resonate.android.nativecore.searchOrderWith
import org.resonate.android.nativecore.searchOrderWithout
import org.resonate.android.nativecore.SearchRelease
import org.resonate.android.nativecore.SearchSong
import org.resonate.android.nativecore.OutputStream
import org.resonate.android.nativecore.Snapshot
import org.resonate.android.nativecore.SuggestedBy
import org.resonate.android.nativecore.SyncConfig
import org.resonate.android.nativecore.SyncStatus
import org.resonate.android.nativecore.SyncedDevice
import org.resonate.android.nativecore.TidalAuthorization
import org.resonate.android.nativecore.Track
import org.resonate.android.nativecore.syncCodeInLink
import org.resonate.android.nativecore.syncCodeSpelled
import org.resonate.android.nativecore.syncDeviceCalled
import org.resonate.android.nativecore.syncNewCode
import org.resonate.android.nativecore.tellWhilePlaying
import org.resonate.android.nativecore.watchClosely
import org.resonate.android.ui.home.HomeFeed
import org.resonate.android.ui.library.LibraryOpening

data class AudioOutput(
    val id: Int,
    val name: String,
    val kind: String,
    val rates: List<Int>,
    val channels: List<Int>,
    val encodings: List<Int>,
    val route: OutputRoute? = null,
    val type: Int = AudioDeviceInfo.TYPE_UNKNOWN,
)

internal fun outputKind(words: Words, type: Int): String =
    words.string(
        when (type) {
            AudioDeviceInfo.TYPE_BUILTIN_SPEAKER,
            AudioDeviceInfo.TYPE_BUILTIN_SPEAKER_SAFE -> R.string.device_kind_speaker
            AudioDeviceInfo.TYPE_BUILTIN_EARPIECE -> R.string.device_kind_earpiece
            AudioDeviceInfo.TYPE_WIRED_HEADPHONES -> R.string.device_kind_wired_headphones
            AudioDeviceInfo.TYPE_WIRED_HEADSET -> R.string.device_kind_wired_headset
            AudioDeviceInfo.TYPE_BLUETOOTH_A2DP,
            AudioDeviceInfo.TYPE_BLUETOOTH_SCO,
            AudioDeviceInfo.TYPE_BLE_HEADSET,
            AudioDeviceInfo.TYPE_BLE_SPEAKER,
            AudioDeviceInfo.TYPE_BLE_BROADCAST -> R.string.device_kind_bluetooth
            AudioDeviceInfo.TYPE_USB_DEVICE,
            AudioDeviceInfo.TYPE_USB_HEADSET,
            AudioDeviceInfo.TYPE_USB_ACCESSORY -> R.string.device_kind_usb
            AudioDeviceInfo.TYPE_HDMI,
            AudioDeviceInfo.TYPE_HDMI_ARC,
            AudioDeviceInfo.TYPE_HDMI_EARC -> R.string.device_kind_hdmi
            else -> R.string.device_kind_other
        }
    )

data class MusicFolder(val uri: Uri, val name: String, val readable: Boolean, val writable: Boolean)

data class PlaylistSync(val playlist: ULong, val missing: UInt, val kept: Boolean)

private data class LyricClock(val track: ULong?, val moving: Boolean, val stillPositionMs: Long)

private const val LYRIC_FRAME_EVERY_MS = 33L
private const val ONLINE_COVERS_AT_ONCE = 3
private const val MISSING_CHECKED_EVERY_MS = 15000L
private const val DEVICE_NAME_SETTING = "device_name"
private const val UNPUBLISHED_LANDINGS_KEY = "unpublished-sync-landings"
private const val SYNC_CERTIFICATE_BYTES_AT_MOST = 1048576uL
private const val RECENT_SEARCHES_KEY = "recent-searches"
private const val REMEMBER_SEARCHES_KEY = "remember-searches"
private const val TELL_FINDINGS_KEY = "tell-findings"
private const val SYNC_IN_BACKGROUND_KEY = "sync-in-background"
private const val RECENT_SEARCHES_KEPT = 10
private const val LINKED_PLAYLISTS_FIRST_LOOK_MS = 60_000L
private const val LINKED_PLAYLISTS_LOOKED_AT_EVERY_MS = 600_000L

class LibraryFeatures(private val context: Context, private val library: LibraryRepository) {
    private val scope =
        CoroutineScope(
            SupervisorJob() +
                Dispatchers.IO +
                CoroutineExceptionHandler { _, failure ->
                    android.util.Log.e("Resonate", "A background task failed", failure)
                    if (failure is Exception) library.report(failure)
                }
        )
    private val derivedScope = CoroutineScope(SupervisorJob() + Dispatchers.Default)
    val portraitGeneration = MutableStateFlow(0)
    private val onlineCoverRequests = Dispatchers.IO.limitedParallelism(ONLINE_COVERS_AT_ONCE)
    private val shown = MutableStateFlow(true)
    private val accounts = ProviderAccountStore(context)
    private val settings = context.getSharedPreferences("library-features", Context.MODE_PRIVATE)
    val appearance = AppearanceStore(context.getSharedPreferences("appearance", Context.MODE_PRIVATE))
    val tidalAuthorization = MutableStateFlow<TidalAuthorization?>(null)
    val tidalBusy = MutableStateFlow(false)
    val jellyfinCode = MutableStateFlow<String?>(null)
    val lastfmAddress = MutableStateFlow<String?>(null)
    val lastfmBusy = MutableStateFlow(false)
    val jellyfinBusy = MutableStateFlow(false)
    private val artistRequest = AtomicLong()
    private val analysisRequest = AtomicLong()
    val corrections = MutableStateFlow<List<AutoEqDevice>>(emptyList())
    val correctionBusy = MutableStateFlow(false)
    val correctionApplying = MutableStateFlow(false)
    val scrobbleAccount = MutableStateFlow<ScrobbleAccount?>(null)
    val spotifyAccount = MutableStateFlow<SpotifyAccount?>(null)
    val spotifyAddress = MutableStateFlow<String?>(null)
    val spotifySigningIn = MutableStateFlow(false)
    val scrobbleStatus = MutableStateFlow<String?>(null)
    val historyKept = MutableStateFlow(StoredChoices.historyKept(settings::storedNumber))
    val historyBusy = MutableStateFlow(false)
    val historyStatus = MutableStateFlow<String?>(null)
    private var submitting: Job? = null
    private var keepingInStep: Job? = null
    private var inStepFailure: String? = null
    private var missingChecked = -MISSING_CHECKED_EVERY_MS
    private var hidingFailure: String? = null
    private val routes =
        OutputWatch(
            context,
            offered = { device, formats -> library.outputOffersChanged(device, formats) },
            changed = { route, listed ->
                library.outputRouteChanged(route)
                library.request { native -> zones.bindRoutes(native, listed) }
            },
            dispatch = { task -> scope.launch(Dispatchers.IO) { task() } },
            described = { devices -> library.describeOutputDevices(devices) },
        )
    private var lastDeviceZone: UInt? = null
    private var lastDeviceRate: UInt = 0u
    val zones = PlayerZones(library)
    val renderers = NetworkRenderers(context, library, settings, scope)
    val catalogOffering = CatalogOffering(context, library, settings)
    val outputStream = MutableStateFlow<OutputStream?>(null)
    val outputs = MutableStateFlow<List<AudioOutput>>(emptyList())
    val selectedOutput = MutableStateFlow(0)
    val actualOutput = MutableStateFlow(0)
    val providerAccounts = MutableStateFlow<ProviderAccountBook?>(null)
    private val downloadSeams =
        object : DownloadSeams {
            override fun accounts() = providerAccounts.value?.asked.orEmpty()

            override fun renewed(token: String) = changeAccounts { it.renewed(token) }

            override fun online() = online.value

            override fun unmetered() = unmetered

            override fun foreground() = foreground

            override fun writable(folder: String?) =
                folder != null &&
                    folders.value.any { it.uri.toString() == folder && it.readable && it.writable }

            override suspend fun landed() {
                library.refresh()
                refreshArtwork()
                enrichment.begin()
                library.holding { refreshWanted(it) }
            }
        }
    val downloads = DownloadQueue(context, library, scope, settings, downloadSeams)
    val listening = Listening(library, scope, { online.value }, { auddToken.value })
    val releases = ReleaseWatch(library, settings, scope, derivedScope, shown)
    val wrappedReminder = WrappedReminder(library, settings)
    val tags = TagEditing(context, library, scope) { songDeletable(it) }
    val recompressing =
        Recompressing(context, library, scope, settings, { songDeletable(it) }) { rereadSongs(it) }
    val downloading: StateFlow<Boolean> =
        downloads.jobs
            .map { jobs -> jobs.any { !it.state.settled } }
            .stateIn(derivedScope, SharingStarted.Eagerly, false)
    val downloadedBytes: StateFlow<ULong> =
        downloads.jobs
            .map(DownloadPlan::received)
            .stateIn(derivedScope, SharingStarted.Eagerly, 0uL)
    val downloadStatus: StateFlow<String?> =
        downloads.jobs
            .map { DownloadPlan.summary(library.words, it) }
            .stateIn(derivedScope, SharingStarted.Eagerly, null)
    val online = MutableStateFlow(settings.getBoolean("online", true))
    val explore = MutableStateFlow(settings.getBoolean("explore", true))
    val hostedServices = MutableStateFlow(settings.getBoolean("hosted-services", true))
    val suggestedBy = MutableStateFlow(StoredChoices.suggestedBy(settings::storedText))
    private val serviceRoles = MutableStateFlow(KeptServiceRoles.read(settings.storedText(KeptServiceRoles.KEY)))
    private val providerOrder = MutableStateFlow(KeptOrders.providers(settings.storedText(KeptOrders.PROVIDERS)))
    private val searchOrder = MutableStateFlow(KeptOrders.search(settings.storedText(KeptOrders.SEARCH)))
    val enrichOnMetered = MutableStateFlow(settings.getBoolean("enrich-on-metered", false))
    val downloadOnMetered = MutableStateFlow(StoredChoices.downloadOnMetered(settings::storedFlag))
    val downloadsWaitOnTheMeter = MutableStateFlow(false)
    val newReleases =
        NewReleasesLook(context, library, settings, scope, online, shown) { native ->
            refreshWanted(native)
            downloads.wantsChanged()
        }
    val served =
        Served(library, scope, online, providerAccounts, hostedServices, serviceRoles, providerOrder) { minted ->
            changeAccounts { it.deviceMinted(minted) }
        }
    val appleMusic =
        AppleMusicAccount(
            scope,
            asking = { action -> library.holding { action(it) } },
            settled = ::appleMusicSettled,
            failed = { failure -> if (failure is Exception) library.report(failure) },
        )
    val folders = MutableStateFlow<List<MusicFolder>>(emptyList())
    val organising =
        FolderOrganising(
            context,
            library,
            settings,
            scope,
            ::rereadSongs,
            { uri -> folders.value.any { it.uri == uri && it.readable && it.writable } },
            ::tellFinding,
        )
    val statistics = MutableStateFlow<LibraryStatistics?>(null)
    val lyrics = MutableStateFlow<LyricSheet?>(null)
    val lyricFrame = MutableStateFlow<LyricFrame?>(null)
    val lyricsLoading = MutableStateFlow(false)
    val lyricsUnread = MutableStateFlow<ULong?>(null)
    val recognitionKey = MutableStateFlow("")
    val auddToken = MutableStateFlow("")
    val searchAsked = MutableStateFlow<String?>(null)
    val rememberSearches = MutableStateFlow(settings.getBoolean(REMEMBER_SEARCHES_KEY, true))
    val tellsFindings = MutableStateFlow(settings.getBoolean(TELL_FINDINGS_KEY, false))
    val recentSearches = MutableStateFlow(if (rememberSearches.value) readRecentSearches() else emptyList())
    val recognition =
        MutableStateFlow<List<org.resonate.android.nativecore.RecognitionCandidate>>(emptyList())
    val recognitionBusy = MutableStateFlow(false)
    val recognitionTrack = MutableStateFlow<ULong?>(null)
    private val recognitionRequest = AtomicLong()
    private val correctionRequest = AtomicLong()
    val artistAlbumsNext = MutableStateFlow<UInt?>(null)
    val analysis = MutableStateFlow<AnalysisReport?>(null)
    val analysisBusy = MutableStateFlow(false)
    val analysisTrack = MutableStateFlow<ULong?>(null)
    val analysisProgress = MutableStateFlow<Float?>(null)
    val artist = MutableStateFlow<ArtistInformation?>(null)
    val playlists = MutableStateFlow<List<MusicPlaylist>>(emptyList())
    val libraryOpening = MutableStateFlow<LibraryOpening?>(null)
    val home = HomeFeed(library, scope)
    val playlistRows = MutableStateFlow<List<Track>>(emptyList())
    val openPlaylist = MutableStateFlow<ULong?>(null)
    val playlistLoading = MutableStateFlow(false)
    val playlistUnread = MutableStateFlow<ULong?>(null)
    val refreshingPlaylists = MutableStateFlow<Set<ULong>>(emptySet())
    val followingProfiles = MutableStateFlow<Set<String>>(emptySet())
    val profilesFollowed = MutableStateFlow<List<ProfileFollowed>>(emptyList())
    val onlineAlbums = MutableStateFlow<List<SearchAlbum>>(emptyList())
    val onlineArtists = MutableStateFlow<List<SearchArtist>>(emptyList())
    val onlineReleases = MutableStateFlow<List<SearchRelease>>(emptyList())
    val onlineSongs = MutableStateFlow<List<SearchSong>>(emptyList())
    val onlineCollection = MutableStateFlow<org.resonate.android.nativecore.OnlineCollection?>(null)
    val wanted = MutableStateFlow<List<org.resonate.android.nativecore.WantedSong>>(emptyList())
    val searching = MutableStateFlow(false)
    val enriching = MutableStateFlow(false)
    val samples = MutableStateFlow<List<Float>>(emptyList())
    val artworkGeneration = MutableStateFlow(0)
    private val mutableArtChanges = MutableSharedFlow<List<ULong>>(extraBufferCapacity = 16)
    val artChanges: SharedFlow<List<ULong>> = mutableArtChanges.asSharedFlow()
    val enrichment =
        ArtworkEnrichment(library, settings, scope, { recognitionKey.value }, ::artworkChangedFor, ::portraitsArrived)
    val room = RoomCorrectionState(context, library, scope, context.contentResolver)
    private val lyricRequest = AtomicLong()
    private val lyricNudges = Mutex()
    private val searchRequest = AtomicLong()
    private var visualization: Job? = null
    private val syncSettings =
        SyncSettingsKeeping(
            accounts::readSync,
            accounts::writeSync,
            ::syncNewCode,
            { trouble, failure ->
                val said =
                    when (trouble) {
                        SyncSettingsTrouble.UNREAD -> R.string.features_sync_settings_unread
                        SyncSettingsTrouble.CODE_UNKEPT -> R.string.features_sync_code_unkept
                    }
                library.report(SyncSettingsUnread(library.words.string(said), failure))
            },
            { failure ->
                library.report(
                    SyncSettingsUnsaved(
                        library.words.string(R.string.features_sync_settings_unsaved),
                        failure,
                    )
                )
            },
            accounts::forgetSyncKey,
        )
    val syncConfig: StateFlow<SyncConfig?> = syncSettings.config
    val syncTrouble = syncSettings.trouble
    val syncStatus = MutableStateFlow<SyncStatus?>(null)
    val musicbrainzCopy = MutableStateFlow<MusicbrainzCopy?>(null)
    val syncHandoffs = MutableStateFlow<List<HandedOff>>(emptyList())
    val syncFolder = MutableStateFlow(settings.getString("sync-folder", null))
    val syncNotice = MutableStateFlow<String?>(null)
    val syncKeeping = MutableStateFlow(0)
    @Volatile private var landingHeldBack: LandingDestination? = null
    @Volatile private var landingAsked = false
    private val landing = LandingLedger()
    @Volatile private var landingWork = landing.work(0, LandingDestination.Nowhere, false)
    val pairingOffered = MutableStateFlow<String?>(null)
    @Volatile private var joinWaiting: String? = null
    val playlistSync = MutableStateFlow<PlaylistSync?>(null)
    val transferring = MutableStateFlow(false)
    val transferServiceRunning = MutableStateFlow(false)
    val syncsInBackground = MutableStateFlow(settings.getBoolean(SYNC_IN_BACKGROUND_KEY, true))
    private val syncPolled = MutableStateFlow<SyncPass?>(null)
    private val backgroundSyncs = AtomicInteger()
    private val pollSoon = Channel<Unit>(Channel.CONFLATED)
    private val syncApplied = MutableStateFlow(false)
    val together =
        Together(context, library, settings, scope, online, syncConfig, syncApplied) { loadPlaylists() }
    private var syncPolling: Job? = null
    private var network: ConnectivityManager.NetworkCallback? = null
    private val beaconsHeard = multicastHearing<MobilePlayer>(context, "resonate-sync")
    @Volatile private var unmetered = false
    @Volatile private var connection = ConnectionMeter.UNKNOWN
    private val foreground: Boolean
        get() = shown.value
    @Volatile private var visualizing = false
    @Volatile private var boundaryOpen = false
    @Volatile private var foldersReadAt = 0L

    fun trimMemory() {
        pictures.evictAll()
        encoded.evictAll()
        served.trimMemory()
    }

    fun downloadServiceReady() {
        downloads.serviceStarted()
    }

    private val pictures =
        object : LruCache<String, Bitmap>(32 * 1024 * 1024) {
            override fun sizeOf(key: String, value: Bitmap) = value.allocationByteCount
        }
    private val encoded =
        object : LruCache<String, ByteArray>(16 * 1024 * 1024) {
            override fun sizeOf(key: String, value: ByteArray) = value.size
        }
    private val lyricWatchers = MutableStateFlow(0)
    private val lyricsWatched =
        combine(lyricWatchers, shown) { watchers, visible -> watchers > 0 && visible }
            .distinctUntilChanged()

    fun routeInUse(): OutputRoute? = routes.routeNow()

    fun initializeStaged(native: MobilePlayer, scene: LabScene) {
        boundaryOpen = true
        tellHowClosely()
        online.value = scene.online
        together.readParty(native)
    }

    fun resetForStage() {
        trimMemory()
        home.clear()
        playlists.value = emptyList()
        playlistRows.value = emptyList()
        openPlaylist.value = null
        lyrics.value = null
        lyricFrame.value = null
        statistics.value = null
        wanted.value = emptyList()
        folders.value = emptyList()
        syncStatus.value = null
        providerAccounts.value = null
        refreshArtwork()
    }

    fun initialize(native: MobilePlayer) {
        boundaryOpen = true
        tellHowClosely()
        beaconsHeard.begin(native)
        room.restore(native)
        zones.bindRoutes(native, outputsNow())
        renderers.begin(native)
        catalogOffering.begin(native)
        routes.start()
        tags.initialize(native)
        val signedInToAppleMusic = appleMusic.read(native)
        providerAccounts.value =
            try {
                accounts.readAccounts().copy(appleMusicSignedIn = signedInToAppleMusic)
            } catch (failure: Exception) {
                library.report(failure)
                ProviderAccountBook()
            }
        scrobbleAccount.value =
            try {
                accounts.readScrobbling()
            } catch (failure: Exception) {
                library.report(failure)
                ScrobbleAccount("", "", "", "")
            }
        spotifyAccount.value =
            try {
                accounts.readSpotify()
            } catch (failure: Exception) {
                library.report(failure)
                SpotifyAccount()
            }
        work { native ->
            spotifyAccount.value?.let { native.configureSpotify(it.clientId, it.refreshToken) }
        }
        recognitionKey.value =
            try {
                accounts.readRecognitionKey()
            } catch (failure: Exception) {
                library.report(failure)
                ""
            }
        auddToken.value =
            try {
                accounts.readAuddToken()
            } catch (failure: Exception) {
                library.report(failure)
                ""
            }
        submitting?.cancel()
        submitting = scope.launch {
            var lastPlaying: ULong? = null
            combine(online, scrobbleAccount) { isOnline, account ->
                    account?.takeIf {
                        isOnline &&
                            (it.listenbrainzToken.isNotEmpty() || it.lastfmSession.isNotEmpty())
                    }
                }
                .distinctUntilChanged()
                .collectLatest { account ->
                    if (account == null) return@collectLatest
                    library.snapshot
                        .map { state ->
                            state?.current?.id?.takeIf {
                                state.transport == org.resonate.android.nativecore.Transport.PLAYING
                            } to (state?.transport == org.resonate.android.nativecore.Transport.PLAYING)
                        }
                        .distinctUntilChanged()
                        .collectLatest { (playing, isPlaying) ->
                            val shouldSubmit = playing != lastPlaying || isPlaying
                            if (!shouldSubmit && !foreground) return@collectLatest
                            do {
                                try {
                                    val count =
                                        library.holding {
                                            it.submitScrobbles(
                                                account,
                                                playing?.takeIf { it != lastPlaying },
                                            )
                                        }
                                    lastPlaying = playing
                                    if (count > 0uL)
                                        scrobbleStatus.value =
                                            library.words.plural(
                                                R.plurals.features_scrobble_submitted,
                                                count.toInt(),
                                                count.toLong(),
                                            )
                                } catch (cancelled: CancellationException) {
                                    throw cancelled
                                } catch (failure: Exception) {
                                    scrobbleStatus.value = failure.message
                                }
                                try {
                                    lovesSaid(library.words, library.holding { it.tellLoves(account) })
                                        ?.let { scrobbleStatus.value = it }
                                } catch (cancelled: CancellationException) {
                                    throw cancelled
                                } catch (failure: Exception) {
                                    scrobbleStatus.value = failure.message
                                }
                                if (!isPlaying) break
                                delay(30_000)
                            } while (isActive)
                        }
                }
        }
        native.configureOnline(online.value)
        native.configureHostedServices(hostedServices.value)
        native.configureSuggestionAlgorithm(suggestedBy.value)
        native.configureServiceRoles(serviceRoles.value)
        giveOrders(native, providerOrder.value, searchOrder.value)
        native.configureEnrichOnMetered(enrichOnMetered.value)
        native.configureDownloadOnMetered(downloadOnMetered.value)
        val kept = historyKept.value
        work { historyForgotten(aged(it, kept)) }
        served.begin(native)
        releases.begin(native)
        newReleases.begin()
        enrichment.initialize(online.value)
        downloads.recover(native)
        settings.getString("unfinished-sync-landing", null)?.let { value ->
            try {
                val stranded = DownloadPlan.stranded(listOf(value), native.songUris().toSet())
                MusicDocuments.settleLeftover(context, Uri.parse(value), value in stranded)
                settings.edit().remove("unfinished-sync-landing").commit()
            } catch (failure: Exception) {
                library.report(failure)
            }
        }
        try {
            settleUnpublishedLandings(native)
        } catch (failure: Exception) {
            library.report(failure)
        }
        refreshFolders()
        syncSettings.read()
        together.begin(native)
        joinWaiting?.let(::joinSync)
        watchNetwork()
        syncPolling?.cancel()
        syncPolling = scope.launch { pollSync() }
        keepingInStep?.cancel()
        keepingInStep = scope.launch { keepLinkedPlaylistsInStep() }
        work { native ->
            applySync(native)
            together.readLists(native)
        }
    }

    private suspend fun keepLinkedPlaylistsInStep() {
        var lookedAtMs: Long? = null
        combine(shown, online) { visible, isOnline -> visible && isOnline }
            .distinctUntilChanged()
            .collectLatest { allowed ->
                if (!allowed) return@collectLatest
                while (currentCoroutineContext().isActive) {
                    val wait =
                        when (val last = lookedAtMs) {
                            null -> LINKED_PLAYLISTS_FIRST_LOOK_MS
                            else ->
                                (LINKED_PLAYLISTS_LOOKED_AT_EVERY_MS -
                                        (SystemClock.elapsedRealtime() - last))
                                    .coerceAtLeast(0L)
                        }
                    if (wait > 0L) delay(wait)
                    if (!foreground || !online.value) break
                    inStepQuietly { native ->
                        native.profilesDueARefresh().forEach { link ->
                            inStepQuietly { follow(it, link, keptInStep = true, asked = false) }
                        }
                    }
                    inStepQuietly { native ->
                        native.playlistsDueARefresh().forEach { id ->
                            inStepQuietly { refreshLinked(it, id, asked = false) }
                        }
                    }
                    lookedAtMs = SystemClock.elapsedRealtime()
                }
            }
    }

    private suspend fun inStepQuietly(action: suspend (MobilePlayer) -> Unit) {
        try {
            library.holding { action(it) }
        } catch (cancelled: CancellationException) {
            throw cancelled
        } catch (failure: Exception) {
            if (failure.message != inStepFailure) {
                inStepFailure = failure.message
                library.report(failure)
            }
        }
    }

    private fun claimProfile(link: String): Boolean {
        var claimed = false
        followingProfiles.update { held ->
            claimed = link !in held
            if (claimed) held + link else held
        }
        return claimed
    }

    private fun follow(native: MobilePlayer, link: String, keptInStep: Boolean, asked: Boolean) {
        if (!claimProfile(link)) return
        try {
            val before = native.playlists()
            val followed =
                try {
                    native.followProfile(link, keptInStep)
                } finally {
                    keepRenewedSpotifyToken(native)
                }
            val after = native.playlists()
            val changes = FollowedProfileWords.changes(before, after, followed)
            if (asked || !changes.quiet) {
                playlists.value = after
                openPlaylist.value?.let { id ->
                    if (after.any { it.id == id }) reloadPlaylist(native, id) else selectPlaylist(null)
                }
            }
            if (keptInStep && followed.playlists.any { it.missing > 0u }) {
                refreshWanted(native)
                downloads.wantsChanged()
            }
            profilesFollowed.value = native.profilesFollowed()
            when {
                asked && keptInStep ->
                    library.notice(FollowedProfileWords.followed(library.words, followed))
                asked -> library.notice(FollowedProfileWords.moved(library.words, followed))
                !changes.quiet ->
                    tellFinding(FollowedProfileWords.refreshed(library.words, followed, changes))
            }
        } finally {
            followingProfiles.update { it - link }
        }
    }

    fun followProfile(link: String, keptInStep: Boolean) = work { native ->
        follow(native, link, keptInStep, asked = true)
    }

    private fun keepRenewedSpotifyToken(native: MobilePlayer) {
        val token = native.refreshedSpotifyToken() ?: return
        val kept = (spotifyAccount.value ?: return).copy(refreshToken = token)
        accounts.writeSpotify(kept)
        spotifyAccount.value = kept
    }

    fun keepSpotifyClient(clientId: String) = work { native ->
        val kept = (spotifyAccount.value ?: SpotifyAccount()).copy(clientId = clientId.trim())
        accounts.writeSpotify(kept)
        spotifyAccount.value = kept
        native.configureSpotify(kept.clientId, kept.refreshToken)
    }

    fun signInToSpotify(clientId: String) {
        if (!spotifySigningIn.compareAndSet(false, true)) return
        work { native ->
            try {
                val given = clientId.trim()
                spotifyAddress.value = native.authorizeSpotify(given)
                val token = native.finishSpotifyAuthorization() ?: return@work
                val kept = SpotifyAccount(given, token)
                accounts.writeSpotify(kept)
                spotifyAccount.value = kept
                native.configureSpotify(kept.clientId, kept.refreshToken)
                library.notice(R.string.spotify_words_signed_in)
            } finally {
                spotifyAddress.value = null
                spotifySigningIn.value = false
            }
        }
    }

    fun cancelSpotifySignIn() = work { native ->
        native.cancelSpotifyAuthorization()
        spotifyAddress.value = null
    }

    fun signOutOfSpotify() = work { native ->
        val kept = (spotifyAccount.value ?: SpotifyAccount()).copy(refreshToken = "")
        accounts.writeSpotify(kept)
        spotifyAccount.value = kept
        native.signOutOfSpotify()
        playlists.value = native.playlists()
        profilesFollowed.value = native.profilesFollowed()
        library.notice(R.string.spotify_words_signed_out)
    }

    fun loadProfilesFollowed() = work { native -> profilesFollowed.value = native.profilesFollowed() }

    fun unfollowProfile(link: String) = work { native ->
        native.unfollowProfile(link)
        profilesFollowed.value = native.profilesFollowed()
        library.notice(R.string.followed_stopped)
    }

    private fun claimRefresh(id: ULong): Boolean {
        var claimed = false
        refreshingPlaylists.update { held ->
            claimed = id !in held
            if (claimed) held + id else held
        }
        return claimed
    }

    private fun refreshLinked(native: MobilePlayer, id: ULong, asked: Boolean) {
        if (!claimRefresh(id)) return
        try {
            val refreshed =
                try {
                    native.refreshLinkedPlaylist(id)
                } finally {
                    keepRenewedSpotifyToken(native)
                }
            val moved = LinkedPlaylistWords.moved(refreshed)
            if (moved) {
                playlists.value = native.playlists()
                if (openPlaylist.value == id) reloadPlaylist(native, id)
            }
            if (refreshed.wanted > 0u) {
                refreshWanted(native)
                downloads.wantsChanged()
            }
            val playlist = playlists.value.firstOrNull { it.id == id } ?: return
            val sentence =
                LinkedPlaylistWords.refreshed(
                    library.words,
                    playlist.name,
                    playlist.link?.service ?: library.words.string(R.string.linked_its_service),
                    refreshed,
                )
            if (asked) library.notice(sentence) else if (moved) tellFinding(sentence)
        } finally {
            refreshingPlaylists.update { it - id }
        }
    }

    fun setOnline(enabled: Boolean) {
        work { native ->
            native.configureOnline(enabled)
            online.value = enabled
            downloads.wantsChanged()
            enrichment.onlineChanged(enabled)
            settings.edit().putBoolean("online", enabled).commit()
            together.onlineTurned(enabled)
            applySync(native)
        }
    }

    fun setExplore(enabled: Boolean) {
        explore.value = enabled
        settings.edit().putBoolean("explore", enabled).apply()
    }

    fun suggestBy(algorithm: SuggestedBy) {
        work { native ->
            native.configureSuggestionAlgorithm(algorithm)
            suggestedBy.value = algorithm
            settings
                .edit()
                .putString(StoredChoices.SUGGESTION_ALGORITHM, StoredChoices.keptAs(algorithm))
                .commit()
        }
    }

    fun useService(service: ServiceBackend, use: ServiceUse) {
        val chosen = serviceRoles.updateAndGet { it.used(service, use) }
        settings.edit().putString(KeptServiceRoles.KEY, KeptServiceRoles.written(chosen)).apply()
        work { native ->
            served.serve(native)
            downloads.wantsChanged()
        }
    }

    fun moveProvider(scheme: String, onto: Int) {
        val order = providerOrder.updateAndGet { providerOrderMoved(it, scheme, onto.toUInt()) }
        settings.edit().putString(KeptOrders.PROVIDERS, KeptOrders.written(order)).apply()
        work { native ->
            served.serve(native)
            downloads.wantsChanged()
        }
    }

    fun moveSearched(source: String, onto: Int) =
        orderSearch { searchOrderMoved(it, source, onto.toUInt()) }

    fun searchAlso(source: String) = orderSearch { searchOrderWith(it, source) }

    fun searchNoMore(source: String) = orderSearch { searchOrderWithout(it, source) }

    fun searchAsBuilt() = orderSearch { defaultSearchOrder() }

    fun leadSearchWith(scheme: String?, linked: List<String>) =
        orderSearch { if (scheme == null) defaultSearchOrder() else searchOrderLedBy(scheme, linked) }

    private fun orderSearch(edit: (List<String>) -> List<String>) {
        val order = edit(searchOrder.value ?: defaultSearchOrder())
        searchOrder.value = order
        settings.edit().putString(KeptOrders.SEARCH, KeptOrders.written(order)).apply()
        work { native ->
            native.configureSearchOrder(order)
            served.rank(native)
        }
    }

    fun setHostedServices(enabled: Boolean) {
        work { native ->
            native.configureHostedServices(enabled)
            hostedServices.value = enabled
            settings.edit().putBoolean("hosted-services", enabled).commit()
        }
    }

    fun setEnrichOnMetered(enabled: Boolean) {
        work { native ->
            native.configureEnrichOnMetered(enabled)
            enrichOnMetered.value = enabled
            settings.edit().putBoolean("enrich-on-metered", enabled).commit()
        }
    }

    fun setDownloadOnMetered(enabled: Boolean) {
        work { native ->
            native.configureDownloadOnMetered(enabled)
            downloadOnMetered.value = enabled
            settings
                .edit()
                .putBoolean(StoredChoices.DOWNLOAD_ON_METERED, enabled)
                .remove(StoredChoices.STALL_DOWNLOADS_ON_METERED)
                .commit()
        }
    }

    fun changeSync(edit: (SyncConfig) -> SyncConfig) {
        syncSettings.ask(edit)
        scope.launch {
            val upTo = syncSettings.keepAsked() ?: return@launch
            work { native -> applySync(native, upTo) }
        }
    }

    fun keepSyncCertificate(uri: Uri) {
        work { native ->
            val read =
                withContext(Dispatchers.IO) {
                    context.contentResolver.readUpTo(uri, SYNC_CERTIFICATE_BYTES_AT_MOST)
                }
            native.syncKeepCertificate(read.bytes)
            changeSync { it.copy(certificate = read.name) }
        }
    }

    suspend fun refreshMusicbrainzCopy() {
        try {
            musicbrainzCopy.value =
                library.holding { native -> withContext(Dispatchers.IO) { native.musicbrainzCopy() } }
        } catch (cancelled: CancellationException) {
            throw cancelled
        } catch (failure: Exception) {
            android.util.Log.w("Resonate", "The copy of MusicBrainz could not be read", failure)
        }
    }

    fun removeMusicbrainzCopy() {
        work { native ->
            withContext(Dispatchers.IO) { native.removeMusicbrainzCopy() }
            musicbrainzCopy.value = native.musicbrainzCopy()
            changeSync(SyncPairing::afterMusicbrainzCopyRemoved)
            library.notice(R.string.sync_musicbrainz_copy_removed)
        }
    }

    fun forgetSyncCertificate() {
        work { native ->
            native.syncForgetCertificate()
            changeSync { it.copy(certificate = "") }
        }
    }

    fun joinSync(code: String) {
        when (val joining = SyncPairing.joining(syncConfig.value, code, ::syncCodeSpelled)) {
            SyncJoining.NotACode -> library.notice(R.string.features_sync_not_a_code)
            is SyncJoining.Waiting -> {
                joinWaiting = joining.code
                library.notice(R.string.features_sync_joining_when_read)
            }
            is SyncJoining.Joined -> {
                joinWaiting = null
                changeSync(joining::into)
            }
        }
    }

    fun offerPairing(link: String) {
        val code = syncCodeInLink(link)
        when {
            code == null -> library.notice(R.string.features_sync_link_holds_no_code)
            code == syncStatus.value?.code || code == syncConfig.value?.key ->
                library.notice(R.string.features_sync_already_with_those)
            else -> pairingOffered.value = code
        }
    }

    fun newSyncGroup() = changeSync { it.copy(key = syncNewCode()) }

    fun startSyncOver() = work { native ->
        syncSettings.startOver() ?: return@work
        val waiting = joinWaiting
        if (waiting != null) joinSync(waiting) else applySync(native)
    }

    fun chooseSyncFolder(folder: MusicFolder) {
        syncFolder.value = folder.uri.toString()
        scope.launch { settings.edit().putString("sync-folder", folder.uri.toString()).commit() }
        landingMayHaveOpened()
    }

    private fun landingNow(known: List<MusicFolder>): LandingDestination =
        SyncLanding.destination(
            known.map {
                LandingFolder(
                    it.uri.toString(),
                    it.readable,
                    it.writable,
                    it.uri == MusicDocuments.downloads,
                )
            },
            syncFolder.value,
        )

    private fun landingWorkOf(waiting: Int, moving: Boolean): LandingWork =
        landing.work(waiting, landingNow(folders.value), moving)

    private fun landingMayHaveOpened() {
        val known = folders.value
        val now = landingNow(known)
        if (!SyncLanding.opened(landingHeldBack, now)) return
        landingHeldBack = null
        landingAsked = true
        syncNotice.value = null
        val into = known.first { it.uri.toString() == (now as LandingDestination.Into).id }
        work { native ->
            val waiting = native.syncReceived().size
            syncKeeping.value = waiting
            if (waiting > 0) transferring.value = true
            library.notice(SyncLanding.beginning(library.words, waiting, into.name))
            if (SyncLanding.followsAgain(syncStatus.value)) native.syncForce()
            pollSoon.trySend(Unit)
        }
    }

    private fun readRecentSearches(): List<String> =
        try {
            val stored = JSONArray(settings.getString(RECENT_SEARCHES_KEY, null) ?: "[]")
            List(stored.length()) { stored.getString(it) }
        } catch (failure: JSONException) {
            emptyList()
        }

    fun setTellsFindings(enabled: Boolean) {
        tellsFindings.value = enabled
        settings.edit().putBoolean(TELL_FINDINGS_KEY, enabled).apply()
    }

    private fun tellFinding(message: String) {
        FindingNotices.shown(tellsFindings.value, message)?.let(library::notice)
    }

    fun setRememberSearches(enabled: Boolean) {
        rememberSearches.value = enabled
        settings.edit().putBoolean(REMEMBER_SEARCHES_KEY, enabled).apply()
        if (!enabled) keepRecentSearches(emptyList())
    }

    fun keepRecentSearches(values: List<String>) {
        val kept = if (rememberSearches.value) values.take(RECENT_SEARCHES_KEPT) else emptyList()
        settings.edit().putString(RECENT_SEARCHES_KEY, JSONArray(kept).toString()).apply()
        recentSearches.value = kept
    }

    fun setSyncInBackground(enabled: Boolean) {
        syncsInBackground.value = enabled
        settings.edit().putBoolean(SYNC_IN_BACKGROUND_KEY, enabled).apply()
        work { syncSettings.serving { it?.let(::paceInBackground) } }
    }

    private fun wakesInBackground(config: SyncConfig): Boolean =
        syncsInBackground.value && config.enabled && (online.value || config.nearbyOnly)

    private fun paceInBackground(config: SyncConfig) {
        try {
            BackgroundSync.pace(context, wakesInBackground(config))
        } catch (failure: Exception) {
            android.util.Log.w("Resonate", "Device sync in the background could not be paced", failure)
        }
    }

    fun carryOnInBackground() {
        if (library.staged.value != null) return
        val config = syncConfig.value ?: return
        val status = syncStatus.value ?: return
        if (!wakesInBackground(config)) return
        if (!transferring.value && BackgroundSync.quiet(status)) return
        try {
            BackgroundSync.carryOn(context)
        } catch (failure: Exception) {
            android.util.Log.w("Resonate", "Device sync could not carry on in the background", failure)
        }
    }

    suspend fun syncUntilQuiet(): BackgroundPass {
        library.ready()
        withTimeoutOrNull(BackgroundSync.RUNS_AT_MOST_MS) { syncApplied.first { it } }
            ?: return BackgroundPass.OUT_OF_TIME
        val began = SystemClock.elapsedRealtime()
        backgroundSyncs.incrementAndGet()
        pollSoon.trySend(Unit)
        try {
            var quietSince: Long? = null
            while (true) {
                val now = SystemClock.elapsedRealtime()
                val pass = syncPolled.value?.takeIf { it.polledAt >= began }
                if (pass != null) {
                    quietSince =
                        if (BackgroundSync.quiet(pass.status)) quietSince ?: pass.polledAt else null
                    val verdict =
                        BackgroundSync.verdict(pass.status, now - began, quietSince?.let { now - it })
                    if (verdict != BackgroundPass.GOING) return verdict
                } else if (now - began >= BackgroundSync.RUNS_AT_MOST_MS) {
                    return BackgroundPass.OUT_OF_TIME
                }
                delay(BackgroundSync.LOOKED_AT_EVERY_MS)
            }
        } finally {
            backgroundSyncs.decrementAndGet()
        }
    }

    internal val inForeground: Boolean
        get() = foreground

    fun foreground(visible: Boolean) {
        shown.value = visible
        tellHowClosely()
        library.wakePoll()
        if (library.staged.value != null) return
        enrichment.foreground(visible)
        renderers.foreground(visible)
        updateSyncMulticast()
        downloads.wantsChanged()
        if (visible) {
            pollSoon.trySend(Unit)
            forgetMissing(afterScan = false)
        }
        if (visible && syncConfig.value == null && syncApplied.value) work(::readSyncAgain)
    }

    @Synchronized
    private fun tellHowClosely() {
        if (!boundaryOpen) return
        watchClosely(foreground && visualizing)
        tellWhilePlaying(!foreground)
    }

    private fun updateSyncMulticast() {
        val wanted =
            syncStatus.value?.standing?.runs == true &&
                (foreground || backgroundSyncs.get() > 0 || transferring.value)
        if (!beaconsHeard.needsChange(wanted)) return
        work { native ->
            val heard =
                syncStatus.value?.standing?.runs == true &&
                    (foreground || backgroundSyncs.get() > 0 || transferring.value)
            beaconsHeard.hear(native, heard)
        }
    }

    private suspend fun readSyncAgain(native: MobilePlayer) {
        if (syncConfig.value != null) return
        syncSettings.read() ?: return
        val waiting = joinWaiting
        if (waiting != null) joinSync(waiting) else applySync(native)
    }

    fun loadPlaylistSync(id: ULong) = work { native ->
        playlistSync.value = PlaylistSync(id, native.syncMissingFrom(id), native.syncKeepsSongs(id))
    }

    fun fetchMissing(id: ULong, device: SyncedDevice) = work { native ->
        val asked = native.syncFetchMissing(id, device.id)
        library.notice(
            if (asked > 0u)
                library.words.plural(
                    R.plurals.features_sync_asking_for_missing,
                    asked.toInt(),
                    device.name,
                    asked.toInt(),
                )
            else library.words.string(R.string.features_sync_nothing_missing, device.name)
        )
    }

    fun keepSongs(id: ULong, keep: Boolean) = work { native ->
        native.syncKeepSongs(id, keep)
        playlistSync.value = PlaylistSync(id, native.syncMissingFrom(id), native.syncKeepsSongs(id))
    }

    fun continueFrom(handoff: HandedOff, play: () -> Unit) = work { native ->
        val loaded = native.syncContinueFrom(handoff.id)
        library.notice(
            library.words.plural(
                R.plurals.features_sync_continuing,
                loaded.toInt(),
                loaded.toInt(),
                handoff.device,
            )
        )
        if (handoff.playing) withContext(Dispatchers.Main) { play() }
    }

    private fun deviceCalled(): String {
        val named =
            Settings.Global.getString(context.contentResolver, DEVICE_NAME_SETTING)
                ?.takeIf { it.isNotBlank() }
        return syncDeviceCalled(named ?: Build.MODEL.orEmpty())
    }

    private suspend fun applySync(native: MobilePlayer, upTo: Long? = null) {
        try {
            syncSettings.applying(upTo) { syncWith(native, it) }
        } finally {
            syncApplied.value = true
        }
    }

    private fun syncWith(native: MobilePlayer, config: SyncConfig) {
        native.togetherServer(config.server)
        if (SyncPairing.forgetsMusicbrainzRemoval(config)) native.syncForgetMusicbrainzRemoval()
        syncedBy(native, config) {
            if (config.enabled && (online.value || config.nearbyOnly))
                native.syncStart(config.copy(device = config.device.ifBlank { deviceCalled() }))
            else {
                native.syncStop()
                native.syncStatus()
            }
        }
    }

    fun retrySync() = work { native ->
        syncSettings.serving { config ->
            if (config != null) syncedBy(native, config) { native.syncRetry() }
        }
    }

    fun keepSyncCodeAgain() = work(::readSyncAgain)

    private fun syncedBy(native: MobilePlayer, config: SyncConfig, started: () -> SyncStatus) {
        try {
            val status = started()
            native.syncNetwork(unmetered)
            beaconsHeard.hear(
                native,
                status.standing.runs &&
                    (foreground || backgroundSyncs.get() > 0 || transferring.value),
            )
            syncStatus.value = status
            pollSoon.trySend(Unit)
            paceInBackground(config)
        } catch (failure: Exception) {
            syncStatus.value = native.syncStatus()
            throw failure
        }
    }

    private fun watchNetwork() {
        if (network != null) return
        val callback =
            object : ConnectivityManager.NetworkCallback() {
                override fun onCapabilitiesChanged(
                    network: Network,
                    networkCapabilities: NetworkCapabilities,
                ) {
                    networkChanged(
                        ConnectionMeters.of(
                            networkCapabilities.hasCapability(
                                NetworkCapabilities.NET_CAPABILITY_NOT_METERED
                            )
                        )
                    )
                }

                override fun onLost(network: Network) {
                    networkChanged(ConnectionMeters.of(null))
                }
            }
        try {
            context
                .getSystemService(ConnectivityManager::class.java)
                .registerDefaultNetworkCallback(callback)
            network = callback
        } catch (failure: Exception) {
            library.report(failure)
        }
    }

    private fun networkChanged(meter: ConnectionMeter) {
        connection = meter
        val free = meter == ConnectionMeter.UNMETERED
        val changed = free != unmetered
        unmetered = free
        work { native ->
            native.reportConnection(connection)
            if (changed) {
                enrichment.networkChanged(free)
                downloads.wantsChanged()
                native.syncNetwork(free)
            }
        }
    }

    private suspend fun takeDeletionsFromOtherDevices(told: List<Track>) {
        if (told.isEmpty()) return
        val deletable = told.filter(::songDeletable)
        val deleted = SongDeletion(context, library) { false }.delete(deletable)
        if (deleted.removed > 0) songsLeft()
    }

    private suspend fun pollSync() {
        var arrivals = 0uL
        var seeded = false
        while (currentCoroutineContext().isActive) {
            val idle =
                seeded &&
                    syncStatus.value?.standing?.runs != true &&
                    landingWork.pending == 0 &&
                    backgroundSyncs.get() == 0
            if (idle) {
                pollSoon.receive()
            } else {
                withTimeoutOrNull(landingWork.pollEveryMs(foreground, backgroundSyncs.get())) {
                    pollSoon.receive()
                }
            }
            try {
                takeDeletionsFromOtherDevices(
                    library.holding { native -> native.takeDeletionsFromOtherDevices() }
                )
                library.holding { native ->
                    val polledAt = SystemClock.elapsedRealtime()
                    val status = native.syncStatus()
                    syncStatus.value = status
                    if (!seeded) {
                        musicbrainzCopy.value = native.musicbrainzCopy()
                        seeded = true
                    }
                    val waiting = native.syncReceived()
                    landing.settle(waiting.map { it.id })
                    landingWork = landingWorkOf(waiting.size, status.moving > 0u)
                    transferring.value = landingWork.transferring
                    if (transferring.value) holdTransfers()
                    if (waiting.isNotEmpty() || landing.unpublishedCount > 0) {
                        landReceived(native, waiting)
                    } else {
                        syncKeeping.value = 0
                    }
                    val remaining = if (waiting.isEmpty()) 0 else native.syncReceived().size
                    landingWork = landingWorkOf(remaining, status.moving > 0u)
                    transferring.value = landingWork.transferring
                    beaconsHeard.hear(
                        native,
                        status.standing.runs &&
                            (foreground || backgroundSyncs.get() > 0 || transferring.value),
                    )
                    syncNotice.value = landingWork.notice(library.words)
                    if (landingWork.rereadsFolders(SystemClock.elapsedRealtime(), foldersReadAt)) {
                        refreshFolders()
                    }
                    syncHandoffs.value =
                        if (status.standing.runs) native.syncHandoffs() else emptyList()
                    if (arrivals != status.arrivals) {
                        arrivals = status.arrivals
                        musicbrainzCopy.value = native.musicbrainzCopy()
                        library.refresh()
                        playlists.value = native.playlists()
                        together.readLists(native)
                        openPlaylist.value?.let { id ->
                            if (playlists.value.any { it.id == id }) reloadPlaylist(native, id)
                        }
                    }
                    syncPolled.value = SyncPass(status, polledAt)
                }
            } catch (cancelled: CancellationException) {
                throw cancelled
            } catch (failure: Exception) {
                library.report(failure)
            }
        }
    }

    private fun holdTransfers() {
        if (transferServiceRunning.value || downloading.value) return
        if (!foreground && backgroundSyncs.get() > 0) return
        try {
            context.startForegroundService(Intent(context, DownloadService::class.java))
        } catch (failure: Exception) {
            android.util.Log.w(
                "Resonate",
                "Device sync continues without a foreground service",
                failure,
            )
        }
    }

    private suspend fun landReceived(native: MobilePlayer, waiting: List<ReceivedSong>) {
        publishAgain()
        if (landing.unpublishedCount > 0 || waiting.isEmpty()) {
            syncKeeping.value = 0
            return
        }
        val known = folders.value
        val destination = landingNow(known)
        val folder =
            when (destination) {
                is LandingDestination.Into -> known.first { it.uri.toString() == destination.id }
                LandingDestination.Away,
                LandingDestination.Nowhere -> {
                    holdLandingBack(destination)
                    return
                }
            }
        landingHeldBack = null
        val now = System.currentTimeMillis()
        val due = waiting.filter { landing.isDue(it.id, now) }
        syncKeeping.value = due.size
        val landed =
            try {
                landEach(native, due, folder)
            } finally {
                syncKeeping.value = 0
            }
        if (landed > 0) {
            library.refresh()
            refreshWanted(native)
            refreshArtwork()
            enrichment.begin()
            val kept = FindingNotices.kept(library.words, landed)
            if (landingAsked) library.notice(kept) else tellFinding(kept)
        }
        if (due.isNotEmpty()) landingAsked = false
    }

    private fun holdLandingBack(destination: LandingDestination) {
        landingHeldBack = destination
        syncKeeping.value = 0
    }

    private fun publishAgain() {
        for (document in landing.duePublications(System.currentTimeMillis())) {
            publishLanded(Uri.parse(document))
        }
    }

    private fun publishLanded(uri: Uri) {
        val document = uri.toString()
        try {
            if (!MusicDocuments.published(context, uri)) {
                notPublished(document, library.words.string(R.string.transfer_not_made_available))
                return
            }
            landing.published(document)
            settings.edit().remove("unfinished-sync-landing").commit()
        } catch (failure: Exception) {
            notPublished(document, LandingLedger.said(library.words, failure))
            library.report(failure)
        }
    }

    private fun notPublished(document: String, said: String) {
        if (!landing.notPublished(document, System.currentTimeMillis(), said)) return
        val unpublished =
            settings.getStringSet(UNPUBLISHED_LANDINGS_KEY, emptySet()).orEmpty() + document
        settings.edit().putStringSet(UNPUBLISHED_LANDINGS_KEY, unpublished).commit()
        if (settings.getString("unfinished-sync-landing", null) == document) {
            settings.edit().remove("unfinished-sync-landing").commit()
        }
    }

    private fun settleUnpublishedLandings(native: MobilePlayer) {
        val left = settings.getStringSet(UNPUBLISHED_LANDINGS_KEY, emptySet()).orEmpty()
        if (left.isEmpty()) return
        val indexed = native.songUris().toSet()
        val stranded = DownloadPlan.stranded(left.toList(), indexed)
        val unsettled = mutableSetOf<String>()
        for (value in left) {
            try {
                MusicDocuments.settleLeftover(context, Uri.parse(value), value in stranded)
            } catch (failure: Exception) {
                unsettled += value
                library.report(failure)
            }
        }
        val edit = settings.edit()
        if (unsettled.isEmpty()) edit.remove(UNPUBLISHED_LANDINGS_KEY)
        else edit.putStringSet(UNPUBLISHED_LANDINGS_KEY, unsettled)
        edit.commit()
    }

    private suspend fun landEach(
        native: MobilePlayer,
        due: List<ReceivedSong>,
        folder: MusicFolder,
    ): Int {
        var landed = 0
        val arrived = ArrayList<String>()
        for ((place, received) in due.withIndex()) {
            currentCoroutineContext().ensureActive()
            if (landing.unpublishedCount > 0) break
            syncKeeping.value = due.size - place
            var created: Uri? = null
            try {
                val layout = organising.layout()
                val filed = native.syncStandingFolders(received.id, layout)
                val standing = MusicDocuments.standing(context, folder.uri, received.name, filed)
                if (
                    standing.isNotEmpty() &&
                        native.syncReceiveStanding(received.id, layout, standing) != null
                ) {
                    landing.landed(received.id)
                    landed++
                    continue
                }
                val uri =
                    MusicDocuments.create(
                        context,
                        folder.uri,
                        mimeOf(received.extension),
                        received.name,
                    )
                created = uri
                if (!settings.edit().putString("unfinished-sync-landing", uri.toString()).commit()) {
                    throw LandingFailed(R.string.features_sync_landing_not_recorded)
                }
                val descriptor =
                    requireNotNull(context.contentResolver.openFileDescriptor(uri, "w")).detachFd()
                native.syncReceive(received.id, descriptor, uri.toString())
                created = null
                landing.landed(received.id)
                landed++
                arrived += uri.toString()
                publishLanded(uri)
            } catch (cancelled: CancellationException) {
                throw cancelled
            } catch (failure: Exception) {
                refuseLanding(native, received.id, LandingLedger.said(library.words, failure))
                library.report(failure)
            } finally {
                created?.let { uri ->
                    try {
                        MusicDocuments.delete(context, uri)
                        settings.edit().remove("unfinished-sync-landing").commit()
                    } catch (failure: Exception) {
                        library.report(failure)
                    }
                }
            }
        }
        organising.fileWhatArrived(folder.uri, arrived)
        return landed
    }

    private fun refuseLanding(native: MobilePlayer, id: ULong, said: String) {
        if (!landing.refuse(id, System.currentTimeMillis(), said)) return
        try {
            native.syncRefuseReceived(id)
        } catch (failure: Exception) {
            android.util.Log.w("Resonate", "A song from another device stays waiting", failure)
        }
    }

    suspend fun useDownloads(): MusicFolder =
        withContext(Dispatchers.IO) {
            val uri = MusicDocuments.downloads
            check(
                settings
                    .edit()
                    .putStringSet(
                        "folders",
                        settings.getStringSet("folders", emptySet()).orEmpty() + uri.toString(),
                    )
                    .commit()
            ) {
                context.getString(R.string.features_folders_downloads_not_saved)
            }
            refreshFolders()
            MusicFolder(uri, context.getString(R.string.features_folders_downloads), true, true)
        }

    fun useDownloadsAndScan() {
        if (library.staged.value != null) return
        scope.launch {
            useDownloads()
            library.scan(MusicDocuments.downloads)
        }
    }

    fun downloadsEnabled() =
        MusicDocuments.downloads.toString() in
            settings.getStringSet("folders", emptySet()).orEmpty()

    fun refreshFolders() {
        if (library.staged.value != null) return
        foldersReadAt = SystemClock.elapsedRealtime()
        scope.launch {
            val granted =
                context.contentResolver.persistedUriPermissions
                    .filter { it.isReadPermission }
                    .map { it.uri.toString() }
                    .toSet()
            val known = settings.getStringSet("folders", emptySet()).orEmpty() + granted
            val found =
                known
                    .map { value ->
                        val uri = Uri.parse(value)
                        if (uri == MusicDocuments.downloads) {
                            return@map MusicFolder(
                                uri,
                                context.getString(R.string.features_folders_downloads),
                                true,
                                true,
                            )
                        }
                        var name =
                            settings.getString("folder-name:$value", null)
                                ?: uri.lastPathSegment.orEmpty().substringAfter(':')
                        var readable = false
                        if (value in granted) {
                            try {
                                val document =
                                    DocumentsContract.buildDocumentUriUsingTree(
                                        uri,
                                        DocumentsContract.getTreeDocumentId(uri),
                                    )
                                context.contentResolver
                                    .query(
                                        document,
                                        arrayOf(DocumentsContract.Document.COLUMN_DISPLAY_NAME),
                                        null,
                                        null,
                                        null,
                                    )
                                    ?.use { cursor ->
                                        if (cursor.moveToFirst()) {
                                            name = cursor.getString(0) ?: name
                                            readable = true
                                        }
                                    }
                            } catch (failure: RuntimeException) {
                                android.util.Log.w(
                                    "Resonate",
                                    "A music folder could not be read",
                                    failure,
                                )
                                readable = false
                            }
                        }
                        MusicFolder(
                            uri,
                            name.ifBlank { context.getString(R.string.features_folders_music_folder) },
                            readable,
                            context.contentResolver.persistedUriPermissions.any {
                                it.uri == uri && it.isWritePermission
                            },
                        )
                    }
                    .sortedBy { it.name.lowercase() }
            val edit = settings.edit().putStringSet("folders", known)
            found.forEach { edit.putString("folder-name:${it.uri}", it.name) }
            edit.commit()
            folders.value = found
            landingMayHaveOpened()
        }
    }

    private fun readableFolders(): List<Uri> {
        val granted =
            context.contentResolver.persistedUriPermissions
                .filter { it.isReadPermission }
                .map { it.uri }
        val trees = granted.filter { treeAnswers(it) }
        val downloads = if (downloadsEnabled()) listOf(MusicDocuments.downloads) else emptyList()
        return trees + downloads
    }

    private fun treeAnswers(tree: Uri): Boolean =
        try {
            val root =
                DocumentsContract.buildDocumentUriUsingTree(
                    tree,
                    DocumentsContract.getTreeDocumentId(tree),
                )
            context.contentResolver
                .query(
                    root,
                    arrayOf(DocumentsContract.Document.COLUMN_DOCUMENT_ID),
                    null,
                    null,
                    null,
                )
                ?.use { it.moveToFirst() } ?: false
        } catch (failure: Exception) {
            false
        }

    fun forgetMissing(afterScan: Boolean) {
        if (library.staged.value != null) return
        val now = SystemClock.elapsedRealtime()
        if (!afterScan && now - missingChecked < MISSING_CHECKED_EVERY_MS) return
        if (
            !afterScan &&
                (library.scanning.value || organising.busy.value || organising.arriving.value)
        )
            return
        missingChecked = now
        scope.launch {
            try {
                library.holding { native ->
                    val folders = readableFolders()
                    if (folders.isEmpty()) return@launch
                    val prefixes = folders.map { MusicDocuments.prefix(it) }
                    val listed = folders.flatMap { MusicDocuments.listed(context, it) }
                    val changed = native.hideUnlistedSongs(prefixes, listed)
                    hidingFailure = null
                    afterHiding(native, changed)
                }
            } catch (cancelled: CancellationException) {
                throw cancelled
            } catch (failure: Exception) {
                if (failure.message != hidingFailure) library.report(failure)
                hidingFailure = failure.message
            }
        }
    }

    private suspend fun afterHiding(native: MobilePlayer, changed: MissingSongs) {
        if (changed.hidden == 0u && changed.restored == 0u && changed.folded == 0u) return
        library.refresh()
        openPlaylist.value?.let { id ->
            if (playlists.value.any { it.id == id }) reloadPlaylist(native, id)
        }
        if (changed.hidden > 0u) {
            val fetching =
                syncConfig.value?.let { it.enabled && (it.everything || it.favourites || it.playlists) }
                    ?: false
            tellFinding(FindingNotices.hidden(library.words, changed.hidden, fetching))
        }
    }

    fun removeFolder(folder: MusicFolder) {
        scope.launch {
            try {
                val permission =
                    context.contentResolver.persistedUriPermissions.find { it.uri == folder.uri }
                if (permission != null)
                    context.contentResolver.releasePersistableUriPermission(
                        folder.uri,
                        (if (permission.isReadPermission) Intent.FLAG_GRANT_READ_URI_PERMISSION
                        else 0) or
                            (if (permission.isWritePermission)
                                Intent.FLAG_GRANT_WRITE_URI_PERMISSION
                            else 0),
                    )
                settings
                    .edit()
                    .putStringSet(
                        "folders",
                        settings.getStringSet("folders", emptySet()).orEmpty() -
                            folder.uri.toString(),
                    )
                    .remove("folder-name:${folder.uri}")
                    .commit()
                refreshFolders()
                if (folder.uri != MusicDocuments.downloads) {
                    library.holding { native ->
                        afterHiding(native, native.hideSongsUnder(MusicDocuments.prefix(folder.uri)))
                    }
                }
            } catch (failure: Exception) {
                library.report(failure)
            }
        }
    }

    fun refreshArtwork() {
        seenPictures.clear()
        artworkGeneration.value++
        portraitsArrived()
    }

    fun portraitsArrived() {
        portraitGeneration.value++
    }

    suspend fun artistPortrait(mbid: String): ByteArray? =
        withContext(Dispatchers.IO) {
            try {
                library.holding { it.artistPortrait(mbid) }
            } catch (cancelled: CancellationException) {
                throw cancelled
            } catch (failure: Exception) {
                android.util.Log.w("Resonate", "An artist portrait could not be read", failure)
                null
            }
        }

    val onlineCovers =
        OnlineCovers(
            scope,
            online = { online.value },
            failed = { android.util.Log.w("Resonate", "An online cover could not be fetched", it) },
        ) { release, group ->
            withContext(onlineCoverRequests) { library.holding { it.onlineCover(release, group) } }
        }

    private val mutablePlaylistImported = MutableStateFlow<ULong?>(null)
    val playlistImported: StateFlow<ULong?> = mutablePlaylistImported.asStateFlow()

    fun openedImportedPlaylist() {
        mutablePlaylistImported.value = null
    }

    fun importPlaylistFile(uri: Uri) = work { native ->
        val file =
            try {
                context.contentResolver.readUpTo(uri, PlaylistFiles.BYTES_AT_MOST.toULong())
            } catch (failure: IOException) {
                android.util.Log.w("Resonate", "A playlist file could not be read", failure)
                null
            } catch (failure: SecurityException) {
                android.util.Log.w("Resonate", "A playlist file could not be read", failure)
                null
            }
        if (file == null) {
            library.notice(R.string.playlist_file_unread)
            return@work
        }
        val imported = native.importPlaylistFile(file.bytes, file.name)
        playlists.value = native.playlists()
        library.notice(PlaylistFiles.told(library.words, imported))
        mutablePlaylistImported.value = imported.id
    }

    fun writePlaylistFile(uri: Uri, text: String) = work {
        try {
            val output = context.contentResolver.openOutputStream(uri, "wt") ?: throw IOException()
            output.use { it.write(text.toByteArray()) }
        } catch (failure: IOException) {
            unwritten(uri, failure)
        } catch (failure: SecurityException) {
            unwritten(uri, failure)
        }
    }

    private fun unwritten(uri: Uri, failure: Exception) {
        android.util.Log.w("Resonate", "A playlist file could not be written", failure)
        try {
            DocumentsContract.deleteDocument(context.contentResolver, uri)
        } catch (kept: Exception) {
            android.util.Log.w("Resonate", "A half written playlist file was left", kept)
        }
        library.notice(R.string.playlist_file_unwritten)
    }

    fun artworkChangedFor(songs: List<ULong>) {
        songs.forEach(seenPictures::remove)
        mutableArtChanges.tryEmit(songs)
    }

    suspend fun artworkBitmap(track: Track, edge: Int): Bitmap? =
        if (track.served || track.streamed) served.bitmap(track.uri, null, edge, track.artRevision)
        else artworkBitmap(track.id, edge, track.artRevision, artworkGeneration.value)

    private class SeenPicture(
        val picture: ULong,
        val revision: ULong,
        val generation: Int,
        val stamp: Int,
    )

    private val seenPictures = java.util.concurrent.ConcurrentHashMap<ULong, SeenPicture>()

    fun cachedArtwork(
        song: ULong,
        edge: Int,
        revision: ULong = 0u,
        generation: Int = 0,
        stamp: Int = 0,
    ): Bitmap? {
        val seen = seenPictures[song] ?: return null
        if (seen.revision != revision || seen.generation != generation || seen.stamp != stamp)
            return null
        return pictures.get("${seen.picture}:$edge")
    }

    suspend fun artworkBitmap(
        song: ULong,
        edge: Int,
        revision: ULong = 0u,
        generation: Int = 0,
        stamp: Int = 0,
    ): Bitmap? =
        withContext(Dispatchers.IO) {
            val known =
                seenPictures[song]?.takeIf {
                    it.revision == revision && it.generation == generation && it.stamp == stamp
                }
            if (known != null) {
                pictures.get("${known.picture}:$edge")?.let {
                    return@withContext it
                }
            }
            try {
                library.holding { native ->
                    val picture =
                        known?.picture
                            ?: native.artworkPicture(song)?.also {
                                seenPictures[song] = SeenPicture(it, revision, generation, stamp)
                            }
                            ?: return@withContext null
                    bitmapOf(native, picture, edge)
                }
            } catch (cancelled: CancellationException) {
                throw cancelled
            } catch (failure: Exception) {
                android.util.Log.w("Resonate", "A cover could not be drawn", failure)
                null
            }
        }

    suspend fun artworkJpeg(track: Track, edge: Int): ByteArray? = artworkJpeg(track.id, edge)

    suspend fun artworkJpeg(song: ULong, edge: Int): ByteArray? =
        withContext(Dispatchers.IO) {
            try {
                library.holding { native ->
                    val picture = native.artworkPicture(song) ?: return@withContext null
                    val key = "$picture:$edge"
                    encoded.get(key)?.let {
                        return@withContext it
                    }
                    val bitmap = bitmapOf(native, picture, edge) ?: return@withContext null
                    val jpeg =
                        java.io.ByteArrayOutputStream().use { output ->
                            bitmap.compress(Bitmap.CompressFormat.JPEG, 85, output)
                            output.toByteArray()
                        }
                    encoded.put(key, jpeg)
                    jpeg
                }
            } catch (cancelled: CancellationException) {
                throw cancelled
            } catch (failure: Exception) {
                android.util.Log.w("Resonate", "A cover could not be encoded", failure)
                null
            }
        }

    private fun bitmapOf(native: MobilePlayer, picture: ULong, edge: Int): Bitmap? {
        val key = "$picture:$edge"
        pictures.get(key)?.let {
            return it
        }
        val bytes = native.picture(picture) ?: return null
        return decoded(bytes, edge)?.also { pictures.put(key, it) }
    }

    private fun servedMediaKey(track: Track): String =
        "media-served:${track.uri}#${track.artRevision}@${artworkGeneration.value}"

    fun cachedMediaArtwork(track: Track): ByteArray? =
        if (track.served || track.streamed) {
            encoded.get(servedMediaKey(track))
        } else {
            val seen = seenPictures[track.id]
            if (
                seen != null &&
                    seen.revision == track.artRevision &&
                    seen.generation == artworkGeneration.value
            ) {
                encoded.get("media:${seen.picture}")
            } else {
                null
            }
        }

    suspend fun mediaArtwork(track: Track): ByteArray? =
        withContext(Dispatchers.IO) {
            cachedMediaArtwork(track)?.let {
                return@withContext it
            }
            if (track.served || track.streamed) {
                val source =
                    served.bitmap(track.uri, null, ArtworkSizes.MEDIA_EDGE, track.artRevision)
                        ?: return@withContext null
                return@withContext encodeMediaThumbnail(source)?.also {
                    encoded.put(servedMediaKey(track), it)
                }
            }
            val generation = artworkGeneration.value
            val (picture, source) =
                try {
                    library.holding { native ->
                        val picture =
                            seenPictures[track.id]
                                ?.takeIf {
                                    it.revision == track.artRevision && it.generation == generation
                                }
                                ?.picture
                                ?: native.artworkPicture(track.id)?.also {
                                    seenPictures[track.id] =
                                        SeenPicture(it, track.artRevision, generation, 0)
                                }
                                ?: return@withContext null
                        encoded.get("media:$picture")?.let {
                            return@withContext it
                        }
                        val decoded =
                            bitmapOf(native, picture, ArtworkSizes.MEDIA_EDGE)
                                ?: return@withContext null
                        picture to decoded
                    }
                } catch (cancelled: CancellationException) {
                    throw cancelled
                } catch (failure: Exception) {
                    android.util.Log.w("Resonate", "A cover could not be drawn", failure)
                    return@withContext null
                }
            encodeMediaThumbnail(source)?.also { encoded.put("media:$picture", it) }
        }

    private fun encodeMediaThumbnail(source: Bitmap): ByteArray? {
        for (edge in listOf(384, 192)) {
            val scale = minOf(1f, edge.toFloat() / maxOf(source.width, source.height))
            val thumbnail =
                Bitmap.createScaledBitmap(
                    source,
                    (source.width * scale).toInt().coerceAtLeast(1),
                    (source.height * scale).toInt().coerceAtLeast(1),
                    true,
                )
            val jpeg =
                try {
                    java.io.ByteArrayOutputStream().use { output ->
                        if (thumbnail.compress(Bitmap.CompressFormat.JPEG, 85, output))
                            output.toByteArray()
                        else null
                    }
                } finally {
                    if (thumbnail !== source) thumbnail.recycle()
                }
            if (jpeg != null && jpeg.size <= 128 * 1024) return jpeg
        }
        return null
    }

    fun songDeletable(track: Track): Boolean =
        track.uri.startsWith(OpenedNames.LOCAL_PREFIX) ||
            folders.value.any { it.writable && track.uri.startsWith(MusicDocuments.prefix(it.uri)) }

    fun songsLeft() = work { native -> rereadSongs(native) }

    private suspend fun rereadSongs(native: MobilePlayer) {
        library.refresh()
        playlists.value = native.playlists()
        openPlaylist.value?.let { id ->
            if (playlists.value.any { it.id == id }) reloadPlaylist(native, id)
        }
    }

    fun syncsWithOtherDevices(): Boolean = syncConfig.value?.enabled == true

    fun deleteSongs(
        tracks: List<Track>,
        consent: suspend (List<Uri>) -> Boolean,
        everywhere: Boolean = false,
    ) {
        scope.launch {
            try {
                val deleted = SongDeletion(context, library, consent).delete(tracks, everywhere)
                if (deleted.removed > 0) songsLeft()
                tellDeleted(deleted)
            } catch (cancelled: CancellationException) {
                throw cancelled
            } catch (failure: Exception) {
                library.report(failure)
            }
        }
    }

    suspend fun deleteCopies(sets: List<IdenticalSongs>, consent: suspend (List<Uri>) -> Boolean) {
        val deleted = SongDeletion(context, library, consent).foldCopies(sets)
        if (deleted.folded > 0) songsLeft()
        val stayed = DeletionSentences.stayed(library.words, deleted)
        if (stayed != null) library.report(IllegalStateException(stayed))
        else if (deleted.folded > 0)
            library.notice(DeletionSentences.folded(library.words, deleted.folded))
    }

    suspend fun keepHigherVersions(picked: List<HigherVersionPicked>) {
        val kept =
            library.holding { native ->
                served.bind(native)
                withContext(Dispatchers.IO) { native.keepHigherVersions(picked) }
            }
        if (kept.downloading.isNotEmpty()) downloadVersions(kept.downloading)
        library.notice(
            HigherVersions.told(
                library.words,
                HigherKept(kept.chosen.toInt(), kept.downloading.size, kept.passedOver.toInt()),
            )
        )
    }

    suspend fun downloadVersions(songs: List<SearchSong>) {
        library.holding { native -> withContext(Dispatchers.IO) { refreshWanted(native) } }
        downloads.wantsChanged()
        val folder =
            folders.value.firstOrNull {
                it.uri.toString() == downloads.rememberedFolder.value && it.readable && it.writable
            }
        when {
            folder != null -> download(songs, folder)
            !downloads.automatic.value -> library.notice(R.string.versions_no_download_folder)
        }
    }

    private fun tellDeleted(deleted: Deleted) {
        if (deleted.kept > 0)
            library.report(
                IllegalStateException(DeletionSentences.kept(library.words, deleted.kept))
            )
        else library.notice(DeletionSentences.deleted(library.words, deleted.titles))
    }

    fun loadPlaylists() = work { native -> playlists.value = native.playlists() }

    fun selectPlaylist(id: ULong?) {
        openPlaylist.value = id
        playlistRows.value = emptyList()
        playlistLoading.value = id != null
        playlistUnread.value = null
        if (id != null)
            work { native ->
                var read = false
                try {
                    reloadPlaylist(native, id)
                    read = true
                } finally {
                    if (openPlaylist.value == id) {
                        if (!read) playlistUnread.value = id
                        playlistLoading.value = false
                    }
                }
            }
    }

    fun createPlaylist(name: String, tracks: List<Track> = emptyList()) = work { native ->
        val id = native.createPlaylist(name)
        if (tracks.isNotEmpty()) native.addToPlaylist(id, tracks.map { it.id })
        playlists.value = native.playlists()
        if (openPlaylist.value == id) reloadPlaylist(native, id)
    }

    fun saveSearch(name: String, search: SavedSearch) = work { native ->
        native.saveSearch(name, search)
        playlists.value = native.playlists()
        library.notice(R.string.features_playlists_saved_search_kept, name)
    }

    fun keepSearchAsPlaylist(name: String, search: SavedSearch) = work { native ->
        val already = native.playlistFillingFrom(search) != null
        val kept = native.keepSearchAsPlaylist(name, search)
        playlists.value = native.playlists()
        library.notice(
            library.words.string(
                if (already) R.string.features_playlists_already_kept else R.string.features_playlists_kept,
                kept.name,
            )
        )
    }

    fun addToPlaylist(id: ULong, track: Track) = addToPlaylist(id, listOf(track))

    fun addToPlaylist(id: ULong, tracks: List<Track>) = work { native ->
        native.addToPlaylist(id, tracks.map { it.id })
        playlists.value = native.playlists()
        if (openPlaylist.value == id) reloadPlaylist(native, id)
    }

    fun editPlaylist(action: (MobilePlayer) -> Unit) = work { native ->
        action(native)
        playlists.value = native.playlists()
        openPlaylist.value?.let { id ->
            if (playlists.value.any { it.id == id }) reloadPlaylist(native, id)
            else selectPlaylist(null)
        }
    }

    private fun reloadPlaylist(native: MobilePlayer, id: ULong) {
        val rows = ArrayList<Track>()
        do {
            val page = native.playlistTracks(id, rows.size.toUInt(), 500u)
            rows.addAll(page)
        } while (page.size == 500)
        if (openPlaylist.value == id) playlistRows.value = rows
        playlists.value = native.playlists()
    }

    fun loadStatistics(days: UInt = 0u) = work { native ->
        statistics.value = native.statistics(days)
    }

    fun loadArtist(id: ULong) {
        val request = artistRequest.incrementAndGet()
        artist.value = null
        work { native ->
            val found = native.artistInformation(id)
            if (request == artistRequest.get()) artist.value = found
        }
    }

    fun onlineArtist(id: String) {
        val request = artistRequest.incrementAndGet()
        artist.value = null
        work { native ->
            val found = native.onlineArtist(id)
            if (request == artistRequest.get()) artist.value = found
        }
    }

    fun loadLyrics(id: ULong, refresh: Boolean = false) {
        val request = lyricRequest.incrementAndGet()
        if (lyrics.value?.trackId != id) {
            lyrics.value = null
            lyricFrame.value = null
        }
        lyricsUnread.value = null
        lyricsLoading.value = true
        work { native ->
            var read = false
            try {
                val sheet = native.lyrics(id, refresh)
                read = true
                if (request == lyricRequest.get()) lyrics.value = sheet
            } finally {
                if (request == lyricRequest.get()) {
                    if (!read) lyricsUnread.value = id
                    lyricsLoading.value = false
                }
            }
        }
    }

    fun nudgeLyrics(id: ULong, nudge: LyricNudge) {
        work { native ->
            lyricNudges.withLock {
                val sheet = native.nudgeLyrics(id, nudge)
                if (lyrics.value?.trackId == id) lyrics.value = sheet
            }
        }
    }

    fun watchLyrics(watching: Boolean) {
        lyricWatchers.update { if (watching) it + 1 else (it - 1).coerceAtLeast(0) }
    }

    fun stopWatchingLyrics() {
        lyricWatchers.value = 0
    }

    suspend fun followLyrics(native: MobilePlayer, place: StateFlow<Place?>) {
        var failing: String? = null
        combine(
                lyricsWatched,
                lyrics,
                place
                    .map { at ->
                        at?.let { LyricClock(it.track, it.moving, if (it.moving) 0L else it.positionMs) }
                    }
                    .distinctUntilChanged(),
            ) { watched, sheet, clock ->
                Triple(watched, sheet, clock)
            }
            .collectLatest { (watched, sheet, clock) ->
                if (!watched || sheet == null || clock == null || clock.track != sheet.trackId)
                    return@collectLatest
                if (sheet.detail == org.resonate.android.nativecore.LyricDetail.UNSYNCED) {
                    lyricFrame.value = null
                    return@collectLatest
                }
                while (currentCoroutineContext().isActive) {
                    val current = place.value ?: return@collectLatest
                    if (current.track != sheet.trackId) return@collectLatest
                    try {
                        val position = current.now().toULong()
                        lyricFrame.value =
                            library.openEngine.holding(native) {
                                it.keptLyricFrame(sheet.trackId, position)
                                    ?: it.lyricFrame(sheet.trackId, position)
                            }
                        failing = null
                    } catch (cancelled: CancellationException) {
                        throw cancelled
                    } catch (failure: Exception) {
                        if (failure.message != failing) library.report(failure)
                        failing = failure.message
                    }
                    if (!current.moving) return@collectLatest
                    delay(LYRIC_FRAME_EVERY_MS)
                }
            }
    }

    fun tick(native: MobilePlayer, snapshot: Snapshot) {
        val staged = library.staged.value != null
        if (!staged) enrichment.playing(snapshot.current?.id)
        if (snapshot.outputRate != 0u || lastDeviceRate != 0u || lastDeviceZone != snapshot.zone) {
            lastDeviceRate = snapshot.outputRate
            lastDeviceZone = snapshot.zone
            val device = native.outputDevice()
            actualOutput.value = device
            if (!staged) routes.streamOn(device)
        }
        zones.tick(native, snapshot)
        zones.listed.value.firstOrNull { it.shown }?.let { selectedOutput.value = it.device }
        if (outputStream.subscriptionCount.value > 0) {
            outputStream.value = native.outputStream()
        }
        if (downloading.value) downloads.follow(native)
        downloadsWaitOnTheMeter.value = downloading.value && native.downloadsWaitOnTheMeter()
        if (analysisBusy.value) analysisProgress.value = native.analysisProgress()
    }

    fun saveAuddToken(value: String) = work {
        val token = value.trim()
        accounts.writeAuddToken(token)
        auddToken.value = token
        library.notice(
            library.words.string(
                if (token.isEmpty()) R.string.features_listen_audd_not_asked else R.string.features_listen_audd_asked
            )
        )
    }

    fun saveRecognitionKey(value: String) = work {
        accounts.writeRecognitionKey(value)
        recognitionKey.value = value
        enrichment.begin()
    }

    fun recognise(id: ULong) {
        val request = recognitionRequest.incrementAndGet()
        recognition.value = emptyList()
        recognitionTrack.value = id
        recognitionBusy.value = true
        work { native ->
            try {
                val found = native.recogniseTrack(id, recognitionKey.value)
                if (request == recognitionRequest.get()) {
                    recognition.value = found
                    if (found.isEmpty())
                        library.notice(R.string.features_recognition_none)
                }
            } finally {
                if (request == recognitionRequest.get()) recognitionBusy.value = false
            }
        }
    }

    fun analyse(id: ULong) {
        recognitionRequest.incrementAndGet()
        recognition.value = emptyList()
        recognitionBusy.value = false
        val request = analysisRequest.incrementAndGet()
        analysis.value = null
        analysisProgress.value = null
        analysisTrack.value = id
        analysisBusy.value = true
        work { native ->
            try {
                val report = native.analyseTrack(id)
                if (request == analysisRequest.get()) analysis.value = report
            } catch (failure: Exception) {
                if (request == analysisRequest.get()) throw failure
            } finally {
                if (request == analysisRequest.get()) analysisBusy.value = false
            }
        }
    }

    fun cancelAnalysis() {
        val request = analysisRequest.incrementAndGet()
        analysisBusy.value = false
        work { if (request == analysisRequest.get()) it.cancelAnalysis() }
    }

    fun enrich(tracks: List<Track>) {
        if (enriching.value) return
        enriching.value = true
        work { native ->
            try {
                var failures = 0
                tracks.forEachIndexed { index, track ->
                    currentCoroutineContext().ensureActive()
                    library.notice(R.string.features_enrichment_enriching, index + 1, tracks.size, track.title)
                    try {
                        native.enrichTrack(track.id)
                    } catch (failure: Exception) {
                        failures++
                        library.report(failure)
                    }
                }
                library.refresh()
                refreshArtwork()
                library.notice(
                    if (failures > 0)
                        library.words.plural(
                            R.plurals.features_enrichment_finished_failing,
                            failures,
                            failures,
                        )
                    else library.words.string(R.string.features_enrichment_finished)
                )
            } finally {
                enriching.value = false
            }
        }
    }

    fun refresh(track: Track) {
        if (enriching.value) return
        enriching.value = true
        work { native ->
            try {
                library.notice(R.string.features_refreshing, track.title)
                try {
                    native.refreshTrack(track.id)
                    library.refresh()
                    refreshArtwork()
                    library.notice(R.string.features_refreshed, track.title)
                } catch (cancelled: CancellationException) {
                    throw cancelled
                } catch (failure: Exception) {
                    library.report(failure)
                }
            } finally {
                enriching.value = false
            }
        }
    }

    fun searchCorrections(text: String) {
        val request = correctionRequest.incrementAndGet()
        correctionBusy.value = true
        work { native ->
            try {
                val found = native.searchAutoEq(text)
                if (request == correctionRequest.get()) corrections.value = found
            } finally {
                if (request == correctionRequest.get()) correctionBusy.value = false
            }
        }
    }

    fun clearCorrections() {
        correctionRequest.incrementAndGet()
        corrections.value = emptyList()
        correctionBusy.value = false
    }

    fun applyCorrection(id: String, name: String) {
        correctionApplying.value = true
        work { native ->
            try {
                val found = native.autoEqProfile(id)
                if (found == null) {
                    library.notice(R.string.features_autoeq_no_correction, name)
                    return@work
                }
                library.updatePreferences {
                    it.copy(equaliserEnabled = true, equaliser = found.curve)
                }
                library.notice(R.string.features_autoeq_applied, found.curve.name)
            } finally {
                correctionApplying.value = false
            }
        }
    }

    fun saveScrobbling(account: ScrobbleAccount, includeHistory: Boolean) = work { native ->
        val previous = scrobbleAccount.value
        if (
            account.listenbrainzToken.isNotEmpty() &&
                (previous?.listenbrainzToken != account.listenbrainzToken || includeHistory)
        )
            native.startScrobbling(ScrobbleService.LISTEN_BRAINZ, includeHistory)
        if (
            account.lastfmSession.isNotEmpty() &&
                (previous?.lastfmSession != account.lastfmSession || includeHistory)
        )
            native.startScrobbling(ScrobbleService.LAST_FM, includeHistory)
        accounts.writeScrobbling(account)
        scrobbleAccount.value = account
        scrobbleStatus.value = library.words.string(R.string.features_scrobble_accounts_saved)
    }

    fun keepHistory(kept: KeptHistory) = work { native ->
        val forgotten = aged(native, kept)
        val edit = settings.edit()
        StoredChoices.historyKeptDays(kept)?.let { edit.putInt(StoredChoices.HISTORY_KEPT_DAYS, it) }
            ?: edit.remove(StoredChoices.HISTORY_KEPT_DAYS)
        edit.commit()
        historyKept.value = kept
        historyForgotten(forgotten)
    }

    private fun aged(native: MobilePlayer, kept: KeptHistory): ULong {
        val zone = TimeZone.getDefault()
        val aged = native.ageHistory(kept, zone.id, zone.getOffset(System.currentTimeMillis()) / 1000)
        return aged.listens
    }

    private fun historyForgotten(listens: ULong) {
        if (listens == 0uL) return
        historyStatus.value =
            library.words.plural(R.plurals.features_history_forgotten, listens.toInt(), listens.toLong())
    }

    fun exportHistory(uri: Uri) = historyWork { native ->
        val descriptor = requireNotNull(context.contentResolver.openFileDescriptor(uri, "wt")).detachFd()
        val count = native.exportHistory(descriptor)
        historyStatus.value =
            library.words.plural(R.plurals.features_history_exported, count.toInt(), count.toLong())
    }

    fun importHistoryFile(uri: Uri) = historyWork { native ->
        val descriptor = requireNotNull(context.contentResolver.openFileDescriptor(uri, "r")).detachFd()
        historyBroughtIn(native.importHistoryFile(descriptor))
    }

    fun importHistory(service: ScrobbleService) = historyWork { native ->
        val account = scrobbleAccount.value ?: return@historyWork
        historyBroughtIn(native.importHistory(service, "", account))
    }

    private suspend fun historyBroughtIn(brought: HistoryBroughtIn) {
        historyStatus.value = historyBroughtInSaid(library.words, brought)
        library.refresh()
    }

    private fun historyWork(action: suspend (MobilePlayer) -> Unit) {
        if (!historyBusy.compareAndSet(false, true)) return
        historyStatus.value = null
        work { native ->
            try {
                action(native)
            } finally {
                historyBusy.value = false
            }
        }
    }

    fun validateScrobbling(account: ScrobbleAccount) = work { native ->
        scrobbleStatus.value = native.validateScrobbling(account).joinToString(" · ")
    }

    fun signInLastFm(account: ScrobbleAccount) {
        lastfmBusy.value = true
        work { native ->
            try {
                lastfmAddress.value = native.authorizeLastfm(account.lastfmKey, account.lastfmSecret)
                val signed = native.finishLastfmAuthorization()
                if (signed == null) {
                    scrobbleStatus.value = library.words.string(R.string.features_scrobble_lastfm_ended)
                    return@work
                }
                val kept = scrobbleAccount.value ?: account.copy(listenbrainzToken = "")
                val signedIn =
                    kept.copy(
                        lastfmKey = account.lastfmKey,
                        lastfmSecret = account.lastfmSecret,
                        lastfmSession = signed.session,
                    )
                accounts.writeScrobbling(signedIn)
                native.startScrobbling(ScrobbleService.LAST_FM, false)
                scrobbleAccount.value = signedIn
                scrobbleStatus.value = library.words.string(R.string.features_scrobble_lastfm_signed_in)
            } finally {
                lastfmAddress.value = null
                lastfmBusy.value = false
            }
        }
    }

    fun signOutLastFm() = work { _ ->
        val kept = scrobbleAccount.value ?: return@work
        val signedOut = kept.copy(lastfmSession = "")
        accounts.writeScrobbling(signedOut)
        scrobbleAccount.value = signedOut
        scrobbleStatus.value = library.words.string(R.string.features_scrobble_lastfm_signed_out)
    }

    fun refreshOutputs() {
        scope.launch {
            outputs.value = outputsNow()
            try {
                library.holding { native -> outputStream.value = native.outputStream() }
            } catch (_: Exception) {}
        }
    }

    private fun outputsNow(): List<AudioOutput> =
        context
            .getSystemService(android.media.AudioManager::class.java)
            ?.let { audioOutputs(it, library.words) }
            .orEmpty()

    fun selectOutput(id: Int) {
        library.request { native ->
            val shown = native.shownZone()
            if (native.zones().any { it.id == shown && it.renderer != null }) {
                native.selectZoneRenderer(shown, null)
            }
            native.selectZoneOutput(shown, id, ZonePlan.routeOf(id, outputsNow()))
            zones.reread(native)
            selectedOutput.value = id
        }
    }

    fun authorizeTidal(id: Long, account: DownloadAccount) {
        tidalBusy.value = true
        work { native ->
            try {
                tidalAuthorization.value =
                    native.authorizeTidal(account.clientId, account.clientSecret)
                val token = native.finishTidalAuthorization() ?: return@work
                changeAccounts { it.saved(id, account.copy(refreshToken = token)) }
                tidalAuthorization.value = null
                downloads.wantsChanged()
                library.notice(R.string.features_provider_tidal_signed_in)
            } finally {
                tidalBusy.value = false
            }
        }
    }

    fun quickConnectJellyfin(id: Long, account: DownloadAccount) {
        jellyfinBusy.value = true
        work { native ->
            try {
                jellyfinCode.value = native.beginJellyfinQuickConnect(account.server).code
                val session = native.finishJellyfinQuickConnect() ?: return@work
                changeAccounts {
                    it.saved(
                        id,
                        account.copy(
                            user = session.name.ifBlank { account.user },
                            password = "",
                            token = session.token,
                            userId = session.userId,
                            device = session.device,
                        ),
                    )
                }
                library.notice(library.words.string(R.string.features_provider_jellyfin_signed_in, session.name))
            } finally {
                jellyfinCode.value = null
                jellyfinBusy.value = false
            }
        }
    }

    private fun changeAccounts(edit: (ProviderAccountBook) -> ProviderAccountBook) {
        synchronized(accounts) {
            val changed = accounts.change(edit)
            providerAccounts.value = changed.copy(appleMusicSignedIn = appleMusic.signing.value.signedIn)
        }
    }

    private fun appleMusicSettled(signedIn: Boolean) {
        changeAccounts { it.appleMusicSettled(signedIn) }
        downloads.wantsChanged()
        library.notice(
            if (signedIn) R.string.apple_music_signed_in else R.string.apple_music_signed_out
        )
    }

    fun keepProviderAccount(id: Long, account: DownloadAccount): Long {
        var kept = id
        changeAccounts { book ->
            if (id == ProviderAccountBook.UNSAVED) kept = book.nextId()
            book.saved(kept, account)
        }
        return kept
    }

    fun saveProviderAccount(id: Long, account: DownloadAccount) = work {
        keepProviderAccount(id, account)
        downloads.wantsChanged()
        library.notice(R.string.features_provider_source_saved)
    }

    fun turnProviderAccount(id: Long, on: Boolean) = work {
        changeAccounts { it.turned(id, on) }
        downloads.wantsChanged()
    }

    fun removeProviderAccount(id: Long) = work {
        changeAccounts { it.removed(id) }
        downloads.wantsChanged()
        library.notice(R.string.features_provider_source_removed)
    }

    fun download(song: SearchSong, folder: MusicFolder) {
        download(listOf(song), folder)
    }

    fun download(songs: List<SearchSong>, folder: MusicFolder) {
        if (providerAccounts.value?.ready != true) {
            library.notice(R.string.features_provider_set_up_first)
            return
        }
        downloads.enqueue(songs, folder.uri)
    }

    fun cancelDownload() = downloads.cancelAll()

    fun clearCollection() {
        onlineCollection.value = null
    }

    fun openLink(text: String) {
        onlineCollection.value = null
        onlineWork(
            { it.openOnlineLink(text) },
            { collection ->
                onlineSongs.value = collection.songs
                onlineReleases.value = collection.releases
                onlineArtists.value = collection.artists
                onlineCollection.value = collection
                if (
                    collection.songs.isEmpty() &&
                        collection.releases.isEmpty() &&
                        collection.artists.isEmpty()
                )
                    library.notice(R.string.features_wants_link_unread)
            },
        )
    }

    fun saveWanted(songs: List<SearchSong>) = work { native ->
        var count = 0uL
        songs.chunked(500).forEach { count += native.saveWanted(it) }
        refreshWanted(native)
        library.notice(
            library.words.plural(R.plurals.features_wants_saved_for_later, count.toInt(), count.toInt())
        )
    }

    fun loadWanted() = work { refreshWanted(it) }

    fun removeWanted(id: ULong) = work { native ->
        native.removeWanted(id)
        refreshWanted(native)
    }

    private fun refreshWanted(native: MobilePlayer) {
        val rows = ArrayList<org.resonate.android.nativecore.WantedSong>()
        do {
            val page = native.wantedSongs(rows.size.toUInt(), 500u)
            rows.addAll(page)
        } while (page.size == 500)
        wanted.value = rows
    }

    fun importPlaylist(name: String, songs: List<SearchSong>) = work { native ->
        val imported = native.importMatchedPlaylist(name, songs)
        playlists.value = native.playlists()
        library.notice(
            LinkedPlaylistWords.imported(
                library.words,
                name,
                null,
                false,
                imported.matched,
                imported.missing,
            )
        )
    }

    fun importLinkedPlaylist(
        link: String,
        name: String,
        songs: List<SearchSong>,
        keptInStep: Boolean,
    ) = work { native ->
        val imported = native.importLinkedPlaylist(link, name, songs, keptInStep)
        playlists.value = native.playlists()
        if (openPlaylist.value == imported.id) reloadPlaylist(native, imported.id)
        val playlist = playlists.value.firstOrNull { it.id == imported.id }
        if (keptInStep && imported.missing > 0u) {
            refreshWanted(native)
            downloads.wantsChanged()
        }
        library.notice(
            LinkedPlaylistWords.imported(
                library.words,
                playlist?.name ?: name,
                playlist?.link?.service ?: playlistLinkService(link),
                keptInStep,
                imported.matched,
                imported.missing,
            )
        )
    }

    fun refreshLinkedPlaylist(id: ULong) = work { native -> refreshLinked(native, id, asked = true) }

    fun keepPlaylistInStep(id: ULong, keptInStep: Boolean) = work { native ->
        native.keepPlaylistInStep(id, keptInStep)
        playlists.value = native.playlists()
        val playlist = playlists.value.firstOrNull { it.id == id } ?: return@work
        playlist.link?.let { link ->
            library.notice(
                LinkedPlaylistWords.inStep(library.words, playlist.name, link.service, keptInStep)
            )
        }
    }

    fun forgetPlaylistLink(id: ULong) = work { native ->
        native.forgetPlaylistLink(id)
        playlists.value = native.playlists()
        playlists.value
            .firstOrNull { it.id == id }
            ?.let { library.notice(LinkedPlaylistWords.forgotten(library.words, it.name)) }
    }

    fun artistAlbums(id: String, from: UInt = 0u) =
        onlineWork(
            { it.artistAlbums(id, from) },
            { page ->
                onlineAlbums.value =
                    if (from == 0u) page.albums
                    else (onlineAlbums.value + page.albums).distinctBy { it.id }
                artistAlbumsNext.value = page.next
            },
        )

    fun searchAlbums(text: String) =
        onlineWork(
            {
                clearCollection()
                it.searchAlbumsOnline(text)
            },
            {
                onlineAlbums.value = it
                artistAlbumsNext.value = null
            },
        )

    fun searchArtists(text: String) =
        onlineWork(
            {
                clearCollection()
                it.searchArtistsOnline(text)
            },
            { onlineArtists.value = it },
        )

    fun onlineReleases(group: String) =
        onlineWork({ it.onlineReleases(group) }, { onlineReleases.value = it })

    fun releaseSongs(id: String) = onlineWork({ it.releaseSongs(id) }, { onlineSongs.value = it })

    private fun <T> onlineWork(action: (MobilePlayer) -> T, publish: (T) -> Unit) {
        val request = searchRequest.incrementAndGet()
        searching.value = true
        work { native ->
            try {
                val value = action(native)
                if (request == searchRequest.get()) publish(value)
            } finally {
                if (request == searchRequest.get()) searching.value = false
            }
        }
    }

    fun searchOnline(text: String) {
        clearCollection()
        val request = searchRequest.incrementAndGet()
        searching.value = true
        work { native ->
            try {
                val result = native.searchOnline(text)
                if (request == searchRequest.get()) onlineSongs.value = result
            } finally {
                if (request == searchRequest.get()) searching.value = false
            }
        }
    }

    fun visualize(enabled: Boolean) {
        visualizing = enabled
        tellHowClosely()
        visualization?.cancel()
        visualization = null
        if (enabled)
            visualization = scope.launch {
                library.holding { native ->
                    try {
                        while (isActive) {
                            samples.value = native.visualizer(true)
                            delay(33)
                        }
                    } finally {
                        try {
                            native.visualizer(false)
                        } catch (failure: Exception) {
                            samples.value = emptyList()
                        }
                    }
                }
            }
    }

    fun stop() {
        routes.stop()
        lastDeviceZone = null
        lastDeviceRate = 0u
        enrichment.close()
        scope.coroutineContext.cancelChildren()
        home.forget()
        submitting = null
        keepingInStep = null
        refreshingPlaylists.value = emptySet()
        followingProfiles.value = emptySet()
        visualization = null
        syncPolling = null
        network?.let { callback ->
            try {
                context
                    .getSystemService(ConnectivityManager::class.java)
                    .unregisterNetworkCallback(callback)
            } catch (failure: Exception) {
                android.util.Log.w("Resonate", "Network watch could not be removed", failure)
            }
        }
        network = null
        beaconsHeard.stop()
        renderers.stop()
        catalogOffering.stop()
        seenPictures.clear()
        visualizing = false
        unmetered = false
        connection = ConnectionMeter.UNKNOWN
        downloadsWaitOnTheMeter.value = false
        transferring.value = false
        syncPolled.value = null
        syncHandoffs.value = emptyList()
        syncApplied.value = false
        together.stopped()
        analysisRequest.incrementAndGet()
        recognitionRequest.incrementAndGet()
        correctionRequest.incrementAndGet()
        recognitionBusy.value = false
        artistRequest.incrementAndGet()
        lyricRequest.incrementAndGet()
        searchRequest.incrementAndGet()
        analysisBusy.value = false
        lyricsLoading.value = false
        lyricsUnread.value = null
        searching.value = false
        enriching.value = false
        tidalBusy.value = false
        jellyfinBusy.value = false
        jellyfinCode.value = null
        lastfmBusy.value = false
        lastfmAddress.value = null
        correctionBusy.value = false
        correctionApplying.value = false
    }

    private fun work(action: suspend (MobilePlayer) -> Unit) {
        scope.launch {
            try {
                library.holding { action(it) }
            } catch (cancelled: CancellationException) {
                throw cancelled
            } catch (failure: Exception) {
                library.report(failure)
            }
        }
    }
}

fun historyBroughtInSaid(words: Words, brought: HistoryBroughtIn): String =
    words.string(
        R.string.features_history_brought_in_detail,
        words.plural(R.plurals.features_history_brought_in, brought.credited.toInt(), brought.credited.toLong()),
        brought.heldAlready.toLong(),
        brought.unmatched.toLong(),
    )
