package org.resonate.android

import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.IntentFilter
import android.media.AudioFocusRequest
import android.media.AudioManager
import android.os.Looper
import android.os.SystemClock
import androidx.core.content.ContextCompat
import androidx.media3.common.C
import androidx.media3.common.MediaItem
import androidx.media3.common.MediaMetadata
import androidx.media3.common.PlaybackParameters
import androidx.media3.common.Player
import androidx.media3.common.SimpleBasePlayer
import androidx.media3.common.util.UnstableApi
import com.google.common.util.concurrent.Futures
import com.google.common.util.concurrent.ListenableFuture
import com.google.common.util.concurrent.SettableFuture
import kotlin.math.abs
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.cancel
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.collectLatest
import kotlinx.coroutines.flow.combine
import kotlinx.coroutines.flow.distinctUntilChanged
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.flow.map
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import kotlinx.coroutines.withTimeoutOrNull
import org.resonate.android.nativecore.HeardElsewhere
import org.resonate.android.nativecore.MobilePlayer
import org.resonate.android.nativecore.Snapshot
import org.resonate.android.nativecore.Track
import org.resonate.android.nativecore.Transport
import org.resonate.android.nativecore.speedSteps
import org.resonate.android.ui.performed

@UnstableApi
class RustMediaPlayer(private val context: Context, private val library: LibraryRepository) :
    SimpleBasePlayer(Looper.getMainLooper()) {
    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.Main.immediate)
    private val audio = context.getSystemService(AudioManager::class.java)
    private val wifi = StreamingWifi(context)
    @Volatile private var snapshot: Snapshot? = null
    private var snapshotAt = 0L
    private var shown = QueueRead.EMPTY
    private var built = emptyList<MediaItemData>()
    private val builtThrough = MutableStateFlow(0L)
    private var artwork: ByteArray? = null
    private var artworkKey: String? = null
    @Volatile private var resumeAfterFocus = false
    @Volatile private var zonesToResume = emptyList<UInt>()
    private var playlist: BuiltPlaylist? = null
    private val coverVersion = MutableStateFlow(0)
    private val focus =
        AudioFocusRequest.Builder(AudioManager.AUDIOFOCUS_GAIN)
            .setAudioAttributes(
                android.media.AudioAttributes.Builder()
                    .setUsage(android.media.AudioAttributes.USAGE_MEDIA)
                    .setContentType(android.media.AudioAttributes.CONTENT_TYPE_MUSIC)
                    .build()
            )
            .setWillPauseWhenDucked(false)
            .setOnAudioFocusChangeListener { change ->
                when (change) {
                    AudioManager.AUDIOFOCUS_LOSS -> pauseSoundingZones()
                    AudioManager.AUDIOFOCUS_LOSS_TRANSIENT -> {
                        resumeAfterFocus = snapshot.anyZoneSounds()
                        library.request { zonesToResume = it.pauseSoundingZones() }
                    }
                    AudioManager.AUDIOFOCUS_GAIN ->
                        if (resumeAfterFocus) {
                            resumeAfterFocus = false
                            library.request {
                                it.playZones(zonesToResume)
                                zonesToResume = emptyList()
                            }
                        }
                }
            }
            .build()
    private val noisy =
        object : BroadcastReceiver() {
            override fun onReceive(context: Context?, intent: Intent?) {
                if (intent?.action == AudioManager.ACTION_AUDIO_BECOMING_NOISY)
                    outputBecameNoisy()
            }
        }

    internal fun outputBecameNoisy() = pauseSoundingZones()

    fun pauseSoundingZones() {
        resumeAfterFocus = false
        library.request { it.pauseSoundingZones() }
    }

    fun stopEveryZone() {
        resumeAfterFocus = false
        library.request { it.stopEveryZone() }
        audio.abandonAudioFocusRequest(focus)
    }

    init {
        ContextCompat.registerReceiver(
            context,
            noisy,
            IntentFilter(AudioManager.ACTION_AUDIO_BECOMING_NOISY),
            ContextCompat.RECEIVER_NOT_EXPORTED,
        )
        scope.launch {
            library.snapshot.collect { value ->
                val now = SystemClock.elapsedRealtime()
                val moved = value.stateKey() != snapshot.stateKey()
                val jumped = positionJumped(snapshot, value, now - snapshotAt)
                val stoppedItself =
                    ZonesHeard.fellSilentOfItself(
                        snapshot.anyZoneSounds(),
                        value.anyZoneSounds(),
                        resumeAfterFocus,
                    )
                val began = ZonesHeard.soundBegan(snapshot.anyZoneSounds(), value.anyZoneSounds())

                snapshot = value
                snapshotAt = now
                wifi.follow(value)
                if (stoppedItself) audio.abandonAudioFocusRequest(focus)
                if (began && audio.requestAudioFocus(focus) != AudioManager.AUDIOFOCUS_REQUEST_GRANTED)
                    library.request { it.pauseSoundingZones() }
                ResonateWidgets.publish(
                    context,
                    value,
                    artwork.takeIf { artworkKey == value?.current?.pictureKey },
                )
                if (moved || jumped) invalidateState()
            }
        }
        scope.launch {
            library.queueRead.collectLatest { read ->
                val items = withContext(Dispatchers.Default) { read.tracks.map { it.itemData(library.words) } }
                shown = read
                built = items
                builtThrough.value = maxOf(builtThrough.value, read.begun)
                invalidateState()
            }
        }
        scope.launch {
            library.features.artChanges.collect { songs ->
                if (snapshot?.current?.id in songs) coverVersion.value++
            }
        }
        scope.launch {
            combine(
                    library.snapshot.map { it?.current }.distinctUntilChanged(::sameCover),
                    library.features.artworkGeneration,
                    coverVersion,
                ) { track, _, _ ->
                    track
                }
                .collectLatest { track ->
                    val cached = track?.let(library.features::cachedMediaArtwork)
                    if (track != null && cached != null) {
                        artwork = cached
                        artworkKey = track.pictureKey
                        ResonateWidgets.publish(context, snapshot, artwork)
                        invalidateState()
                    } else {
                        artwork = null
                        artworkKey = null
                        invalidateState()
                        if (track != null) {
                            artwork = library.features.mediaArtwork(track)
                            artworkKey = track.pictureKey
                            ResonateWidgets.publish(context, snapshot, artwork)
                            invalidateState()
                        }
                    }
                }
        }
    }

    private fun playlistOf(value: Snapshot?): List<MediaItemData> {
        val cover = artwork
        val read = shown
        val coverIndex =
            if (cover == null) null
            else
                value?.queueIndex?.toInt()?.minus(read.first)?.takeIf { index ->
                    val track = read.tracks.getOrNull(index)
                    track != null &&
                        track.pictureKey == value.current?.pictureKey &&
                        track.pictureKey == artworkKey
                }
        playlist
            ?.takeIf { it.built === built && it.cover === cover && it.coverIndex == coverIndex }
            ?.let {
                return it.items
            }
        val items =
            if (coverIndex == null || coverIndex !in built.indices) built
            else
                built.toMutableList().also {
                    it[coverIndex] = read.tracks[coverIndex].itemData(library.words, cover)
                }
        playlist = BuiltPlaylist(built, cover, coverIndex, items)
        return items
    }

    override fun getState(): State {
        val value = snapshot
        value.spokenElsewhere()?.let { heard -> return stateHeardElsewhere(value, heard) }
        val playlist = playlistOf(value)
        return State.Builder()
            .setAvailableCommands(commandsHeardHere(value))
            .setPlaylist(playlist)
            .setCurrentMediaItemIndex(
                if (playlist.isEmpty()) C.INDEX_UNSET
                else ((value?.queueIndex?.toInt() ?: 0) - shown.first).coerceIn(playlist.indices)
            )
            .setContentPositionMs { snapshot?.positionMs?.toLong() ?: 0L }
            .setPlayWhenReady(
                value.playsOrLoads(),
                Player.PLAY_WHEN_READY_CHANGE_REASON_USER_REQUEST,
            )
            .setPlaybackState(
                if (playlist.isEmpty()) Player.STATE_IDLE else playbackStateOf(value)
            )
            .setRepeatMode(value?.repeat?.toInt() ?: Player.REPEAT_MODE_OFF)
            .setShuffleModeEnabled(value?.shuffle ?: false)
            .setVolume(value?.volume ?: 1f)
            .setPlaybackParameters(Pacing.parameters(value?.let(Pacing::of) ?: Pace.NORMAL))
            .build()
    }

    private fun stateHeardElsewhere(value: Snapshot?, heard: HeardElsewhere): State {
        val song = requireNotNull(heard.current)
        val item =
            MediaItemData.Builder("${HEARD_ELSEWHERE_ITEM}${heard.zone}:${song.queueId ?: song.id}")
                .setMediaItem(song.mediaItem(words = library.words))
                .lasting(song.live, heard.durationMs)
                .setIsSeekable(false)
                .build()
        return State.Builder()
            .setAvailableCommands(
                Player.Commands.Builder()
                    .addAll(*HEARD_ELSEWHERE_COMMANDS)
                    .build()
            )
            .setPlaylist(listOf(item))
            .setCurrentMediaItemIndex(0)
            .setContentPositionMs { snapshot?.heardElsewhere?.positionMs?.toLong() ?: 0L }
            .setPlayWhenReady(true, Player.PLAY_WHEN_READY_CHANGE_REASON_USER_REQUEST)
            .setPlaybackState(
                if (heard.transport == Transport.LOADING) Player.STATE_BUFFERING
                else Player.STATE_READY
            )
            .setRepeatMode(value?.repeat?.toInt() ?: Player.REPEAT_MODE_OFF)
            .setShuffleModeEnabled(value?.shuffle ?: false)
            .setVolume(value?.volume ?: 1f)
            .setPlaybackParameters(Pacing.parameters(heard))
            .build()
    }

    override fun handleSetPlayWhenReady(playWhenReady: Boolean): ListenableFuture<*> {
        if (!playWhenReady && snapshot.spokenElsewhere() != null) {
            pauseSoundingZones()
            return Futures.immediateVoidFuture()
        }
        if (playWhenReady) {
            if (audio.requestAudioFocus(focus) == AudioManager.AUDIOFOCUS_REQUEST_GRANTED)
                library.request { it.play() }
        } else {
            resumeAfterFocus = false
            library.request { it.pause() }
            audio.abandonAudioFocusRequest(focus)
        }
        return Futures.immediateVoidFuture()
    }

    override fun handleSetMediaItems(
        mediaItems: List<MediaItem>,
        startIndex: Int,
        startPositionMs: Long,
    ): ListenableFuture<*> {
        val held = library.queueRead.value
        if (mediaItems.isNotEmpty() && namesTheQueueHeld(mediaItems.map { it.mediaId }, held.tracks)) {
            val row = QueueWindow.row(startIndex, held)
            library.request { it.jumpToAt(row.toUInt(), startPositionMs.coerceAtLeast(0).toULong()) }
            return Futures.immediateVoidFuture()
        }

        val (songs, start) =
            BrowseIds.playable(mediaItems.map { it.mediaId }, startIndex, BrowseIds::queueSongOf)
        if (songs.isEmpty()) return Futures.immediateVoidFuture()

        library.request {
            it.loadSongs(songs, start.toUInt(), false)
            if (startPositionMs > 0) it.seek(startPositionMs.toULong())
        }
        return Futures.immediateVoidFuture()
    }

    override fun handleAddMediaItems(
        index: Int,
        mediaItems: List<MediaItem>,
    ): ListenableFuture<*> {
        val ids = mediaItems.mapNotNull { BrowseIds.trackOf(it.mediaId) }
        return queueEdited { native, read ->
            val moves = QueueEdits.appendedThenMoved(read.total, read.first + index, ids.size)
            native.addToQueue(ids)
            moves.forEach { native.moveInQueue(it.from.toUInt(), it.to.toUInt()) }
        }
    }

    override fun handleMoveMediaItems(
        fromIndex: Int,
        toIndex: Int,
        newIndex: Int,
    ): ListenableFuture<*> = queueEdited { native, read ->
        QueueEdits.rangeMoved(
                read.total,
                read.first + fromIndex,
                read.first + toIndex,
                read.first + newIndex,
            )
            .forEach { native.moveInQueue(it.from.toUInt(), it.to.toUInt()) }
    }

    override fun handleRemoveMediaItems(fromIndex: Int, toIndex: Int): ListenableFuture<*> =
        queueEdited { native, read ->
            QueueEdits.rowsIn(read.tracks.map { it.queueId }, fromIndex, toIndex).forEach {
                native.removeFromQueue(it)
            }
        }

    private fun queueEdited(edit: (MobilePlayer, QueueRead) -> Unit): ListenableFuture<*> {
        val settled = SettableFuture.create<Unit>()
        val landed = CompletableDeferred<Long?>()
        library.editQueue(edit) { landed.complete(it) }
        scope.launch {
            try {
                withTimeoutOrNull(QUEUE_EDIT_HEARD_WITHIN_MS) {
                    landed.await()?.let { begun -> builtThrough.first { it >= begun } }
                }
            } finally {
                settled.set(Unit)
            }
        }
        return settled
    }

    override fun handleSeek(
        mediaItemIndex: Int,
        positionMs: Long,
        seekCommand: Int,
    ): ListenableFuture<*> {
        val seeking =
            Seeking.of(
                seekCommand,
                mediaItemIndex,
                positionMs,
                shown.first,
                snapshot?.queueIndex?.toInt(),
            )

        library.request {
            when (seeking) {
                Seeking.Previous -> it.previous()
                Seeking.Next -> it.next()
                is Seeking.Within -> it.seek(seeking.positionMs)
                is Seeking.ToRow -> it.jumpToAt(seeking.row, seeking.positionMs)
            }
        }
        return Futures.immediateVoidFuture()
    }

    override fun handleSetVolume(volume: Float, flags: Int): ListenableFuture<*> {
        library.request { it.setVolume(volume) }
        return Futures.immediateVoidFuture()
    }

    override fun handleSetPlaybackParameters(
        playbackParameters: PlaybackParameters
    ): ListenableFuture<*> {
        Pacing.asked(playbackParameters.speed, speedSteps())?.let { rate ->
            library.request { it.setSpeed(rate) }
        }
        return Futures.immediateVoidFuture()
    }

    override fun handleSetShuffleModeEnabled(shuffleModeEnabled: Boolean): ListenableFuture<*> {
        library.request { it.setShuffle(shuffleModeEnabled) }
        return Futures.immediateVoidFuture()
    }

    override fun handleSetRepeatMode(repeatMode: Int): ListenableFuture<*> {
        library.request { it.setRepeat(repeatMode.toUInt()) }
        return Futures.immediateVoidFuture()
    }

    override fun handlePrepare(): ListenableFuture<*> = Futures.immediateVoidFuture()

    override fun handleStop(): ListenableFuture<*> {
        resumeAfterFocus = false
        library.request { it.stop() }
        audio.abandonAudioFocusRequest(focus)
        return Futures.immediateVoidFuture()
    }

    override fun handleRelease(): ListenableFuture<*> {
        scope.cancel()
        wifi.release()
        ResonateWidgets.stopped(context)
        context.unregisterReceiver(noisy)
        audio.abandonAudioFocusRequest(focus)
        library.release()
        return Futures.immediateVoidFuture()
    }
}

