package app.ticklite.client

import android.app.PendingIntent
import android.appwidget.AppWidgetManager
import android.appwidget.AppWidgetProvider
import android.content.ComponentName
import android.content.Context
import android.content.Intent
import android.graphics.Color
import android.view.View
import android.widget.RemoteViews
import java.time.Instant
import java.time.LocalDate
import java.time.ZoneId
import java.time.format.DateTimeFormatter
import java.util.Locale

class TodayWidgetProvider : AppWidgetProvider() {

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

  internal data class WidgetTask(
    val uid: String,
    val title: String,
    val dueLabel: String,
    val overdue: Boolean,
    val kanoPrefix: String = ""
  )

  companion object {
    private val TIME_FMT: DateTimeFormatter = DateTimeFormatter.ofPattern("HH:mm", Locale.US)
    private val DATE_FMT: DateTimeFormatter = DateTimeFormatter.ofPattern("dd.MM", Locale.US)

    fun refreshAll(context: Context) {
      val appCtx = context.applicationContext
      NativeDbExecutor.submit(appCtx) {
        refreshAllSync(appCtx)
      }
    }

    internal fun refreshAllSync(context: Context) {
      val mgr = AppWidgetManager.getInstance(context)
      val ids = mgr.getAppWidgetIds(ComponentName(context, TodayWidgetProvider::class.java))
      for (id in ids) {
        updateWidgetSync(context, mgr, id)
      }
    }

    private fun updateWidgetSync(
      context: Context,
      mgr: AppWidgetManager,
      appWidgetId: Int
    ) {
      val views = RemoteViews(context.packageName, R.layout.widget_today)
      val isEn = NativeDbExecutor.getCachedLanguage(context) == "en"
      val prefs = ReminderScheduler.loadAppPrefsJson(context)
      val jediMode = prefs?.optString("jedi_mode", "off")?.trim()?.lowercase(Locale.ROOT) ?: "off"
      val jediActive = jediMode != "off"
      val jediLimit = (prefs?.optInt("jedi_must_today_limit", 3) ?: 3).coerceIn(1, 4)
      val jediVacation = prefs?.optBoolean("jedi_vacation_mode", false) ?: false
      val (totalCount, tasks) = if (jediActive) {
        loadJediMustTodayTasks(context, jediLimit, jediVacation)
      } else {
        loadTodayTasks(context)
      }
      val titlePrefix = if (jediActive) {
        if (isEn) "Focus Today" else "Главные на сегодня"
      } else {
        if (isEn) "Today" else "Сегодня"
      }
      val emptyText = if (isEn) "No open tasks for today" else "Нет открытых задач на сегодня"
      views.setTextViewText(R.id.widget_today_title, "$titlePrefix · $totalCount")
      views.setTextViewText(R.id.widget_today_empty, emptyText)

      val rowIds = intArrayOf(R.id.widget_row_1, R.id.widget_row_2, R.id.widget_row_3, R.id.widget_row_4)
      val taskIds = intArrayOf(R.id.widget_task_1, R.id.widget_task_2, R.id.widget_task_3, R.id.widget_task_4)
      val dueIds = intArrayOf(R.id.widget_due_1, R.id.widget_due_2, R.id.widget_due_3, R.id.widget_due_4)

      for (i in rowIds.indices) {
        if (i < tasks.size) {
          val t = tasks[i]
          val prefix = if (t.kanoPrefix.isNotEmpty()) "${t.kanoPrefix} " else "☐  "
          views.setTextViewText(taskIds[i], "$prefix${t.title}")
          views.setTextViewText(dueIds[i], t.dueLabel)
          views.setTextColor(
            dueIds[i],
            if (!jediActive && t.overdue) Color.parseColor("#FF4D6D") else Color.parseColor("#C78BFF")
          )
          views.setViewVisibility(dueIds[i], if (t.dueLabel.isNotEmpty()) View.VISIBLE else View.GONE)
          views.setViewVisibility(rowIds[i], View.VISIBLE)

          val openTask = Intent(context, ShortcutDispatchActivity::class.java).apply {
            addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
            putExtra(MainActivity.EXTRA_OPEN_ITEM_UID, t.uid)
          }
          val taskPi = PendingIntent.getActivity(
            context,
            110 + i,
            openTask,
            PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE
          )
          views.setOnClickPendingIntent(rowIds[i], taskPi)
        } else {
          views.setViewVisibility(rowIds[i], View.GONE)
        }
      }
      views.setViewVisibility(
        R.id.widget_today_empty,
        if (tasks.isEmpty()) View.VISIBLE else View.GONE
      )

      val openApp = Intent(context, ShortcutDispatchActivity::class.java).apply {
        addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
        putExtra(MainActivity.EXTRA_OPEN_TAB, "tasks")
      }
      val openPi = PendingIntent.getActivity(
        context,
        101,
        openApp,
        PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE
      )
      views.setOnClickPendingIntent(R.id.widget_today_header, openPi)

      val quickAdd = Intent(context, ShortcutDispatchActivity::class.java).apply {
        addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
        putExtra(MainActivity.EXTRA_OPEN_QUICK_ADD, true)
      }
      val addPi = PendingIntent.getActivity(
        context,
        102,
        quickAdd,
        PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE
      )
      views.setOnClickPendingIntent(R.id.widget_today_add, addPi)

      mgr.updateAppWidget(appWidgetId, views)
    }

    private fun loadTodayTasks(context: Context): Pair<Int, List<WidgetTask>> {
      val zone = ZoneId.systemDefault()
      val today = LocalDate.now(zone)
      val startTodayEpoch = today.atStartOfDay(zone).toInstant().toEpochMilli()
      val endTodayEpoch = today.plusDays(1).atStartOfDay(zone).toInstant().toEpochMilli() - 1L
      val startTodayIsoDate = today.toString()
      val endTodayIso = "${startTodayIsoDate}T23:59:59Z"
      val timeFormatter = TIME_FMT.withZone(zone)
      val dateFormatter = DATE_FMT.withZone(zone)

      return NativeDbExecutor.withReadOnlyDb(context) { db ->
        var hasPendingActions = false
        db.rawQuery(
          "SELECT 1 FROM sqlite_master WHERE type='table' AND name='native_pending_actions' LIMIT 1",
          emptyArray()
        ).use { c ->
          hasPendingActions = c.moveToFirst()
        }
        val pendingFilter = if (hasPendingActions) {
          "AND NOT EXISTS (SELECT 1 FROM native_pending_actions npa WHERE npa.item_uid = i.uid AND npa.action IN ('complete', 'cancel'))"
        } else {
          ""
        }

        var total = 0
        db.rawQuery(
          """
          SELECT COUNT(*)
          FROM items i
          LEFT JOIN lists l ON l.uid = i.list_uid
          WHERE i.status = 'open'
            AND i.kind = 'task'
            AND COALESCE(l.smart_list_visibility, 'show') != 'hide'
            AND COALESCE(l.kind, 'task') != 'note'
            $pendingFilter
            AND (
              (i.due_epoch_ms IS NOT NULL AND i.due_epoch_ms <= ?)
              OR (i.due_epoch_ms IS NULL AND i.due_at IS NOT NULL AND substr(i.due_at, 1, 10) <= substr(?, 1, 10))
            )
          """.trimIndent(),
          arrayOf(endTodayEpoch.toString(), endTodayIso)
        ).use { c ->
          if (c.moveToFirst()) total = c.getInt(0)
        }

        val list = mutableListOf<WidgetTask>()
        db.rawQuery(
          """
          SELECT i.uid, i.title, i.due_at, i.due_epoch_ms, i.all_day
          FROM items i
          LEFT JOIN lists l ON l.uid = i.list_uid
          WHERE i.status = 'open'
            AND i.kind = 'task'
            AND COALESCE(l.smart_list_visibility, 'show') != 'hide'
            AND COALESCE(l.kind, 'task') != 'note'
            $pendingFilter
            AND (
              (i.due_epoch_ms IS NOT NULL AND i.due_epoch_ms <= ?)
              OR (i.due_epoch_ms IS NULL AND i.due_at IS NOT NULL AND substr(i.due_at, 1, 10) <= substr(?, 1, 10))
            )
          ORDER BY i.priority DESC, COALESCE(i.due_epoch_ms, 9999999999999) ASC
          LIMIT 4
          """.trimIndent(),
          arrayOf(endTodayEpoch.toString(), endTodayIso)
        ).use { c ->
          while (c.moveToNext()) {
            val uid = c.getString(0).orEmpty()
            val title = c.getString(1)?.trim().orEmpty()
            val dueRaw = c.getString(2)
            val dueMs = if (!c.isNull(3)) c.getLong(3) else ReminderScheduler.parseIsoMillis(dueRaw)
            val allDay = c.getInt(4) != 0
            if (uid.isEmpty() || title.isEmpty()) continue
            val isOverdue = when {
              dueMs != null -> dueMs < startTodayEpoch
              !dueRaw.isNullOrBlank() && dueRaw.length >= 10 -> dueRaw.substring(0, 10) < startTodayIsoDate
              else -> false
            }
            val dueLabel = when {
              dueMs != null && isOverdue -> dateFormatter.format(Instant.ofEpochMilli(dueMs))
              dueMs != null && !allDay -> timeFormatter.format(Instant.ofEpochMilli(dueMs))
              isOverdue && !dueRaw.isNullOrBlank() && dueRaw.length >= 10 -> {
                val parts = dueRaw.substring(0, 10).split("-")
                if (parts.size == 3) "${parts[2]}.${parts[1]}" else ""
              }
              else -> ""
            }
            list.add(WidgetTask(uid, title, dueLabel, isOverdue))
          }
        }
        total to list
      } ?: (0 to emptyList())
    }

    internal fun loadJediMustTodayTasks(
      context: Context,
      limit: Int,
      vacationMode: Boolean
    ): Pair<Int, List<WidgetTask>> {
      val zone = ZoneId.systemDefault()
      val today = LocalDate.now(zone)
      val startTodayEpoch = today.atStartOfDay(zone).toInstant().toEpochMilli()
      val endTodayEpoch = today.plusDays(1).atStartOfDay(zone).toInstant().toEpochMilli() - 1L
      val timeFormatter = TIME_FMT.withZone(zone)
      val clampedLimit = limit.coerceIn(1, 4)

      return NativeDbExecutor.withReadOnlyDb(context) { db ->
        val hasJediBox = ReminderScheduler.hasColumn(db, "items", "jedi_box")
        val hasIsGreen = ReminderScheduler.hasColumn(db, "items", "is_green")
        val hasIsProject = ReminderScheduler.hasColumn(db, "items", "is_project")
        val hasDeferUntil = ReminderScheduler.hasColumn(db, "items", "defer_until")
        val hasWorkScope = ReminderScheduler.hasColumn(db, "lists", "is_work_scope")

        var hasPendingActions = false
        db.rawQuery(
          "SELECT 1 FROM sqlite_master WHERE type='table' AND name='native_pending_actions' LIMIT 1",
          emptyArray()
        ).use { c ->
          hasPendingActions = c.moveToFirst()
        }
        val pendingFilter = if (hasPendingActions) {
          "AND NOT EXISTS (SELECT 1 FROM native_pending_actions npa WHERE npa.item_uid = i.uid AND npa.action IN ('complete', 'cancel'))"
        } else {
          ""
        }
        val projFilter = if (hasIsProject) "AND COALESCE(i.is_project, 0) = 0" else ""
        val deferFilter = if (hasDeferUntil) "AND (i.defer_until IS NULL OR i.defer_until <= $endTodayEpoch)" else ""
        val vacFilter = if (vacationMode && hasWorkScope) "AND COALESCE(l.is_work_scope, 0) = 0" else ""
        val parentFilter = "AND NOT EXISTS (SELECT 1 FROM items sub WHERE sub.parent_uid = i.uid AND sub.status = 'open' AND sub.kind != 'note')"
        val inboxFilter = if (hasJediBox) {
          "AND NOT (COALESCE(i.list_uid, '') LIKE 'inbox%' AND i.jedi_box IS NULL AND i.due_epoch_ms IS NULL)"
        } else {
          "AND NOT (COALESCE(i.list_uid, '') LIKE 'inbox%' AND i.due_epoch_ms IS NULL)"
        }
        val mustCond = if (hasJediBox) {
          "(i.jedi_box = 'must_today' OR (i.jedi_box IS NULL AND i.due_epoch_ms IS NOT NULL AND i.due_epoch_ms >= $startTodayEpoch AND i.due_epoch_ms <= $endTodayEpoch))"
        } else {
          "(i.due_epoch_ms IS NOT NULL AND i.due_epoch_ms >= $startTodayEpoch AND i.due_epoch_ms <= $endTodayEpoch)"
        }
        val greenSel = if (hasIsGreen) "COALESCE(i.is_green, 0)" else "0"
        val orderSql = if (hasIsGreen) {
          "ORDER BY COALESCE(i.is_green, 0) DESC, COALESCE(i.pinned, 0) DESC, COALESCE(i.sort_order, 0) ASC, i.priority DESC"
        } else {
          "ORDER BY COALESCE(i.pinned, 0) DESC, COALESCE(i.sort_order, 0) ASC, i.priority DESC"
        }

        val baseWhere = """
          WHERE i.status = 'open'
            AND i.kind != 'note'
            $inboxFilter
            AND COALESCE(l.smart_list_visibility, 'all') != 'hide'
            AND COALESCE(l.kind, 'task') != 'note'
            $pendingFilter
            $projFilter
            $deferFilter
            $vacFilter
            $parentFilter
            AND $mustCond
        """.trimIndent()

        var total = 0
        db.rawQuery(
          "SELECT COUNT(*) FROM items i LEFT JOIN lists l ON l.uid = i.list_uid $baseWhere",
          emptyArray()
        ).use { c ->
          if (c.moveToFirst()) total = c.getInt(0)
        }

        val list = mutableListOf<WidgetTask>()
        db.rawQuery(
          """
          SELECT i.uid, i.title, i.due_at, i.due_epoch_ms, i.all_day, i.priority, $greenSel
          FROM items i
          LEFT JOIN lists l ON l.uid = i.list_uid
          $baseWhere
          $orderSql
          LIMIT $clampedLimit
          """.trimIndent(),
          emptyArray()
        ).use { c ->
          while (c.moveToNext()) {
            val uid = c.getString(0).orEmpty()
            val title = c.getString(1)?.trim().orEmpty()
            val dueRaw = c.getString(2)
            val dueMs = if (!c.isNull(3)) c.getLong(3) else ReminderScheduler.parseIsoMillis(dueRaw)
            val allDay = c.getInt(4) != 0
            val prio = c.getInt(5)
            val isGreen = c.getInt(6) != 0
            if (uid.isEmpty() || title.isEmpty()) continue
            val isHigh = prio >= 5
            val kano = when {
              isGreen -> "🟢"
              isHigh -> "🔴"
              else -> "⚪"
            }
            val dueLabel = if (dueMs != null && !allDay) {
              timeFormatter.format(Instant.ofEpochMilli(dueMs))
            } else {
              ""
            }
            list.add(WidgetTask(uid, title, dueLabel, false, kano))
          }
        }
        total to list
      } ?: (0 to emptyList())
    }
  }
}
