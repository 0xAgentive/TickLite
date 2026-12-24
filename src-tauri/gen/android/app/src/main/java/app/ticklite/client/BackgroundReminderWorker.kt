package app.ticklite.client

import android.content.Context
import androidx.work.Worker
import androidx.work.WorkerParameters
import org.json.JSONObject
import java.io.BufferedReader
import java.io.InputStreamReader
import java.net.HttpURLConnection
import java.net.URL
import java.time.Instant
import java.time.LocalTime
import java.time.OffsetDateTime
import java.time.ZoneId

class BackgroundReminderWorker(
  appContext: Context,
  workerParams: WorkerParameters
) : Worker(appContext, workerParams) {

  override fun doWork(): Result {
    return try {
      // Lightweight bounded delta pull so PC-created reminders arrive while backgrounded
      // without mutating sync_last_seq (foreground Rust engine replays full HLC ops).
      pullPendingRemindersLight(applicationContext)
      ReminderScheduler.scheduleNextAlarm(applicationContext)
      TodayWidgetProvider.refreshAllSync(applicationContext)
      FocusWidgetProvider.refreshAllSync(applicationContext)
      Result.success()
    } catch (e: Throwable) {
      ReminderScheduler.logDiag(
        applicationContext,
        "error",
        "worker_failed",
        e.message ?: e.javaClass.simpleName
      )
      Result.success()
    }
  }

  private fun pullPendingRemindersLight(context: Context) {
    val dbFile = ReminderScheduler.resolveDbFile(context)
    if (!dbFile.exists() || !dbFile.canRead()) return

    var endpoint = ""
    var token = ""
    var lastSeq = 0L
    NativeDbExecutor.withReadOnlyDb(context) { db ->
      db.rawQuery(
        "SELECT key, value FROM app_settings WHERE key IN ('sync_endpoint', 'sync_token', 'sync_last_seq')",
        emptyArray()
      ).use { c ->
        while (c.moveToNext()) {
          when (c.getString(0)) {
            "sync_endpoint" -> endpoint = c.getString(1)?.trim().orEmpty()
            "sync_token" -> token = c.getString(1)?.trim().orEmpty()
            "sync_last_seq" -> lastSeq = c.getString(1)?.trim()?.toLongOrNull() ?: 0L
          }
        }
      }
    }
    if (!endpoint.startsWith("https://") && !endpoint.startsWith("http://")) return
    if (token.isEmpty()) return

    val url = URL("${endpoint.trimEnd('/')}/v1/sync/pull?since=$lastSeq&limit=50")
    val conn = (url.openConnection() as HttpURLConnection).apply {
      requestMethod = "GET"
      connectTimeout = 8000
      readTimeout = 8000
      setRequestProperty("Authorization", "Bearer $token")
      setRequestProperty("Accept", "application/json")
    }
    try {
      if (conn.responseCode !in 200..299) return
      val body = BufferedReader(InputStreamReader(conn.inputStream, Charsets.UTF_8)).use { it.readText() }
      val root = JSONObject(body)
      val ops = root.optJSONArray("ops") ?: return
      if (ops.length() == 0) return

      data class PulledReminderUpdate(
        val uid: String,
        val title: String,
        val listUid: String,
        val anchor: String?,
        val allDay: Boolean,
        val triggers: List<String>
      )

      val updates = mutableListOf<PulledReminderUpdate>()
      val cutoffMs = System.currentTimeMillis() - 5L * 60_000L
      val nowIso = ReminderScheduler.formatUtcIso(System.currentTimeMillis())
      for (i in 0 until ops.length()) {
        val op = ops.optJSONObject(i) ?: continue
        if (op.optString("entity_type") != "item") continue
        val uid = op.optString("entity_uid").trim()
        if (uid.isEmpty()) continue
        val payload = op.optJSONObject("payload_json") ?: continue
        if (!payload.has("reminders") && !payload.has("due_at") && !payload.has("start_at")) continue
        val status = payload.optString("status", "open")
        val title = payload.optString("title", "").trim().ifEmpty { "TickLite" }
        val listUid = payload.optString("list_uid", "inbox").trim().ifEmpty { "inbox" }
        val allDay = payload.optBoolean("all_day", false)
        if (status != "open") {
          updates.add(PulledReminderUpdate(uid, title, listUid, null, allDay, emptyList()))
          continue
        }
        val anchor = payload.optString("start_at", "").takeIf { it.isNotBlank() && it != "null" }
          ?: payload.optString("due_at", "").takeIf { it.isNotBlank() && it != "null" }
          ?: continue
        val arr = payload.optJSONArray("reminders") ?: continue
        val trigs = mutableListOf<String>()
        for (j in 0 until arr.length()) {
          val tr = arr.optString(j, "").trim()
          if (tr.isNotEmpty()) {
            computeTriggerUtcZ(tr, anchor, allDay, cutoffMs)?.let { trigs.add(it) }
          }
        }
        if (trigs.isNotEmpty()) {
          updates.add(PulledReminderUpdate(uid, title, listUid, anchor, allDay, trigs))
        }
      }
      if (updates.isNotEmpty()) {
        NativeDbExecutor.withReadWriteTx(context) { rw ->
          for (u in updates) {
            if (u.triggers.isNotEmpty()) {
              // Ensure brand-new PC-created tasks exist locally so ReminderScheduler's JOIN items succeeds.
              rw.execSQL(
                "INSERT OR IGNORE INTO items(uid, kind, status, title, list_uid, due_at, all_day, updated_at) VALUES (?, 'task', 'open', ?, ?, ?, ?, ?)",
                arrayOf<Any?>(u.uid, u.title, u.listUid, u.anchor, if (u.allDay) 1 else 0, nowIso)
              )
            }
            rw.execSQL("DELETE FROM reminder_queue WHERE item_uid = ? AND checklist_id IS NULL AND status = 'pending'", arrayOf(u.uid))
            for (t in u.triggers) {
              rw.execSQL(
                "INSERT INTO reminder_queue(item_uid, checklist_id, trigger_at, status) VALUES (?, NULL, ?, 'pending')",
                arrayOf(u.uid, t)
              )
            }
          }
        }
        ReminderScheduler.logDiag(context, "info", "bg_pull_reminders", "updated=${updates.size}")
      }
    } catch (e: Throwable) {
      ReminderScheduler.logDiag(context, "warn", "bg_pull_err", e.message ?: "error")
    } finally {
      conn.disconnect()
    }
  }

  private fun computeTriggerUtcZ(
    trigger: String,
    anchorIso: String,
    allDay: Boolean,
    cutoffMs: Long
  ): String? {
    return try {
      val clean = trigger.trim().removePrefix("TRIGGER:")
      val neg = clean.startsWith("-")
      val durRaw = if (neg) clean.substring(1) else clean
      if (!durRaw.startsWith("P")) return null
      val rest = durRaw.substring(1)
      val tIdx = rest.indexOf('T')
      val datePart = if (tIdx >= 0) rest.substring(0, tIdx) else rest
      val timePart = if (tIdx >= 0) rest.substring(tIdx + 1) else ""

      var totalSecs = 0L
      var num = StringBuilder()
      for (ch in datePart) {
        if (ch.isDigit()) {
          num.append(ch)
        } else {
          val v = num.toString().toLongOrNull() ?: return null
          num = StringBuilder()
          when (ch) {
            'W' -> totalSecs += v * 7L * 86_400L
            'D' -> totalSecs += v * 86_400L
            else -> return null
          }
        }
      }
      for (ch in timePart) {
        if (ch.isDigit()) {
          num.append(ch)
        } else {
          val v = num.toString().toLongOrNull() ?: return null
          num = StringBuilder()
          when (ch) {
            'H' -> totalSecs += v * 3_600L
            'M' -> totalSecs += v * 60L
            'S' -> totalSecs += v
            else -> return null
          }
        }
      }

      val baseInstant = try {
        Instant.parse(anchorIso)
      } catch (_: Throwable) {
        OffsetDateTime.parse(anchorIso).toInstant()
      }
      val anchor = if (allDay) {
        val zone = ZoneId.systemDefault()
        val civil = baseInstant.atZone(zone).toLocalDate()
        val anchorTime = if (neg || totalSecs == 0L) LocalTime.of(9, 0) else LocalTime.MIDNIGHT
        civil.atTime(anchorTime).atZone(zone).toInstant()
      } else {
        baseInstant
      }
      val deltaSecs = if (neg) -totalSecs else totalSecs
      val ms = anchor.plusSeconds(deltaSecs).toEpochMilli()
      if (ms <= cutoffMs) null else ReminderScheduler.formatUtcIso(ms)
    } catch (_: Throwable) {
      null
    }
  }

  companion object {
    const val CHANNEL_ID = ReminderScheduler.CHANNEL_ID
    const val WORK_NAME = "ticklite_background_reminders"

    fun ensureChannel(context: Context) {
      ReminderScheduler.ensureChannel(context)
    }
  }
}
