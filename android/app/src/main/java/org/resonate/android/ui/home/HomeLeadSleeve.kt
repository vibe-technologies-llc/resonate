package org.resonate.android.ui.home

import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.height
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.Pause
import androidx.compose.material.icons.rounded.PlayArrow
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.RectangleShape
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.unit.dp
import org.resonate.android.R
import org.resonate.android.ui.components.Artwork
import org.resonate.android.ui.components.Credit
import org.resonate.android.ui.components.CreditLine
import org.resonate.android.ui.components.PlaybackButtons
import org.resonate.android.ui.components.PrimaryAction
import org.resonate.android.ui.components.SleeveHeader
import org.resonate.android.ui.components.SongArtwork
import org.resonate.android.ui.components.rememberArtwork
import org.resonate.android.ui.components.rememberCover
import org.resonate.android.ui.library.LocalSleeveInset
import org.resonate.android.ui.shownArtist
import org.resonate.android.ui.shownTitle
import org.resonate.android.ui.theme.rememberSeedOf

@Composable
fun rememberLeadSeed(lead: HomeLead?): Color? {
    val picture =
        when (lead) {
            is HomeLead.Loaded -> rememberCover(lead.track, SEED_EDGE)
            is HomeLead.HeardLast -> rememberArtwork(lead.album.cover, 0u, SEED_EDGE)
            null -> null
        }
    return rememberSeedOf(picture)
}

@Composable
fun HomeLeadSleeve(lead: HomeLead, presses: HomePresses) {
    when (lead) {
        is HomeLead.Loaded -> LoadedLead(lead, presses)
        is HomeLead.HeardLast -> HeardLastLead(lead.album, presses)
    }
}

@Composable
private fun LoadedLead(lead: HomeLead.Loaded, presses: HomePresses) {
    val track = lead.track
    SleeveHeader(
        title = track.shownTitle,
        cover = { side -> Artwork(track, side, shape = RectangleShape) },
        modifier = Modifier.testTag("home-lead"),
        topInset = LocalSleeveInset.current,
        eyebrow = stringResource(if (lead.sounding) R.string.home_lead_playing else R.string.home_lead_waiting),
        onTitle = presses::openPlayer,
        onTitleLabel = stringResource(R.string.home_lead_open),
    ) {
        CreditLine(Credit(track.shownArtist))
        Spacer(Modifier.height(ABOVE_THE_BUTTON))
        PrimaryAction(
            icon = if (lead.sounding) Icons.Rounded.Pause else Icons.Rounded.PlayArrow,
            label = stringResource(if (lead.sounding) R.string.player_pause else R.string.home_lead_resume),
            onClick = presses::toggle,
            modifier = Modifier.testTag("home-resume"),
        )
    }
}

@Composable
private fun HeardLastLead(album: HeardAlbum, presses: HomePresses) {
    SleeveHeader(
        title = album.title,
        cover = { side -> SongArtwork(album.cover, side, shape = RectangleShape) },
        modifier = Modifier.testTag("home-lead"),
        topInset = LocalSleeveInset.current,
        eyebrow = stringResource(R.string.home_lead_last),
        onTitle = { presses.open(album.screen) },
    ) {
        if (album.artist.isNotBlank()) CreditLine(Credit(album.artist))
        Spacer(Modifier.height(ABOVE_THE_BUTTON))
        PlaybackButtons(
            onPlay = { presses.playHeard(album, shuffled = false) },
            onShuffle = { presses.playHeard(album, shuffled = true) },
        )
    }
}

private val ABOVE_THE_BUTTON = 14.dp

private const val SEED_EDGE = 96
