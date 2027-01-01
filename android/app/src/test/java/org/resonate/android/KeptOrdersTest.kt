package org.resonate.android

import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test
import org.resonate.android.nativecore.MusicProvider

class KeptOrdersTest {
    private val ranked = listOf("apple-music", "subsonic", "hifi-api")

    private val asked = mutableListOf<Pair<String, Any?>>()
    private val native = nativeAnswering { call, args ->
        asked += call to args.single()
        Unit
    }

    @Test
    fun anOrderIsReadBackAsItWasWritten() {
        val written = KeptOrders.written(ranked)

        assertEquals("apple-music,subsonic,hifi-api", written)
        assertEquals(ranked, KeptOrders.providers(written))
        assertEquals(ranked, KeptOrders.search(written))
    }

    @Test
    fun aSearchThatAsksNobodyIsKeptApartFromOneNeverOrdered() {
        assertEquals(emptyList<String>(), KeptOrders.search(KeptOrders.written(emptyList())))
        assertNull(KeptOrders.search(null))
        assertEquals(emptyList<String>(), KeptOrders.providers(null))
    }

    @Test
    fun aMalformedOrderReadsAsNeverKept() {
        listOf("subsonic,", ",", "subsonic,subsonic", "Apple Music", "tidal=stream").forEach {
            assertNull(it, KeptOrders.search(it))
            assertEquals(it, emptyList<String>(), KeptOrders.providers(it))
        }
    }

    @Test
    fun theOrdersAreGivenWithoutASearchOrderNobodyChose() {
        giveOrders(native, ranked, search = null)
        giveOrders(native, emptyList(), search = emptyList())

        assertEquals(
            listOf(
                "configureProviderOrder" to ranked,
                "configureProviderOrder" to emptyList<String>(),
                "configureSearchOrder" to emptyList<String>(),
            ),
            asked,
        )
    }

    @Test
    fun theOrderIsGivenBeforeTheAccountsAreUsed() {
        val accounts = listOf(emptyAccount(MusicProvider.APPLE_MUSIC))

        handOver(native, ServedFrom(accounts, emptyList(), ranked))

        assertEquals(
            listOf("configureServiceRoles", "configureProviderOrder", "serveFrom"),
            asked.map { it.first },
        )
        assertEquals(ranked, asked[1].second)
        assertEquals(accounts, asked[2].second)
    }
}
