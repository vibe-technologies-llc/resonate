package org.resonate.android

import android.app.Application
import android.content.Context
import android.content.Intent
import android.content.res.Configuration
import android.net.Uri
import android.os.SystemClock
import android.provider.DocumentsContract
import android.util.Log
import androidx.annotation.StringRes
import java.util.concurrent.atomic.AtomicLong
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.CoroutineExceptionHandler
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.NonCancellable
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.cancel
import kotlinx.coroutines.channels.Channel
import kotlinx.coroutines.currentCoroutineContext
import kotlinx.coroutines.ensureActive
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.MutableSharedFlow
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.SharedFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asSharedFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.map
import kotlinx.coroutines.isActive
import kotlinx.coroutines.launch
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock
import kotlinx.coroutines.withContext
import kotlinx.coroutines.withTimeoutOrNull
import org.resonate.android.nativecore.Documents
import org.resonate.android.nativecore.LabScene
import org.resonate.android.nativecore.MobilePlayer
import org.resonate.android.nativecore.OutputDevice
import org.resonate.android.nativecore.OutputFormat
import org.resonate.android.nativecore.OutputSetupsHeld
import org.resonate.android.nativecore.PlaybackPreferences
import org.resonate.android.nativecore.PlayerWatch
import org.resonate.android.nativecore.Snapshot
import org.resonate.android.nativecore.Transport
import org.resonate.android.nativecore.Track
import org.resonate.android.nativecore.TrackFilter
import org.resonate.android.nativecore.TrackOrder
import org.resonate.android.nativecore.audioExtensions
import org.resonate.android.nativecore.defaultTrackFilter
import org.resonate.android.nativecore.documentNotFound
import org.resonate.android.nativecore.documentRefused
import org.resonate.android.nativecore.standardBesideASetup
import org.resonate.android.ui.Playback
import org.resonate.android.ui.Resonate
import org.resonate.android.ui.components.trimPictureMemory
import org.resonate.android.ui.theme.trimThemeMemory

data class Favourited(val id: ULong, val enabled: Boolean)

private data class PollSignature(
    val zone: UInt,
    val queueRevision: ULong,
    val queueIndex: UInt?,
    val trackId: ULong?,
    val transport: Transport,
    val positionSec: ULong,
)

class ResonateApplication : Application() {
    val staging: Staging = labStaging()
    val library by lazy { LibraryRepository(this, staging) }
    val current by lazy { CurrentActivity() }
    val welcoming by lazy {
        Welcoming(getSharedPreferences("library-features", MODE_PRIVATE)) {
            EarlierInstall.of(this)
        }
    }
    val resonate by lazy {
        Resonate(library, Playback(library) { current.controller }, current, welcoming)
    }

    override fun onCreate() {
        super.onCreate()
        welcoming
    }

    fun stageFrom(intent: Intent): Boolean {
        val request = staging.asked(intent)
        if (request !is StageRequest.Asked) return false
        welcoming.hide()
        library.stage(request)
        return true
    }

    fun inBackgroundUnlessShown() {
        if (!current.attached) library.features.foreground(false)
    }

    override fun onConfigurationChanged(newConfig: Configuration) {
        super.onConfigurationChanged(newConfig)
        library.languagesChanged(newConfig)
    }

    @androidx.annotation.OptIn(markerClass = [androidx.media3.common.util.UnstableApi::class])
    override fun onTrimMemory(level: Int) {
        super.onTrimMemory(level)
        if (level >= TRIM_MEMORY_UI_HIDDEN) {
            library.features.trimMemory()
            ResonateWidgets.trimMemory()
            trimPictureMemory()
            trimThemeMemory()
        }
    }
}

val NO_SETUPS = OutputSetupsHeld(emptyList(), null)

data class QueueRead(
    val first: Int,
    val total: Int,
    val tracks: List<Track>,
    val begun: Long = 0,
) {
    companion object {
        val EMPTY = QueueRead(0, 0, emptyList())
    }
}

data class Place(
    val track: ULong?,
    val positionMs: Long,
    val durationMs: Long,
    val moving: Boolean,
    val readAt: Long,
    val speed: Double = Pacing.NORMAL,
) {
    fun now(): Long {
        if (!moving) return positionMs
        val reached = Pacing.reached(positionMs, SystemClock.elapsedRealtime() - readAt, speed)
        return if (durationMs > 0) reached.coerceAtMost(durationMs) else reached
    }
}