@UnstableApi
private class BuiltPlaylist(
    val built: List<SimpleBasePlayer.MediaItemData>,
    val cover: ByteArray?,
    val coverIndex: Int?,
    val items: List<SimpleBasePlayer.MediaItemData>,
)

@UnstableApi
internal fun Track.itemData(words: Words, cover: ByteArray? = null): SimpleBasePlayer.MediaItemData =
    SimpleBasePlayer.MediaItemData.Builder((queueId ?: id).toString())
        .setMediaItem(mediaItem(cover, words))
        .lasting(live, durationMs)
        .setIsSeekable(!live)
        .build()

@UnstableApi
private fun SimpleBasePlayer.MediaItemData.Builder.lasting(
    live: Boolean,
    durationMs: ULong,
): SimpleBasePlayer.MediaItemData.Builder =
    if (live)
        setDurationUs(C.TIME_UNSET)
            .setIsDynamic(true)
            .setLiveConfiguration(MediaItem.LiveConfiguration.UNSET)
    else setDurationUs(durationMs.toLong() * 1000)

@UnstableApi
internal fun commandsHeardHere(snapshot: Snapshot?): Player.Commands =
    Player.Commands.Builder()
        .addAll(*HEARD_HERE_COMMANDS)
        .removeIf(
            Player.COMMAND_SEEK_IN_CURRENT_MEDIA_ITEM,
            snapshot != null && (snapshot.live || !snapshot.seekable),
        )
        .removeIf(Player.COMMAND_SET_SPEED_AND_PITCH, snapshot?.live == true)
        .build()

