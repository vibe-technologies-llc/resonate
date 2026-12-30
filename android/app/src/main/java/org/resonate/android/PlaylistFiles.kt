package org.resonate.android

import org.resonate.android.nativecore.ImportedPlaylistFile
import org.resonate.android.nativecore.PlaylistFileFormat

enum class PlaylistFileKind(
    val format: PlaylistFileFormat,
    val title: String,
    val extension: String,
) {
    M3U(PlaylistFileFormat.M3U, "M3U8", "m3u8"),
    PLS(PlaylistFileFormat.PLS, "PLS", "pls"),
    XSPF(PlaylistFileFormat.XSPF, "XSPF", "xspf"),
}

object PlaylistFiles {
    const val BYTES_AT_MOST = 8 * 1024 * 1024
    const val EXPORTED_TYPE = "application/octet-stream"

    val OPENED_TYPES =
        listOf(
            "audio/x-mpegurl",
            "audio/mpegurl",
            "application/x-mpegurl",
            "application/vnd.apple.mpegurl",
            "audio/x-scpls",
            "application/pls+xml",
            "application/xspf+xml",
            "application/xml",
            "text/*",
            EXPORTED_TYPE,
        )

    private const val UNNAMEABLE = "/\\:*?\"<>|"

    fun suggestedName(playlist: String, kind: PlaylistFileKind): String {
        val stem = playlist.map { if (it in UNNAMEABLE || it.isISOControl()) '-' else it }.joinToString("").trim()
        return "${stem.ifEmpty { kind.title }}.${kind.extension}"
    }

    fun told(words: Words, imported: ImportedPlaylistFile): String {
        val matched = imported.matched.toInt()
        val listed = matched + imported.missing.toInt()
        return if (imported.missing == 0u)
            words.plural(R.plurals.playlist_file_imported_all, matched, imported.name, matched)
        else words.plural(R.plurals.playlist_file_imported_some, listed, imported.name, matched, listed)
    }
}
