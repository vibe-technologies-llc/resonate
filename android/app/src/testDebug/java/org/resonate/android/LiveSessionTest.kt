package org.resonate.android

import android.app.Application
import androidx.media3.common.C
import androidx.media3.common.Player
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.resonate.android.nativecore.Transport
import org.resonate.android.ui.player.Playing
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import org.resonate.android.ui.Repeat

@RunWith(RobolectricTestRunner::class)
@Config(sdk = [36], application = Application::class)
class LiveSessionTest {
    private val channel = heardTrack("apple-music:station/1", title = "Kestrel One", live = true)
    private val song = heardTrack("apple-music:track/1", title = "Sing", artist = "Kestrel", durationMs = 215_000uL)

    @Test
    fun aLiveChannelOffersNeitherASeekNorASpeed() {
        val live = commandsHeardHere(heardSnapshot(Transport.PLAYING, channel, live = true, seekable = false))
        val stored = commandsHeardHere(heardSnapshot(Transport.PLAYING, song))

        assertFalse(live.contains(Player.COMMAND_SEEK_IN_CURRENT_MEDIA_ITEM))
        assertFalse(live.contains(Player.COMMAND_SET_SPEED_AND_PITCH))
        assertTrue(live.contains(Player.COMMAND_PLAY_PAUSE))
        assertTrue(live.contains(Player.COMMAND_SEEK_TO_NEXT))

        assertTrue(stored.contains(Player.COMMAND_SEEK_IN_CURRENT_MEDIA_ITEM))
        assertTrue(stored.contains(Player.COMMAND_SET_SPEED_AND_PITCH))
    }

    @Test
    fun aSongThatCannotBeSoughtKeepsItsSpeed() {
        val commands = commandsHeardHere(heardSnapshot(Transport.PLAYING, song, seekable = false))

        assertFalse(commands.contains(Player.COMMAND_SEEK_IN_CURRENT_MEDIA_ITEM))
        assertTrue(commands.contains(Player.COMMAND_SET_SPEED_AND_PITCH))
    }

    @Test
    fun aPausedLiveChannelStaysInTheSessionAndAStoppedSongLeavesIt() {
        val paused = heardSnapshot(Transport.STOPPED, channel, live = true, seekable = false)

        assertEquals(Player.STATE_READY, playbackStateOf(paused))
        assertEquals(Player.STATE_IDLE, playbackStateOf(paused.copy(current = null)))
        assertEquals(Player.STATE_IDLE, playbackStateOf(heardSnapshot(Transport.STOPPED, song)))
        assertEquals(Player.STATE_BUFFERING, playbackStateOf(heardSnapshot(Transport.LOADING, channel, live = true)))
    }

    @Test
    fun theSessionsItemOfALiveChannelHasNoLengthAndSaysItIsLive() {
        val live = channel.itemData(English)
        val stored = song.itemData(English)

        assertTrue(live.isDynamic)
        assertFalse(live.isSeekable)
        assertEquals(C.TIME_UNSET, live.durationUs)
        assertEquals("Live", live.mediaItem.mediaMetadata.artist.toString())
        assertEquals(
            "Live · Kestrel",
            channel.copy(artist = "Kestrel").itemData(English).mediaItem.mediaMetadata.artist.toString(),
        )

        assertTrue(stored.isSeekable)
        assertEquals(215_000_000L, stored.durationUs)
        assertEquals("Kestrel", stored.mediaItem.mediaMetadata.artist.toString())
    }

    @Test
    fun thePlayersSeekKeysHaveNowhereToGoInALiveChannel() {
        val playing = Playing(song, Transport.PLAYING, 215_000L, 1f, false, Repeat.entries.first(), null, 0)

        assertEquals(215_000L, playing.seekableMs)
        assertEquals(0L, playing.copy(live = true).seekableMs)
        assertEquals(0L, playing.copy(seekable = false).seekableMs)
    }
}
