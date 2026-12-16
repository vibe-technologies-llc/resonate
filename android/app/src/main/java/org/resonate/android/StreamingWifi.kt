package org.resonate.android

import android.content.Context
import android.net.wifi.WifiManager
import org.resonate.android.nativecore.Snapshot
import org.resonate.android.nativecore.Track
import org.resonate.android.nativecore.Transport

internal fun streamsOverTheNetwork(current: Track?, transport: Transport?): Boolean =
    current?.served == true && (transport == Transport.PLAYING || transport == Transport.LOADING)

internal class StreamingWifi(context: Context) {
    private val app = context.applicationContext
    @Suppress("DEPRECATION")
    private val lock: WifiManager.WifiLock? by lazy {
        app.getSystemService(WifiManager::class.java)
            ?.createWifiLock(WifiManager.WIFI_MODE_FULL_HIGH_PERF, "resonate-streaming")
            ?.apply { setReferenceCounted(false) }
    }
    private var held = false

    fun follow(snapshot: Snapshot?) {
        val primary = streamsOverTheNetwork(snapshot?.current, snapshot?.transport)
        val elsewhere =
            snapshot?.heardElsewhere?.let { streamsOverTheNetwork(it.current, it.transport) } == true
        if (primary || elsewhere) hold() else release()
    }

    fun release() {
        if (!held) return
        held = false
        lock?.takeIf { it.isHeld }?.release()
    }

    private fun hold() {
        if (held) return
        val wifi = lock ?: return
        if (!wifi.isHeld) wifi.acquire()
        held = wifi.isHeld
    }
}
