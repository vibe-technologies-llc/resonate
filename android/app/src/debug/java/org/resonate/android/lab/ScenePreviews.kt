package org.resonate.android.lab

import android.content.res.Configuration.UI_MODE_NIGHT_YES
import androidx.compose.foundation.isSystemInDarkTheme
import androidx.compose.runtime.Composable
import androidx.compose.runtime.remember
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.tooling.preview.Preview
import androidx.compose.ui.tooling.preview.PreviewParameter
import androidx.compose.ui.tooling.preview.PreviewParameterProvider
import org.resonate.android.ui.search.LibraryScope

class LabSceneNames : PreviewParameterProvider<String> {
    override val values = LabScene.NAMES.asSequence()
}

class LyricsSceneNames : PreviewParameterProvider<String> {
    override val values = sequenceOf("playing-with-lyrics", "hebrew-rtl")
}

class MiniPlayerSceneNames : PreviewParameterProvider<String> {
    override val values = LabScene.NAMES.asSequence().filterNot { it == "empty" }
}

class CollectionPageSceneNames : PreviewParameterProvider<String> {
    override val values = COLLECTION_PAGE_SCENES.asSequence()
}

class SettingsSceneNames : PreviewParameterProvider<String> {
    override val values = SETTINGS_SCENES.asSequence()
}

class SearchResultSceneNames : PreviewParameterProvider<String> {
    override val values = SEARCH_RESULT_SCENES.asSequence()
}

class BannerSceneNames : PreviewParameterProvider<String> {
    override val values = BANNER_SCENES.asSequence()
}

class WantedSceneNames : PreviewParameterProvider<String> {
    override val values = WANTED_SCENES.asSequence()
}

class PartySceneNames : PreviewParameterProvider<String> {
    override val values = PARTY_SCENES.asSequence()
}

@Composable
private fun OnStage(name: String, screen: @Composable (LabScene) -> Unit) {
    val context = LocalContext.current
    val scene = remember(context, name) { LabScene.read(context, name) }
    Staged(scene, isSystemInDarkTheme()) { screen(scene) }
}

@Preview(widthDp = 360, heightDp = 760)
@Preview(widthDp = 360, heightDp = 760, uiMode = UI_MODE_NIGHT_YES)
@Composable
private fun NowPlayingPreview(@PreviewParameter(LabSceneNames::class) scene: String) {
    OnStage(scene) { NowPlayingOnStage(it) }
}

@Preview(widthDp = 360, heightDp = 760)
@Preview(widthDp = 360, heightDp = 760, uiMode = UI_MODE_NIGHT_YES)
@Composable
private fun LyricsPreview(@PreviewParameter(LyricsSceneNames::class) scene: String) {
    OnStage(scene) { NowPlayingOnStage(it, showLyrics = true) }
}

@Preview(widthDp = 360, heightDp = 760)
@Preview(widthDp = 360, heightDp = 760, uiMode = UI_MODE_NIGHT_YES)
@Composable
private fun MiniPlayerPreview(@PreviewParameter(MiniPlayerSceneNames::class) scene: String) {
    OnStage(scene) { MiniPlayerOnStage(it) }
}

@Preview(widthDp = 360, heightDp = 760)
@Preview(widthDp = 360, heightDp = 760, uiMode = UI_MODE_NIGHT_YES)
@Composable
private fun LibraryPreview(@PreviewParameter(LabSceneNames::class) scene: String) {
    OnStage(scene) { LibraryOnStage(it) }
}

@Preview(widthDp = 360, heightDp = 760)
@Preview(widthDp = 360, heightDp = 760, uiMode = UI_MODE_NIGHT_YES)
@Composable
private fun AlbumsPreview(@PreviewParameter(LabSceneNames::class) scene: String) {
    OnStage(scene) { AlbumsOnStage(it) }
}

@Preview(widthDp = 360, heightDp = 760)
@Preview(widthDp = 360, heightDp = 760, uiMode = UI_MODE_NIGHT_YES)
@Composable
private fun ArtistsPreview(@PreviewParameter(LabSceneNames::class) scene: String) {
    OnStage(scene) { ArtistsOnStage(it) }
}

@Preview(widthDp = 360, heightDp = 760)
@Preview(widthDp = 360, heightDp = 760, uiMode = UI_MODE_NIGHT_YES)
@Composable
private fun PlaylistsPreview(@PreviewParameter(LabSceneNames::class) scene: String) {
    OnStage(scene) { PlaylistsOnStage(it) }
}

