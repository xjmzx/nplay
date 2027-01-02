package uk.fizx.nplay

import android.app.Service
import android.content.Intent
import android.content.pm.ServiceInfo
import android.os.IBinder

/** Keeps the app running with the screen off, for as long as Player needs it. */
class PlayerService : Service() {
  override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
    when (intent?.action) {
      "toggle" -> Player.toggle()
      "next" -> Player.next()
      "previous" -> Player.previous()
    }
    val note = Player.notification(this)
    // Android wants the notification even from a service that stops at once.
    startForeground(1, note, ServiceInfo.FOREGROUND_SERVICE_TYPE_MEDIA_PLAYBACK)
    Player.service = this
    if (!Player.loaded()) finish()
    return START_NOT_STICKY
  }

  fun finish() {
    stopForeground(STOP_FOREGROUND_REMOVE)
    stopSelf()
  }

  override fun onDestroy() {
    if (Player.service !== this) return
    Player.service = null
    Player.stop(keep = true)
  }

  override fun onBind(intent: Intent?): IBinder? = null
}
