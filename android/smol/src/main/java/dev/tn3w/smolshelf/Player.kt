package dev.tn3w.smolshelf

import android.annotation.SuppressLint
import android.app.LocaleManager
import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.app.Service
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.IntentFilter
import android.content.pm.ServiceInfo
import android.graphics.drawable.Icon
import android.media.AudioAttributes
import android.media.AudioFocusRequest
import android.media.AudioManager
import android.media.MediaMetadata
import android.media.MediaPlayer
import android.media.session.MediaSession
import android.media.session.PlaybackState
import android.os.Build
import android.speech.tts.TextToSpeech
import android.speech.tts.UtteranceProgressListener
import android.widget.Toast
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.MainScope
import kotlinx.coroutines.cancel
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.distinctUntilChanged
import kotlinx.coroutines.flow.map
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch
import java.util.Locale

private const val AHEAD = 12
private const val SAVE_EVERY = 15_000L

data class Playback(
    val book: String? = null,
    val title: String = "",
    val playing: Boolean = false,
    val block: Int = -1,
)

private val ATTRIBUTES = AudioAttributes.Builder()
    .setUsage(AudioAttributes.USAGE_MEDIA)
    .setContentType(AudioAttributes.CONTENT_TYPE_SPEECH)
    .build()

@SuppressLint("StaticFieldLeak")
object Player : UtteranceProgressListener() {
    val state = MutableStateFlow(Playback())
    private lateinit var context: Context
    private val scope = MainScope()
    private var speech: TextToSpeech? = null
    private var speechReady = false
    private var media: MediaPlayer? = null
    private var saving: Job? = null
    private var texts = emptyList<String>()
    private var queued = 0
    private var lastUtterance = ""

    private val focus by lazy {
        AudioFocusRequest.Builder(AudioManager.AUDIOFOCUS_GAIN)
            .setAudioAttributes(ATTRIBUTES)
            .setOnAudioFocusChangeListener { if (it < 0) pause() }
            .build()
    }

    val position get() = media?.currentPosition ?: 0

    val duration get() = media?.duration ?: 0

    fun init(context: Context) {
        this.context = context.applicationContext
    }

    fun speak(book: Book, document: Document, from: Int) {
        stop()
        texts = document.speakable
        state.value = Playback(book.id, book.title, playing = true, block = from)
        begin()
        val engine = speech
        if (engine != null && speechReady) return startSpeaking(from)
        if (engine != null) return
        speech = TextToSpeech(context) { status ->
            speechReady = status == TextToSpeech.SUCCESS
            if (!speechReady) {
                speech = null
                return@TextToSpeech noEngine()
            }
            speech?.setOnUtteranceProgressListener(this)
            speech?.setAudioAttributes(ATTRIBUTES)
            if (state.value.playing) startSpeaking(state.value.block)
        }
    }

    fun jump(block: Int) {
        state.update { it.copy(block = block, playing = true) }
        startSpeaking(block)
    }

    fun listen(book: Book) {
        stop()
        state.value = Playback(book.id, book.title, playing = true)
        media = MediaPlayer().apply {
            setAudioAttributes(ATTRIBUTES)
            setDataSource(Library.file(book).path)
            prepare()
            seekTo(book.position)
            setOnCompletionListener { pause() }
        }
        Library.update(book.id) { it.copy(total = duration) }
        resume()
    }

    fun seekTo(milliseconds: Int) {
        media?.seekTo(milliseconds.coerceIn(0, duration))
        savePosition()
    }

    fun toggle() = if (state.value.playing) pause() else resume()

    fun resume() {
        if (state.value.book == null) return
        state.update { it.copy(playing = true) }
        begin()
        val player = media ?: return startSpeaking(state.value.block)
        player.playbackParams = player.playbackParams.setSpeed(Settings.rate)
        player.start()
        saving = scope.launch {
            while (true) {
                delay(SAVE_EVERY)
                savePosition()
            }
        }
    }

    fun pause() {
        state.update { it.copy(playing = false) }
        speech?.stop()
        media?.takeIf { it.isPlaying }?.pause()
        saving?.cancel()
        savePosition()
        audioManager().abandonAudioFocusRequest(focus)
    }

    fun stop() {
        if (state.value.book == null) return
        pause()
        media?.release()
        media = null
        state.value = Playback()
    }

    fun changeRate() {
        Settings.nextRate()
        if (state.value.playing) resume()
    }

    private fun begin() {
        audioManager().requestAudioFocus(focus)
        context.startForegroundService(Intent(context, PlaybackService::class.java))
    }

