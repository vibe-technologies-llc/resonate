package org.resonate.android

import android.content.Context
import android.net.Uri
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.drop
import kotlinx.coroutines.launch
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock
import kotlinx.coroutines.withContext
import org.resonate.android.nativecore.MobilePlayer
import org.resonate.android.nativecore.RoomCorrection
import org.resonate.android.nativecore.roomCorrectionChunkBytes
import org.resonate.android.nativecore.speakerLimits

private const val ON_KEY = "room-correction"
private const val NAME_KEY = "room-correction-name"
private const val ANGLE_KEY = "speaker-angle"
private const val ELEVATION_KEY = "speaker-elevation"
private const val YAW_KEY = "head-yaw"
private const val STANDARD_SPEAKER_ANGLE_DEGREES = 30

val RESPONSE_DOCUMENTS =
    arrayOf("audio/*", "application/x-hdf5", "application/x-netcdf", "application/octet-stream")
private const val RESPONSE_BYTES_AT_MOST = 64 * 1024 * 1024

data class RoomView(
    val on: Boolean,
    val name: String?,
    val kept: RoomCorrection?,
    val reading: Boolean,
    val left: RoomHalf? = null,
    val angle: Int,
    val elevation: Int,
    val yaw: Int,
)

data class RoomHalf(val uri: Uri, val name: String)

fun roomStem(name: String): String = name.substringBeforeLast('.')

fun roomExtension(name: String): String = name.substringAfterLast('.', "")

fun pairedRoomName(words: Words, left: String, right: String): String =
    words.string(R.string.equaliser_room_pair_name, roomStem(left), roomStem(right))

