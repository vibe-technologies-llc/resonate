package org.resonate.android

import android.content.Context
import android.net.wifi.WifiManager

interface HeldLock {
    val isHeld: Boolean

    fun acquire()

    fun release()
}

class MulticastHearing<E : Any>(private val lock: () -> HeldLock?) {
    private var hearingFor: E? = null
    private var held = false

    @Synchronized
    fun begin(engine: E) {
        hearingFor = engine
    }

    @Synchronized
    fun needsChange(wanted: Boolean): Boolean = hearingFor != null && held != wanted

    @Synchronized
    fun hear(engine: E, wanted: Boolean) {
        if (engine !== hearingFor) return
        if (!wanted && !held) return
        val current = lock() ?: return
        if (wanted && !current.isHeld) current.acquire()
        if (!wanted && current.isHeld) current.release()
        held = current.isHeld
    }

    @Synchronized
    fun stop() {
        hearingFor = null
        if (!held) return
        held = false
        val current = lock() ?: return
        if (current.isHeld) current.release()
    }
}

private class WifiMulticastLock(private val lock: WifiManager.MulticastLock) : HeldLock {
    override val isHeld: Boolean
        get() = lock.isHeld

    override fun acquire() = lock.acquire()

    override fun release() = lock.release()
}

fun <E : Any> multicastHearing(context: Context, tag: String): MulticastHearing<E> {
    val lock: HeldLock? by lazy {
        context.applicationContext
            .getSystemService(WifiManager::class.java)
            ?.createMulticastLock(tag)
            ?.apply { setReferenceCounted(false) }
            ?.let(::WifiMulticastLock)
    }
    return MulticastHearing { lock }
}
