package uk.fizx.nplay

import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.IntentFilter
import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.graphics.drawable.Icon
import android.media.AudioAttributes
import android.media.AudioFocusRequest
import android.media.AudioManager
import android.media.MediaMetadata
import android.media.MediaPlayer
import android.media.session.MediaSession
import android.media.session.PlaybackState
import android.os.Handler
import android.os.Looper
import android.os.PowerManager
import android.util.Log

/** A track to play. `row` is its place in the window's playlist. */
class Item(
  val row: Int, val path: String, val title: String, val artist: String, val album: String, val cover: String?
)

/**
 * The phone's player: Android's own, with the whole play order, because the
 * window sleeps when the screen is off and can't say what comes next.
 * Everything here runs on the main thread.
 */
object Player {
  private const val TAG = "nplay"

  /** Which play order this is, as numbered by the window. */
  var gen = 0L
    private set
  var service: PlayerService? = null

  private lateinit var app: Context
  private val main = Handler(Looper.getMainLooper())
  private var queue: List<Item> = emptyList()
  private var at = -1
  private var repeat = "off"
  private var now: Item? = null
  private var player: MediaPlayer? = null
  private var ended = false
  /** Where to go on from when there is no open player: Android closes a long-paused one. */
  private var left = 0
  private var resumeAfterFocus = false
  private var failures = 0
  private var cover: Pair<String, Bitmap?>? = null

  private val music = AudioAttributes.Builder().setUsage(AudioAttributes.USAGE_MEDIA)
    .setContentType(AudioAttributes.CONTENT_TYPE_MUSIC).build()
  private val audio by lazy { app.getSystemService(AudioManager::class.java) }
  private val focus by lazy {
    AudioFocusRequest.Builder(AudioManager.AUDIOFOCUS_GAIN).setAudioAttributes(music)
      .setOnAudioFocusChangeListener(::onFocus, main).build()
  }
  // Held between tracks as well, or the phone may fall asleep before the next.
  private val awake by lazy {
    app.getSystemService(PowerManager::class.java).newWakeLock(PowerManager.PARTIAL_WAKE_LOCK, "nplay:player")
      .apply { setReferenceCounted(false) }
  }
  private val session by lazy {
    MediaSession(app, TAG).apply {
      setCallback(object : MediaSession.Callback() {
        override fun onPlay() = resume()
        override fun onPause() = pause()
        override fun onStop() = this@Player.stop(keep = true)
        override fun onSkipToNext() = next()
        override fun onSkipToPrevious() = previous()
        override fun onSeekTo(ms: Long) = seek(ms.toInt())
      })
    }
  }
  private val unplugged = object : BroadcastReceiver() {
    override fun onReceive(c: Context, i: Intent) = pause()
  }

  fun loaded() = player != null
  fun playing() = player?.isPlaying == true
  fun position() = player?.currentPosition ?: left
  fun duration() = if (player == null) 0 else maxOf(0, player!!.duration)
  fun row() = queue.getOrNull(at)?.row ?: -1

  /** A new play order; with `play`, start its track `start`. */
  fun load(context: Context, number: Long, items: List<Item>, start: Int, repeats: String, play: Boolean) {
    // They can arrive out of turn.
    if (number <= gen) return
    if (!::app.isInitialized) {
      app = context
      app.getSystemService(NotificationManager::class.java)
        .createNotificationChannel(NotificationChannel("play", "Playing", NotificationManager.IMPORTANCE_LOW))
      app.registerReceiver(unplugged, IntentFilter(AudioManager.ACTION_AUDIO_BECOMING_NOISY))
    }
    gen = number
    queue = items
    repeat = repeats
    if (play) {
      failures = 0
      at = start
      if (items.getOrNull(start) != null) open()
      return
    }
    // The player may have moved on since the window last looked.
    val path = now?.path
    at = if (path == null || items.getOrNull(start)?.path == path) start else items.indexOfFirst { it.path == path }
  }

  private fun open(from: Int = 0) {
    val item = queue[at]
    now = item
    ended = false
    left = 0
    player?.release()
    player = null
    awake.acquire()
    try {
      val p = MediaPlayer()
      player = p
      p.setAudioAttributes(music)
      p.setDataSource(item.path)
      p.setOnCompletionListener { onEnd() }
      p.setOnErrorListener { _, what, extra -> skipBroken("$what/$extra"); true }
      p.prepare()
      if (from > 0) p.seekTo(from)
      session.setMetadata(
        MediaMetadata.Builder().putString(MediaMetadata.METADATA_KEY_TITLE, item.title)
          .putString(MediaMetadata.METADATA_KEY_ARTIST, item.artist)
          .putString(MediaMetadata.METADATA_KEY_ALBUM, item.album)
          .putLong(MediaMetadata.METADATA_KEY_DURATION, p.duration.toLong())
          .putBitmap(MediaMetadata.METADATA_KEY_ALBUM_ART, art(item.cover)).build()
      )
      session.isActive = true
      resume()
      failures = 0
    } catch (e: Exception) {
      main.post { if (now === item) skipBroken(e.toString()) }
    }
  }

  private fun onEnd() {
    if (repeat == "one") {
      seek(0)
      resume()
    } else if (!step(1)) {
      ended = true
      rest()
    }
  }