@Preview(widthDp = 360, heightDp = 760)
@Preview(widthDp = 360, heightDp = 760, uiMode = UI_MODE_NIGHT_YES)
@Composable
private fun AlbumPreview(@PreviewParameter(CollectionPageSceneNames::class) scene: String) {
    OnStage(scene) { AlbumOnStage(it) }
}

@Preview(widthDp = 360, heightDp = 760)
@Preview(widthDp = 360, heightDp = 760, uiMode = UI_MODE_NIGHT_YES)
@Composable
private fun ArtistPreview(@PreviewParameter(CollectionPageSceneNames::class) scene: String) {
    OnStage(scene) { ArtistOnStage(it) }
}

@Preview(widthDp = 360, heightDp = 760)
@Preview(widthDp = 360, heightDp = 760, uiMode = UI_MODE_NIGHT_YES)
@Composable
private fun PlaylistPreview(@PreviewParameter(CollectionPageSceneNames::class) scene: String) {
    OnStage(scene) { PlaylistOnStage(it) }
}

@Preview(widthDp = 360, heightDp = 760)
@Preview(widthDp = 360, heightDp = 760, uiMode = UI_MODE_NIGHT_YES)
@Composable
private fun SettingsPreview(@PreviewParameter(SettingsSceneNames::class) scene: String) {
    OnStage(scene) { SettingsOnStage(it) }
}

@Preview(widthDp = 360, heightDp = 760)
@Preview(widthDp = 360, heightDp = 760, uiMode = UI_MODE_NIGHT_YES)
@Composable
private fun HomePreview(@PreviewParameter(LabSceneNames::class) scene: String) {
    OnStage(scene) { HomeOnStage(it) }
}

@Preview(widthDp = 360, heightDp = 760)
@Preview(widthDp = 360, heightDp = 760, uiMode = UI_MODE_NIGHT_YES)
@Composable
private fun AppearancePreview(@PreviewParameter(SettingsSceneNames::class) scene: String) {
    OnStage(scene) { AppearanceOnStage() }
}

@Preview(widthDp = 360, heightDp = 760)
@Preview(widthDp = 360, heightDp = 760, uiMode = UI_MODE_NIGHT_YES)
@Composable
private fun PlaybackPreview(@PreviewParameter(SettingsSceneNames::class) scene: String) {
    OnStage(scene) { PlaybackOnStage(it) }
}

@Preview(widthDp = 360, heightDp = 760)
@Preview(widthDp = 360, heightDp = 760, uiMode = UI_MODE_NIGHT_YES)
@Composable
private fun ProcessingPreview(@PreviewParameter(SettingsSceneNames::class) scene: String) {
    OnStage(scene) { ProcessingOnStage(it) }
}

@Preview(widthDp = 360, heightDp = 760)
@Preview(widthDp = 360, heightDp = 760, uiMode = UI_MODE_NIGHT_YES)
@Composable
private fun OutputPreview(@PreviewParameter(SettingsSceneNames::class) scene: String) {
    OnStage(scene) { OutputOnStage(it) }
}

@Preview(widthDp = 360, heightDp = 760)
@Preview(widthDp = 360, heightDp = 760, uiMode = UI_MODE_NIGHT_YES)
@Composable
private fun QueuePreview(@PreviewParameter(LabSceneNames::class) scene: String) {
    OnStage(scene) { QueueOnStage(it) }
}

@Preview(widthDp = 360, heightDp = 760)
@Preview(widthDp = 360, heightDp = 760, uiMode = UI_MODE_NIGHT_YES)
@Composable
private fun ZonesPreview(@PreviewParameter(LabSceneNames::class) scene: String) {
    OnStage(scene) { ZonesOnStage(it) }
}

@Preview(widthDp = 360, heightDp = 760)
@Preview(widthDp = 360, heightDp = 760, uiMode = UI_MODE_NIGHT_YES)
@Composable
private fun SpeedPreview(@PreviewParameter(LabSceneNames::class) scene: String) {
    OnStage(scene) { SpeedOnStage(it) }
}

@Preview(widthDp = 360, heightDp = 760)
@Preview(widthDp = 360, heightDp = 760, uiMode = UI_MODE_NIGHT_YES)
@Composable
private fun MarksPreview(@PreviewParameter(LabSceneNames::class) scene: String) {
    OnStage(scene) { MarksOnStage(it) }
}

