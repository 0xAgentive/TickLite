package app.ticklite.client

import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.app.Service
import android.content.Context
import android.content.Intent
import android.content.pm.ServiceInfo
import android.content.res.Configuration
import android.graphics.Color
import android.graphics.PixelFormat
import android.graphics.drawable.GradientDrawable
import android.os.Build
import android.os.IBinder
import android.provider.Settings
import android.util.TypedValue
import android.view.Gravity
import android.view.MotionEvent
import android.view.View
import android.view.WindowManager
import android.widget.FrameLayout
import android.widget.ImageView
import androidx.core.app.NotificationCompat
import kotlin.math.abs

class QuickBallService : Service() {
  companion object {
    const val CHANNEL_ID = "ticklite_quick_ball"
    const val NOTIF_ID = 980201
    const val ACTION_HIDE = "app.ticklite.client.ACTION_HIDE_QUICK_BALL"
    const val ACTION_SHOW_ONGOING = "app.ticklite.client.ACTION_SHOW_ONGOING_ADD"
    const val ONGOING_CHANNEL_ID = "ticklite_ongoing_add"
    const val ONGOING_NOTIF_ID = 980202

    @Volatile
    var isRunning: Boolean = false

    fun updateOngoingQuickAddNotification(context: Context, enabled: Boolean): Boolean {
      return try {
        val mgr = context.getSystemService(Context.NOTIFICATION_SERVICE) as? NotificationManager
          ?: return false
        if (!enabled) {
          mgr.cancel(ONGOING_NOTIF_ID)
          return true
        }
        val isEn = NativeDbExecutor.getCachedLanguage(context) == "en"
        val chName = if (isEn) "TickLite Quick Add" else "TickLite Быстрое добавление"
        val title = if (isEn) "Add task to TickLite" else "Добавить задачу в TickLite"
        val body = if (isEn) {
          "Tap to quickly create a task"
        } else {
          "Нажмите, чтобы быстро создать задачу"
        }
        val accent = NativeDbExecutor.getCachedAccentColor(context)
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O) {
          val existing = mgr.getNotificationChannel(ONGOING_CHANNEL_ID)
          if (existing == null) {
            val ch = NotificationChannel(
              ONGOING_CHANNEL_ID,
              chName,
              NotificationManager.IMPORTANCE_LOW
            ).apply {
              setShowBadge(false)
              enableVibration(false)
              setSound(null, null)
            }
            mgr.createNotificationChannel(ch)
          } else if (existing.name?.toString() != chName) {
            mgr.createNotificationChannel(
              NotificationChannel(ONGOING_CHANNEL_ID, chName, existing.importance)
            )
          }
        }
        val addIntent = Intent(context, ShortcutDispatchActivity::class.java).apply {
          action = "app.ticklite.client.ACTION_SHORTCUT"
          addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
          putExtra(MainActivity.EXTRA_SHORTCUT_ACTION, "quick_add")
        }
        val addPi = PendingIntent.getActivity(
          context,
          980210,
          addIntent,
          PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE
        )
        val notif = NotificationCompat.Builder(context, ONGOING_CHANNEL_ID)
          .setSmallIcon(R.drawable.ic_stat_ticklite)
          .setColor(accent)
          .setContentTitle(title)
          .setContentText(body)
          .setOngoing(true)
          .setPriority(NotificationCompat.PRIORITY_LOW)
          .setContentIntent(addPi)
          .build()
        mgr.notify(ONGOING_NOTIF_ID, notif)
        true
      } catch (e: Throwable) {
        ReminderScheduler.logDiag(context, "warn", "ongoing_notif_err", e.message ?: "error")
        false
      }
    }
  }

  private var windowManager: WindowManager? = null
  private var bubbleView: View? = null
  private var bubbleParams: WindowManager.LayoutParams? = null
  private var bubbleSizePx: Int = 0
  private var snappedRight: Boolean = true

  override fun onBind(intent: Intent?): IBinder? = null

  override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
    if (intent?.action == ACTION_HIDE) {
      stopSelf()
      return START_NOT_STICKY
    }
    // Always call startForeground before any stopSelf() on Android 12+ to avoid
    // ForegroundServiceDidNotStartInTimeException when started via startForegroundService.
    startAsForeground()
    if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.M && !Settings.canDrawOverlays(this)) {
      ReminderScheduler.logDiag(this, "warn", "quick_ball_no_overlay", "SYSTEM_ALERT_WINDOW not granted")
      stopSelf()
      return START_NOT_STICKY
    }
    if (bubbleView == null) {
      attachBubble()
    }
    isRunning = bubbleView != null
    return START_STICKY
  }

  override fun onConfigurationChanged(newConfig: Configuration) {
    super.onConfigurationChanged(newConfig)
    val container = bubbleView ?: return
    val params = bubbleParams ?: return
    val wm = windowManager ?: return
    val curW = resources.displayMetrics.widthPixels
    val curH = resources.displayMetrics.heightPixels
    val sizePx = if (bubbleSizePx > 0) bubbleSizePx else dp(48)
    val maxX = (curW - sizePx).coerceAtLeast(0)
    val maxY = (curH - sizePx - dp(64)).coerceAtLeast(dp(48))
    params.x = if (snappedRight) {
      (curW - sizePx - dp(6)).coerceIn(0, maxX)
    } else {
      dp(6).coerceIn(0, maxX)
    }
    params.y = params.y.coerceIn(dp(48), maxY)
    try {
      wm.updateViewLayout(container, params)
    } catch (_: Throwable) {
    }
  }

  private fun startAsForeground() {
    val isEn = NativeDbExecutor.getCachedLanguage(this) == "en"
    val chName = if (isEn) "TickLite Quick Ball" else "TickLite Быстрый мяч"
    val title = if (isEn) "Hide Quick Ball" else "Скрыть Быстрый мяч"
    val body = if (isEn) {
      "Tap to hide the quick-add floating ball"
    } else {
      "Нажмите, чтобы скрыть шар для быстрого добавления со стартовой страницы"
    }
    val accent = NativeDbExecutor.getCachedAccentColor(this)

    val mgr = getSystemService(Context.NOTIFICATION_SERVICE) as? NotificationManager
    if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O && mgr != null) {
      val existing = mgr.getNotificationChannel(CHANNEL_ID)
      if (existing == null) {
        val ch = NotificationChannel(
          CHANNEL_ID,
          chName,
          NotificationManager.IMPORTANCE_LOW
        ).apply {
          setShowBadge(false)
          enableVibration(false)
          setSound(null, null)
        }
        mgr.createNotificationChannel(ch)
      } else if (existing.name?.toString() != chName) {
        mgr.createNotificationChannel(
          NotificationChannel(CHANNEL_ID, chName, existing.importance)
        )
      }
    }
    val hideIntent = Intent(this, QuickBallService::class.java).apply {
      action = ACTION_HIDE
    }
    val hidePi = PendingIntent.getService(
      this,
      NOTIF_ID,
      hideIntent,
      PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE
    )
    val notif = NotificationCompat.Builder(this, CHANNEL_ID)
      .setSmallIcon(R.drawable.ic_stat_ticklite)
      .setColor(accent)
      .setContentTitle(title)
      .setContentText(body)
      .setOngoing(true)
      .setPriority(NotificationCompat.PRIORITY_LOW)
      .setContentIntent(hidePi)
      .build()

    if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.UPSIDE_DOWN_CAKE) {
      startForeground(NOTIF_ID, notif, ServiceInfo.FOREGROUND_SERVICE_TYPE_SPECIAL_USE)
    } else {
      startForeground(NOTIF_ID, notif)
    }
  }

  private fun dp(v: Int): Int {
    return TypedValue.applyDimension(
      TypedValue.COMPLEX_UNIT_DIP,
      v.toFloat(),
      resources.displayMetrics
    ).toInt()
  }

  private fun attachBubble() {
    val wm = getSystemService(Context.WINDOW_SERVICE) as WindowManager
    windowManager = wm
    val sizePx = dp(48)
    bubbleSizePx = sizePx
    val initW = resources.displayMetrics.widthPixels
    val initH = resources.displayMetrics.heightPixels
    val accent = NativeDbExecutor.getCachedAccentColor(this)

    val container = FrameLayout(this).apply {
      background = GradientDrawable().apply {
        shape = GradientDrawable.OVAL
        setColor(Color.parseColor("#CC14121B"))
        setStroke(dp(2), accent)
      }
      elevation = dp(6).toFloat()
      val icon = ImageView(this@QuickBallService).apply {
        setImageResource(R.drawable.ic_sc_add)
        scaleType = ImageView.ScaleType.CENTER_INSIDE
      }
      addView(icon, FrameLayout.LayoutParams(dp(44), dp(44), Gravity.CENTER))
    }

    val params = WindowManager.LayoutParams(
      sizePx,
      sizePx,
      if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O)
        WindowManager.LayoutParams.TYPE_APPLICATION_OVERLAY
      else
        @Suppress("DEPRECATION")
        WindowManager.LayoutParams.TYPE_PHONE,
      WindowManager.LayoutParams.FLAG_NOT_FOCUSABLE or WindowManager.LayoutParams.FLAG_LAYOUT_NO_LIMITS,
      PixelFormat.TRANSLUCENT
    ).apply {
      gravity = Gravity.TOP or Gravity.START
      x = (initW - sizePx - dp(6)).coerceAtLeast(0)
      y = (initH * 0.62f).toInt().coerceIn(dp(48), (initH - sizePx - dp(64)).coerceAtLeast(dp(48)))
    }
    snappedRight = true
    bubbleParams = params

    var startX = 0
    var startY = 0
    var touchStartX = 0f
    var touchStartY = 0f
    var moved = false

    container.setOnTouchListener { _, ev ->
      val curW = resources.displayMetrics.widthPixels
      val curH = resources.displayMetrics.heightPixels
      val maxX = (curW - sizePx).coerceAtLeast(0)
      val maxY = (curH - sizePx - dp(64)).coerceAtLeast(dp(48))
      when (ev.action) {
        MotionEvent.ACTION_DOWN -> {
          startX = params.x
          startY = params.y
          touchStartX = ev.rawX
          touchStartY = ev.rawY
          moved = false
          true
        }
        MotionEvent.ACTION_MOVE -> {
          val dx = (ev.rawX - touchStartX).toInt()
          val dy = (ev.rawY - touchStartY).toInt()
          if (abs(dx) > 10 || abs(dy) > 10) moved = true
          params.x = (startX + dx).coerceIn(0, maxX)
          params.y = (startY + dy).coerceIn(dp(48), maxY)
          try {
            wm.updateViewLayout(container, params)
          } catch (_: Throwable) {
          }
          true
        }
        MotionEvent.ACTION_UP -> {
          if (!moved) {
            val open = Intent(this@QuickBallService, ShortcutDispatchActivity::class.java).apply {
              action = "app.ticklite.client.ACTION_SHORTCUT"
              putExtra(MainActivity.EXTRA_SHORTCUT_ACTION, "quick_add")
              addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
            }
            startActivity(open)
          } else {
            snappedRight = params.x + sizePx / 2 >= curW / 2
            params.x = if (snappedRight) {
              (curW - sizePx - dp(6)).coerceIn(0, maxX)
            } else {
              dp(6).coerceIn(0, maxX)
            }
            try {
              wm.updateViewLayout(container, params)
            } catch (_: Throwable) {
            }
          }
          true
        }
        else -> false
      }
    }

    try {
      wm.addView(container, params)
      bubbleView = container
      ReminderScheduler.logDiag(this, "info", "quick_ball_started", "overlay attached")
    } catch (e: Throwable) {
      ReminderScheduler.logDiag(this, "error", "quick_ball_attach_failed", e.message ?: "error")
      bubbleParams = null
      stopSelf()
    }
  }

  override fun onDestroy() {
    isRunning = false
    try {
      bubbleView?.let { windowManager?.removeView(it) }
    } catch (_: Throwable) {
    }
    bubbleView = null
    bubbleParams = null
    super.onDestroy()
  }
}