internal fun playbackStateOf(snapshot: Snapshot?): Int =
    when (snapshot?.transport) {
        Transport.LOADING -> Player.STATE_BUFFERING
        Transport.STOPPED ->
            if (snapshot.live && snapshot.current != null) Player.STATE_READY else Player.STATE_IDLE
        else -> Player.STATE_READY
    }

private data class StateKey(
    val transport: Transport,
    val queueIndex: UInt,
    val repeat: UInt,
    val shuffle: Boolean,
    val volume: Float,
    val current: ULong?,
    val heardElsewhere: HeardKey?,
    val speedHeard: Double,
    val pitchFollowsSpeed: Boolean,
    val live: Boolean,
    val seekable: Boolean,
)

private data class HeardKey(
    val zone: UInt,
    val transport: Transport,
    val current: ULong?,
    val speedHeard: Double,
)

private fun Snapshot?.stateKey() =
    this?.let {
        StateKey(
            it.transport,
            it.queueIndex,
            it.repeat,
            it.shuffle,
            it.volume,
            it.current?.id,
            spokenElsewhere()?.let { heard ->
                HeardKey(heard.zone, heard.transport, heard.current?.id, heard.speedHeard)
            },
            it.speedHeard,
            it.pitchFollowsSpeed,
            it.live,
            it.seekable,
        )
    }

