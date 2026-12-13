package org.resonate.android

import android.content.Context
import android.media.AudioDeviceCallback
import android.media.AudioDeviceInfo
import android.media.AudioManager
import android.os.Handler
import android.os.Looper
import org.resonate.android.nativecore.OutputDevice
import org.resonate.android.nativecore.OutputFormat
import org.resonate.android.nativecore.RouteKind

data class OutputRoute(val id: String, val name: String)

private const val ROUTE_FORM = "v1"

val namedByType =
    setOf(
        AudioDeviceInfo.TYPE_BUILTIN_SPEAKER,
        AudioDeviceInfo.TYPE_BUILTIN_SPEAKER_SAFE,
        AudioDeviceInfo.TYPE_BUILTIN_EARPIECE,
    )

fun outputName(type: Int, kind: String, productName: String): String =
    if (type in namedByType) kind else productName.ifBlank { kind }

private fun routeKind(type: Int): String =
    when (type) {
        AudioDeviceInfo.TYPE_BUILTIN_SPEAKER,
        AudioDeviceInfo.TYPE_BUILTIN_SPEAKER_SAFE -> "speaker"
        AudioDeviceInfo.TYPE_BUILTIN_EARPIECE -> "earpiece"
        AudioDeviceInfo.TYPE_WIRED_HEADPHONES -> "wired-headphones"
        AudioDeviceInfo.TYPE_WIRED_HEADSET -> "wired-headset"
        AudioDeviceInfo.TYPE_BLUETOOTH_A2DP,
        AudioDeviceInfo.TYPE_BLUETOOTH_SCO,
        AudioDeviceInfo.TYPE_BLE_HEADSET,
        AudioDeviceInfo.TYPE_BLE_SPEAKER,
        AudioDeviceInfo.TYPE_BLE_BROADCAST,
        AudioDeviceInfo.TYPE_HEARING_AID -> "bluetooth"
        AudioDeviceInfo.TYPE_USB_DEVICE,
        AudioDeviceInfo.TYPE_USB_HEADSET,
        AudioDeviceInfo.TYPE_USB_ACCESSORY -> "usb"
        AudioDeviceInfo.TYPE_HDMI,
        AudioDeviceInfo.TYPE_HDMI_ARC,
        AudioDeviceInfo.TYPE_HDMI_EARC -> "hdmi"
        else -> "type-$type"
    }

fun outputRouteOf(type: Int, address: String, productName: String, title: String): OutputRoute {
    val kind = routeKind(type)
    val which = if (kind == "bluetooth" && address.isNotBlank()) address else productName
    return OutputRoute("$ROUTE_FORM:$kind:$which", title)
}

fun routeInUse(outputs: List<AudioOutput>, actual: Int, expected: List<Int>): OutputRoute? {
    fun routeOf(id: Int) = outputs.firstOrNull { it.id == id }?.route
    return routeOf(actual) ?: expected.firstNotNullOfOrNull(::routeOf)
}

fun audioOutputs(manager: AudioManager, words: Words): List<AudioOutput> =
    audioOutputs(manager.getDevices(AudioManager.GET_DEVICES_OUTPUTS), words)

fun audioOutputs(devices: Array<AudioDeviceInfo>, words: Words): List<AudioOutput> =
    devices.map { device ->
        val kind = outputKind(words, device.type)
        val name = device.productName.toString()
        AudioOutput(
            device.id,
            name,
            kind,
            device.sampleRates.toList(),
            device.channelCounts.toList(),
            device.encodings.toList(),
            outputRouteOf(device.type, device.address, name, outputName(device.type, kind, name)),
            device.type,
        )
    }

private val notForMusic =
    setOf(AudioDeviceInfo.TYPE_BLUETOOTH_SCO, AudioDeviceInfo.TYPE_BUILTIN_SPEAKER_SAFE)

fun oneForEachRoute(outputs: List<AudioOutput>): List<AudioOutput> {
    val best =
        outputs
            .filter { it.route != null }
            .groupBy { it.route?.id }
            .mapValues { (_, twins) ->
                twins.minWith(
                    compareBy<AudioOutput> { it.type in notForMusic }
                        .thenByDescending { it.rates.size }
                )
            }
    val placed = mutableSetOf<String>()

    return outputs.mapNotNull { output ->
        val route = output.route?.id ?: return@mapNotNull output
        if (placed.add(route)) best[route] else null
    }
}

