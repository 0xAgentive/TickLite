package app.ticklite.client

import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent

class ReminderAlarmReceiver : BroadcastReceiver() {
  override fun onReceive(context: Context, intent: Intent?) {
    val pending = goAsync()
    val appCtx = context.applicationContext
    NativeDbExecutor.submit(appCtx) {
      try {
        ReminderScheduler.scheduleNextAlarm(appCtx)
        TodayWidgetProvider.refreshAllSync(appCtx)
      } finally {
        pending.finish()
      }
    }
  }
}