private const val HEARD_ELSEWHERE_ITEM = "heard-elsewhere:"

private val HEARD_HERE_COMMANDS =
    intArrayOf(
        Player.COMMAND_PLAY_PAUSE,
        Player.COMMAND_PREPARE,
        Player.COMMAND_STOP,
        Player.COMMAND_SEEK_IN_CURRENT_MEDIA_ITEM,
        Player.COMMAND_SEEK_TO_NEXT,
        Player.COMMAND_SEEK_TO_PREVIOUS,
        Player.COMMAND_SEEK_TO_MEDIA_ITEM,
        Player.COMMAND_SEEK_TO_NEXT_MEDIA_ITEM,
        Player.COMMAND_SEEK_TO_PREVIOUS_MEDIA_ITEM,
        Player.COMMAND_GET_TIMELINE,
        Player.COMMAND_GET_CURRENT_MEDIA_ITEM,
        Player.COMMAND_GET_METADATA,
        Player.COMMAND_SET_MEDIA_ITEM,
        Player.COMMAND_CHANGE_MEDIA_ITEMS,
        Player.COMMAND_SET_REPEAT_MODE,
        Player.COMMAND_SET_SHUFFLE_MODE,
        Player.COMMAND_SET_VOLUME,
        Player.COMMAND_SET_SPEED_AND_PITCH,
        Player.COMMAND_RELEASE,
    )