    private fun speechLocale(): Locale {
        val system = Locale.getDefault()
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.TIRAMISU) return system
        val app = context.getSystemService(LocaleManager::class.java).applicationLocales
        return app[0] ?: system
    }

    private fun audioManager() = context.getSystemService(AudioManager::class.java)

    private fun noEngine() {
        Toast.makeText(context, R.string.no_speech, Toast.LENGTH_LONG).show()
        stop()
    }

    @Synchronized
    private fun startSpeaking(from: Int) {
        val engine = speech?.takeIf { speechReady } ?: return
        engine.stop()
        engine.setSpeechRate(Settings.rate)
        engine.setLanguage(speechLocale())
        queued = from.coerceAtLeast(0)
        fill(queued)
    }

    @Synchronized
    private fun fill(current: Int) {
        val engine = speech ?: return
        val limit = TextToSpeech.getMaxSpeechInputLength() - 1
        while (queued < texts.size && queued <= current + AHEAD) {
            texts[queued].chunked(limit).forEachIndexed { part, text ->
                lastUtterance = "$queued:$part"
                engine.speak(text, TextToSpeech.QUEUE_ADD, null, lastUtterance)
            }
            queued++
        }
    }

    private fun savePosition() {
        val playback = state.value
        val book = playback.book ?: return
        val position = media?.currentPosition ?: playback.block.coerceAtLeast(0)
        val total = media?.duration ?: texts.size
        Library.update(book) { it.copy(position = position, total = total) }
    }

    override fun onStart(utteranceId: String) {
        val block = utteranceId.substringBefore(':').toInt()
        state.update { it.copy(block = block) }
        fill(block)
        savePosition()
    }

    override fun onDone(utteranceId: String) {
        if (utteranceId == lastUtterance && queued >= texts.size) scope.launch { pause() }
    }

    @Deprecated("Deprecated in Java")
    override fun onError(utteranceId: String) = Unit
}

class PlaybackService : Service() {
    private val scope = CoroutineScope(Dispatchers.Main)
    private lateinit var session: MediaSession

    private val noisy = object : BroadcastReceiver() {
        override fun onReceive(context: Context, intent: Intent) = Player.pause()
    }

    override fun onCreate() {
        super.onCreate()
        val channel = NotificationChannel(
            "playback",
            getString(R.string.playback),
            NotificationManager.IMPORTANCE_LOW,
        )
        val notifications = getSystemService(NotificationManager::class.java)
        notifications.createNotificationChannel(channel)
        session = MediaSession(this, "smolshelf").apply {
            setCallback(object : MediaSession.Callback() {
                override fun onPlay() = Player.resume()

                override fun onPause() = Player.pause()

                override fun onStop() = Player.stop()
            })
            isActive = true
        }
        registerReceiver(noisy, IntentFilter(AudioManager.ACTION_AUDIO_BECOMING_NOISY))
        scope.launch {
            Player.state.map {
                it.copy(block = -1)
            }.distinctUntilChanged().collect(::show)
        }
    }

    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        when (intent?.action) {
            "toggle" -> Player.toggle()
            "stop" -> Player.stop()
        }
        show(Player.state.value)
        return START_NOT_STICKY
    }

    private fun show(playback: Playback) {
        val actions = PlaybackState.ACTION_PLAY_PAUSE or PlaybackState.ACTION_PLAY or
            PlaybackState.ACTION_PAUSE or PlaybackState.ACTION_STOP
        val status = if (playback.playing) {
            PlaybackState.STATE_PLAYING
        } else {
            PlaybackState.STATE_PAUSED
        }
        session.setPlaybackState(
            PlaybackState.Builder()
                .setActions(actions)
                .setState(status, Player.position.toLong(), 1f)
                .build(),
        )
        session.setMetadata(
            MediaMetadata.Builder()
                .putString(MediaMetadata.METADATA_KEY_TITLE, playback.title)
                .build(),
        )
        val notification = notification(playback)
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) {
            val type = ServiceInfo.FOREGROUND_SERVICE_TYPE_MEDIA_PLAYBACK
            startForeground(1, notification, type)
        } else {
            startForeground(1, notification)
        }
        if (playback.book != null) return
        stopForeground(STOP_FOREGROUND_REMOVE)
        stopSelf()
    }

    private fun notification(playback: Playback): Notification {
        val open = PendingIntent.getActivity(
            this,
            0,
            Intent(this, MainActivity::class.java).putExtra("book", playback.book),
            PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT,
        )
        val toggle = if (playback.playing) {
            action(android.R.drawable.ic_media_pause, R.string.pause, "toggle")
        } else {
            action(android.R.drawable.ic_media_play, R.string.play, "toggle")
        }
        val stop =
            action(android.R.drawable.ic_menu_close_clear_cancel, R.string.stop, "stop")
        return Notification.Builder(this, "playback")
            .setSmallIcon(R.drawable.ic_launcher_monochrome)
            .setContentTitle(playback.title)
            .setContentIntent(open)
            .addAction(toggle)
            .addAction(stop)
            .setStyle(
                Notification.MediaStyle().setMediaSession(session.sessionToken)
                    .setShowActionsInCompactView(0, 1),
            )
            .build()
    }

    private fun action(icon: Int, label: Int, name: String): Notification.Action {
        val intent = Intent(this, PlaybackService::class.java).setAction(name)
        val flags = PendingIntent.FLAG_IMMUTABLE
        val pending = PendingIntent.getService(this, name.hashCode(), intent, flags)
        val image = Icon.createWithResource(this, icon)
        return Notification.Action.Builder(image, getString(label), pending)
            .build()
    }

    override fun onDestroy() {
        scope.cancel()
        unregisterReceiver(noisy)
        session.release()
        super.onDestroy()
    }

    override fun onBind(intent: Intent?) = null
}