@Preview(widthDp = 360, heightDp = 760)
@Preview(widthDp = 360, heightDp = 760, uiMode = UI_MODE_NIGHT_YES)
@Composable
private fun SignalPathPreview(@PreviewParameter(LabSceneNames::class) scene: String) {
    OnStage(scene) { SignalPathOnStage(it) }
}

@Preview(widthDp = 360, heightDp = 760)
@Preview(widthDp = 360, heightDp = 760, uiMode = UI_MODE_NIGHT_YES)
@Composable
private fun SearchPreview(@PreviewParameter(LabSceneNames::class) scene: String) {
    OnStage(scene) { SearchOnStage(it) }
}

@Preview(widthDp = 360, heightDp = 760)
@Preview(widthDp = 360, heightDp = 760, uiMode = UI_MODE_NIGHT_YES)
@Composable
private fun SearchSongsPreview(@PreviewParameter(SearchResultSceneNames::class) scene: String) {
    OnStage(scene) { SearchOnStage(it, LibraryScope.SONGS) }
}

@Preview(widthDp = 360, heightDp = 760)
@Preview(widthDp = 360, heightDp = 760, uiMode = UI_MODE_NIGHT_YES)
@Composable
private fun SearchAlbumsPreview(@PreviewParameter(SearchResultSceneNames::class) scene: String) {
    OnStage(scene) { SearchOnStage(it, LibraryScope.ALBUMS) }
}

@Preview(widthDp = 360, heightDp = 760)
@Preview(widthDp = 360, heightDp = 760, uiMode = UI_MODE_NIGHT_YES)
@Composable
private fun SearchArtistsPreview(@PreviewParameter(SearchResultSceneNames::class) scene: String) {
    OnStage(scene) { SearchOnStage(it, LibraryScope.ARTISTS) }
}

@Preview(widthDp = 360, heightDp = 760)
@Preview(widthDp = 360, heightDp = 760, uiMode = UI_MODE_NIGHT_YES)
@Composable
private fun SearchOnlinePreview(@PreviewParameter(SearchResultSceneNames::class) scene: String) {
    OnStage(scene) { OnlineSearchOnStage(it) }
}

@Preview(widthDp = 360, heightDp = 760)
@Preview(widthDp = 360, heightDp = 760, uiMode = UI_MODE_NIGHT_YES)
@Composable
private fun BannersPreview(@PreviewParameter(BannerSceneNames::class) scene: String) {
    OnStage(scene) { BannersOnStage(it) }
}

@Preview(widthDp = 360, heightDp = 760)
@Preview(widthDp = 360, heightDp = 760, uiMode = UI_MODE_NIGHT_YES)
@Composable
private fun PartyPreview(@PreviewParameter(PartySceneNames::class) scene: String) {
    OnStage(scene) { PartyOnStage(it) }
}

@Preview(widthDp = 360, heightDp = 760)
@Preview(widthDp = 360, heightDp = 760, uiMode = UI_MODE_NIGHT_YES)
@Composable
private fun EqualiserPreview(@PreviewParameter(SettingsSceneNames::class) scene: String) {
    OnStage(scene) { EqualiserOnStage(it) }
}

@Preview(widthDp = 360, heightDp = 760)
@Preview(widthDp = 360, heightDp = 760, uiMode = UI_MODE_NIGHT_YES)
@Composable
private fun HeadphoneCorrectionPreview(@PreviewParameter(SettingsSceneNames::class) scene: String) {
    OnStage(scene) { HeadphoneCorrectionOnStage(it) }
}

@Preview(widthDp = 360, heightDp = 760)
@Preview(widthDp = 360, heightDp = 760, uiMode = UI_MODE_NIGHT_YES)
@Composable
private fun OutputCurvesPreview(@PreviewParameter(SettingsSceneNames::class) scene: String) {
    OnStage(scene) { OutputCurvesOnStage() }
}

@Preview(widthDp = 360, heightDp = 760)
@Preview(widthDp = 360, heightDp = 760, uiMode = UI_MODE_NIGHT_YES)
@Composable
private fun ListeningTestPreview(@PreviewParameter(SettingsSceneNames::class) scene: String) {
    OnStage(scene) { ListeningTestOnStage(it) }
}

