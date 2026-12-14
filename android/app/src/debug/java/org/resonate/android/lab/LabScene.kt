package org.resonate.android.lab

import android.content.Context
import android.graphics.Bitmap
import android.graphics.BitmapFactory
import java.util.Base64
import org.json.JSONArray
import org.json.JSONObject
import org.resonate.android.nativecore.Track
import org.resonate.android.ui.components.HeldCovers

class LabQueue(val tracks: List<Track>, val row: Int, val positionMs: Long, val playing: Boolean) {
    val current: Track?
        get() = tracks.getOrNull(row)

    val next: Track?
        get() = tracks.getOrNull(row + 1)
}

class LabScene(
    val name: String,
    val language: String,
    val rightToLeft: Boolean,
    val online: Boolean,
    val songs: Int,
    val library: List<Track>,
    val queue: LabQueue?,
    val covers: HeldCovers,
) {
    companion object {
        val NAMES =
            listOf(
                "empty",
                "huge-library",
                "long-titles",
                "hebrew-rtl",
                "playing-with-lyrics",
                "offline",
                "errors",
                "party-guest",
            )

        fun read(context: Context, name: String): LabScene =
            context.assets.open("lab/$name.json").bufferedReader().use { parsed(it.readText()) }

        fun parsed(text: String): LabScene {
            val scene = JSONObject(text)
            val queue = scene.optJSONObject("queue")
            return LabScene(
                name = scene.getString("scene"),
                language = scene.getString("language"),
                rightToLeft = scene.getBoolean("rightToLeft"),
                online = scene.getBoolean("online"),
                songs = scene.getInt("songs"),
                library = scene.getJSONArray("library").tracks(),
                queue =
                    queue?.let {
                        LabQueue(
                            tracks = it.getJSONArray("tracks").tracks(),
                            row = it.getInt("row"),
                            positionMs = it.getLong("positionMs"),
                            playing = it.getBoolean("playing"),
                        )
                    },
                covers = covers(scene.getJSONArray("covers"), scene.getJSONObject("coverOf")),
            )
        }

        private fun covers(pictures: JSONArray, coverOf: JSONObject): HeldCovers {
            val decoded =
                List(pictures.length()) { index ->
                    val bytes = Base64.getDecoder().decode(pictures.getString(index))
                    BitmapFactory.decodeByteArray(bytes, 0, bytes.size)
                }
            val bySong = mutableMapOf<ULong, Bitmap>()
            coverOf.keys().forEach { song ->
                decoded.getOrNull(coverOf.getInt(song))?.let { bySong[song.toULong()] = it }
            }
            return HeldCovers(bySong)
        }

        private fun JSONArray.tracks(): List<Track> = List(length()) { getJSONObject(it).track() }

        private fun JSONObject.track() =
            Track(
                id = getLong("id").toULong(),
                uri = getString("uri"),
                name = getString("name"),
                title = getString("title"),
                artist = getString("artist"),
                album = getString("album"),
                durationMs = getLong("durationMs").toULong(),
                rate = getInt("rate").toUInt(),
                codec = getString("codec"),
                favourite = getBoolean("favourite"),
                albumArtist = getString("albumArtist"),
                genre = getString("genre"),
                date = getString("date"),
                trackNumber = count("trackNumber"),
                discNumber = count("discNumber"),
                bits = count("bits"),
                channels = getInt("channels").toUInt(),
                recording = text("recording"),
                release = text("release"),
                artistMbid = text("artistMbid"),
                artRevision = getLong("artRevision").toULong(),
                queueId = if (isNull("queueId")) null else getLong("queueId").toULong(),
            )

        private fun JSONObject.count(key: String): UInt? =
            if (isNull(key)) null else getInt(key).toUInt()

        private fun JSONObject.text(key: String): String? = if (isNull(key)) null else getString(key)
    }
}
