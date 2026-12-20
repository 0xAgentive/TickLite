package app.ticklite.client

import android.app.PendingIntent
import android.appwidget.AppWidgetManager
import android.appwidget.AppWidgetProvider
import android.content.ComponentName
import android.content.Context
import android.content.Intent
import android.os.SystemClock
import android.widget.RemoteViews
import org.json.JSONObject
import java.time.LocalDate
import java.time.ZoneId
import java.util.Locale

class FocusWidgetProvider : AppWidgetProvider() {

  override fun onUpdate(
    context: Context,
    appWidgetManager: AppWidgetManager,
    appWidgetIds: IntArray
  ) {
    val pending = goAsync()
    val appCtx = context.applicationContext
    val ids = appWidgetIds.copyOf()
    NativeDbExecutor.submit(appCtx) {
      try {
        for (id in ids) {
          updateWidgetSync(appCtx, appWidgetManager, id)
        }
      } finally {
        pending.finish()
      }
    }
  }

  private data class FocusWidgetData(
    val timerText: String,
    val label: String,
    val statsText: String,
    val running: Boolean,
    val chronometerActive: Boolean,
    val countDown: Boolean,
    val chronometerBaseElapsedMs: Long
  )

  companion object {
    fun refreshAll(context: Context) {
      val appCtx = context.applicationContext
      NativeDbExecutor.submit(appCtx) {
        refreshAllSync(appCtx)
      }
    }

    internal fun refreshAllSync(context: Context) {
      val mgr = AppWidgetManager.getInstance(context)
      val ids = mgr.getAppWidgetIds(ComponentName(context, FocusWidgetProvider::class.java))
      for (id in ids) {
        updateWidgetSync(context, mgr, id)
      }
    }

    private fun updateWidgetSync(
      context: Context,
      mgr: AppWidgetManager,
      appWidgetId: Int
    ) {
      val views = RemoteViews(context.packageName, R.layout.widget_focus)
      val data = loadFocusData(context)

      if (data.chronometerActive) {
        views.setChronometerCountDown(R.id.widget_focus_time, data.countDown)
        views.setChronometer(R.id.widget_focus_time, data.chronometerBaseElapsedMs, null, true)
      } else {
        views.setChronometerCountDown(R.id.widget_focus_time, false)
        views.setChronometer(R.id.widget_focus_time, SystemClock.elapsedRealtime(), null, false)
        views.setTextViewText(R.id.widget_focus_time, data.timerText)
      }

      views.setTextViewText(R.id.widget_focus_label, data.label)
      views.setTextViewText(R.id.widget_focus_stats, data.statsText)
      views.setTextViewText(R.id.widget_focus_toggle, if (data.running) "⏸" else "▶")

      val openFocus = Intent(context, ShortcutDispatchActivity::class.java).apply {
        addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
        putExtra(MainActivity.EXTRA_OPEN_TAB, "pomodoro")
      }
      val pi = PendingIntent.getActivity(
        context,
        201,
        openFocus,
        PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE
      )
      views.setOnClickPendingIntent(R.id.widget_focus_root, pi)

      val toggleIntent = Intent(context, ShortcutDispatchActivity::class.java).apply {
        addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
        putExtra(MainActivity.EXTRA_TOGGLE_FOCUS, true)
      }
      val togglePi = PendingIntent.getActivity(
        context,
        202,
        toggleIntent,
        PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE
      )
      views.setOnClickPendingIntent(R.id.widget_focus_toggle, togglePi)

      mgr.updateAppWidget(appWidgetId, views)
    }

    private fun fmtMmSs(totalSecs: Int): String {
      val s = totalSecs.coerceAtLeast(0)
      val m = s / 60
      val sec = s % 60
      return String.format(Locale.US, "%02d:%02d", m, sec)
    }

    private fun defaultData(context: Context): FocusWidgetData {
      val isEn = NativeDbExecutor.getCachedLanguage(context) == "en"
      return FocusWidgetData(
        timerText = "25:00",
        label = if (isEn) "Focus · Pomo" else "Фокус · Помо",
        statsText = if (isEn) "0 · 0m" else "0 · 0м",
        running = false,
        chronometerActive = false,
        countDown = false,
        chronometerBaseElapsedMs = SystemClock.elapsedRealtime()
      )
    }

    private fun loadFocusData(context: Context): FocusWidgetData {
      val isEn = NativeDbExecutor.getCachedLanguage(context) == "en"
      val zone = ZoneId.systemDefault()
      val today = LocalDate.now(zone)
      val startInstant = today.atStartOfDay(zone).toInstant()
      val endInstant = today.plusDays(1).atStartOfDay(zone).toInstant()
      val startMs = startInstant.toEpochMilli()
      val endMs = endInstant.toEpochMilli()
      // Widen SQL prefilter by +/- 1 day UTC so RFC3339 offsets (+00:00, Z, +/-HH:MM) are never missed
      val preStart = ReminderScheduler.formatUtcIso(startInstant.minusSeconds(86_400L).toEpochMilli())
      val preEnd = ReminderScheduler.formatUtcIso(endInstant.plusSeconds(86_400L).toEpochMilli())

      return NativeDbExecutor.withReadOnlyDb(context) { db ->
        var count = 0
        var secs = 0L
        db.rawQuery(
          """
          SELECT started_at, duration_sec
          FROM focus_sessions_log
          WHERE completed = 1
            AND started_at >= ?
            AND started_at < ?
          """.trimIndent(),
          arrayOf(preStart, preEnd)
        ).use { c ->
          while (c.moveToNext()) {
            val startedMs = ReminderScheduler.parseIsoMillis(c.getString(0)) ?: continue
            if (startedMs in startMs until endMs) {
              count += 1
              secs += c.getLong(1)
            }
          }
        }

        var defaultMins = 25
        var rtJson: String? = null
        db.rawQuery(
          "SELECT key, value FROM app_settings WHERE key IN ('focus_config', 'focus_runtime_state')",
          emptyArray()
        ).use { c ->
          while (c.moveToNext()) {
            val k = c.getString(0)
            val v = c.getString(1)
            if (k == "focus_config" && !v.isNullOrBlank()) {
              try {
                defaultMins = JSONObject(v).optInt("pomo_minutes", 25).coerceIn(1, 180)
              } catch (_: Throwable) {}
            } else if (k == "focus_runtime_state" && !v.isNullOrBlank()) {
              rtJson = v
            }
          }
        }

        var timerText = fmtMmSs(defaultMins * 60)
        var label = if (isEn) "Focus · Pomo" else "Фокус · Помо"
        var running = false
        var chronometerActive = false
        var countDown = false
        var baseElapsedMs = SystemClock.elapsedRealtime()

        if (!rtJson.isNullOrBlank()) {
          try {
            val obj = JSONObject(rtJson)
            val phase = obj.optString("phase", "idle")
            val mode = obj.optString("mode", "pomodoro")
            running = obj.optBoolean("running", false)
            val elapsed = obj.optInt("elapsed_secs", 0).coerceAtLeast(0)
            val target = obj.optInt("target_secs", defaultMins * 60).coerceAtLeast(0)
            val savedAt = obj.optLong("saved_at_epoch_secs", 0L)
            val delta = if (running && savedAt > 0L) {
              ((System.currentTimeMillis() / 1000L) - savedAt).coerceAtLeast(0L).toInt()
            } else 0
            val nowElapsed = SystemClock.elapsedRealtime()
            if (phase != "idle") {
              if (mode == "stopwatch") {
                val totalElapsed = (elapsed + delta).coerceAtLeast(0)
                timerText = fmtMmSs(totalElapsed)
                label = if (isEn) "Stopwatch" else "Секундомер"
                if (running) {
                  chronometerActive = true
                  countDown = false
                  baseElapsedMs = nowElapsed - totalElapsed * 1000L
                }
              } else {
                val rem = (target - (elapsed + delta)).coerceAtLeast(0)
                timerText = fmtMmSs(rem)
                label = when (phase) {
                  "short_break", "long_break" -> if (isEn) "Break" else "Перерыв"
                  else -> if (running) {
                    if (isEn) "Focusing" else "Фокус идёт"
                  } else {
                    if (isEn) "Paused" else "Пауза"
                  }
                }
                if (running && rem > 0) {
                  chronometerActive = true
                  countDown = true
                  baseElapsedMs = nowElapsed + rem * 1000L
                }
              }
            }
          } catch (_: Throwable) {}
        }

        val unit = if (isEn) "m" else "м"
        FocusWidgetData(
          timerText = timerText,
          label = label,
          statsText = "$count · ${secs / 60L}$unit",
          running = running,
          chronometerActive = chronometerActive,
          countDown = countDown,
          chronometerBaseElapsedMs = baseElapsedMs
        )
      } ?: defaultData(context)
    }
  }
}
