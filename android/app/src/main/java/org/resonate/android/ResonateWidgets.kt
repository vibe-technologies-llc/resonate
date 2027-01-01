package org.resonate.android

import android.app.PendingIntent
import android.appwidget.AppWidgetManager
import android.appwidget.AppWidgetProvider
import android.content.BroadcastReceiver
import android.content.ComponentName
import android.content.Context
import android.content.Intent
import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.graphics.Canvas
import android.graphics.Color
import android.graphics.Paint
import android.graphics.RadialGradient
import android.graphics.Shader
import android.os.Bundle
import android.util.Base64
import android.util.Log
import android.view.KeyEvent
import android.widget.RemoteViews
import androidx.core.content.ContextCompat
import androidx.media3.common.util.UnstableApi
import androidx.media3.session.MediaController
import androidx.media3.session.SessionToken
import java.util.concurrent.TimeUnit
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.CoroutineExceptionHandler
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.ensureActive
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import org.resonate.android.nativecore.Snapshot
import org.resonate.android.nativecore.Transport
import org.resonate.android.ui.performed

@UnstableApi
open class ResonatePlayerWidgetProvider : AppWidgetProvider() {
    override fun onUpdate(context: Context, manager: AppWidgetManager, ids: IntArray) {
        ResonateWidgets.refresh(context, goAsync())
    }

    override fun onAppWidgetOptionsChanged(
        context: Context,
        manager: AppWidgetManager,
        id: Int,
        options: Bundle,
    ) {
        ResonateWidgets.refresh(context, goAsync())
    }

    override fun onReceive(context: Context, intent: Intent) {
        super.onReceive(context, intent)
        if (intent.action in WidgetPresses.actions) {
            ResonateWidgets.control(
                context.applicationContext,
                requireNotNull(intent.action),
                goAsync(),
            )
        }
    }
}

@UnstableApi class ResonateArtworkWidgetProvider : ResonatePlayerWidgetProvider()

@UnstableApi
object ResonateWidgets {
    private const val ARTWORK_EDGE_AT_MOST = 512
    private val scope =
        CoroutineScope(
            SupervisorJob() +
                Dispatchers.Main.immediate +
                CoroutineExceptionHandler { _, failure ->
                    Log.w("ResonateWidgets", "A widget update failed", failure)
                }
        )
    private val io = Dispatchers.IO.limitedParallelism(1)
    @Volatile private var latest: WidgetSong? = null
    @Volatile private var kept: WidgetSong? = null
    @Volatile private var rendered: RenderedArtwork? = null
    private var publishing: Job? = null

    private class RenderedArtwork(
        val bytes: ByteArray?,
        val art: Bitmap?,
        val backdrop: Bitmap,
    )

    fun trimMemory() {
        rendered = null
    }

    private data class WidgetSong(
        val title: String,
        val artist: String,
        val album: String,
        val playing: Boolean,
        val held: Boolean,
        val artwork: ByteArray?,
    )

    fun publish(context: Context, snapshot: Snapshot?, artwork: ByteArray?) {
        val track = snapshot?.current
        val title = track?.title ?: "Resonate"
        val album = track?.album.orEmpty()
        val playing =
            snapshot?.transport == Transport.PLAYING ||
                snapshot?.transport == Transport.LOADING
        val held = PlaybackService.running
        val rawArtist =
            if (track?.live == true) track.performed(ResourceWords(context.resources)) else track?.artist
        val current = latest
        if (
            current != null &&
                current.playing == playing &&
                current.held == held &&
                current.artwork === artwork &&
                current.title == title &&
                current.album == album &&
                (if (rawArtist.isNullOrBlank())
                    current.artist == context.getString(R.string.widget_artist)
                else current.artist == rawArtist)
        )
            return
        val song =
            WidgetSong(
                title,
                rawArtist.orEmpty().ifBlank { context.getString(R.string.widget_artist) },
                album,
                playing,
                held,
                artwork,
            )
        latest = song
        publishing?.cancel()
        publishing = scope.launch {
            withContext(io) {
                val installed = installedWidgets(context)
                if (installed.isEmpty()) return@withContext
                keep(context, song)
                ensureActive()
                render(context, song, installed)
            }
        }
    }

    private fun keep(context: Context, song: WidgetSong) {
        val before = kept
        val artworkMoved = before == null || before.artwork !== song.artwork
        val wordsMoved =
            before == null ||
                before.title != song.title ||
                before.artist != song.artist ||
                before.album != song.album
        if (!artworkMoved && !wordsMoved) return
        val editing =
            context
                .getSharedPreferences("widgets", Context.MODE_PRIVATE)
                .edit()
                .putString("title", song.title)
                .putString("artist", song.artist)
                .putString("album", song.album)
        if (artworkMoved)
            editing.putString(
                "artwork",
                song.artwork?.let { Base64.encodeToString(it, Base64.NO_WRAP) },
            )
        editing.apply()
        kept = song
    }