@androidx.annotation.OptIn(markerClass = [androidx.media3.common.util.UnstableApi::class])
class LibraryRepository(
    private val context: Context,
    private val staging: Staging = object : Staging {},
) {
    val words: Words = ResourceWords(context.resources)
    private val scope =
        CoroutineScope(
            SupervisorJob() +
                Dispatchers.IO +
                CoroutineExceptionHandler { _, failure ->
                    Log.e("Resonate", "A library task failed", failure)
                    fail(words.string(R.string.notice_player_failed))
                }
        )
    @PublishedApi internal val engine = AwaitedEngine<MobilePlayer>()
    private val actions = Channel<(MobilePlayer) -> Unit>(Channel.UNLIMITED)
    private val access = Mutex()
    @PublishedApi internal val openEngine = OpenEngine<MobilePlayer> { it.close() }
    private val pollWakes = Channel<Unit>(Channel.CONFLATED)
    @Volatile private var busyUntil = 0L
    private val scanAccess = Mutex()
    private val mutableAllTracks = MutableStateFlow<List<Track>>(emptyList())
    val allTracks = mutableAllTracks.asStateFlow()
    private val mutableUnread = MutableStateFlow(false)
    val unread = mutableUnread.asStateFlow()
    private val mutableTracks = MutableStateFlow<List<Track>>(emptyList())
    private val mutableQueue = MutableStateFlow<List<Track>>(emptyList())
    private val mutableQueueRead = MutableStateFlow(QueueRead.EMPTY)
    private val queueAsks = Channel<QueueAsk>(Channel.CONFLATED)
    private val queueReadsBegun = AtomicLong()
    private val queuePublishing = Any()
    private var queueReadPublished = 0L
    @Volatile private var queueShown = QueueShown()
    private val mutableSnapshot = MutableStateFlow<Snapshot?>(null)
    private val mutablePlace = MutableStateFlow<Place?>(null)
    val place = mutablePlace.asStateFlow()
    private val mutableStatus = MutableStateFlow<String?>(null)
    private val mutableScanning = MutableStateFlow(false)
    private val mutableScanRead = MutableStateFlow(0)
    private val mutablePreferences = MutableStateFlow<PlaybackPreferences?>(null)
    private val mutableRoute = MutableStateFlow<OutputRoute?>(null)
    private val mutableFollowsSongRate = MutableStateFlow(false)
    private val mutableBoundRoutes = MutableStateFlow<List<OutputRoute>>(emptyList())
    private val mutableOutputSetups = MutableStateFlow(NO_SETUPS)
    private val mutableRoomWorn = MutableStateFlow<Boolean?>(null)
    private val mutableStaged = MutableStateFlow<LabScene?>(null)
    val staged: StateFlow<LabScene?> = mutableStaged.asStateFlow()
    @Volatile private var stageRequest: StageRequest = StageRequest.Ordinary
    private val mutableFavourites = MutableSharedFlow<Favourited>(extraBufferCapacity = 64)
    val favourites: SharedFlow<Favourited> = mutableFavourites.asSharedFlow()
    val tracks = mutableTracks.asStateFlow()
    val queue = mutableQueue.asStateFlow()
    val queueRead = mutableQueueRead.asStateFlow()
    val snapshot = mutableSnapshot.asStateFlow()
    val status = mutableStatus.asStateFlow()
    val scanning = mutableScanning.asStateFlow()
    val scanRead = mutableScanRead.asStateFlow()
    val preferences = mutablePreferences.asStateFlow()
    val route = mutableRoute.asStateFlow()
    val followsSongRate = mutableFollowsSongRate.asStateFlow()
    val boundRoutes = mutableBoundRoutes.asStateFlow()
    val outputSetups = mutableOutputSetups.asStateFlow()
    val roomWorn = mutableRoomWorn.asStateFlow()
    private var started = false
    private var owners = 0

    @Synchronized
    fun retain() {
        owners++
        start()
    }

    @Synchronized
    fun release() {
        if (owners > 0) owners--
        if (owners == 0) close()
    }

    internal val retained: Int
        @Synchronized get() = owners

    private var playbackJob: Job? = null
    private var documentScope: CoroutineScope? = null
    private var search = ""
    private val queryRequest = java.util.concurrent.atomic.AtomicLong()
    val filter = MutableStateFlow<TrackFilter?>(null)
    val features = LibraryFeatures(context, this)
    val openedFiles = OpenedFiles(context, this)
    val browse = LibraryBrowse(context, this)

    internal suspend fun ready() {
        engine.await()
    }

    internal suspend inline fun <T> holding(action: (MobilePlayer) -> T): T =
        openEngine.holding(engine.await(), action)

    @Volatile private var indexed: Pair<List<Track>, Map<ULong, Track>>? = null

    fun findTrack(id: ULong): Track? {
        if (id == 0uL) return null
        val rows = mutableAllTracks.value
        val index =
            indexed?.takeIf { it.first === rows }?.second
                ?: rows.associateBy { it.id }.also { indexed = rows to it }
        return index[id]
            ?: mutableQueue.value.firstOrNull { it.id == id }
            ?: mutableSnapshot.value?.current?.takeIf { it.id == id }
    }

    internal suspend fun refresh() =
        withContext(Dispatchers.IO) {
            try {
                mutableAllTracks.value = pagedTracks(defaultTrackFilter()) { true }
                reload()
                mutableUnread.value = false
            } catch (cancelled: CancellationException) {
                throw cancelled
            } catch (failure: Exception) {
                mutableUnread.value = true
                throw failure
            }
        }

    fun reread() {
        scope.launch {
            try {
                refresh()
            } catch (cancelled: CancellationException) {
                throw cancelled
            } catch (failure: Exception) {
                report(failure)
            }
        }
    }

    private suspend fun pagedTracks(query: TrackFilter, stillWanted: () -> Boolean): List<Track> =
        holding { native ->
            pagedPinned(PAGE_ROWS, Track::id, stillWanted) { offset, limit, pinned ->
                access.withLock { native.filteredPage(query, offset, limit, pinned) }
                    .let { it.tracks to it.revision }
            }
        }

    @Volatile private var failureText: String? = null

    val statusIsFailure: Flow<Boolean> = status.map { it != null && it == failureText }

    private fun fail(message: String) {
        failureText = message
        mutableStatus.value = message
    }

    internal fun notice(message: String) {
        mutableStatus.value = message
    }

    internal fun notice(@StringRes id: Int, vararg args: Any) {
        notice(words.string(id, *args))
    }

    fun clearFilter() {
        filter.value = null
        search = ""
        scope.launch { reload() }
    }

    fun setFilter(value: TrackFilter) {
        if (isDefaultFilter(value)) {
            clearFilter()
        } else {
            filter.value = value
            search = value.text
            scope.launch { reload() }
        }
    }

    init {
        scope.launch {
            for (action in actions) {
                try {
                    val native = engine.await()
                    access.withLock { openEngine.run(native, action) }
                } catch (cancelled: CancellationException) {
                    currentCoroutineContext().ensureActive()
                } catch (failure: Exception) {
                    report(failure)
                }
            }
        }
    }

    fun languagesChanged(configuration: Configuration) {
        if (!engine.settled || mutableStaged.value != null) return
        scope.launch { SpokenLanguages.tell(configuration) }
    }

    @Synchronized
    fun stage(request: StageRequest) {
        stageRequest = request
        if (started) {
            close()
            start()
        }
    }

    private fun clearForStage() {
        failureText = null
        mutableStatus.value = null
        mutablePlace.value = null
        mutableAllTracks.value = emptyList()
        mutableTracks.value = emptyList()
        mutableUnread.value = false
        filter.value = null
        search = ""
        queueShown = QueueShown()
        features.resetForStage()
        trimPictureMemory()
        trimThemeMemory()
    }

    private fun openOrdinaryPlayer(): MobilePlayer =
        MobilePlayer(
            context.filesDir.absolutePath,
            object : Documents {
                override fun openDocument(uri: String): Int =
                    openedFiles.descriptor(uri) ?: openGranted(uri)

                private fun openGranted(uri: String): Int {
                    val document = Uri.parse(uri)
                    return try {
                        context.contentResolver.openFileDescriptor(document, "r")?.detachFd()
                            ?: documentRefused()
                    } catch (failure: Exception) {
                        val answer =
                            DocumentPresence.failure(failure) {
                                MusicDocuments.presence(context, document)
                            }
                        when (answer) {
                            OpenFailure.NotFound -> documentNotFound()
                            OpenFailure.Refused -> {
                                Log.w("Resonate", "Document grant could not be opened", failure)
                                documentRefused()
                            }
                        }
                    }
                }
            },
        )

    @Synchronized
    fun start() {
        if (started) return
        started = true
        documentScope = CoroutineScope(SupervisorJob(scope.coroutineContext[Job]) + Dispatchers.IO)
        val previous = playbackJob
        val ready = engine.opening()
        playbackJob = scope.launch {
            previous?.join()
            var opened: MobilePlayer? = null
            try {
                val requested = stageRequest
                if (requested is StageRequest.Asked || mutableStaged.value != null) clearForStage()
                Logcat.install()
                SpokenLanguages.tell(context.resources.configuration)
                val stagedOpened = staging.open(context, requested)
                val scene = stagedOpened?.scene
                val native = stagedOpened?.player ?: openOrdinaryPlayer()
                opened = native
                mutableStaged.value = scene
                val store = preferencesStore()
                if (scene == null) {
                    native.rewriteDocumentsWith(DocumentRewrites(context))
                    native.writeSheetsBesideWith(SheetsBesideTree(context))
                    native.watchOutputMixer(BitPerfectMixer(context))
                }
                mutableFollowsSongRate.value = store.followsSongRate()
                native.setFollowSongRate(mutableFollowsSongRate.value)
                mutableRoute.value = features.routeInUse()
                mutableBoundRoutes.value = store.boundRoutes()
                val worn = native.wornOutputSetup(mutableRoute.value?.id, store.read(mutableRoute.value))
                native.configurePlayback(worn.preferences)
                mutablePreferences.value = worn.preferences
                mutableOutputSetups.value = setupsOf(native, mutableRoute.value)
                mutableRoomWorn.value = worn.roomCorrection
                if (scene != null) features.initializeStaged(native, scene)
                else features.initialize(native)
                native.watchPlayer(
                    object : PlayerWatch {
                        override fun moved() = wakePoll()
                    }
                )
                openEngine.opened(native)
                ready.complete(native)
                try {
                    refresh()
                    if (scene != null) features.refreshArtwork()
                } catch (cancelled: CancellationException) {
                    throw cancelled
                } catch (failure: Exception) {
                    report(failure)
                }
                val queueReads = QueueReads()
                val lyricClock = launch { features.followLyrics(native, mutablePlace) }
                val queueReader = launch { readQueues(native, queueReads) }
                try {
                    poll(native, queueReads)
                } finally {
                    lyricClock.cancel()
                    queueReader.cancel()
                }
            } catch (cancelled: CancellationException) {
                ready.cancel(cancelled)
                throw cancelled
            } catch (failure: Exception) {
                ready.completeExceptionally(failure)
                report(failure)
            } catch (failure: LinkageError) {
                ready.completeExceptionally(
                    IllegalStateException(words.string(R.string.notice_library_unloaded), failure)
                )
                Log.e("Resonate", "Native audio library could not be loaded", failure)
                fail(words.string(R.string.notice_library_unloaded))
            } finally {
                withContext(NonCancellable) {
                    opened?.let { native ->
                        access.withLock {
                            openEngine.closing(native)
                            try {
                                native.partyLeave()
                                native.shutdown()
                            } catch (failure: Exception) {
                                report(failure)
                            }
                        }
                        openEngine.closed(native)
                    }
                    mutableSnapshot.value = null
                    publishQueue(QueueRead.EMPTY.copy(begun = queueReadsBegun.incrementAndGet()))
                }
                ended(currentCoroutineContext()[Job])
            }
        }
    }

    private suspend fun poll(native: MobilePlayer, queueReads: QueueReads) {
        var savedAt = SystemClock.elapsedRealtime()
        var saveOwed = false
        var lastSignature: PollSignature? = null
        var failing: String? = null
        var waiting: String? = null
        while (currentCoroutineContext().isActive) {
            var wait: Long? = PollPace.BUSY_MS
            var shouldSave = false
            try {
                val state = access.withLock { openEngine.holding(native) { it.snapshot() } }
                val now = SystemClock.elapsedRealtime()
                openEngine.holding(native) { features.tick(it, state) }
                mutableSnapshot.value = state
                val playingNow = state.transport == Transport.PLAYING
                mutablePlace.value =
                    Place(
                        track = state.current?.lyricsKey,
                        positionMs = state.positionMs.toLong(),
                        durationMs = state.durationMs.toLong(),
                        moving = playingNow,
                        readAt = if (playingNow) now else 0L,
                        speed = state.speedHeard,
                    )
                val signature =
                    PollSignature(
                        zone = state.zone,
                        queueRevision = state.queueRevision,
                        queueIndex = state.queueIndex,
                        trackId = state.current?.id,
                        transport = state.transport,
                        positionSec = state.positionMs / 1_000uL,
                    )
                if (signature != lastSignature) {
                    lastSignature = signature
                    saveOwed = true
                }
                val moving =
                    state.transport == Transport.PLAYING || state.transport == Transport.LOADING
                val working =
                    features.analysisBusy.value ||
                        features.downloading.value ||
                        mutableScanning.value
                val backgroundHeld =
                    state.heardElsewhere != null ||
                        state.waiting != null ||
                        features.transferring.value
                wait =
                    PollPace.intervalMs(
                        foreground = features.inForeground,
                        moving = moving,
                        working = working,
                        asked = now < busyUntil,
                        backgroundHeld = backgroundHeld,
                    )
                state.failure?.let(::fail)
                if (state.waiting != waiting) {
                    if (waiting != null && mutableStatus.value == waiting) {
                        mutableStatus.value = null
                    }
                    waiting = state.waiting
                    state.waiting?.let { mutableStatus.value = it }
                }
                val asked =
                    QueueAsk(
                        state.zone,
                        state.queueRevision,
                        state.catalogRevision,
                        state.queueIndex,
                    )
                if (queueReads.due(asked, queueShown, now)) queueAsks.trySend(asked)
                val saveEvery =
                    if (features.inForeground) SAVE_EVERY_MS else SAVE_BACKGROUND_EVERY_MS
                if (saveOwed && (wait == null || now - savedAt >= saveEvery)) {
                    savedAt = now
                    saveOwed = false
                    shouldSave = true
                }
                if (shouldSave && mutableStaged.value == null) {
                    openEngine.holding(native) { it.save() }
                }
                failing = null
            } catch (cancelled: CancellationException) {
                throw cancelled
            } catch (failure: Exception) {
                if (failure.message != failing) report(failure)
                failing = failure.message
            }
            val sleepMs = wait
            if (sleepMs == null) pollWakes.receive()
            else withTimeoutOrNull(sleepMs) { pollWakes.receive() }
        }
    }

    private suspend fun readQueues(native: MobilePlayer, reads: QueueReads) {
        var failing: String? = null
        for (asked in queueAsks) {
            val shown = queueShown
            val now = SystemClock.elapsedRealtime()
            if (!reads.due(asked, shown, now)) continue
            try {
                val begun = queueReadsBegun.incrementAndGet()
                val read = openEngine.holding(native) { windowOf(it, shown, begun) }
                reads.noted(asked, shown, now)
                publishQueue(read)
                failing = null
            } catch (cancelled: CancellationException) {
                throw cancelled
            } catch (failure: Exception) {
                if (failure.message != failing) report(failure)
                failing = failure.message
            }
        }
    }

    private fun windowOf(native: MobilePlayer, shown: QueueShown, begun: Long): QueueRead {
        val window = native.queueWindow(shown.heard.toUInt(), shown.ahead.toUInt())
        return QueueRead(window.first.toInt(), window.total.toInt(), window.tracks, begun)
    }

    private fun publishQueue(read: QueueRead) =
        synchronized(queuePublishing) {
            if (read.begun < queueReadPublished) return@synchronized
            queueReadPublished = read.begun
            mutableQueueRead.value = read
            mutableQueue.value = read.tracks
        }

    private fun reviseQueue(change: (List<Track>) -> List<Track>) =
        synchronized(queuePublishing) {
            val read = mutableQueueRead.value
            publishQueue(read.copy(tracks = change(read.tracks)))
        }

    fun editQueue(edit: (MobilePlayer, QueueRead) -> Unit, landed: (Long?) -> Unit) {
        request { native ->
            val edited = runCatching {
                edit(native, windowOf(native, queueShown, queueReadsBegun.incrementAndGet()))
            }
            val published = runCatching {
                windowOf(native, queueShown, queueReadsBegun.incrementAndGet()).also(::publishQueue)
            }
            landed(published.getOrNull()?.begun)
            edited.getOrThrow()
        }
    }

    fun widenQueue(earlier: Boolean) {
        queueShown = queueShown.widened(earlier)
        snapshot.value?.let {
            queueAsks.trySend(QueueAsk(it.zone, it.queueRevision, it.catalogRevision, it.queueIndex))
        }
    }

    suspend fun wholeQueue(): List<Track> = holding { withContext(Dispatchers.IO) { it.queue() } }

    private val mutableQueueRemoval = MutableStateFlow<QueueRemoval?>(null)
    val queueRemoval = mutableQueueRemoval.asStateFlow()
    val queueSheetOpen = MutableStateFlow(false)

    fun removeFromQueue(rows: List<ULong>) {
        if (rows.isEmpty()) return
        request { native ->
            val before = runCatching { native.queue() }
            rows.forEach { native.removeFromQueue(it) }
            mutableQueueRemoval.value =
                before.getOrNull()?.let { QueueUndo.removal(snapshot.value?.zone, it, rows) }
        }
    }

    fun queueRemovalAnswered(removal: QueueRemoval, undo: Boolean) {
        if (!mutableQueueRemoval.compareAndSet(removal, null) || !undo) return
        request { native ->
            if (!QueueUndo.stands(removal, snapshot.value?.zone, native.queue())) {
                notice(R.string.queue_undo_lapsed)
                return@request
            }
            QueueUndo.runs(removal).forEach { native.insertInQueue(it.trackIds, it.at.toUInt()) }
            notice(R.string.queue_restored)
        }
    }

    fun wakePoll() {
        pollWakes.trySend(Unit)
    }

    @Synchronized
    private fun ended(job: Job?) {
        if (playbackJob === job) {
            started = false
            mutableStaged.value = null
        }
    }

    fun request(action: (MobilePlayer) -> Unit) {
        busyUntil = SystemClock.elapsedRealtime() + PollPace.BUSY_AFTER_ASKING_MS
        actions.trySend(action)
        wakePoll()
    }

    fun pauseForRecording() {
        val state = snapshot.value?.transport
        if (state == Transport.PLAYING || state == Transport.LOADING) request { it.pause() }
    }

    fun saveNow() {
        if (mutableStaged.value != null) return
        actions.trySend { native -> native.save() }
    }

    fun setFavourite(id: ULong, enabled: Boolean) = setFavourites(listOf(id), enabled)

    fun setFavourites(ids: List<ULong>, enabled: Boolean) {
        if (ids.isEmpty()) return
        val changed = ids.toSet()
        request { native ->
            ids.forEach { native.favourite(it, enabled) }
            fun updated(rows: List<Track>) = rows.map {
                if (it.id in changed) it.copy(favourite = enabled) else it
            }
            mutableAllTracks.value = updated(mutableAllTracks.value)
            mutableTracks.value =
                updated(mutableTracks.value).filter {
                    filter.value?.favourites != true || it.favourite
                }
            reviseQueue(::updated)
            mutableSnapshot.value?.let { state ->
                mutableSnapshot.value =
                    state.copy(
                        current =
                            state.current?.let {
                                if (it.id in changed) it.copy(favourite = enabled) else it
                            }
                    )
            }
            features.playlistRows.value = updated(features.playlistRows.value)
            ids.forEach { mutableFavourites.tryEmit(Favourited(it, enabled)) }
            scope.launch { reload() }
        }
    }

    private val balanceHold = BalanceHold()

    fun updatePreferences(change: (PlaybackPreferences) -> PlaybackPreferences) {
        request { native ->
            balanceHold.clear()
            val next = change(native.playbackPreferences())
            native.configurePlayback(next)
            mutablePreferences.value = next
            keep(native, next)
        }
    }

    fun previewBalance(balance: Byte) {
        request { native ->
            balanceHold.preview(balance)
            val current = native.playbackPreferences()
            if (current.balance == balance) return@request
            val next = current.copy(balance = balance)
            native.configurePlayback(next)
            mutablePreferences.value = next
        }
    }

    fun commitBalance(balance: Byte) {
        request { native ->
            balanceHold.clear()
            val next = native.playbackPreferences().copy(balance = balance)
            native.configurePlayback(next)
            mutablePreferences.value = next
            keep(native, next)
        }
    }

    private fun keepHeldBalance(native: MobilePlayer) {
        val held = balanceHold.take() ?: return
        val next = native.playbackPreferences().copy(balance = held)
        keep(native, next)
    }

    private fun keep(native: MobilePlayer, preferences: PlaybackPreferences) {
        val route = mutableRoute.value
        val store = preferencesStore()
        if (native.keepInOutputSetup(route?.id, preferences, null))
            store.write(standardBesideASetup(preferences, store.read(route)), route)
        else store.write(preferences, route)
    }

    fun roomKeptInSetup(native: MobilePlayer, on: Boolean): Boolean =
        native.keepInOutputSetup(mutableRoute.value?.id, native.playbackPreferences(), on)

    fun saveOutputSetup(name: String, roomCorrection: Boolean) = changeSetups { native, route ->
        native.saveOutputSetup(route.id, name, roomCorrection)
    }

    fun renameOutputSetup(from: String, to: String) = changeSetups { native, route ->
        native.renameOutputSetup(route.id, from, to)
    }

    fun forgetOutputSetup(name: String) = changeSetups { native, route ->
        native.forgetOutputSetup(route.id, name)
    }

    fun chooseOutputSetup(name: String?) = changeSetups { native, route ->
        native.chooseOutputSetup(route.id, name)
    }

    private fun changeSetups(change: (MobilePlayer, OutputRoute) -> OutputSetupsHeld) {
        request { native ->
            val route = mutableRoute.value ?: return@request
            keepHeldBalance(native)
            mutableOutputSetups.value = change(native, route)
            followRoute(native)
        }
    }

    private fun setupsOf(native: MobilePlayer, route: OutputRoute?): OutputSetupsHeld =
        route?.let { native.outputSetups(it.id) } ?: NO_SETUPS

    fun outputRouteChanged(now: OutputRoute?) {
        request { native ->
            if (now == mutableRoute.value) return@request
            keepHeldBalance(native)
            mutableRoute.value = now
            followRoute(native)
        }
    }

    fun outputOffersChanged(device: Int, bitPerfect: List<OutputFormat>) {
        request { native -> native.outputOffersChanged(device, bitPerfect) }
    }

    fun describeOutputDevices(devices: List<OutputDevice>) {
        request { native -> native.describeOutputDevices(devices) }
    }

    fun followSongRate(follows: Boolean) {
        request { native ->
            native.setFollowSongRate(follows)
            preferencesStore().keepFollowsSongRate(follows)
            mutableFollowsSongRate.value = follows
        }
    }

    fun bindEqualiser(bound: Boolean) {
        request { native ->
            val route = mutableRoute.value ?: return@request
            val store = preferencesStore()
            if (bound) store.bind(route, native.playbackPreferences().equaliser)
            else store.unbind(route)
            mutableBoundRoutes.value = store.boundRoutes()
            if (!bound) {
                keepHeldBalance(native)
                followRoute(native)
            }
        }
    }

    fun forgetEqualiser(forgotten: OutputRoute) {
        request { native ->
            val store = preferencesStore()
            store.unbind(forgotten)
            mutableBoundRoutes.value = store.boundRoutes()
            if (forgotten.id == mutableRoute.value?.id) {
                keepHeldBalance(native)
                followRoute(native)
            }
            notice(R.string.equaliser_curve_forgotten, forgotten.name)
        }
    }

    private fun followRoute(native: MobilePlayer) {
        val route = mutableRoute.value
        val worn = native.wornOutputSetup(route?.id, preferencesStore().read(route))
        mutableOutputSetups.value = setupsOf(native, route)
        mutableRoomWorn.value = worn.roomCorrection
        if (worn.preferences == native.playbackPreferences()) return
        native.configurePlayback(worn.preferences)
        mutablePreferences.value = worn.preferences
    }

    private fun preferencesStore() =
        PlaybackPreferencesStore(
            context.getSharedPreferences("playback", Context.MODE_PRIVATE),
            words,
        )

    fun search(text: String) {
        search = text
        scope.launch { reload() }
    }

    private fun isDefaultFilter(target: TrackFilter): Boolean =
        target.text.isEmpty() &&
            target.genre.isEmpty() &&
            target.artist.isEmpty() &&
            target.album.isEmpty() &&
            target.minimumRate == 0u &&
            target.minimumBits == 0u &&
            !target.favourites &&
            !target.unplayed &&
            target.order == TrackOrder.TITLE &&
            !target.descending

    private suspend fun reload() {
        val request = queryRequest.incrementAndGet()
        val currentFilter = filter.value
        val isDefault = currentFilter == null || isDefaultFilter(currentFilter)
        if (isDefault && search.isEmpty()) {
            mutableTracks.value = mutableAllTracks.value
            return
        }
        val query = (currentFilter ?: defaultTrackFilter()).copy(text = search)
        val found = pagedTracks(query) { request == queryRequest.get() }
        if (request == queryRequest.get()) mutableTracks.value = found
    }

    suspend fun <T> afterScans(action: suspend () -> T): T = scanAccess.withLock { action() }

    suspend fun <T> inOrder(action: (MobilePlayer) -> T): T {
        val answer = CompletableDeferred<T>()
        request { native ->
            try {
                answer.complete(action(native))
            } catch (failure: Exception) {
                answer.completeExceptionally(failure)
            }
        }
        return answer.await()
    }

    fun scan(tree: Uri) {
        if (mutableStaged.value != null) return
        val workers = documentScope ?: return
        features.refreshFolders()
        workers.launch { scanAccess.withLock { scanFolder(tree) } }
    }

    private suspend fun scanFolder(tree: Uri) {
        mutableScanning.value = true
        mutableScanRead.value = 0
        mutableStatus.value = words.string(R.string.scan_reading)
        val began = System.currentTimeMillis() / 1000
        var indexed = 0
        var failed = 0
        try {
            holding { native ->
                if (tree == MusicDocuments.downloads) {
                    for ((uri, name, size, modified) in MusicDocuments.downloadedAudio(context)) {
                        currentCoroutineContext().ensureActive()
                        if (
                            name.substringAfterLast('.', "").lowercase(java.util.Locale.ROOT) !in
                                extensions
                        )
                            continue
                        try {
                            native.scanDocument(
                                uri.toString(),
                                name,
                                size.coerceAtLeast(0L).toULong(),
                                modified,
                            )
                            indexed++
                        } catch (failure: Exception) {
                            Log.w("Resonate", "Downloaded audio could not be indexed", failure)
                            failed++
                        }
                        mutableStatus.value = scanSummary(indexed, failed)
                        mutableScanRead.value = indexed
                    }
                } else {
                    val root = DocumentsContract.getTreeDocumentId(tree)
                    val pending = ArrayDeque<Pair<String, Int>>()
                    pending.add(root to 0)
                    while (pending.isNotEmpty()) {
                        val (parent, depth) = pending.removeFirst()
                        val children = DocumentsContract.buildChildDocumentsUriUsingTree(tree, parent)
                        val columns =
                            arrayOf(
                                DocumentsContract.Document.COLUMN_DOCUMENT_ID,
                                DocumentsContract.Document.COLUMN_DISPLAY_NAME,
                                DocumentsContract.Document.COLUMN_MIME_TYPE,
                                DocumentsContract.Document.COLUMN_SIZE,
                                DocumentsContract.Document.COLUMN_LAST_MODIFIED,
                            )
                        val audio = ArrayList<ScannedAudio>()
                        val sidecars = HashMap<String, Uri>()
                        val covers = HashMap<String, Uri>()
                        context.contentResolver.query(children, columns, null, null, null)?.use { cursor
                            ->
                            while (cursor.moveToNext()) {
                                currentCoroutineContext().ensureActive()
                                val id = cursor.getString(0)
                                val name = cursor.getString(1) ?: continue
                                val mime = cursor.getString(2)
                                val uri = DocumentsContract.buildDocumentUriUsingTree(tree, id)
                                val lower = name.lowercase(java.util.Locale.ROOT)
                                if (mime == DocumentsContract.Document.MIME_TYPE_DIR) {
                                    if (depth < MusicDocuments.TREE_DEPTH_AT_MOST)
                                        pending.add(id to depth + 1)
                                } else if (lower.substringAfterLast('.', "") in extensions)
                                    audio.add(
                                        ScannedAudio(
                                            uri,
                                            name,
                                            if (cursor.isNull(3)) 0L else cursor.getLong(3),
                                            if (cursor.isNull(4)) 0L else cursor.getLong(4),
                                        )
                                    )
                                else if (lower.endsWith(".lrc"))
                                    sidecars[lower.removeSuffix(".lrc")] = uri
                                else if (lower in FOLDER_COVER_NAMES) covers[lower] = uri
                            }
                        }
                        val cover =
                            if (audio.isEmpty()) null
                            else
                                FOLDER_COVER_NAMES.firstNotNullOfOrNull { covers[it] }
                                    ?.let { readDocumentWithin(it, FOLDER_COVER_AT_MOST) }
                        val covered = ArrayList<ULong>()
                        for ((uri, name, size, modified) in audio) {
                            currentCoroutineContext().ensureActive()
                            try {
                                val track =
                                    native.scanDocument(
                                        uri.toString(),
                                        name,
                                        size.coerceAtLeast(0L).toULong(),
                                        modified,
                                    )
                                indexed++
                                covered.add(track.id)
                                try {
                                    sidecars[
                                            name
                                                .substringBeforeLast('.')
                                                .lowercase(java.util.Locale.ROOT)]
                                        ?.let { sidecar ->
                                            readDocumentWithin(sidecar, 1024 * 1024)?.let {
                                                native.keepSidecarLyrics(track.id, it)
                                            }
                                        }
                                } catch (failure: Exception) {
                                    Log.w(
                                        "Resonate",
                                        "Companion artwork or lyrics could not be read",
                                        failure,
                                    )
                                }
                            } catch (failure: Exception) {
                                Log.w("Resonate", "Audio document could not be indexed", failure)
                                failed++
                            }
                            mutableStatus.value = scanSummary(indexed, failed)
                            mutableScanRead.value = indexed
                        }
                        if (cover != null && covered.isNotEmpty()) {
                            try {
                                native.keepFolderCover(covered, cover)
                            } catch (failure: Exception) {
                                Log.w("Resonate", "Folder artwork could not be kept", failure)
                            }
                        }
                    }
                }
            }
            refresh()
            features.refreshArtwork()
            features.refreshFolders()
            features.enrichment.begin()
            mutableStatus.value = scanSummary(indexed, failed)
            features.organising.fileWhatArrivedNow(tree) { native ->
                native.songsArrivedUnder(MusicDocuments.rootDocument(tree), began)
            }
            if (failed == 0) features.forgetMissing(afterScan = true)
        } catch (cancelled: CancellationException) {
            throw cancelled
        } catch (failure: Exception) {
            report(failure)
        } finally {
            mutableScanning.value = false
        }
    }

    private fun readDocumentWithin(uri: Uri, limit: Int): ByteArray? =
        try {
            context.contentResolver.openInputStream(uri)?.use { stream ->
                stream.readNBytes(limit + 1).takeIf { it.size <= limit }
            }
        } catch (failure: Exception) {
            Log.w("Resonate", "Companion document could not be opened", failure)
            null
        }

    fun rescan() {
        if (mutableStaged.value != null) return
        if (features.downloadsEnabled()) scan(MusicDocuments.downloads)
        context.contentResolver.persistedUriPermissions
            .filter { it.isReadPermission }
            .forEach { scan(it.uri) }
    }

    fun dismissStatus() {
        mutableStatus.value = null
    }

    fun dismissStatus(shown: String) {
        mutableStatus.compareAndSet(shown, null)
    }

    @Synchronized
    fun close() {
        started = false
        features.stop()
        documentScope?.cancel()
        documentScope = null
        playbackJob?.cancel()
        engine.closing()
    }

    private fun scanSummary(indexed: Int, failed: Int): String =
        words.plural(R.plurals.scan_read, indexed, indexed) +
            if (failed > 0) words.plural(R.plurals.scan_unreadable, failed, failed) else ""

    internal fun report(failure: Exception) {
        Log.e("Resonate", "Player operation failed", failure)
        fail(failure.message ?: words.string(R.string.notice_player_failed))
    }

    companion object {
        private const val SAVE_EVERY_MS = 5_000L
        private const val SAVE_BACKGROUND_EVERY_MS = 30_000L
        private const val PAGE_ROWS = 500u
        private const val FOLDER_COVER_AT_MOST = 8 * 1024 * 1024
        private val FOLDER_COVER_NAMES =
            listOf(
                "cover.jpg",
                "cover.png",
                "folder.jpg",
                "folder.png",
                "front.jpg",
                "front.png",
            )
        private val extensions by lazy { audioExtensions().toSet() }
    }
}

data class ScannedAudio(
    val uri: Uri,
    val name: String,
    val size: Long,
    val modified: Long,
)