fun routeKindOf(type: Int): RouteKind =
    when (type) {
        AudioDeviceInfo.TYPE_BUILTIN_SPEAKER,
        AudioDeviceInfo.TYPE_BUILTIN_SPEAKER_SAFE,
        AudioDeviceInfo.TYPE_BUILTIN_EARPIECE -> RouteKind.BUILT_IN
        AudioDeviceInfo.TYPE_WIRED_HEADPHONES,
        AudioDeviceInfo.TYPE_WIRED_HEADSET,
        AudioDeviceInfo.TYPE_LINE_ANALOG,
        AudioDeviceInfo.TYPE_LINE_DIGITAL,
        AudioDeviceInfo.TYPE_AUX_LINE -> RouteKind.WIRED
        AudioDeviceInfo.TYPE_BLUETOOTH_A2DP,
        AudioDeviceInfo.TYPE_BLUETOOTH_SCO,
        AudioDeviceInfo.TYPE_BLE_HEADSET,
        AudioDeviceInfo.TYPE_BLE_SPEAKER,
        AudioDeviceInfo.TYPE_BLE_BROADCAST,
        AudioDeviceInfo.TYPE_HEARING_AID -> RouteKind.BLUETOOTH
        AudioDeviceInfo.TYPE_USB_DEVICE,
        AudioDeviceInfo.TYPE_USB_HEADSET,
        AudioDeviceInfo.TYPE_USB_ACCESSORY -> RouteKind.USB
        AudioDeviceInfo.TYPE_HDMI,
        AudioDeviceInfo.TYPE_HDMI_ARC,
        AudioDeviceInfo.TYPE_HDMI_EARC -> RouteKind.HDMI
        AudioDeviceInfo.TYPE_BUS -> RouteKind.CAR
        else -> RouteKind.OTHER
    }

fun outputDevices(outputs: List<AudioOutput>, expected: List<Int>): List<OutputDevice> {
    val chosen = expected.firstOrNull { id -> outputs.any { it.id == id } }
    return outputs.map { output ->
        OutputDevice(
            output.id,
            routeKindOf(output.type),
            outputName(output.type, output.kind, output.name),
            output.id == chosen,
        )
    }
}

fun deviceInUse(outputs: List<AudioOutput>, actual: Int, expected: List<Int>): Int? =
    outputs.firstOrNull { it.id == actual }?.id
        ?: expected.firstOrNull { id -> outputs.any { it.id == id } }

class OutputWatch(
    private val context: Context,
    private val offered: (Int, List<OutputFormat>) -> Unit,
    private val changed: (OutputRoute?, List<AudioOutput>) -> Unit,
    private val dispatch: (() -> Unit) -> Unit = { it() },
    private val described: (List<OutputDevice>) -> Unit = {},
) {
    private var registered: AudioDeviceCallback? = null
    @Volatile private var actual = 0
    private val manager: AudioManager? by lazy { context.getSystemService(AudioManager::class.java) }
    private val words: Words = ResourceWords(context.resources)

    fun routeNow(): OutputRoute? {
        val manager = manager ?: return null
        val expected = manager.getAudioDevicesForAttributes(mediaAttributes()).map { it.id }
        return routeInUse(audioOutputs(manager, words), actual, expected)
    }

    @Synchronized
    fun start() {
        if (registered != null) return
        val callback =
            object : AudioDeviceCallback() {
                override fun onAudioDevicesAdded(addedDevices: Array<out AudioDeviceInfo>) =
                    dispatch(::follow)

                override fun onAudioDevicesRemoved(removedDevices: Array<out AudioDeviceInfo>) =
                    dispatch(::follow)
            }
        manager?.registerAudioDeviceCallback(callback, Handler(Looper.getMainLooper()))
        registered = callback
        follow()
    }

    @Synchronized
    fun stop() {
        registered?.let { manager?.unregisterAudioDeviceCallback(it) }
        registered = null
        actual = 0
    }

    fun streamOn(device: Int) {
        if (device == actual) return
        actual = device
        follow()
    }

    @Synchronized
    private fun follow() {
        val manager = manager ?: return
        val expected = manager.getAudioDevicesForAttributes(mediaAttributes()).map { it.id }
        val devices = manager.getDevices(AudioManager.GET_DEVICES_OUTPUTS)
        val outputs = audioOutputs(devices, words)
        val device = deviceInUse(outputs, actual, expected)
        val info = device?.let { id -> devices.firstOrNull { it.id == id } }
        offered(device ?: 0, info?.let { bitPerfectFormats(manager, it) }.orEmpty())
        described(outputDevices(outputs, expected))
        changed(routeInUse(outputs, actual, expected), outputs)
    }
}