    fun stopped(context: Context) {
        val song = latest ?: return
        val gone = song.copy(playing = false, held = false)
        latest = gone
        publishing?.cancel()
        publishing = scope.launch(io) { render(context, gone) }
    }

    fun refresh(context: Context, result: BroadcastReceiver.PendingResult) {
        scope.launch {
            try {
                withContext(io) {
                    val preferences = context.getSharedPreferences("widgets", Context.MODE_PRIVATE)
                    val song =
                        latest
                            ?: WidgetSong(
                                preferences.getString("title", "Resonate") ?: "Resonate",
                                preferences
                                    .getString("artist", context.getString(R.string.widget_artist))
                                    .orEmpty(),
                                preferences.getString("album", "").orEmpty(),
                                false,
                                PlaybackService.running,
                                preferences.getString("artwork", null)?.let(::storedArtwork),
                            )
                    render(context, song)
                }
            } finally {
                result.finish()
            }
        }
    }

    private fun storedArtwork(encoded: String): ByteArray? =
        try {
            Base64.decode(encoded, Base64.NO_WRAP)
        } catch (failure: IllegalArgumentException) {
            Log.w("ResonateWidgets", "The kept artwork could not be read", failure)
            null
        }

    private fun playPress(context: Context): Intent =
        Intent(Intent.ACTION_MEDIA_BUTTON)
            .setClass(context, PlaybackService::class.java)
            .putExtra(Intent.EXTRA_KEY_EVENT, KeyEvent(KeyEvent.ACTION_DOWN, KeyEvent.KEYCODE_MEDIA_PLAY))

    private fun skipPress(context: Context, action: String): Intent =
        Intent(context, PlaybackService::class.java).setAction(action)

    fun startPress(context: Context, action: String): Intent =
        if (action == WidgetPresses.TOGGLE) playPress(context) else skipPress(context, action)

    private fun started(context: Context, action: String, result: BroadcastReceiver.PendingResult) {
        try {
            ContextCompat.startForegroundService(context, startPress(context, action))
            result.finish()
        } catch (refused: IllegalStateException) {
            Log.w("ResonateWidgets", "Start the playback service", refused)
            refresh(context, result)
        }
    }

    fun control(context: Context, action: String, result: BroadcastReceiver.PendingResult) {
        when (WidgetPresses.pressed(PlaybackService.running)) {
            WidgetPress.CONTROLLED -> controlled(context, action, result)
            WidgetPress.STARTED -> started(context, action, result)
        }
    }

    private fun controlled(context: Context, action: String, result: BroadcastReceiver.PendingResult) {
        scope.launch {
            val connection =
                MediaController.Builder(
                        context,
                        SessionToken(context, ComponentName(context, PlaybackService::class.java)),
                    )
                    .buildAsync()
            try {
                val controller = withContext(Dispatchers.IO) { connection.get(8, TimeUnit.SECONDS) }
                when (action) {
                    WidgetPresses.TOGGLE ->
                        if (controller.playWhenReady) controller.pause()
                        else {
                            controller.prepare()
                            controller.play()
                        }
                    WidgetPresses.PREVIOUS -> controller.seekToPrevious()
                    WidgetPresses.NEXT -> controller.seekToNext()
                }
            } catch (failure: java.util.concurrent.ExecutionException) {
                Log.w("ResonateWidgets", "Connect playback session", failure)
            } catch (failure: java.util.concurrent.TimeoutException) {
                Log.w("ResonateWidgets", "Connect playback session", failure)
            } catch (cancelled: CancellationException) {
                throw cancelled
            } catch (failure: IllegalStateException) {
                Log.w("ResonateWidgets", "Control playback session", failure)
            } catch (failure: SecurityException) {
                Log.w("ResonateWidgets", "Control playback session", failure)
            } finally {
                MediaController.releaseFuture(connection)
                result.finish()
            }
        }
    }

    private fun installedWidgets(context: Context): List<Pair<IntArray, Int>> {
        val manager = AppWidgetManager.getInstance(context)
        val layouts =
            listOf(
                ResonatePlayerWidgetProvider::class.java to R.layout.resonate_player_widget,
                ResonateArtworkWidgetProvider::class.java to R.layout.resonate_artwork_widget,
            )
        return layouts
            .map { (provider, layout) ->
                manager.getAppWidgetIds(ComponentName(context, provider)) to layout
            }
            .filter { it.first.isNotEmpty() }
    }