@Preview(widthDp = 360, heightDp = 760)
@Preview(widthDp = 360, heightDp = 760, uiMode = UI_MODE_NIGHT_YES)
@Composable
private fun ListeningRunPreview(@PreviewParameter(SettingsSceneNames::class) scene: String) {
    OnStage(scene) { ListeningRunOnStage(it) }
}

@Preview(widthDp = 360, heightDp = 760)
@Preview(widthDp = 360, heightDp = 760, uiMode = UI_MODE_NIGHT_YES)
@Composable
private fun MeasurementPreview(@PreviewParameter(SettingsSceneNames::class) scene: String) {
    OnStage(scene) { MeasurementOnStage(it) }
}

@Preview(widthDp = 360, heightDp = 760)
@Preview(widthDp = 360, heightDp = 760, uiMode = UI_MODE_NIGHT_YES)
@Composable
private fun RoomCorrectionPreview(@PreviewParameter(SettingsSceneNames::class) scene: String) {
    OnStage(scene) { RoomCorrectionOnStage(it) }
}

@Preview(widthDp = 360, heightDp = 760)
@Preview(widthDp = 360, heightDp = 760, uiMode = UI_MODE_NIGHT_YES)
@Composable
private fun FoldersPreview(@PreviewParameter(SettingsSceneNames::class) scene: String) {
    OnStage(scene) { FoldersOnStage(it) }
}

@Preview(widthDp = 360, heightDp = 760)
@Preview(widthDp = 360, heightDp = 760, uiMode = UI_MODE_NIGHT_YES)
@Composable
private fun LibraryToolsPreview(@PreviewParameter(SettingsSceneNames::class) scene: String) {
    OnStage(scene) { LibraryToolsOnStage(it) }
}

@Preview(widthDp = 360, heightDp = 760)
@Preview(widthDp = 360, heightDp = 760, uiMode = UI_MODE_NIGHT_YES)
@Composable
private fun StatisticsPreview(@PreviewParameter(SettingsSceneNames::class) scene: String) {
    OnStage(scene) { StatisticsOnStage(it) }
}

@Preview(widthDp = 360, heightDp = 760)
@Preview(widthDp = 360, heightDp = 760, uiMode = UI_MODE_NIGHT_YES)
@Composable
private fun SuggestionsPreview(@PreviewParameter(SettingsSceneNames::class) scene: String) {
    OnStage(scene) { SuggestionsOnStage(it) }
}

@Preview(widthDp = 360, heightDp = 760)
@Preview(widthDp = 360, heightDp = 760, uiMode = UI_MODE_NIGHT_YES)
@Composable
private fun WantedPreview(@PreviewParameter(WantedSceneNames::class) scene: String) {
    OnStage(scene) { WantedOnStage(it) }
}

@Preview(widthDp = 360, heightDp = 760)
@Preview(widthDp = 360, heightDp = 760, uiMode = UI_MODE_NIGHT_YES)
@Composable
private fun StoragePreview(@PreviewParameter(SettingsSceneNames::class) scene: String) {
    OnStage(scene) { StorageOnStage(it) }
}

@Preview(widthDp = 360, heightDp = 760)
@Preview(widthDp = 360, heightDp = 760, uiMode = UI_MODE_NIGHT_YES)
@Composable
private fun MusicbrainzCopyPreview(@PreviewParameter(SettingsSceneNames::class) scene: String) {
    OnStage(scene) { MusicbrainzCopyOnStage(it) }
}

@Preview(widthDp = 360, heightDp = 760)
@Preview(widthDp = 360, heightDp = 760, uiMode = UI_MODE_NIGHT_YES)
@Composable
private fun ProvidersPreview(@PreviewParameter(SettingsSceneNames::class) scene: String) {
    OnStage(scene) { ProvidersOnStage(it) }
}

@Preview(widthDp = 360, heightDp = 760)
@Preview(widthDp = 360, heightDp = 760, uiMode = UI_MODE_NIGHT_YES)
@Composable
private fun ProviderAccountPreview(@PreviewParameter(SettingsSceneNames::class) scene: String) {
    OnStage(scene) { ProviderAccountOnStage(it) }
}

@Preview(widthDp = 360, heightDp = 760)
@Preview(widthDp = 360, heightDp = 760, uiMode = UI_MODE_NIGHT_YES)
@Composable
private fun ServerPreview(@PreviewParameter(SettingsSceneNames::class) scene: String) {
    OnStage(scene) { ServerOnStage(it) }
}