private val HEARD_ELSEWHERE_COMMANDS =
    intArrayOf(
        Player.COMMAND_PLAY_PAUSE,
        Player.COMMAND_PREPARE,
        Player.COMMAND_STOP,
        Player.COMMAND_GET_TIMELINE,
        Player.COMMAND_GET_CURRENT_MEDIA_ITEM,
        Player.COMMAND_GET_METADATA,
        Player.COMMAND_SET_MEDIA_ITEM,
        Player.COMMAND_CHANGE_MEDIA_ITEMS,
        Player.COMMAND_RELEASE,
    )

private const val POSITION_JUMP_MS = 1_000L

private const val QUEUE_EDIT_HEARD_WITHIN_MS = 5_000L

internal fun positionJumped(before: Snapshot?, after: Snapshot?, elapsedMs: Long): Boolean {
    if (before == null || after == null) return false

    val expected =
        if (before.playsOrLoads()) Pacing.reached(before.positionMs.toLong(), elapsedMs, before.speedHeard)
        else before.positionMs.toLong()
    return abs(after.positionMs.toLong() - expected) > POSITION_JUMP_MS
}

private fun sameCover(first: Track?, second: Track?): Boolean =
    first?.pictureKey == second?.pictureKey &&
        first?.queueId == second?.queueId &&
        first?.artRevision == second?.artRevision

private fun Snapshot?.playsOrLoads() =
    this?.transport == Transport.PLAYING || this?.transport == Transport.LOADING

internal fun Track.mediaId(): String = if (served) uri else id.toString()

internal fun namesTheQueueHeld(mediaIds: List<String>, held: List<Track>): Boolean =
    held.isNotEmpty() && mediaIds == held.map(Track::mediaId)

fun Track.mediaItem(artwork: ByteArray? = null, words: Words? = null): MediaItem =
    MediaItem.Builder()
        .setMediaId(mediaId())
        .setUri(uri)
        .setMediaMetadata(
            MediaMetadata.Builder()
                .setTitle(title)
                .setArtist(if (live && words != null) performed(words) else artist)
                .setAlbumTitle(album)
                .setAlbumArtist(albumArtist)
                .setArtworkData(artwork, MediaMetadata.PICTURE_TYPE_FRONT_COVER)
                .setIsPlayable(true)
                .setIsBrowsable(false)
                .build()
        )
        .build()