    private fun render(
        context: Context,
        song: WidgetSong,
        installed: List<Pair<IntArray, Int>> = installedWidgets(context),
    ) {
        try {
            drawn(context, song, installed)
        } catch (failure: Exception) {
            Log.w("ResonateWidgets", "The widgets could not be drawn", failure)
        } catch (failure: OutOfMemoryError) {
            Log.w("ResonateWidgets", "The widget artwork did not fit in memory", failure)
        }
    }

    private fun drawn(
        context: Context,
        song: WidgetSong,
        installed: List<Pair<IntArray, Int>>,
    ) {
        if (installed.isEmpty()) return
        val manager = AppWidgetManager.getInstance(context)
        val cached = rendered?.takeIf { it.bytes === song.artwork }
        val art = if (cached != null) cached.art else song.artwork?.let(::decoded)
        val background = cached?.backdrop ?: backdrop(art)
        if (cached == null) rendered = RenderedArtwork(song.artwork, art, background)
        for ((ids, layout) in installed) {
            val views = RemoteViews(context.packageName, layout)
            views.setTextViewText(R.id.widget_title, song.title)
            views.setTextViewText(R.id.widget_artist, song.artist)
            views.setTextViewText(R.id.widget_album, song.album)
            views.setImageViewBitmap(R.id.widget_backdrop, background)
            if (art != null) views.setImageViewBitmap(R.id.widget_artwork, art)
            else views.setImageViewResource(R.id.widget_artwork, R.drawable.widget_cover)
            views.setImageViewResource(
                R.id.widget_play_pause,
                if (song.playing) R.drawable.widget_pause else R.drawable.widget_play,
            )
            views.setContentDescription(
                R.id.widget_play_pause,
                context.getString(
                    if (song.playing) R.string.widget_pause else R.string.widget_play
                ),
            )
            views.setOnClickPendingIntent(
                R.id.widget_root,
                PendingIntent.getActivity(
                    context,
                    0,
                    Intent(context, MainActivity::class.java)
                        .addFlags(Intent.FLAG_ACTIVITY_SINGLE_TOP),
                    PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE,
                ),
            )
            for ((id, action) in
                listOf(
                    R.id.widget_prev to WidgetPresses.PREVIOUS,
                    R.id.widget_play_pause to WidgetPresses.TOGGLE,
                    R.id.widget_next to WidgetPresses.NEXT,
                )) {
                views.setOnClickPendingIntent(id, pressOf(context, id, action, song))
            }
            manager.updateAppWidget(ids, views)
        }
    }

    private fun pressOf(context: Context, id: Int, action: String, song: WidgetSong): PendingIntent =
        if (WidgetPresses.startsTheService(action, song.playing, song.held))
            PendingIntent.getForegroundService(
                context,
                id,
                startPress(context, action),
                PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE,
            )
        else
            PendingIntent.getBroadcast(
                context,
                id,
                widgetPress(context, action),
                PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE,
            )

    fun widgetPress(context: Context, action: String): Intent =
        Intent(context, ResonatePlayerWidgetProvider::class.java)
            .setAction(action)
            .addFlags(Intent.FLAG_RECEIVER_FOREGROUND)

    private fun decoded(bytes: ByteArray): Bitmap? {
        val bounds = BitmapFactory.Options().apply { inJustDecodeBounds = true }
        BitmapFactory.decodeByteArray(bytes, 0, bytes.size, bounds)

        var sample = 1
        while (maxOf(bounds.outWidth, bounds.outHeight) / (sample * 2) >= ARTWORK_EDGE_AT_MOST)
            sample *= 2
        val options = BitmapFactory.Options().apply { inSampleSize = sample }
        return BitmapFactory.decodeByteArray(bytes, 0, bytes.size, options)
    }

    private fun backdrop(art: Bitmap?): Bitmap {
        val bitmap = Bitmap.createBitmap(320, 180, Bitmap.Config.ARGB_8888)
        val canvas = Canvas(bitmap)
        canvas.drawColor(Color.TRANSPARENT)
        val tone = art?.getPixel(art.width / 2, art.height / 2) ?: Color.rgb(185, 170, 255)
        val glow = Color.argb(100, Color.red(tone), Color.green(tone), Color.blue(tone))
        canvas.drawCircle(
            50f,
            20f,
            290f,
            Paint().apply {
                shader =
                    RadialGradient(50f, 20f, 290f, glow, Color.TRANSPARENT, Shader.TileMode.CLAMP)
            },
        )
        return bitmap
    }
}