  private fun skipBroken(why: String) {
    Log.w(TAG, "can't play ${now?.title}: $why")
    failures++
    player?.release()
    player = null
    if (failures >= queue.size || !step(1)) stop()
  }

  /** To the next or previous track, if there is one. */
  private fun step(by: Int): Boolean {
    if (queue.isEmpty()) return false
    val to = if (at < 0) 0 else at + by
    at = when {
      to in queue.indices -> to
      repeat == "all" -> (to + queue.size) % queue.size
      else -> return false
    }
    open()
    return true
  }

  fun next() {
    step(1)
  }

  fun previous() {
    if (position() > 3000 || !step(-1)) seek(0)
  }

  fun toggle() = if (playing()) pause() else resume()

  fun resume() {
    val p = player ?: return reopen()
    if (audio.requestAudioFocus(focus) != AudioManager.AUDIOFOCUS_REQUEST_GRANTED) return
    resumeAfterFocus = false
    ended = false
    awake.acquire()
    p.start()
    if (service == null) app.startForegroundService(Intent(app, PlayerService::class.java))
    show()
  }

  private fun reopen() {
    if (queue.getOrNull(at) != null) open(left)
  }

  fun pause() {
    resumeAfterFocus = false
    if (playing()) player?.pause()
    rest()
  }

  private fun rest() {
    if (!::app.isInitialized) return
    awake.release()
    show()
  }

  fun seek(ms: Int) {
    val p = player
    if (p == null) {
      left = ms
      return
    }
    p.seekTo(ms)
    show(ms)
  }

  /** With `keep`, Play goes on from here. */
  fun stop(keep: Boolean = false) {
    if (!::app.isInitialized) return
    left = if (keep) position() else 0
    player?.release()
    player = null
    if (!keep) now = null
    resumeAfterFocus = false
    audio.abandonAudioFocusRequest(focus)
    awake.release()
    session.isActive = false
    // Let go of it first: a track started right after needs a new one.
    val old = service
    service = null
    old?.finish()
  }

  private fun onFocus(change: Int) {
    when (change) {
      AudioManager.AUDIOFOCUS_GAIN -> if (resumeAfterFocus) resume()
      AudioManager.AUDIOFOCUS_LOSS_TRANSIENT_CAN_DUCK -> {}
      else -> if (playing()) {
        pause()
        resumeAfterFocus = change == AudioManager.AUDIOFOCUS_LOSS_TRANSIENT
      }
    }
  }

  /** Tell the lock screen, the notification and the headphones. */
  private fun show(position: Int = position()) {
    val on = playing()
    session.setPlaybackState(
      PlaybackState.Builder().setActions(
        PlaybackState.ACTION_PLAY or PlaybackState.ACTION_PAUSE or PlaybackState.ACTION_PLAY_PAUSE or
          PlaybackState.ACTION_SEEK_TO or PlaybackState.ACTION_STOP or
          PlaybackState.ACTION_SKIP_TO_NEXT or PlaybackState.ACTION_SKIP_TO_PREVIOUS
      ).setState(
        if (on) PlaybackState.STATE_PLAYING else PlaybackState.STATE_PAUSED, position.toLong(), if (on) 1f else 0f
      ).build()
    )
    if (service != null) app.getSystemService(NotificationManager::class.java).notify(1, notification(app))
    Log.i(TAG, "${if (on) "playing" else if (ended) "ended" else "paused"} row ${row()} at $position ms")
  }

  fun notification(context: Context): Notification {
    fun button(action: String, label: String, icon: Int): Notification.Action {
      val intent = Intent(context, PlayerService::class.java).setAction(action)
      val press = PendingIntent.getService(context, action.hashCode(), intent, PendingIntent.FLAG_IMMUTABLE)
      // Up to Android 12 the lock screen shows these icons.
      return Notification.Action.Builder(Icon.createWithResource(context, icon), label, press).build()
    }
    val open = PendingIntent.getActivity(
      context, 0, Intent(context, MainActivity::class.java), PendingIntent.FLAG_IMMUTABLE
    )
    return Notification.Builder(context, "play").setSmallIcon(android.R.drawable.ic_media_play)
      .setContentTitle(now?.title).setContentText(now?.artist).setLargeIcon(art(now?.cover))
      .setContentIntent(open).setVisibility(Notification.VISIBILITY_PUBLIC).setOngoing(playing())
      .addAction(button("previous", "Previous", android.R.drawable.ic_media_previous))
      .addAction(
        if (playing()) button("toggle", "Pause", android.R.drawable.ic_media_pause)
        else button("toggle", "Play", android.R.drawable.ic_media_play)
      )
      .addAction(button("next", "Next", android.R.drawable.ic_media_next))
      .setStyle(
        Notification.MediaStyle().setMediaSession(session.sessionToken).setShowActionsInCompactView(0, 1, 2)
      ).build()
  }

  private fun art(path: String?): Bitmap? {
    if (path == null) return null
    cover?.let { if (it.first == path) return it.second }
    val size = BitmapFactory.Options().apply { inJustDecodeBounds = true }
    BitmapFactory.decodeFile(path, size)
    val scale = maxOf(1, Integer.highestOneBit(maxOf(1, minOf(size.outWidth, size.outHeight) / 400)))
    val image = BitmapFactory.decodeFile(path, BitmapFactory.Options().apply { inSampleSize = scale })
    cover = path to image
    return image
  }
}
