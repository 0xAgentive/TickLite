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
    var syncLastSeq = 0L
    var bgLastSeq = 0L
    NativeDbExecutor.withReadOnlyDb(context) { db ->
      db.rawQuery(
        "SELECT key, value FROM app_settings WHERE key IN ('sync_endpoint', 'sync_token', 'sync_last_seq', 'bg_reminder_last_seq')",
        emptyArray()
      ).use { c ->
        while (c.moveToNext()) {
          when (c.getString(0)) {
            "sync_endpoint" -> endpoint = c.getString(1)?.trim().orEmpty()
            "sync_token" -> token = c.getString(1)?.trim().orEmpty()
            "sync_last_seq" -> syncLastSeq = c.getString(1)?.trim()?.toLongOrNull() ?: 0L
            "bg_reminder_last_seq" -> bgLastSeq = c.getString(1)?.trim()?.toLongOrNull() ?: 0L
          }
        }
      }
    }
    if (!endpoint.startsWith("https://") && !endpoint.startsWith("http://")) return
    if (token.isEmpty()) return

    // BL-159 (D2): Use dedicated bg_reminder_last_seq cursor (NEVER mutate sync_last_seq),
    // correct ?since_seq= parameter, and bounded has_more pagination loop.
    var cursor = maxOf(syncLastSeq, bgLastSeq)
    val maxPages = 20
    val cutoffMs = System.currentTimeMillis() - 5L * 60_000L
    val nowIso = ReminderScheduler.formatUtcIso(System.currentTimeMillis())

    data class PulledReminderUpdate(
      val uid: String,
      val hasTitle: Boolean,
      val title: String,
      val listUid: String,
      val anchor: String?,
      val allDay: Boolean,
      val triggers: List<String>
    )

    var totalUpdated = 0
    for (page in 0 until maxPages) {
      val prevCursor = cursor
      val url = URL("${endpoint.trimEnd('/')}/v1/sync/pull?since_seq=$cursor&limit=100")
      val conn = (url.openConnection() as HttpURLConnection).apply {
        requestMethod = "GET"
        connectTimeout = 8000
        readTimeout = 8000
        setRequestProperty("Authorization", "Bearer $token")
        setRequestProperty("Accept", "application/json")
      }
      var hasMore = false
      var pageOpsCount = 0
      var nextCursor = cursor
      val updates = mutableListOf<PulledReminderUpdate>()
      try {
        if (conn.responseCode !in 200..299) break
        val body = BufferedReader(InputStreamReader(conn.inputStream, Charsets.UTF_8)).use { it.readText() }
        val root = JSONObject(body)
        hasMore = root.optBoolean("has_more", false)
        nextCursor = root.optLong("server_seq", cursor)
        val ops = root.optJSONArray("ops") ?: break
        pageOpsCount = ops.length()
        if (pageOpsCount == 0) break

        for (i in 0 until ops.length()) {
          val op = ops.optJSONObject(i) ?: continue
          if (op.optString("entity_type") != "item") continue
          val uid = op.optString("entity_uid").trim()
          if (uid.isEmpty()) continue
          val payload = op.optJSONObject("payload_json") ?: continue
          val hasRem = payload.has("reminders")
          val hasDue = payload.has("due_at")
          val hasStart = payload.has("start_at")
          val hasStatus = payload.has("status")
          if (!hasRem && !hasDue && !hasStart && !hasStatus) continue

          val opKind = op.optString("op_kind", "upsert")
          if (opKind == "delete") {
            updates.add(PulledReminderUpdate(uid, false, "TickLite", "inbox", null, false, emptyList()))
            continue
          }
          val status = if (hasStatus) payload.optString("status", "open") else "open"
          val hasTitle = payload.has("title") && !payload.isNull("title") && payload.optString("title", "").isNotBlank()
          val title = if (hasTitle) payload.optString("title", "").trim() else "TickLite"
          val listUid = payload.optString("list_uid", "inbox").trim().ifEmpty { "inbox" }
          val allDay = payload.optBoolean("all_day", false)
          if (hasStatus && status != "open") {
            updates.add(PulledReminderUpdate(uid, hasTitle, title, listUid, null, allDay, emptyList()))
            continue
          }
          // Explicit due_at: null clears reminders when start_at is absent or null
          val dueNull = hasDue && (payload.isNull("due_at") || payload.optString("due_at", "").let { it.isBlank() || it == "null" })
          val startVal = if (hasStart) payload.optString("start_at", "").takeIf { !payload.isNull("start_at") && it.isNotBlank() && it != "null" } else null
          val dueVal = if (hasDue) payload.optString("due_at", "").takeIf { !payload.isNull("due_at") && it.isNotBlank() && it != "null" } else null
          if (dueNull && startVal == null) {
            updates.add(PulledReminderUpdate(uid, hasTitle, title, listUid, null, allDay, emptyList()))
            continue
          }

          var anchor = startVal ?: dueVal
          var effAllDay = allDay
          var remArr = if (hasRem) payload.optJSONArray("reminders") else null
          if (hasRem && (payload.isNull("reminders") || (remArr != null && remArr.length() == 0))) {
            updates.add(PulledReminderUpdate(uid, hasTitle, title, listUid, anchor, effAllDay, emptyList()))
            continue
          }
          // For partial Patch ops missing reminders/anchor, look up existing local item values.
          if (remArr == null || anchor == null) {
            NativeDbExecutor.withReadOnlyDb(context) { db ->
              db.rawQuery(
                "SELECT start_at, due_at, all_day, COALESCE(reminders_json, '[]') FROM items WHERE uid = ?",
                arrayOf(uid)
              ).use { c ->
                if (c.moveToFirst()) {
                  if (anchor == null) {
                    anchor = c.getString(0)?.takeIf { it.isNotBlank() }
                      ?: c.getString(1)?.takeIf { it.isNotBlank() }
                  }
                  if (!payload.has("all_day")) {
                    effAllDay = c.getInt(2) != 0
                  }
                  if (remArr == null) {
                    val rawJson = c.getString(3)
                    remArr = try { org.json.JSONArray(rawJson) } catch (_: Throwable) { null }
                  }
                }
              }
            }
          }
          val resolvedAnchor = anchor ?: continue
          val arr = remArr ?: continue
          val trigs = mutableListOf<String>()
          for (j in 0 until arr.length()) {
            val tr = arr.optString(j, "").trim()
            if (tr.isNotEmpty()) {
              computeTriggerUtcZ(tr, resolvedAnchor, effAllDay, cutoffMs)?.let { trigs.add(it) }
            }
          }
          updates.add(PulledReminderUpdate(uid, hasTitle, title, listUid, resolvedAnchor, effAllDay, trigs))
        }
      } catch (e: Throwable) {
        ReminderScheduler.logDiag(context, "warn", "bg_pull_err", e.message ?: "error")
        break
      } finally {
        conn.disconnect()
      }

      if (updates.isNotEmpty() || nextCursor > prevCursor) {
        // NEVER write to `items` here: Android's system SQLite lacks FTS5 and triggers `items_fts_ai`.
        // Metadata for not-yet-synced PC items lives in SharedPreferences(BG_META_PREFS).
        val committed = NativeDbExecutor.withReadWriteTx(context) { rw ->
          for (u in updates) {
            // BL-161 parity: preserve active snoozed_until and never re-queue fired or past-dismissed slots.
            val activeSnoozes = mutableMapOf<String, String>()
            rw.rawQuery(
              "SELECT trigger_at, snoozed_until FROM reminder_queue WHERE item_uid = ? AND checklist_id IS NULL AND status = 'pending' AND snoozed_until IS NOT NULL AND snoozed_until > ?",
              arrayOf(u.uid, nowIso)
            ).use { c ->
              while (c.moveToNext()) {
                activeSnoozes[c.getString(0)] = c.getString(1)
              }
            }
            val handled = mutableSetOf<String>()
            rw.rawQuery(
              "SELECT trigger_at FROM reminder_queue WHERE item_uid = ? AND checklist_id IS NULL AND (status = 'fired' OR (status = 'dismissed' AND trigger_at <= ?))",
              arrayOf(u.uid, nowIso)
            ).use { c ->
              while (c.moveToNext()) {
                handled.add(c.getString(0))
              }
            }
            rw.execSQL("DELETE FROM reminder_queue WHERE item_uid = ? AND checklist_id IS NULL AND status = 'pending'", arrayOf(u.uid))
            for (t in u.triggers) {
              if (handled.contains(t)) continue
              val snz = activeSnoozes[t]
              rw.execSQL(
                "INSERT INTO reminder_queue(item_uid, checklist_id, trigger_at, snoozed_until, status) VALUES (?, NULL, ?, ?, 'pending')",
                arrayOf<Any?>(u.uid, t, snz)
              )
            }
          }
          if (nextCursor > prevCursor) {
            rw.execSQL(
              "INSERT INTO app_settings(key, value) VALUES ('bg_reminder_last_seq', ?) ON CONFLICT(key) DO UPDATE SET value = excluded.value",
              arrayOf<Any>(nextCursor.toString())
            )
          }
          true
        } == true
        if (!committed) {
          ReminderScheduler.logDiag(context, "warn", "bg_pull_tx_failed", "cursor stayed at $prevCursor")
          break
        }
        val bgPrefs = context.getSharedPreferences(ReminderScheduler.BG_META_PREFS, Context.MODE_PRIVATE)
        val editor = bgPrefs.edit()
        for (u in updates) {
          if (u.triggers.isNotEmpty()) {
            val prevMeta = bgPrefs.getString(u.uid, null)?.let {
              try { JSONObject(it) } catch (_: Throwable) { null }
            }
            val effectiveTitle = when {
              u.hasTitle -> u.title
              prevMeta != null && prevMeta.optString("title", "").isNotBlank() -> prevMeta.optString("title")
              else -> u.title
            }
            val meta = JSONObject().apply {
              put("title", effectiveTitle)
              put("list_uid", u.listUid)
              if (u.anchor != null) put("due_at", u.anchor)
              put("all_day", u.allDay)
            }
            editor.putString(u.uid, meta.toString())
          } else {
            editor.remove(u.uid)
          }
        }
        editor.apply()
        totalUpdated += updates.size
        if (nextCursor > prevCursor) {
          cursor = nextCursor
        }
      }
      if (!hasMore || pageOpsCount == 0 || cursor <= prevCursor) {
        break
      }
    }
    if (totalUpdated > 0) {
      ReminderScheduler.logDiag(context, "info", "bg_pull_reminders", "updated=$totalUpdated cursor=$cursor")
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
