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

  private data class WidgetTask(
    val uid: String,
    val title: String,
    val dueLabel: String,
    val overdue: Boolean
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
      val (totalCount, tasks) = loadTodayTasks(context)
      val titlePrefix = if (isEn) "Today" else "Сегодня"
      val emptyText = if (isEn) "No open tasks for today" else "Нет открытых задач на сегодня"
      views.setTextViewText(R.id.widget_today_title, "$titlePrefix · $totalCount")
      views.setTextViewText(R.id.widget_today_empty, emptyText)

      val rowIds = intArrayOf(R.id.widget_row_1, R.id.widget_row_2, R.id.widget_row_3, R.id.widget_row_4)
      val taskIds = intArrayOf(R.id.widget_task_1, R.id.widget_task_2, R.id.widget_task_3, R.id.widget_task_4)
      val dueIds = intArrayOf(R.id.widget_due_1, R.id.widget_due_2, R.id.widget_due_3, R.id.widget_due_4)

      for (i in rowIds.indices) {
        if (i < tasks.size) {
          val t = tasks[i]
          views.setTextViewText(taskIds[i], "☐  ${t.title}")
          views.setTextViewText(dueIds[i], t.dueLabel)
          views.setTextColor(
            dueIds[i],
            if (t.overdue) Color.parseColor("#FF4D6D") else Color.parseColor("#C78BFF")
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
  }
}
