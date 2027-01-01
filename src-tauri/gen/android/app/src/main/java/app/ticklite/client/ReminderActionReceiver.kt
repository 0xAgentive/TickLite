package app.ticklite.client

import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import androidx.core.app.NotificationManagerCompat
import java.time.ZonedDateTime

class ReminderActionReceiver : BroadcastReceiver() {
  override fun onReceive(context: Context, intent: Intent?) {
    if (intent == null) return
    val action = intent.action ?: return
    val remId = intent.getLongExtra(ReminderScheduler.EXTRA_REMINDER_ID, -1L)
    val itemUid = intent.getStringExtra(ReminderScheduler.EXTRA_ITEM_UID).orEmpty()
    val notifId = intent.getIntExtra(ReminderScheduler.EXTRA_NOTIF_ID, -1)

    if (notifId > 0) {
      try {
        NotificationManagerCompat.from(context).cancel(notifId)
      } catch (_: Throwable) {
      }
    }

    if (action == ReminderScheduler.ACTION_START_FOCUS) {
      val launch = Intent(context, ShortcutDispatchActivity::class.java).apply {
        addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
        if (itemUid.isNotBlank()) {
          putExtra(MainActivity.EXTRA_START_FOCUS_UID, itemUid)
        } else {
          putExtra(MainActivity.EXTRA_SHORTCUT_ACTION, "pomodoro")
        }
      }
      try {
        context.startActivity(launch)
      } catch (e: Throwable) {
        ReminderScheduler.logDiag(context, "warn", "notif_focus_launch_failed", e.message ?: "error")
      }
      return
    }

    val pending = goAsync()
    val appCtx = context.applicationContext
    NativeDbExecutor.submit(appCtx) {
      try {
        val dbFile = ReminderScheduler.resolveDbFile(appCtx)
        if (!dbFile.exists() || !dbFile.canWrite()) {
          ReminderScheduler.logDiag(appCtx, "warn", "notif_action_no_db", "action=$action db=${dbFile.absolutePath}")
          return@submit
        }

        NativeDbExecutor.withReadWriteTx(appCtx) { db ->
          val nowMs = System.currentTimeMillis()
          val nowIso = ReminderScheduler.formatUtcIso(nowMs)

          when (action) {
            ReminderScheduler.ACTION_SNOOZE_15M,
            ReminderScheduler.ACTION_SNOOZE_1H,
            ReminderScheduler.ACTION_SNOOZE_3H,
            ReminderScheduler.ACTION_SNOOZE_TOMORROW -> {
              val extraMins = intent.getIntExtra("snooze_minutes", -1)
              val nextMs = if (extraMins > 0) {
                nowMs + extraMins.toLong() * 60_000L
              } else when (action) {
                ReminderScheduler.ACTION_SNOOZE_15M -> nowMs + 15L * 60_000L
                ReminderScheduler.ACTION_SNOOZE_1H -> nowMs + 60L * 60_000L
                ReminderScheduler.ACTION_SNOOZE_3H -> nowMs + 180L * 60_000L
                else -> ZonedDateTime.now()
                  .plusDays(1)
                  .withHour(9)
                  .withMinute(0)
                  .withSecond(0)
                  .withNano(0)
                  .toInstant()
                  .toEpochMilli()
              }
              val nextIso = ReminderScheduler.formatUtcIso(nextMs)
              if (remId > 0) {
                db.execSQL(
                  "UPDATE reminder_queue SET trigger_at = ?, snoozed_until = ?, status = 'pending' WHERE id = ?",
                  arrayOf<Any>(nextIso, nextIso, remId)
                )
                ReminderScheduler.clearFiredKey(appCtx, remId, itemUid)
              }
              ReminderScheduler.logDiag(appCtx, "info", "notif_snooze", "action=$action remId=$remId next=$nextIso")
            }

            ReminderScheduler.ACTION_COMPLETE_TASK,
            ReminderScheduler.ACTION_WONT_DO -> {
              if (itemUid.isNotBlank()) {
                val isCancel = action == ReminderScheduler.ACTION_WONT_DO
                val nextStatus = if (isCancel) "cancelled" else "completed"
                val pendingAct = if (isCancel) "cancel" else "complete"
                db.execSQL(
                  """
                  CREATE TABLE IF NOT EXISTS native_pending_actions (
                    id INTEGER PRIMARY KEY AUTOINCREMENT,
                    action TEXT NOT NULL,
                    item_uid TEXT NOT NULL,
                    payload TEXT,
                    created_at TEXT NOT NULL
                  )
                  """.trimIndent()
                )
                // BL-159 (D1): Never finalize items.status here — let Rust drain_native_pending_actions
                // run toggle_complete / set_item_status so recurrence rollover, cascade, reminder rebuild,
                // and op_log sync always execute. TodayWidgetProvider hides items with pending actions.
                db.execSQL(
                  "UPDATE reminder_queue SET status = 'dismissed', snoozed_until = NULL WHERE item_uid = ? AND status = 'pending'",
                  arrayOf<Any>(itemUid)
                )
                db.execSQL(
                  "INSERT INTO native_pending_actions(action, item_uid, payload, created_at) VALUES (?, ?, ?, ?)",
                  arrayOf<Any>(pendingAct, itemUid, "", nowIso)
                )
                ReminderScheduler.logDiag(appCtx, "info", "notif_queued_$nextStatus", "itemUid=$itemUid")
              }
            }
          }
        }

        if (action == ReminderScheduler.ACTION_COMPLETE_TASK || action == ReminderScheduler.ACTION_WONT_DO) {
          if (itemUid.isNotBlank()) {
            appCtx.getSharedPreferences(ReminderScheduler.BG_META_PREFS, Context.MODE_PRIVATE)
              .edit()
              .remove(itemUid)
              .commit()
          }
        }
        ReminderScheduler.scheduleNextAlarm(appCtx)
        TodayWidgetProvider.refreshAllSync(appCtx)
      } finally {
        pending.finish()
      }
    }
  }
}
