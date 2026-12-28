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
import android.view.HapticFeedbackConstants
import android.view.MotionEvent
import android.view.View
import android.view.WindowManager
import android.widget.FrameLayout
import android.widget.ImageView
import androidx.core.app.NotificationCompat
import org.json.JSONObject
import kotlin.math.abs
import kotlin.math.hypot

class QuickBallService : Service() {
  companion object {
    const val CHANNEL_ID = "ticklite_quick_ball"
    const val NOTIF_ID = 980201
    const val ACTION_HIDE = "app.ticklite.client.ACTION_HIDE_QUICK_BALL"
    const val ACTION_SET_OPACITY = "app.ticklite.client.ACTION_SET_OPACITY"
    const val EXTRA_OPACITY = "opacity"
    const val ACTION_SHOW_ONGOING = "app.ticklite.client.ACTION_SHOW_ONGOING_ADD"
    const val ONGOING_CHANNEL_ID = "ticklite_ongoing_add"
    const val ONGOING_NOTIF_ID = 980202
    private const val PREFS_NAME = "ticklite_native_prefs"
    private const val KEY_OPACITY = "quick_ball_opacity"
    private const val DEFAULT_OPACITY = 85

    @Volatile
    var isRunning: Boolean = false

    fun getCachedOpacity(context: Context): Int {
      val appCtx = context.applicationContext ?: context
      return appCtx.getSharedPreferences(PREFS_NAME, Context.MODE_PRIVATE)
        .getInt(KEY_OPACITY, DEFAULT_OPACITY)
        .coerceIn(20, 100)
    }

    fun setCachedOpacity(context: Context, percent: Int): Int {
      val clamped = percent.coerceIn(20, 100)
      val appCtx = context.applicationContext ?: context
      appCtx.getSharedPreferences(PREFS_NAME, Context.MODE_PRIVATE)
        .edit()
        .putInt(KEY_OPACITY, clamped)
        .apply()
      return clamped
    }

    private fun persistQuickBallDisabled(context: Context) {
      val appCtx = context.applicationContext ?: context
      NativeDbExecutor.submit(appCtx) {
        NativeDbExecutor.withReadWriteTx(appCtx) { db ->
          val raw = db.rawQuery(
            "SELECT value FROM app_settings WHERE key = 'app_prefs_v1' LIMIT 1",
            emptyArray()
          ).use { c ->
            if (c.moveToFirst()) c.getString(0) else null
          }
          if (!raw.isNullOrBlank()) {
            val json = JSONObject(raw)
            json.put("mobile_quick_ball", false)
            db.execSQL(
              "UPDATE app_settings SET value = ? WHERE key = 'app_prefs_v1'",
              arrayOf(json.toString())
            )
          }
        }
      }
    }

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
  private var trashView: FrameLayout? = null
  private var trashBg: GradientDrawable? = null
  private var trashParams: WindowManager.LayoutParams? = null
  private var trashShown: Boolean = false
  private var hoveringTrash: Boolean = false
  private var bubbleSizePx: Int = 0
  private var trashSizePx: Int = 0
  private var opacityPercent: Int = DEFAULT_OPACITY
  private var snappedRight: Boolean = true

  override fun onBind(intent: Intent?): IBinder? = null

  override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
    if (intent?.action == ACTION_HIDE) {
      persistQuickBallDisabled(this)
      MainActivity.notifyQuickBallDismissed()
      stopSelf()
      return START_NOT_STICKY
    }
    if (intent?.action == ACTION_SET_OPACITY) {
      val next = setCachedOpacity(this, intent.getIntExtra(EXTRA_OPACITY, opacityPercent))
      opacityPercent = next
      bubbleView?.alpha = next / 100f
      return if (isRunning) START_STICKY else START_NOT_STICKY
    }
    opacityPercent = if (intent?.hasExtra(EXTRA_OPACITY) == true) {
      setCachedOpacity(this, intent.getIntExtra(EXTRA_OPACITY, getCachedOpacity(this)))
    } else {
      getCachedOpacity(this)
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
    } else {
      bubbleView?.alpha = opacityPercent / 100f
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

    // Enrich QuickBall notification subtitle asynchronously with Top-3 anchor count/first task
    // when Jedi mode is enabled (1 tap on the floating bubble still opens quick_add directly!).
    val appCtx = applicationContext ?: this
    NativeDbExecutor.submit(appCtx) {
      try {
        val prefs = ReminderScheduler.loadAppPrefsJson(appCtx) ?: return@submit
        val jediMode = prefs.optString("jedi_mode", "off").trim().lowercase()
        if (jediMode == "off") return@submit
        val limit = prefs.optInt("jedi_must_today_limit", 3).coerceIn(1, 4)
        val vac = prefs.optBoolean("jedi_vacation_mode", false)
        val (cnt, items) = TodayWidgetProvider.loadJediMustTodayTasks(appCtx, limit, vac)
        val firstTitle = items.firstOrNull()?.title?.take(42)
        val enrichedBody = when {
          cnt == 0 -> if (isEn) "Must Today is clear — tap bubble to capture" else "«Надо сегодня» пусто — тап для ввода"
          firstTitle != null -> if (isEn) "Must Today ($cnt): $firstTitle" else "Надо сегодня ($cnt): $firstTitle"
          else -> if (isEn) "Must Today: $cnt" else "Надо сегодня: $cnt"
        }
        val nm = appCtx.getSystemService(Context.NOTIFICATION_SERVICE) as? NotificationManager ?: return@submit
        val updated = NotificationCompat.Builder(appCtx, CHANNEL_ID)
          .setSmallIcon(R.drawable.ic_stat_ticklite)
          .setColor(accent)
          .setContentTitle(title)
          .setContentText(enrichedBody)
          .setOngoing(true)
          .setPriority(NotificationCompat.PRIORITY_LOW)
          .setContentIntent(hidePi)
          .build()
        if (isRunning) nm.notify(NOTIF_ID, updated)
      } catch (_: Throwable) {
      }
    }
  }

  private fun dp(v: Int): Int {
    return TypedValue.applyDimension(
      TypedValue.COMPLEX_UNIT_DIP,
      v.toFloat(),
      resources.displayMetrics
    ).toInt()
  }

  private fun overlayWindowType(): Int {
    return if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O)
      WindowManager.LayoutParams.TYPE_APPLICATION_OVERLAY
    else
      @Suppress("DEPRECATION")
      WindowManager.LayoutParams.TYPE_PHONE
  }

