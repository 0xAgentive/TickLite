package app.ticklite.client

import android.Manifest
import android.app.AlarmManager
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.content.Context
import android.content.Intent
import android.content.SharedPreferences
import android.content.pm.PackageManager
import android.database.sqlite.SQLiteDatabase
import android.graphics.Color
import android.media.AudioAttributes
import android.media.RingtoneManager
import android.os.Build
import androidx.core.app.NotificationCompat
import androidx.core.app.NotificationManagerCompat
import androidx.core.content.ContextCompat
import org.json.JSONObject
import java.io.File
import java.time.Instant
import java.time.LocalDate
import java.time.LocalDateTime
import java.time.OffsetDateTime
import java.time.ZoneId
import java.time.ZoneOffset
import java.time.format.DateTimeFormatter
import java.time.format.DateTimeFormatterBuilder
import java.util.Locale

object ReminderScheduler {
  const val CHANNEL_ID = "ticklite_reminders"
  const val PREFS_NAME = "ticklite_reminders_fired"
  const val BG_META_PREFS = "ticklite_bg_reminder_meta"
  const val KEY_FIRED = "fired_ids"

  const val ACTION_ALARM_FIRE = "app.ticklite.client.ACTION_REMINDER_ALARM"
  const val ACTION_COMPLETE_TASK = "app.ticklite.client.ACTION_COMPLETE_TASK"
  const val ACTION_SNOOZE_15M = "app.ticklite.client.ACTION_SNOOZE_15M"
  const val ACTION_SNOOZE_1H = "app.ticklite.client.ACTION_SNOOZE_1H"
  const val ACTION_SNOOZE_3H = "app.ticklite.client.ACTION_SNOOZE_3H"
  const val ACTION_SNOOZE_TOMORROW = "app.ticklite.client.ACTION_SNOOZE_TOMORROW"
  const val ACTION_START_FOCUS = "app.ticklite.client.ACTION_START_FOCUS"
  const val ACTION_WONT_DO = "app.ticklite.client.ACTION_WONT_DO"

  const val EXTRA_REMINDER_ID = "rem_id"
  const val EXTRA_ITEM_UID = "item_uid"
  const val EXTRA_NOTIF_ID = "notif_id"

  private const val ALARM_REQ_CODE = 7701
  private const val FIRED_TTL_MS = 7L * 86_400_000L
  private const val DUE_LOOKBACK_MS = 48L * 3_600_000L

  private val UTC_ISO_FMT: DateTimeFormatter = DateTimeFormatter
    .ofPattern("yyyy-MM-dd'T'HH:mm:ss'Z'", Locale.US)
    .withZone(ZoneOffset.UTC)

  private val TIME_HH_MM_FMT: DateTimeFormatter = DateTimeFormatter
    .ofPattern("HH:mm", Locale.US)

  private val FLEX_OFFSET_DT_FMT: DateTimeFormatter = DateTimeFormatterBuilder()
    .parseCaseInsensitive()
    .append(DateTimeFormatter.ISO_LOCAL_DATE_TIME)
    .appendOffset("+HHmm", "Z")
    .toFormatter(Locale.ROOT)

  private data class NotifConfig(
    val mode: String = "auto",
    val showDetails: String = "always",
    val showDescription: Boolean = true,
    val showChecklist: Boolean = true,
    val showSubtasks: Boolean = true,
    val quickActions: List<String> = listOf("complete", "snooze_15m", "snooze_1h"),
    val accentColor: Int = NativeDbExecutor.DEFAULT_ACCENT_COLOR,
    val language: String = "ru",
    val jediMode: String = "off",
    val jediQuietAlarms: Boolean = true,
    val jediVacationMode: Boolean = false
  )

  fun hasColumn(db: SQLiteDatabase, table: String, column: String): Boolean {
    return try {
      db.rawQuery("PRAGMA table_info($table)", emptyArray()).use { c ->
        val nameIdx = c.getColumnIndex("name")
        if (nameIdx < 0) return false
        while (c.moveToNext()) {
          if (c.getString(nameIdx).equals(column, ignoreCase = true)) return true
        }
      }
      false
    } catch (_: Throwable) {
      false
    }
  }

  fun resolveDbFile(context: Context): File = NativeDbExecutor.resolveDbFile(context)

