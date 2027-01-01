package org.resonate.android.ui.navigation

import androidx.compose.runtime.Composable
import org.resonate.android.ui.equaliser.EqualiserScreen
import org.resonate.android.ui.equaliser.HeadphoneCorrectionScreen
import org.resonate.android.ui.equaliser.ListeningTestScreen
import org.resonate.android.ui.equaliser.MeasurementScreen
import org.resonate.android.ui.equaliser.OutputCurvesScreen
import org.resonate.android.ui.equaliser.RoomCorrectionScreen
import org.resonate.android.ui.home.HomeScreen
import org.resonate.android.ui.library.AlbumScreen
import org.resonate.android.ui.library.ArtistScreen
import org.resonate.android.ui.library.ExplorePlaylistScreen
import org.resonate.android.ui.library.FavouritesScreen
import org.resonate.android.ui.library.LibraryScreen
import org.resonate.android.ui.library.MixScreen
import org.resonate.android.ui.library.PlaylistScreen
import org.resonate.android.ui.library.SuggestedScreen
import org.resonate.android.ui.search.SearchScreen
import org.resonate.android.ui.search.WantedScreen
import org.resonate.android.ui.server.RadioScreen
import org.resonate.android.ui.server.ServedAlbumScreen
import org.resonate.android.ui.server.StationScreen
import org.resonate.android.ui.server.ServedArtistScreen
import org.resonate.android.ui.server.ServerScreen
import org.resonate.android.ui.settings.AppearanceScreen
import org.resonate.android.ui.settings.FoldersScreen
import org.resonate.android.ui.settings.MusicbrainzCopyScreen
import org.resonate.android.ui.settings.IdenticalSongsScreen
import org.resonate.android.ui.settings.LibraryToolsScreen
import org.resonate.android.ui.settings.OrganiseScreen
import org.resonate.android.ui.settings.OutputScreen
import org.resonate.android.ui.settings.PlaybackScreen
import org.resonate.android.ui.settings.ProcessingScreen
import org.resonate.android.ui.settings.ProviderAccountScreen
import org.resonate.android.ui.settings.ProvidersScreen
import org.resonate.android.ui.settings.ScrobblingScreen
import org.resonate.android.ui.settings.SearchingScreen
import org.resonate.android.ui.settings.SettingsScreen
import org.resonate.android.ui.settings.SpotifyScreen
import org.resonate.android.ui.settings.StatisticsScreen
import org.resonate.android.ui.settings.StorageScreen
import org.resonate.android.ui.settings.SuggestionsScreen
import org.resonate.android.ui.settings.SyncDeviceScreen
import org.resonate.android.ui.settings.SyncScreen
import org.resonate.android.ui.together.PartyScreen
import org.resonate.android.ui.tools.AnalysisScreen
import org.resonate.android.ui.tools.DetailsScreen
import org.resonate.android.ui.tools.LyricsScreen
import org.resonate.android.ui.tools.VisualizerScreen
import org.resonate.android.ui.welcome.WelcomeTour

@Composable
fun ScreenContent(screen: Screen) {
    when (screen) {
        Screen.Home -> HomeScreen()
        Screen.Library -> LibraryScreen()
        Screen.Search -> SearchScreen()
        Screen.Settings -> SettingsScreen()
        is Screen.Album -> AlbumScreen(screen)
        is Screen.Artist -> ArtistScreen(screen)
        is Screen.Playlist -> PlaylistScreen(screen)
        Screen.Favourites -> FavouritesScreen()
        is Screen.Mix -> MixScreen(screen.mix)
        is Screen.Suggested -> SuggestedScreen(screen)
        is Screen.Lyrics -> LyricsScreen(screen.track)
        is Screen.Analysis -> AnalysisScreen(screen.track)
        is Screen.Details -> DetailsScreen(screen.track)
        Screen.Visualizer -> VisualizerScreen()
        Screen.Equaliser -> EqualiserScreen()
        Screen.HeadphoneCorrection -> HeadphoneCorrectionScreen()
        Screen.Measurement -> MeasurementScreen()
        Screen.RoomCorrection -> RoomCorrectionScreen()
        Screen.ListeningTest -> ListeningTestScreen()
        Screen.OutputCurves -> OutputCurvesScreen()
        Screen.Processing -> ProcessingScreen()
        Screen.Output -> OutputScreen()
        Screen.Playback -> PlaybackScreen()
        Screen.Folders -> FoldersScreen()
        is Screen.Organise -> OrganiseScreen(screen.folder)
        Screen.LibraryTools -> LibraryToolsScreen()
        Screen.Statistics -> StatisticsScreen()
        Screen.Suggestions -> SuggestionsScreen()
        is Screen.ExplorePlaylist -> ExplorePlaylistScreen(screen)
        Screen.IdenticalSongs -> IdenticalSongsScreen()
        Screen.Wanted -> WantedScreen()
        Screen.Storage -> StorageScreen()
        Screen.MusicbrainzCopy -> MusicbrainzCopyScreen()
        Screen.Providers -> ProvidersScreen()
        is Screen.ProviderAccount -> ProviderAccountScreen(screen)
        Screen.Searching -> SearchingScreen()
        Screen.Scrobbling -> ScrobblingScreen()
        Screen.Spotify -> SpotifyScreen()
        Screen.Sync -> SyncScreen()
        is Screen.SyncDevice -> SyncDeviceScreen(screen.id)
        Screen.Party -> PartyScreen()
        Screen.Appearance -> AppearanceScreen()
        Screen.Welcome -> WelcomeTour()
        Screen.Server -> ServerScreen()
        is Screen.ServedArtist -> ServedArtistScreen(screen)
        is Screen.ServedAlbum -> ServedAlbumScreen(screen)
        is Screen.Radio -> RadioScreen(screen)
        is Screen.Station -> StationScreen(screen)
    }
}