class RoomCorrectionState(
    context: Context,
    private val library: LibraryRepository,
    private val scope: CoroutineScope,
    private val resolver: android.content.ContentResolver,
) {
    private val settings = context.getSharedPreferences("playback", Context.MODE_PRIVATE)
    private val access = Mutex()
    val limits by lazy { speakerLimits() }
    val view =
        MutableStateFlow(
            RoomView(
                on = settings.getBoolean(ON_KEY, false),
                name = settings.getString(NAME_KEY, null),
                kept = null,
                reading = false,
                angle = settings.getInt(ANGLE_KEY, STANDARD_SPEAKER_ANGLE_DEGREES),
                elevation = settings.getInt(ELEVATION_KEY, 0),
                yaw = settings.getInt(YAW_KEY, 0),
            )
        )

    init {
        scope.launch {
            library.roomWorn.drop(1).collect { worn ->
                step { library.holding { native -> wear(native, worn) } }
            }
        }
    }

    private fun wear(native: MobilePlayer, worn: Boolean?) {
        val on = worn ?: settings.getBoolean(ON_KEY, false)
        if (view.value.on == on) return
        val applied = native.applyRoomCorrection(on)
        view.value = view.value.copy(on = on && applied != null, kept = applied ?: view.value.kept)
    }

    fun restore(native: MobilePlayer) = step {
        try {
            val defaultAngle = limits.angleStandardDegrees.toInt()
            if (!settings.contains(ANGLE_KEY) && view.value.angle != defaultAngle) {
                view.value = view.value.copy(angle = defaultAngle)
            }
            native.setSpeakerAngle(view.value.angle.toUByte())
            native.setSpeakerElevation(view.value.elevation.toShort())
            native.setHeadYaw(view.value.yaw.toShort())
            view.value = view.value.copy(kept = native.keptRoomCorrection())
            library.roomWorn.value?.let { worn -> view.value = view.value.copy(on = worn) }
            if (view.value.on && native.applyRoomCorrection(true) == null) gone()
        } catch (failure: Exception) {
            remember(false)
            throw failure
        }
    }

    fun turn(on: Boolean) = step { library.holding { native -> apply(native, on) } }

    fun choose(uri: Uri) {
        view.value = view.value.copy(reading = true)
        step {
            try {
                library.holding { native ->
                    val name = resolver.displayNameOf(uri)
                    val kept = withContext(Dispatchers.IO) { stage(native, uri, roomExtension(name)) }
                    val stem = roomStem(name)
                    settings.edit().putString(NAME_KEY, stem).apply()
                    view.value = view.value.copy(kept = kept, name = stem)
                    apply(native, true)
                }
            } finally {
                view.value = view.value.copy(reading = false)
            }
        }
    }

    fun chooseLeft(uri: Uri) = step {
        view.value = view.value.copy(left = RoomHalf(uri, resolver.displayNameOf(uri)))
    }

    fun chooseRight(uri: Uri) {
        val left = view.value.left ?: return
        view.value = view.value.copy(reading = true)
        step {
            try {
                library.holding { native ->
                    val right = resolver.displayNameOf(uri)
                    val leftBytes = withContext(Dispatchers.IO) { read(left.uri) }
                    val rightBytes = withContext(Dispatchers.IO) { read(uri) }
                    val kept =
                        native.keepBinauralRoomCorrection(
                            leftBytes,
                            roomExtension(left.name),
                            rightBytes,
                            roomExtension(right),
                        )
                    val named = pairedRoomName(library.words, left.name, right)
                    settings.edit().putString(NAME_KEY, named).apply()
                    view.value = view.value.copy(kept = kept, name = named)
                    apply(native, true)
                }
            } finally {
                view.value = view.value.copy(reading = false, left = null)
            }
        }
    }

    fun speakAt(angle: Int) = step {
        library.holding { native ->
            val kept = native.setSpeakerAngle(angle.toUByte())
            settings.edit().putInt(ANGLE_KEY, angle).apply()
            view.value = view.value.copy(angle = angle, kept = kept ?: view.value.kept)
        }
    }

    fun raiseTo(elevation: Int) = step {
        library.holding { native ->
            val kept = native.setSpeakerElevation(elevation.toShort())
            settings.edit().putInt(ELEVATION_KEY, elevation).apply()
            view.value = view.value.copy(elevation = elevation, kept = kept ?: view.value.kept)
        }
    }

    fun turnTo(yaw: Int) = step {
        library.holding { native ->
            val kept = native.setHeadYaw(yaw.toShort())
            settings.edit().putInt(YAW_KEY, yaw).apply()
            view.value = view.value.copy(yaw = yaw, kept = kept ?: view.value.kept)
        }
    }

    fun cancelPair() {
        view.value = view.value.copy(left = null)
    }

    fun forget() = step {
        library.holding { it.forgetRoomCorrection() }
        settings.edit().remove(NAME_KEY).apply()
        view.value = view.value.copy(kept = null, name = null)
        remember(false)
    }

    private fun step(action: suspend () -> Unit) {
        scope.launch {
            access.withLock {
                try {
                    action()
                } catch (cancelled: CancellationException) {
                    throw cancelled
                } catch (failure: Exception) {
                    library.report(failure)
                }
            }
        }
    }

    private fun apply(native: MobilePlayer, wanted: Boolean) {
        val applied = native.applyRoomCorrection(wanted)
        view.value = view.value.copy(kept = applied ?: view.value.kept)
        val on = wanted && applied != null
        if (library.roomKeptInSetup(native, on)) view.value = view.value.copy(on = on)
        else remember(on)
        if (wanted && applied == null) gone()
    }

    private fun gone() {
        remember(false)
        library.notice(R.string.equaliser_room_gone)
    }

    private fun remember(on: Boolean) {
        settings.edit().putBoolean(ON_KEY, on).apply()
        view.value = view.value.copy(on = on)
    }

    private fun stage(native: MobilePlayer, uri: Uri, extension: String): RoomCorrection {
        native.beginRoomCorrection(extension)
        try {
            resolver.openInputStream(uri)?.use { input ->
                val chunk = ByteArray(roomCorrectionChunkBytes().toInt())
                while (true) {
                    val count = input.read(chunk)
                    if (count < 0) break
                    native.stageRoomCorrection(chunk.copyOf(count))
                }
            }
            return native.finishRoomCorrection()
        } catch (failure: Exception) {
            native.abandonRoomCorrection()
            throw failure
        }
    }

    private fun read(uri: Uri): ByteArray =
        resolver.openInputStream(uri)?.use { it.readNBytes(RESPONSE_BYTES_AT_MOST + 1) }
            ?: ByteArray(0)
}