  fun readBgMeta(context: Context, itemUid: String): JSONObject? {
    if (itemUid.isBlank()) return null
    val prefs = context.getSharedPreferences(BG_META_PREFS, Context.MODE_PRIVATE)
    val raw = prefs.getString(itemUid, null) ?: return null
    return try {
      JSONObject(raw)
    } catch (e: Throwable) {
      logDiag(context, "warn", "bg_meta_corrupt", "uid=$itemUid err=${e.message ?: e.javaClass.simpleName}")
      prefs.edit().remove(itemUid).commit()
      null
    }
  }

  private fun loadValidBgMeta(context: Context, db: SQLiteDatabase): Map<String, JSONObject> {
    val prefs = context.getSharedPreferences(BG_META_PREFS, Context.MODE_PRIVATE)
    if (prefs.all.isEmpty()) return emptyMap()
    val hasToken = try {
      db.rawQuery("SELECT value FROM app_settings WHERE key = 'sync_token' LIMIT 1", emptyArray()).use { c ->
        c.moveToFirst() && !c.getString(0).isNullOrBlank()
      }
    } catch (e: Throwable) {
      logDiag(context, "warn", "bg_meta_token_check_failed", e.message ?: "error")
      true
    }
    if (!hasToken) {
      prefs.edit().clear().commit()
      return emptyMap()
    }
    val valid = mutableMapOf<String, JSONObject>()
    val allKeys = prefs.all.keys.toList()
    for (uid in allKeys) {
      readBgMeta(context, uid)?.let { valid[uid] = it }
    }
    if (valid.isEmpty()) return emptyMap()

    val toPrune = mutableSetOf<String>()
    val chunked = valid.keys.toList().chunked(200)
    for (chunk in chunked) {
      val ph = chunk.joinToString(",") { "?" }
      val args = chunk.toTypedArray()
      try {
        // Any item now synced into `items` no longer needs BG_META_PREFS fallback.
        db.rawQuery("SELECT uid FROM items WHERE uid IN ($ph)", args).use { c ->
          while (c.moveToNext()) toPrune.add(c.getString(0))
        }
        // Keep entries with pending reminders OR recently fired reminders (48h) so notification Snooze works.
        val firedKeepIso = formatUtcIso(System.currentTimeMillis() - DUE_LOOKBACK_MS)
        val withActive = mutableSetOf<String>()
        db.rawQuery(
          "SELECT DISTINCT item_uid FROM reminder_queue WHERE (status = 'pending' OR (status = 'fired' AND REPLACE(COALESCE(snoozed_until, trigger_at), '+00:00', 'Z') >= ?)) AND item_uid IN ($ph)",
          arrayOf(firedKeepIso, *args)
        ).use { c ->
          while (c.moveToNext()) withActive.add(c.getString(0))
        }
        for (uid in chunk) {
          if (!withActive.contains(uid)) toPrune.add(uid)
        }
      } catch (e: Throwable) {
        logDiag(context, "warn", "bg_meta_prune_failed", e.message ?: "error")
      }
    }
    if (toPrune.isNotEmpty()) {
      val ed = prefs.edit()
      for (uid in toPrune) {
        ed.remove(uid)
        valid.remove(uid)
      }
      ed.commit()
    }
    return valid
  }

  private fun parseLanguage(prefs: JSONObject?): String {
    val raw = prefs?.optString("language", "ru")?.trim()?.lowercase(Locale.ROOT).orEmpty()
    return if (raw.startsWith("en")) "en" else "ru"
  }

  private fun parseAccentHex(prefs: JSONObject?): String? {
    if (prefs == null) return null
    val customHex = prefs.optString("custom_accent", "").trim()
    if (customHex.isNotEmpty()) {
      val normalized = if (customHex.startsWith("#")) customHex else "#$customHex"
      return try {
        Color.parseColor(normalized)
        normalized
      } catch (_: Throwable) {
        null
      }
    }
    return when (prefs.optString("theme", "obsidian-neon")) {
      "plum", "ticktick-plum" -> "#9B7ED9"
      else -> "#8A04ED"
    }
  }

  private fun colorFromHex(hex: String?): Int {
    if (hex.isNullOrBlank()) return NativeDbExecutor.DEFAULT_ACCENT_COLOR
    return try {
      Color.parseColor(if (hex.startsWith("#")) hex else "#$hex")
    } catch (_: Throwable) {
      NativeDbExecutor.DEFAULT_ACCENT_COLOR
    }
  }

