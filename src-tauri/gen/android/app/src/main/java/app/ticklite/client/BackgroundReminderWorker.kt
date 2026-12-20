package app.ticklite.client

import android.content.Context
import androidx.work.Worker
import androidx.work.WorkerParameters

class BackgroundReminderWorker(
  appContext: Context,
  workerParams: WorkerParameters
) : Worker(appContext, workerParams) {

  override fun doWork(): Result {
    return try {
      // Strictly local: fires due reminders, schedules next alarm, and refreshes widgets from SQLite.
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

  companion object {
    const val CHANNEL_ID = ReminderScheduler.CHANNEL_ID
    const val WORK_NAME = "ticklite_background_reminders"

    fun ensureChannel(context: Context) {
      ReminderScheduler.ensureChannel(context)
    }
  }
}
