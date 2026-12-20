package app.ticklite.client

import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.os.Build
import android.provider.Settings

class BootReceiver : BroadcastReceiver() {
  override fun onReceive(context: Context, intent: Intent?) {
    val pending = goAsync()
    val appCtx = context.applicationContext
    NativeDbExecutor.submit(appCtx) {
      try {
        val prefs = ReminderScheduler.loadAppPrefsJson(appCtx)
        ReminderScheduler.ensureChannel(appCtx)
        ReminderScheduler.scheduleNextAlarm(appCtx)
        TodayWidgetProvider.refreshAllSync(appCtx)
        FocusWidgetProvider.refreshAllSync(appCtx)
        ShortcutManagerHelper.syncFromPrefsDb(appCtx)
        if (prefs?.optBoolean("mobile_ongoing_notif", false) == true) {
          QuickBallService.updateOngoingQuickAddNotification(appCtx, true)
        }
        val canDraw = Build.VERSION.SDK_INT < Build.VERSION_CODES.M || Settings.canDrawOverlays(appCtx)
        if (prefs?.optBoolean("mobile_quick_ball", false) == true && canDraw) {
          try {
            val svc = Intent(appCtx, QuickBallService::class.java)
            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O) {
              appCtx.startForegroundService(svc)
            } else {
              appCtx.startService(svc)
            }
          } catch (e: Throwable) {
            ReminderScheduler.logDiag(
              appCtx,
              "warn",
              "boot_quick_ball_start_failed",
              e.message ?: e.javaClass.simpleName
            )
          }
        }
      } finally {
        pending.finish()
      }
    }
  }
}