  fun loadAppPrefsJson(context: Context): JSONObject? {
    return NativeDbExecutor.withReadOnlyDb(context) { db ->
      db.rawQuery("SELECT value FROM app_settings WHERE key = 'app_prefs_v1' LIMIT 1", emptyArray()).use { c ->
        if (c.moveToFirst()) {
          val raw = c.getString(0)
          if (!raw.isNullOrBlank()) {
            val json = JSONObject(raw)
            NativeDbExecutor.cachePrefs(context, parseLanguage(json), parseAccentHex(json))
            json
          } else null
        } else null
      }
    }
  }

  fun resolveAccentColor(context: Context): Int = NativeDbExecutor.getCachedAccentColor(context)

  private fun loadNotifConfig(context: Context): NotifConfig {
    val prefs = loadAppPrefsJson(context)
    val lang = if (prefs != null) parseLanguage(prefs) else NativeDbExecutor.getCachedLanguage(context)
    val accentColor = if (prefs != null) {
      colorFromHex(parseAccentHex(prefs))
    } else {
      NativeDbExecutor.getCachedAccentColor(context)
    }
    val notifObj = prefs?.optJSONObject("notifications")
      ?: return NotifConfig(accentColor = accentColor, language = lang)
    val arr = notifObj.optJSONArray("quick_actions")
    val actions = mutableListOf<String>()
    if (arr != null) {
      for (i in 0 until arr.length()) {
        val id = arr.optString(i, "").trim()
        if (id.isNotEmpty() && !actions.contains(id)) actions.add(id)
      }
    }
    return NotifConfig(
      mode = notifObj.optString("mode", "auto").trim().lowercase(Locale.ROOT),
      showDetails = notifObj.optString("show_details", "always").trim().lowercase(Locale.ROOT),
      showDescription = notifObj.optBoolean("show_description", true),
      showChecklist = notifObj.optBoolean("show_checklist", true),
      showSubtasks = notifObj.optBoolean("show_subtasks", true),
      quickActions = if (actions.isEmpty()) listOf("complete", "snooze_15m", "snooze_1h") else actions.take(3),
      accentColor = accentColor,
      language = lang,
      jediMode = prefs.optString("jedi_mode", "off").trim().lowercase(Locale.ROOT),
      jediQuietAlarms = prefs.optBoolean("jedi_quiet_alarms", true),
      jediVacationMode = prefs.optBoolean("jedi_vacation_mode", false)
    )
  }

  fun logDiag(context: Context, level: String, event: String, message: String) {
    try {
      val logDir = File(context.dataDir, "logs")
      if (!logDir.exists()) logDir.mkdirs()
      val logFile = File(logDir, "ticklite-diag.jsonl")
      if (logFile.exists() && logFile.length() > 2 * 1024 * 1024) {
        logFile.writeText("")
      }
      val row = JSONObject().apply {
        put("ts", formatUtcIso(System.currentTimeMillis()))
        put("level", level)
        put("source", "android")
        put("event", event)
        put("message", message)
      }
      logFile.appendText(row.toString() + "\n")
    } catch (_: Throwable) {
    }
  }

  fun formatUtcIso(ms: Long): String = UTC_ISO_FMT.format(Instant.ofEpochMilli(ms))

  fun parseIsoMillis(raw: String?): Long? {
    if (raw.isNullOrBlank()) return null
    val s = raw.trim()
    val candidate = if (s.contains(' ') && !s.contains('T')) s.replace(' ', 'T') else s
    return try {
      Instant.parse(candidate).toEpochMilli()
    } catch (_: Throwable) {
      try {
        OffsetDateTime.parse(candidate).toInstant().toEpochMilli()
      } catch (_: Throwable) {
        try {
          OffsetDateTime.parse(candidate, FLEX_OFFSET_DT_FMT).toInstant().toEpochMilli()
        } catch (_: Throwable) {
          try {
            LocalDateTime.parse(candidate).toInstant(ZoneOffset.UTC).toEpochMilli()
          } catch (_: Throwable) {
            try {
              LocalDate.parse(candidate).atStartOfDay(ZoneOffset.UTC).toInstant().toEpochMilli()
            } catch (_: Throwable) {
              null
            }
          }
        }
      }
    }
  }

  private fun loadFiredMap(prefs: SharedPreferences, nowMs: Long): Pair<JSONObject, Boolean> {
    var pruned = false
    val raw = try {
      prefs.getString(KEY_FIRED, null)
    } catch (_: ClassCastException) {
      // Legacy StringSet storage; migrate cleanly to JSONObject map
      pruned = true
      null
    }
    val out = JSONObject()
    if (raw.isNullOrBlank()) return out to pruned
    try {
      val src = JSONObject(raw)
      val keys = src.keys()
      while (keys.hasNext()) {
        val k = keys.next()
        val ts = src.optLong(k, -1L)
        if (ts > 0L && (nowMs - ts) <= FIRED_TTL_MS) {
          out.put(k, ts)
        } else {
          pruned = true
        }
      }
    } catch (_: Throwable) {
      pruned = true
    }
    return out to pruned
  }

