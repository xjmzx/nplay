package uk.fizx.nplay

import android.app.Activity
import android.net.Uri
import android.os.Build
import android.provider.OpenableColumns
import android.provider.Settings
import android.view.WindowManager
import app.tauri.annotation.Command
import app.tauri.annotation.TauriPlugin
import app.tauri.plugin.Invoke
import app.tauri.plugin.JSObject
import app.tauri.plugin.Plugin
import java.io.File
import kotlin.concurrent.thread

/** What the window can ask of the player (src/lib/tauri.ts). */
@TauriPlugin
class PlayerPlugin(private val activity: Activity) : Plugin(activity) {
  private fun run(invoke: Invoke, work: () -> Unit) {
    activity.runOnUiThread {
      try {
        work()
        invoke.resolve()
      } catch (e: Exception) {
        invoke.reject(e.toString())
      }
    }
  }

  @Command
  fun load(invoke: Invoke) = run(invoke) {
    val args = invoke.getArgs()
    val items = args.getJSONArray("items")
    val queue = (0 until items.length()).map {
      val o = items.getJSONObject(it)
      fun text(key: String) = if (o.isNull(key)) null else o.optString(key)
      Item(o.getInt("row"), o.getString("path"), text("title") ?: "", text("artist") ?: "", text("album") ?: "", text("cover"))
    }
    Player.load(
      activity.applicationContext, args.getLong("gen"), queue, args.getInt("at"),
      args.getString("repeat") ?: "off", args.getBoolean("play")
    )
  }

  @Command
  fun restart(invoke: Invoke) = run(invoke) { Player.seek(0); Player.resume() }

  @Command
  fun pause(invoke: Invoke) = run(invoke) { Player.pause() }

  @Command
  fun resume(invoke: Invoke) = run(invoke) { Player.resume() }

  @Command
  fun stop(invoke: Invoke) = run(invoke) { Player.stop() }

  @Command
  fun seek(invoke: Invoke) = run(invoke) { Player.seek((invoke.getArgs().getDouble("seconds") * 1000).toInt()) }

  /** A file picked on the phone has no path: copy it to where nplay can read it. */
  @Command
  fun fetch(invoke: Invoke) {
    val from = Uri.parse(invoke.getArgs().getString("uri"))
    thread {
      try {
        val dir = File(activity.cacheDir, "picked")
        dir.deleteRecursively()
        dir.mkdirs()
        val copy = File(dir, File(nameOf(from)).name)
        activity.contentResolver.openInputStream(from)!!.use { i -> copy.outputStream().use { i.copyTo(it) } }
        invoke.resolve(JSObject().apply { put("path", copy.path) })
      } catch (e: Exception) {
        invoke.reject("couldn't read that file: ${e.message}")
      }
    }
  }

  private fun nameOf(uri: Uri) =
    activity.contentResolver.query(uri, arrayOf(OpenableColumns.DISPLAY_NAME), null, null, null)
      ?.use { if (it.moveToFirst()) it.getString(0) else null } ?: "file"

  /** The folder a computer reaches (store.rs), and what the phone is called. */
  @Command
  @Suppress("DEPRECATION")
  fun shared(invoke: Invoke) {
    val dir = activity.externalMediaDirs.firstOrNull { it != null }
    if (dir == null) invoke.reject("the phone's storage isn't there")
    else {
      dir.mkdirs()
      val called = Settings.Global.getString(activity.contentResolver, Settings.Global.DEVICE_NAME)
      invoke.resolve(JSObject().apply {
        put("path", dir.path)
        put("name", called ?: Build.MODEL)
      })
    }
  }

  /** Keep the screen on: Android cuts the Wi-Fi line of an app that is out of sight. */
  @Command
  fun awake(invoke: Invoke) {
    val on = invoke.getArgs().getBoolean("on")
    run(invoke) {
      val flag = WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON
      if (on) activity.window.addFlags(flag) else activity.window.clearFlags(flag)
    }
  }

  private fun outgoingFile() = File(activity.cacheDir, "outgoing")

  /** Where to write a file that `deliver` then puts where the person chose. */
  @Command
  fun outgoing(invoke: Invoke) = invoke.resolve(JSObject().apply { put("path", outgoingFile().path) })

  @Command
  fun deliver(invoke: Invoke) {
    val to = Uri.parse(invoke.getArgs().getString("uri"))
    thread {
      try {
        // "wt": a longer file that was there leaves nothing behind.
        activity.contentResolver.openOutputStream(to, "wt")!!.use { o -> outgoingFile().inputStream().use { it.copyTo(o) } }
        outgoingFile().delete()
        invoke.resolve(JSObject().apply { put("name", nameOf(to)) })
      } catch (e: Exception) {
        invoke.reject("couldn't write that file: ${e.message}")
      }
    }
  }

  @Command
  fun status(invoke: Invoke) {
    activity.runOnUiThread {
      val s = JSObject()
      s.put("positionMs", Player.position())
      s.put("durationMs", Player.duration())
      s.put("playing", Player.playing())
      // The player goes on by itself: the window only follows.
      s.put("finished", false)
      s.put("error", false)
      s.put("offlineSource", null as Any?)
      s.put("gen", Player.gen)
      s.put("row", Player.row())
      invoke.resolve(s)
    }
  }
}