@Preview(widthDp = 360, heightDp = 760)
@Preview(widthDp = 360, heightDp = 760, uiMode = UI_MODE_NIGHT_YES)
@Composable
private fun ScrobblingPreview(@PreviewParameter(SettingsSceneNames::class) scene: String) {
    OnStage(scene) { ScrobblingOnStage(it) }
}

@Preview(widthDp = 360, heightDp = 760)
@Preview(widthDp = 360, heightDp = 760, uiMode = UI_MODE_NIGHT_YES)
@Composable
private fun SpotifyPreview(@PreviewParameter(SettingsSceneNames::class) scene: String) {
    OnStage(scene) { SpotifyOnStage(it) }
}

@Preview(widthDp = 360, heightDp = 760)
@Preview(widthDp = 360, heightDp = 760, uiMode = UI_MODE_NIGHT_YES)
@Composable
private fun SyncPreview(@PreviewParameter(SettingsSceneNames::class) scene: String) {
    OnStage(scene) { SyncOnStage(it) }
}


class SongPageSceneNames : PreviewParameterProvider<String> {
    override val values = SONG_PAGE_SCENES.asSequence()
}

@Preview(widthDp = 360, heightDp = 760)
@Preview(widthDp = 360, heightDp = 760, uiMode = UI_MODE_NIGHT_YES)
@Composable
private fun FavouritesPreview(@PreviewParameter(SongPageSceneNames::class) scene: String) {
    OnStage(scene) { FavouritesOnStage(it) }
}

@Preview(widthDp = 360, heightDp = 760)
@Preview(widthDp = 360, heightDp = 760, uiMode = UI_MODE_NIGHT_YES)
@Composable
private fun MixPreview(@PreviewParameter(SongPageSceneNames::class) scene: String) {
    OnStage(scene) { MixOnStage(it) }
}

@Preview(widthDp = 360, heightDp = 760)
@Preview(widthDp = 360, heightDp = 760, uiMode = UI_MODE_NIGHT_YES)
@Composable
private fun DetailsPreview(@PreviewParameter(SongPageSceneNames::class) scene: String) {
    OnStage(scene) { DetailsOnStage(it) }
}

@Preview(widthDp = 360, heightDp = 760)
@Preview(widthDp = 360, heightDp = 760, uiMode = UI_MODE_NIGHT_YES)
@Composable
private fun AnalysisPreview(@PreviewParameter(SongPageSceneNames::class) scene: String) {
    OnStage(scene) { AnalysisOnStage(it) }
}

@Preview(widthDp = 360, heightDp = 760)
@Preview(widthDp = 360, heightDp = 760, uiMode = UI_MODE_NIGHT_YES)
@Composable
private fun VisualizerPreview(@PreviewParameter(SongPageSceneNames::class) scene: String) {
    OnStage(scene) { VisualizerOnStage(it) }
}

@Preview(widthDp = 360, heightDp = 760)
@Preview(widthDp = 360, heightDp = 760, uiMode = UI_MODE_NIGHT_YES)
@Composable
private fun WelcomePreview(@PreviewParameter(SongPageSceneNames::class) scene: String) {
    OnStage(scene) { WelcomeOnStage(it) }
}

class WrappedSceneNames : PreviewParameterProvider<String> {
    override val values = WRAPPED_SCENES.asSequence()
}

@Preview(widthDp = 360, heightDp = 760)
@Preview(widthDp = 360, heightDp = 760, uiMode = UI_MODE_NIGHT_YES)
@Composable
private fun IdenticalSongsPreview(@PreviewParameter(SongPageSceneNames::class) scene: String) {
    OnStage(scene) { IdenticalSongsOnStage(it) }
}

@Preview(widthDp = 360, heightDp = 760)
@Preview(widthDp = 360, heightDp = 760, uiMode = UI_MODE_NIGHT_YES)
@Composable
private fun OrganisePreview(@PreviewParameter(SongPageSceneNames::class) scene: String) {
    OnStage(scene) { OrganiseOnStage(it) }
}

@Preview(widthDp = 360, heightDp = 760)
@Preview(widthDp = 360, heightDp = 760, uiMode = UI_MODE_NIGHT_YES)
@Composable
private fun WrappedPreview(@PreviewParameter(WrappedSceneNames::class) scene: String) {
    OnStage(scene) { WrappedOnStage(it) }
}

class DeviceActivitySceneNames : PreviewParameterProvider<String> {
    override val values = DEVICE_ACTIVITY_SCENES.asSequence()
}