  private fun showTrashTarget() {
    val wm = windowManager ?: return
    if (trashView == null) {
      val sz = dp(68)
      trashSizePx = sz
      val bg = GradientDrawable().apply {
        shape = GradientDrawable.OVAL
        setColor(Color.parseColor("#B814121B"))
        setStroke(dp(2), Color.parseColor("#CCFFFFFF"))
      }
      trashBg = bg
      val tv = FrameLayout(this).apply {
        background = bg
        elevation = dp(8).toFloat()
        alpha = 0f
        scaleX = 0.85f
        scaleY = 0.85f
        val icon = ImageView(this@QuickBallService).apply {
          setImageResource(android.R.drawable.ic_menu_delete)
          setColorFilter(Color.WHITE)
          scaleType = ImageView.ScaleType.CENTER_INSIDE
        }
        addView(icon, FrameLayout.LayoutParams(dp(30), dp(30), Gravity.CENTER))
      }
      val tp = WindowManager.LayoutParams(
        sz,
        sz,
        overlayWindowType(),
        WindowManager.LayoutParams.FLAG_NOT_FOCUSABLE or WindowManager.LayoutParams.FLAG_NOT_TOUCHABLE or WindowManager.LayoutParams.FLAG_LAYOUT_IN_SCREEN,
        PixelFormat.TRANSLUCENT
      ).apply {
        gravity = Gravity.BOTTOM or Gravity.CENTER_HORIZONTAL
        y = dp(48)
      }
      trashView = tv
      trashParams = tp
      try {
        wm.addView(tv, tp)
      } catch (_: Throwable) {
        trashView = null
        trashBg = null
        trashParams = null
        return
      }
    }
    if (!trashShown) {
      trashShown = true
      hoveringTrash = false
      updateTrashHoverVisual(false)
      trashView?.visibility = View.VISIBLE
      trashView?.animate()?.alpha(1f)?.scaleX(1f)?.scaleY(1f)?.setDuration(140)?.start()
    }
  }

  private fun updateTrashHoverVisual(hovered: Boolean) {
    trashBg?.apply {
      if (hovered) {
        setColor(Color.parseColor("#E6EF4444"))
        setStroke(dp(2), Color.parseColor("#FFFFA8A8"))
      } else {
        setColor(Color.parseColor("#B814121B"))
        setStroke(dp(2), Color.parseColor("#CCFFFFFF"))
      }
    }
    val targetScale = if (hovered) 1.18f else 1f
    trashView?.animate()?.scaleX(targetScale)?.scaleY(targetScale)?.setDuration(100)?.start()
  }

