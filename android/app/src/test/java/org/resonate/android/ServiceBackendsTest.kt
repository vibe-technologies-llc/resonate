package org.resonate.android

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test
import org.resonate.android.nativecore.ServedService
import org.resonate.android.nativecore.ServiceBackend
import org.resonate.android.nativecore.ServiceRoles

class ServiceBackendsTest {
    private val nothingTurnedOff = emptyList<ServiceRoles>()
    private val streamOnly = ServiceRoles("tidal", stream = true, download = false)
    private val downloadOnly = ServiceRoles("hifi-api", stream = false, download = true)
    private val neither = ServiceRoles("subsonic", stream = false, download = false)
    private val both = ServiceRoles("monochrome", stream = true, download = true)

    @Test
    fun whatIsLeftOnIsReadBackAsItWasWritten() {
        val chosen = listOf(streamOnly, downloadOnly, neither)

        assertEquals("tidal=stream,hifi-api=download,subsonic=none", KeptServiceRoles.written(chosen))
        assertEquals(chosen, KeptServiceRoles.read(KeptServiceRoles.written(chosen)))
    }

    @Test
    fun aServiceWithEverythingOnIsNotKept() {
        assertEquals("", KeptServiceRoles.written(listOf(both)))
        assertEquals("tidal=stream", KeptServiceRoles.written(listOf(both, streamOnly)))
        assertEquals(nothingTurnedOff, KeptServiceRoles.read(""))
        assertEquals(nothingTurnedOff, KeptServiceRoles.read(null))
    }

    @Test
    fun aMalformedValueReadsAsEverythingOn() {
        listOf(
                "tidal",
                "tidal=",
                "=stream",
                "tidal=play",
                "tidal=stream=download",
                "tidal=stream,",
                "tidal=stream,subsonic",
                "tidal=stream,tidal=none",
                "Tidal radio=stream",
            )
            .forEach { assertEquals(it, nothingTurnedOff, KeptServiceRoles.read(it)) }
    }

    @Test
    fun turningARoleOffLeavesTheOtherAndTheOtherServicesAsTheyWere() {
        val first = nothingTurnedOff.turned("tidal", ServiceRole.DOWNLOAD, false)
        val second = first.turned("subsonic", ServiceRole.STREAM, false).turned("subsonic", ServiceRole.DOWNLOAD, false)

        assertEquals(listOf(streamOnly), first)
        assertEquals(listOf(streamOnly, neither), second)
    }

    @Test
    fun turningTheLastRoleBackOnForgetsTheService() {
        val chosen = listOf(streamOnly, neither)

        assertEquals(listOf(neither), chosen.turned("tidal", ServiceRole.DOWNLOAD, true))
        assertEquals(
            listOf(streamOnly, ServiceRoles("subsonic", stream = true, download = false)),
            chosen.turned("subsonic", ServiceRole.STREAM, true),
        )
        assertEquals(chosen, chosen.turned("monochrome", ServiceRole.STREAM, true))
    }

    @Test
    fun aServiceIsAskedOnlyAboutTheRolesItOffers() {
        val jellyfin =
            ServiceBackend(
                scheme = "jellyfin",
                title = "Jellyfin",
                offersStream = true,
                offersDownload = false,
                stream = true,
                download = false,
            )

        assertEquals(listOf(ServiceRole.STREAM), ServiceRole.entries.filter(jellyfin::offers))
        assertTrue(jellyfin.leavesOn(ServiceRole.STREAM))
        assertFalse(jellyfin.leavesOn(ServiceRole.DOWNLOAD))
    }

    private val tidal =
        ServiceBackend(
            scheme = "tidal",
            title = "TIDAL",
            offersStream = true,
            offersDownload = true,
            stream = true,
            download = false,
        )

    @Test
    fun aServiceIsUsedForOnlyWhatItOffers() {
        val streamsAlone = tidal.copy(offersDownload = false)

        assertEquals(ServiceUse.entries.toList(), tidal.uses)
        assertEquals(listOf(ServiceUse.STREAM, ServiceUse.NOTHING), streamsAlone.uses)
        assertEquals(ServiceUse.STREAM, tidal.use)
    }

    @Test
    fun choosingAUseTurnsBothRolesAndLeavesTheOtherServicesAsTheyWere() {
        val nothing = listOf(neither).used(tidal, ServiceUse.NOTHING)

        assertEquals(listOf(neither, ServiceRoles("tidal", stream = false, download = false)), nothing)
        assertEquals(listOf(neither), nothing.used(tidal, ServiceUse.STREAM_AND_DOWNLOAD))
        assertEquals(listOf(neither, downloadOnly.copy(scheme = "tidal")), nothing.used(tidal, ServiceUse.DOWNLOAD))
    }

    @Test
    fun aSongIsPlayedAndDownloadedUnlessItsServiceWasToldNotTo() {
        val services =
            listOf(
                ServedService("tidal", "TIDAL", true, plays = true, downloads = false),
                ServedService("subsonic", "Subsonic", true, plays = false, downloads = true),
            )

        assertTrue(services.playSongsOf("tidal:track/1"))
        assertFalse(services.downloadSongsOf("tidal:track/1"))
        assertFalse(services.playSongsOf("subsonic:album/1"))
        assertTrue(services.downloadSongsOf("subsonic:track/1"))
        assertTrue(services.playSongsOf("monochrome:track/1"))
        assertTrue(services.downloadSongsOf("monochrome:track/1"))
    }
}
