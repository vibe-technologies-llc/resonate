package org.resonate.android.lab

import androidx.compose.runtime.Composable
import androidx.compose.ui.res.stringResource
import org.resonate.android.R
import org.resonate.android.nativecore.HandedOff
import org.resonate.android.nativecore.ListeningParty
import org.resonate.android.nativecore.NewReleaseFound
import org.resonate.android.nativecore.PartyConnection
import org.resonate.android.nativecore.PartyFollowing
import org.resonate.android.nativecore.PartyHandingOver
import org.resonate.android.nativecore.PartyRequest
import org.resonate.android.nativecore.TogetherPerson
import org.resonate.android.ui.SyncActivity
import org.resonate.android.ui.shownArtist
import org.resonate.android.ui.shownTitle
import org.resonate.android.ui.together.InvitationLinkContent
import org.resonate.android.ui.together.PartyPage

val DEVICE_ACTIVITY_SCENES = listOf("playing-with-lyrics", "hebrew-rtl")

@Composable
fun PartyHostOnStage(scene: LabScene) {
    val guest = if (scene.rightToLeft) "נועה" else "Mira"
    val (song, request) = scene.library.take(2).mapIndexed { index, track ->
        PartyRequest(byteArrayOf(index.toByte()), track.shownTitle, track.shownArtist)
    }
    val party =
        ListeningParty(
            hosting = true,
            link = "https://sync.example/p/staged-room",
            connection = PartyConnection.HERE,
            people =
                listOf(
                    TogetherPerson(byteArrayOf(1), "", isMe = true, isHost = true),
                    TogetherPerson(byteArrayOf(2), guest, isMe = false, isHost = false),
                ),
            following = PartyFollowing.IN_STEP,
            song = song,
            requests = listOf(request),
            roundTripMs = null,
            apart = null,
            chat = emptyList(),
            handing = PartyHandingOver.Handing(guest),
            streamedBy = null,
        )
    PartyPage(party, Unpressed) { link ->
        InvitationLinkContent(
            stringResource(R.string.party_link_says),
            link,
            tag = "party",
            onCopy = {},
            onShare = {},
            qrAtFirst = true,
        )
    }
}

fun stagedNewReleases(scene: LabScene): List<NewReleaseFound> =
    listOf(
        NewReleaseFound(
            group = "staged-release",
            artist = scene.library.first().artist,
            title = if (scene.rightToLeft) "אור אחרון" else "After the Rain",
            kind = "Album",
            released = "Jun 14, 2024",
            covered = false,
        ),
    )

fun stagedHandoffs(): List<HandedOff> =
    listOf(HandedOff("desk", "Studio desktop", songs = 4u, playing = true))

@Composable
fun ScanAndSyncOnStage(scene: LabScene) =
    BannersOnStage(scene, scanning = true, activity = SyncActivity.Syncing)

@Composable
fun FetchingOnStage(scene: LabScene) =
    BannersOnStage(scene, activity = SyncActivity.Fetching(songs = 3, fraction = 0.6f))