  private fun saveFiredMap(prefs: SharedPreferences, map: JSONObject) {
    prefs.edit().remove(KEY_FIRED).putString(KEY_FIRED, map.toString()).apply()
  }

  fun ensureChannel(context: Context, language: String? = null) {
    if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O) {
      val mgr = context.getSystemService(Context.NOTIFICATION_SERVICE) as? NotificationManager ?: return
      val isEn = (language ?: NativeDbExecutor.getCachedLanguage(context)) == "en"
      val chName = if (isEn) "TickLite Reminders" else "TickLite Напоминания"
      val chDesc = if (isEn) {
        "Task and focus reminders from TickLite"
      } else {
        "Напоминания о задачах и фокусе TickLite"
      }
      val existing = mgr.getNotificationChannel(CHANNEL_ID)
      if (existing == null) {
        val soundUri = RingtoneManager.getDefaultUri(RingtoneManager.TYPE_NOTIFICATION)
        val audioAttrs = AudioAttributes.Builder()
          .setUsage(AudioAttributes.USAGE_NOTIFICATION_EVENT)
          .setContentType(AudioAttributes.CONTENT_TYPE_SONIFICATION)
          .build()
        val ch = NotificationChannel(
          CHANNEL_ID,
          chName,
          NotificationManager.IMPORTANCE_HIGH
        ).apply {
          description = chDesc
          enableVibration(true)
          vibrationPattern = longArrayOf(0L, 180L, 100L, 180L)
          setSound(soundUri, audioAttrs)
        }
        mgr.createNotificationChannel(ch)
      } else if (existing.name?.toString() != chName || existing.description != chDesc) {
        val updated = NotificationChannel(CHANNEL_ID, chName, existing.importance).apply {
          description = chDesc
        }
        mgr.createNotificationChannel(updated)
      }
    }
  }

  private fun hasNotifPermission(context: Context): Boolean {
    return if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
      ContextCompat.checkSelfPermission(
        context,
        Manifest.permission.POST_NOTIFICATIONS
      ) == PackageManager.PERMISSION_GRANTED
    } else {
      true
    }
  }

  fun scheduleNextAlarm(context: Context) {
    val dbFile = resolveDbFile(context)
    if (!dbFile.exists() || !dbFile.canRead()) return
    val am = context.getSystemService(Context.ALARM_SERVICE) as? AlarmManager ?: return

    val cfg = loadNotifConfig(context)
    val intent = Intent(context, ReminderAlarmReceiver::class.java).apply {
      action = ACTION_ALARM_FIRE
    }
    val pi = PendingIntent.getBroadcast(
      context,
      ALARM_REQ_CODE,
      intent,
      PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE
    )
    if (cfg.mode == "off") {
      am.cancel(pi)
      return
    }

    // Fire any due reminders ONCE before querying only future pending alarms
    fireDueRemindersNow(context)

    val prefs = context.getSharedPreferences(PREFS_NAME, Context.MODE_PRIVATE)
    val nowMs = System.currentTimeMillis()
    val nowIso = formatUtcIso(nowMs)
    val (firedMap, pruned) = loadFiredMap(prefs, nowMs)
    if (pruned) {
      saveFiredMap(prefs, firedMap)
    }

    val nextTriggerMs: Long? = NativeDbExecutor.withReadOnlyDb(context) { db ->
      val bgMetaMap = loadValidBgMeta(context, db)
      val bgKeys = bgMetaMap.keys.take(200)
      val itemFilterSql = if (bgKeys.isEmpty()) {
        "AND i.uid IS NOT NULL"
      } else {
        "AND (i.uid IS NOT NULL OR rq.item_uid IN (${bgKeys.joinToString(",") { "?" }}))"
      }
      val jediActive = cfg.jediMode != "off"
      val quietAllDaySql = if (jediActive && cfg.jediQuietAlarms && hasColumn(db, "items", "all_day")) {
        "AND COALESCE(i.all_day, 0) = 0"
      } else {
        ""
      }
      val vacWorkSql = if (jediActive && cfg.jediVacationMode && hasColumn(db, "lists", "is_work_scope")) {
        "AND COALESCE((SELECT l.is_work_scope FROM lists l WHERE l.uid = i.list_uid), 0) = 0"
      } else {
        ""
      }
      val nextArgs = mutableListOf<String>().apply {
        addAll(bgKeys)
        add(nowIso)
      }.toTypedArray()
      var candidate: Long? = null
      db.rawQuery(
        """
        SELECT rq.id, rq.item_uid, REPLACE(COALESCE(rq.snoozed_until, rq.trigger_at), '+00:00', 'Z'), i.uid
        FROM reminder_queue rq
        LEFT JOIN items i ON i.uid = rq.item_uid
        LEFT JOIN checklist_items ci ON ci.item_uid = rq.item_uid AND ci.id = rq.checklist_id
        WHERE rq.status = 'pending'
          AND COALESCE(i.status, 'open') = 'open'
          $itemFilterSql
          $quietAllDaySql
          $vacWorkSql
          AND (rq.checklist_id IS NULL OR COALESCE(ci.completed, 0) = 0)
          AND REPLACE(COALESCE(rq.snoozed_until, rq.trigger_at), '+00:00', 'Z') > ?
        ORDER BY REPLACE(COALESCE(rq.snoozed_until, rq.trigger_at), '+00:00', 'Z') ASC
        LIMIT 25
        """.trimIndent(),
        nextArgs
      ).use { c ->
        while (c.moveToNext()) {
          val remId = c.getLong(0)
          val itemUid = c.getString(1) ?: ""
          if (c.isNull(3) && !bgMetaMap.containsKey(itemUid)) continue
          val trigMs = parseIsoMillis(c.getString(2)) ?: continue
          if (trigMs <= nowMs) continue
          val key = "$remId:$trigMs"
          if (firedMap.has(key)) continue
          if (candidate == null || trigMs < candidate!!) {
            candidate = trigMs
          }
        }
      }
      candidate
    }

    val triggerAt = nextTriggerMs ?: run {
      am.cancel(pi)
      return
    }

    val showIntent = Intent(context, MainActivity::class.java).apply {
      addFlags(Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_ACTIVITY_SINGLE_TOP)
    }
    val showPi = PendingIntent.getActivity(
      context,
      ALARM_REQ_CODE + 1,
      showIntent,
      PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE
    )

    try {
      if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.LOLLIPOP) {
        am.setAlarmClock(AlarmManager.AlarmClockInfo(triggerAt, showPi), pi)
      } else {
        am.setExact(AlarmManager.RTC_WAKEUP, triggerAt, pi)
      }
    } catch (se: SecurityException) {
      logDiag(context, "warn", "alarm_clock_denied", se.message ?: "SecurityException")
      try {
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.M) {
          am.setExactAndAllowWhileIdle(AlarmManager.RTC_WAKEUP, triggerAt, pi)
        } else {
          am.setExact(AlarmManager.RTC_WAKEUP, triggerAt, pi)
        }
      } catch (se2: SecurityException) {
        logDiag(context, "warn", "alarm_exact_denied", se2.message ?: "SecurityException")
        try {
          if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.M) {
            am.setAndAllowWhileIdle(AlarmManager.RTC_WAKEUP, triggerAt, pi)
          } else {
            am.set(AlarmManager.RTC_WAKEUP, triggerAt, pi)
          }
        } catch (e3: Throwable) {
          logDiag(context, "error", "alarm_fallback_failed", e3.message ?: e3.javaClass.simpleName)
        }
      }
    }
  }

  private fun buildRichBody(
    db: SQLiteDatabase,
    itemUid: String,
    rawDesc: String?,
    listName: String?,
    timeFmt: String,
    cfg: NotifConfig
  ): Pair<String, String> {
    val isEn = cfg.language == "en"
    val lines = mutableListOf<String>()
    val shortLine = when {
      !listName.isNullOrBlank() -> "$listName · $timeFmt"
      isEn -> "TickLite Reminder · $timeFmt"
      else -> "Напоминание TickLite · $timeFmt"
    }
    if (cfg.showDescription && !rawDesc.isNullOrBlank()) {
      val clean = rawDesc.trim().take(280)
      lines.add(clean)
    }
    if (cfg.showChecklist && itemUid.isNotBlank()) {
      try {
        db.rawQuery(
          "SELECT title, completed FROM checklist_items WHERE item_uid = ? ORDER BY sort_order ASC, id ASC LIMIT 6",
          arrayOf(itemUid)
        ).use { cc ->
          while (cc.moveToNext()) {
            val mark = if (cc.getInt(1) != 0) "☑" else "☐"
            val t = cc.getString(0)?.trim().orEmpty()
            if (t.isNotEmpty()) lines.add("$mark $t")
          }
        }
      } catch (_: Throwable) {}
    }
    if (cfg.showSubtasks && itemUid.isNotBlank()) {
      try {
        db.rawQuery(
          "SELECT title FROM items WHERE parent_uid = ? AND status = 'open' ORDER BY COALESCE(sort_order, 0) ASC LIMIT 4",
          arrayOf(itemUid)
        ).use { sc ->
          while (sc.moveToNext()) {
            val t = sc.getString(0)?.trim().orEmpty()
            if (t.isNotEmpty()) lines.add("↳ $t")
          }
        }
      } catch (_: Throwable) {}
    }
    val summary = if (lines.isNotEmpty()) lines.first().lines().first().take(90) else shortLine
    val bigText = if (lines.isNotEmpty()) lines.joinToString("\n") else shortLine
    return summary to bigText
  }

  fun fireDueRemindersNow(context: Context): Int {
    val dbFile = resolveDbFile(context)
    if (!dbFile.exists() || !dbFile.canRead()) return 0
    if (!hasNotifPermission(context)) return 0

    val cfg = loadNotifConfig(context)
    if (cfg.mode == "off") return 0
    val isEn = cfg.language == "en"
    val hideDetails = cfg.showDetails == "hide"
    ensureChannel(context, cfg.language)

    val prefs = context.getSharedPreferences(PREFS_NAME, Context.MODE_PRIVATE)
    val nowMs = System.currentTimeMillis()
    val nowIso = formatUtcIso(nowMs)
    val minus48hIso = formatUtcIso(nowMs - DUE_LOOKBACK_MS)
    val (firedMap, pruned) = loadFiredMap(prefs, nowMs)
    val fallbackTitle = if (isEn) "TickLite Task" else "Задача TickLite"
    val maskedTitle = if (isEn) "TickLite Reminder" else "Напоминание TickLite"
    val maskedBody = if (isEn) "Scheduled reminder" else "Запланированное напоминание"
    val timeFormatter = TIME_HH_MM_FMT.withZone(ZoneId.systemDefault())
    var changed = pruned
    var firedCount = 0
    val firedIds = mutableListOf<Long>()

    NativeDbExecutor.withReadOnlyDb(context) { db ->
      val bgMetaMap = loadValidBgMeta(context, db)
      val bgKeys = bgMetaMap.keys.take(200)
      val itemFilterSql = if (bgKeys.isEmpty()) {
        "AND i.uid IS NOT NULL"
      } else {
        "AND (i.uid IS NOT NULL OR rq.item_uid IN (${bgKeys.joinToString(",") { "?" }}))"
      }
      val jediActive = cfg.jediMode != "off"
      val quietAllDaySql = if (jediActive && cfg.jediQuietAlarms && hasColumn(db, "items", "all_day")) {
        "AND COALESCE(i.all_day, 0) = 0"
      } else {
        ""
      }
      val vacWorkSql = if (jediActive && cfg.jediVacationMode && hasColumn(db, "lists", "is_work_scope")) {
        "AND COALESCE((SELECT l.is_work_scope FROM lists l WHERE l.uid = i.list_uid), 0) = 0"
      } else {
        ""
      }
      val fireArgs = mutableListOf<String>().apply {
        addAll(bgKeys)
        add(nowIso)
        add(minus48hIso)
      }.toTypedArray()
      db.rawQuery(
        """
        SELECT rq.id, rq.item_uid, i.title, REPLACE(COALESCE(rq.snoozed_until, rq.trigger_at), '+00:00', 'Z'),
               COALESCE(NULLIF(TRIM(i.content), ''), NULLIF(TRIM(i.desc_text), '')),
               COALESCE(i.list_name, (SELECT l2.name FROM lists l2 WHERE l2.uid = i.list_uid)),
               i.uid
        FROM reminder_queue rq
        LEFT JOIN items i ON i.uid = rq.item_uid
        LEFT JOIN checklist_items ci ON ci.item_uid = rq.item_uid AND ci.id = rq.checklist_id
        WHERE rq.status = 'pending'
          AND COALESCE(i.status, 'open') = 'open'
          $itemFilterSql
          $quietAllDaySql
          $vacWorkSql
          AND (rq.checklist_id IS NULL OR COALESCE(ci.completed, 0) = 0)
          AND REPLACE(COALESCE(rq.snoozed_until, rq.trigger_at), '+00:00', 'Z') <= ?
          AND REPLACE(COALESCE(rq.snoozed_until, rq.trigger_at), '+00:00', 'Z') >= ?
        ORDER BY REPLACE(COALESCE(rq.snoozed_until, rq.trigger_at), '+00:00', 'Z') DESC
        LIMIT 30
        """.trimIndent(),
        fireArgs
      ).use { c ->
        val nm = NotificationManagerCompat.from(context)
        while (c.moveToNext()) {
          val remId = c.getLong(0)
          val itemUid = c.getString(1) ?: ""
          val itemMissing = c.isNull(6)
          val bgMeta = if (itemMissing) bgMetaMap[itemUid] else null
          if (itemMissing && bgMeta == null) continue
          val rawTitle = if (itemMissing) {
            bgMeta?.optString("title", "")?.takeIf { it.isNotBlank() } ?: fallbackTitle
          } else {
            c.getString(2)?.takeIf { it.isNotBlank() } ?: fallbackTitle
          }
          val trigMs = parseIsoMillis(c.getString(3)) ?: continue
          if (trigMs > nowMs || (nowMs - trigMs) > DUE_LOOKBACK_MS) continue
          val key = "$remId:$trigMs"
          if (firedMap.has(key)) continue
          val desc = if (itemMissing) null else c.getString(4)
          var listName = if (itemMissing) null else c.getString(5)
          if (itemMissing && listName.isNullOrBlank()) {
            val luid = bgMeta?.optString("list_uid", "")?.trim().orEmpty()
            if (luid.isNotEmpty()) {
              try {
                db.rawQuery("SELECT name FROM lists WHERE uid = ? LIMIT 1", arrayOf(luid)).use { lc ->
                  if (lc.moveToFirst()) listName = lc.getString(0)
                }
              } catch (e: Throwable) {
                logDiag(context, "warn", "bg_list_lookup_failed", e.message ?: "error")
              }
            }
          }
          val timeFmt = timeFormatter.format(Instant.ofEpochMilli(trigMs))
          val (title, summary, bigText) = if (hideDetails) {
            Triple(maskedTitle, "$maskedBody · $timeFmt", "$maskedBody · $timeFmt")
          } else {
            val (s, b) = buildRichBody(db, itemUid, desc, listName, timeFmt, cfg)
            Triple(rawTitle, s, b)
          }

          postReminderNotification(context, nm, remId, itemUid, title, summary, bigText, cfg)
          firedMap.put(key, nowMs)
          firedIds.add(remId)
          changed = true
          firedCount += 1
        }
      }
    }

    if (changed) {
      saveFiredMap(prefs, firedMap)
    }
    if (firedIds.isNotEmpty()) {
      NativeDbExecutor.withReadWriteTx(context) { rwDb ->
        for (id in firedIds) {
          rwDb.execSQL("UPDATE reminder_queue SET status = 'fired' WHERE id = ?", arrayOf(id))
        }
      }
    }
    return firedCount
  }

  private fun actionMeta(actionId: String, isEn: Boolean): Triple<String, String, Int>? {
    return when (actionId) {
      "complete" -> Triple(if (isEn) "Complete" else "Выполнить", ACTION_COMPLETE_TASK, 10000)
      "snooze_15m" -> Triple(if (isEn) "+15m" else "+15 мин", ACTION_SNOOZE_15M, 20000)
      "snooze_1h" -> Triple(if (isEn) "+1h" else "+1 ч", ACTION_SNOOZE_1H, 30000)
      "snooze_3h" -> Triple(if (isEn) "+3h" else "+3 ч", ACTION_SNOOZE_3H, 40000)
      "snooze_tomorrow" -> Triple(if (isEn) "Tomorrow" else "Завтра", ACTION_SNOOZE_TOMORROW, 50000)
      "start_focus" -> Triple(if (isEn) "Start focus" else "Фокус", ACTION_START_FOCUS, 60000)
      "wont_do" -> Triple(if (isEn) "Won't do" else "Не буду", ACTION_WONT_DO, 70000)
      else -> null
    }
  }

  private fun postReminderNotification(
    context: Context,
    nm: NotificationManagerCompat,
    remId: Long,
    itemUid: String,
    title: String,
    summaryText: String,
    bigBodyText: String,
    cfg: NotifConfig
  ) {
    val notifId = (remId.hashCode() and 0x7FFFFFFF).coerceAtLeast(1)
    val isEn = cfg.language == "en"

    val openIntent = Intent(context, ShortcutDispatchActivity::class.java).apply {
      addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
      putExtra(MainActivity.EXTRA_OPEN_ITEM_UID, itemUid)
    }
    val openPi = PendingIntent.getActivity(
      context,
      notifId,
      openIntent,
      PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE
    )

    fun actionPi(actionName: String, reqOffset: Int): PendingIntent {
      val act = Intent(context, ReminderActionReceiver::class.java).apply {
        action = actionName
        putExtra(EXTRA_REMINDER_ID, remId)
        putExtra(EXTRA_ITEM_UID, itemUid)
        putExtra(EXTRA_NOTIF_ID, notifId)
      }
      return PendingIntent.getBroadcast(
        context,
        notifId + reqOffset,
        act,
        PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE
      )
    }

    val builder = NotificationCompat.Builder(context, CHANNEL_ID)
      .setSmallIcon(R.drawable.ic_stat_ticklite)
      .setColor(cfg.accentColor)
      .setContentTitle(title)
      .setContentText(summaryText)
      .setStyle(NotificationCompat.BigTextStyle().bigText(bigBodyText))
      .setPriority(NotificationCompat.PRIORITY_HIGH)
      .setCategory(NotificationCompat.CATEGORY_REMINDER)
      .setAutoCancel(true)
      .setDefaults(NotificationCompat.DEFAULT_ALL)
      .setContentIntent(openPi)

    cfg.quickActions.take(3).forEach { actId ->
      val meta = actionMeta(actId, isEn) ?: return@forEach
      builder.addAction(0, meta.first, actionPi(meta.second, meta.third))
    }

    try {
      nm.notify(notifId, builder.build())
    } catch (se: SecurityException) {
      logDiag(context, "warn", "notif_notify_denied", se.message ?: "SecurityException")
    }
  }

  fun showTestNotification(context: Context): Boolean {
    val allowed = hasNotifPermission(context)
    if (!allowed) {
      logDiag(context, "warn", "notif_test_denied", "POST_NOTIFICATIONS not granted")
      return false
    }
    val cfg = loadNotifConfig(context)
    val isEn = cfg.language == "en"
    ensureChannel(context, cfg.language)
    val timeFmt = TIME_HH_MM_FMT.withZone(ZoneId.systemDefault()).format(Instant.now())
    val lines = mutableListOf<String>()
    if (cfg.showDescription) {
      lines.add(
        if (isEn) "Task description is displayed in a unified format."
        else "Описание задачи отображается в едином формате."
      )
    }
    if (cfg.showChecklist) {
      if (isEn) {
        lines.add("☐ Check checklist item")
        lines.add("☑ Completed step")
      } else {
        lines.add("☐ Проверить пункт чек-листа")
        lines.add("☑ Готовый шаг")
      }
    }
    if (cfg.showSubtasks) {
      lines.add(if (isEn) "↳ Subtask in notification shade" else "↳ Подзадача в шторке")
    }
    val fallbackBody = if (isEn) "TickLite Reminder · $timeFmt" else "Напоминание TickLite · $timeFmt"
    val testTitle = if (isEn) "TickLite Notification Test · $timeFmt" else "Тест уведомлений TickLite · $timeFmt"
    val summary = lines.firstOrNull() ?: fallbackBody
    val bigText = if (lines.isNotEmpty()) lines.joinToString("\n") else fallbackBody
    val nm = NotificationManagerCompat.from(context)
    postReminderNotification(
      context,
      nm,
      999001L,
      "",
      testTitle,
      summary,
      bigText,
      cfg
    )
    logDiag(context, "info", "notif_test_posted", "id=999001 actions=${cfg.quickActions.joinToString(",")}")
    return true
  }

  fun clearFiredKey(context: Context, remId: Long, @Suppress("UNUSED_PARAMETER") itemUid: String) {
    val prefs = context.getSharedPreferences(PREFS_NAME, Context.MODE_PRIVATE)
    val (firedMap, pruned) = loadFiredMap(prefs, System.currentTimeMillis())
    val prefix = "$remId:"
    val toRemove = mutableListOf<String>()
    val keys = firedMap.keys()
    while (keys.hasNext()) {
      val k = keys.next()
      if (k.startsWith(prefix)) toRemove.add(k)
    }
    for (k in toRemove) firedMap.remove(k)
    if (pruned || toRemove.isNotEmpty()) {
      saveFiredMap(prefs, firedMap)
    }
  }
}