@Preview(widthDp = 360, heightDp = 760)
@Preview(widthDp = 360, heightDp = 760, uiMode = UI_MODE_NIGHT_YES)
@Composable
private fun PartyHostPreview(@PreviewParameter(DeviceActivitySceneNames::class) scene: String) {
    OnStage(scene) { PartyHostOnStage(it) }
}

@Preview(widthDp = 360, heightDp = 760)
@Preview(widthDp = 360, heightDp = 760, uiMode = UI_MODE_NIGHT_YES)
@Composable
private fun HomeDevicesAndReleasesPreview(@PreviewParameter(DeviceActivitySceneNames::class) scene: String) {
    OnStage(scene) { HomeOnStage(it, withReleasesAndDevices = true) }
}

@Preview(widthDp = 360, heightDp = 760)
@Preview(widthDp = 360, heightDp = 760, uiMode = UI_MODE_NIGHT_YES)
@Composable
private fun ScanAndSyncPreview(@PreviewParameter(DeviceActivitySceneNames::class) scene: String) {
    OnStage(scene) { ScanAndSyncOnStage(it) }
}

@Preview(widthDp = 360, heightDp = 760)
@Preview(widthDp = 360, heightDp = 760, uiMode = UI_MODE_NIGHT_YES)
@Composable
private fun FetchingPreview(@PreviewParameter(DeviceActivitySceneNames::class) scene: String) {
    OnStage(scene) { FetchingOnStage(it) }
}

@Preview(widthDp = 360, heightDp = 760)
@Preview(widthDp = 360, heightDp = 760, uiMode = UI_MODE_NIGHT_YES)
@Composable
private fun ExplorePlaylistPreview(@PreviewParameter(SongPageSceneNames::class) scene: String) {
    OnStage(scene) { ExplorePlaylistOnStage(it) }
}

@Preview(widthDp = 360, heightDp = 760)
@Preview(widthDp = 360, heightDp = 760, uiMode = UI_MODE_NIGHT_YES)
@Composable
private fun SyncDevicePreview(@PreviewParameter(SongPageSceneNames::class) scene: String) {
    OnStage(scene) { SyncDeviceOnStage(it) }
}

@Preview(widthDp = 360, heightDp = 760)
@Preview(widthDp = 360, heightDp = 760, uiMode = UI_MODE_NIGHT_YES)
@Composable
private fun ServedArtistPreview(@PreviewParameter(SongPageSceneNames::class) scene: String) {
    OnStage(scene) { ServedArtistOnStage(it) }
}

@Preview(widthDp = 360, heightDp = 760)
@Preview(widthDp = 360, heightDp = 760, uiMode = UI_MODE_NIGHT_YES)
@Composable
private fun ServedAlbumPreview(@PreviewParameter(SongPageSceneNames::class) scene: String) {
    OnStage(scene) { ServedAlbumOnStage(it) }
}

@Preview(widthDp = 360, heightDp = 760)
@Preview(widthDp = 360, heightDp = 760, uiMode = UI_MODE_NIGHT_YES)
@Composable
private fun SongLyricsPreview(@PreviewParameter(LyricsSceneNames::class) scene: String) {
    OnStage(scene) { SongLyricsOnStage(it) }
}

@Preview(widthDp = 360, heightDp = 760)
@Preview(widthDp = 360, heightDp = 760, uiMode = UI_MODE_NIGHT_YES)
@Composable
private fun OnlineResultsPreview(@PreviewParameter(SearchResultSceneNames::class) scene: String) {
    OnStage(scene) { OnlineResultsOnStage(it) }
}

class ServicePages : PreviewParameterProvider<ServicePage> {
    override val values = ServicePage.entries.asSequence()
}

@Preview(widthDp = 360, heightDp = 760)
@Preview(widthDp = 360, heightDp = 760, uiMode = UI_MODE_NIGHT_YES)
@Composable
private fun ServicePreview(@PreviewParameter(ServicePages::class) page: ServicePage) {
    OnStage("playing-with-lyrics") { page.draw(it) }
}

@Preview(widthDp = 360, heightDp = 760)
@Preview(widthDp = 360, heightDp = 760, uiMode = UI_MODE_NIGHT_YES)
@Composable
private fun HebrewServicePreview(@PreviewParameter(ServicePages::class) page: ServicePage) {
    OnStage("hebrew-rtl") { page.draw(it) }
}
