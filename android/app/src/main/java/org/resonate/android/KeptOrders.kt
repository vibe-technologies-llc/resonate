package org.resonate.android

import org.resonate.android.nativecore.MobilePlayerInterface

object KeptOrders {
    const val PROVIDERS = "provider-order"
    const val SEARCH = "search-order"

    private const val BETWEEN_SERVICES = ","
    private val service = Regex("[a-z0-9-]+")

    fun providers(stored: String?): List<String> = read(stored).orEmpty()

    fun search(stored: String?): List<String>? = read(stored)

    fun written(order: List<String>): String = order.joinToString(BETWEEN_SERVICES)

    private fun read(stored: String?): List<String>? {
        if (stored == null) return null
        if (stored.isEmpty()) return emptyList()
        val named = stored.split(BETWEEN_SERVICES)
        return named.takeIf { all -> all.all(service::matches) && all.distinct().size == all.size }
    }
}

internal fun giveOrders(native: MobilePlayerInterface, providers: List<String>, search: List<String>?) {
    native.configureProviderOrder(providers)
    search?.let(native::configureSearchOrder)
}