  private fun hideTrashTarget() {
    trashShown = false
    hoveringTrash = false
    val tv = trashView ?: return
    tv.animate().alpha(0f).scaleX(0.85f).scaleY(0.85f).setDuration(120).withEndAction {
      if (!trashShown) tv.visibility = View.GONE
    }.start()
  }

  private fun removeTrashTarget() {
    trashShown = false
    hoveringTrash = false
    try {
      trashView?.let { windowManager?.removeView(it) }
    } catch (_: Throwable) {
    }
    trashView = null
    trashBg = null
    trashParams = null
  }

  private fun isOverTrash(bubbleCenterX: Float, bubbleCenterY: Float): Boolean {
    val curW = resources.displayMetrics.widthPixels.toFloat()
    val curH = resources.displayMetrics.heightPixels.toFloat()
    val sz = if (trashSizePx > 0) trashSizePx.toFloat() else dp(68).toFloat()
    val trashCenterX = curW / 2f
    val trashCenterY = curH - dp(48) - sz / 2f
    val dist = hypot((bubbleCenterX - trashCenterX).toDouble(), (bubbleCenterY - trashCenterY).toDouble())
    return dist <= dp(72).toDouble()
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
      alpha = opacityPercent / 100f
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
      overlayWindowType(),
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

    container.setOnTouchListener { view, ev ->
      val curW = resources.displayMetrics.widthPixels
      val curH = resources.displayMetrics.heightPixels
      val maxX = (curW - sizePx).coerceAtLeast(0)
      val maxY = (curH - sizePx - dp(16)).coerceAtLeast(dp(48))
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
          if (!moved && (abs(dx) > 10 || abs(dy) > 10)) {
            moved = true
            showTrashTarget()
          }
          params.x = (startX + dx).coerceIn(0, maxX)
          params.y = (startY + dy).coerceIn(dp(48), maxY)
          try {
            wm.updateViewLayout(container, params)
          } catch (_: Throwable) {
          }
          if (moved) {
            val over = isOverTrash(params.x + sizePx / 2f, params.y + sizePx / 2f)
            if (over != hoveringTrash) {
              hoveringTrash = over
              updateTrashHoverVisual(over)
              if (over) {
                view.performHapticFeedback(HapticFeedbackConstants.LONG_PRESS)
              }
            }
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
          } else if (hoveringTrash || isOverTrash(params.x + sizePx / 2f, params.y + sizePx / 2f)) {
            val hapticConst = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R)
              HapticFeedbackConstants.CONFIRM
            else
              HapticFeedbackConstants.LONG_PRESS
            view.performHapticFeedback(hapticConst)
            removeTrashTarget()
            persistQuickBallDisabled(this@QuickBallService)
            MainActivity.notifyQuickBallDismissed()
            ReminderScheduler.logDiag(this@QuickBallService, "info", "quick_ball_dismissed_trash", "dragged to trash")
            stopSelf()
          } else {
            hideTrashTarget()
            snappedRight = params.x + sizePx / 2 >= curW / 2
            params.x = if (snappedRight) {
              (curW - sizePx - dp(6)).coerceIn(0, maxX)
            } else {
              dp(6).coerceIn(0, maxX)
            }
            params.y = params.y.coerceIn(dp(48), (curH - sizePx - dp(64)).coerceAtLeast(dp(48)))
            try {
              wm.updateViewLayout(container, params)
            } catch (_: Throwable) {
            }
          }
          true
        }
        MotionEvent.ACTION_CANCEL -> {
          hideTrashTarget()
          true
        }
        else -> false
      }
    }

    try {
      wm.addView(container, params)
      bubbleView = container
      ReminderScheduler.logDiag(this, "info", "quick_ball_started", "overlay attached opacity=$opacityPercent")
    } catch (e: Throwable) {
      ReminderScheduler.logDiag(this, "error", "quick_ball_attach_failed", e.message ?: "error")
      bubbleParams = null
      stopSelf()
    }
  }

  override fun onDestroy() {
    isRunning = false
    removeTrashTarget()
    try {
      bubbleView?.let { windowManager?.removeView(it) }
    } catch (_: Throwable) {
    }
    bubbleView = null
    bubbleParams = null
    super.onDestroy()
  }
}
