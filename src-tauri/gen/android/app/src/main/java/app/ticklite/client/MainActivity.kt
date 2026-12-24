package app.ticklite.client

import android.Manifest
import android.app.AlarmManager
import android.content.ComponentName
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.graphics.Color
import android.net.Uri
import android.os.Build
import android.os.Bundle
import android.os.Handler
import android.os.Looper
import android.os.PowerManager
import android.os.VibrationEffect
import android.os.Vibrator
import android.os.VibratorManager
import android.provider.Settings
import android.view.HapticFeedbackConstants
import android.view.View
import android.view.ViewGroup
import android.webkit.JavascriptInterface
import android.webkit.WebView
import androidx.activity.OnBackPressedCallback
import androidx.activity.SystemBarStyle
import androidx.activity.enableEdgeToEdge
import androidx.activity.result.contract.ActivityResultContracts
import androidx.core.app.NotificationManagerCompat
import androidx.core.content.ContextCompat
import androidx.core.content.FileProvider
import androidx.core.view.ViewCompat
import androidx.core.view.WindowCompat
import androidx.core.view.WindowInsetsCompat
import androidx.work.ExistingPeriodicWorkPolicy
import androidx.work.PeriodicWorkRequestBuilder
import androidx.work.WorkManager
import com.journeyapps.barcodescanner.ScanContract
import com.journeyapps.barcodescanner.ScanOptions
import org.json.JSONObject
import java.io.File
import java.lang.ref.WeakReference
import java.util.concurrent.TimeUnit

class MainActivity : TauriActivity() {
  private val handler = Handler(Looper.getMainLooper())
  private var bridgeAttached = false

  @Volatile
  private var pendingIntentJson: String? = null

  private val requestNotifPermission = registerForActivityResult(
    ActivityResultContracts.RequestPermission()
  ) { _ ->
    scheduleReminderWorker()
    NativeDbExecutor.submit(applicationContext) {
      ReminderScheduler.scheduleNextAlarm(applicationContext)
    }
  }

  private val scanQrLauncher = registerForActivityResult(ScanContract()) { result ->
    val contents = result.contents?.trim()
    if (!contents.isNullOrEmpty()) {
      dispatchScannedQr(contents)
    }
  }

  private fun dispatchScannedQr(raw: String) {
    val quoted = JSONObject.quote(raw)
    handler.post {
      findWebView(window.decorView)?.evaluateJavascript(
        "(function(){ try { var s=$quoted; if(typeof window.__tickliteOnQrScanned==='function'){ window.__tickliteOnQrScanned(s); return 'ok'; } if(typeof window.__tickliteReceivePair==='function'){ window.__tickliteReceivePair(s); return 'pair'; } } catch(_e){} return 'none'; })();",
        null
      )
    }
  }

  private inner class TickLiteAndroidBridge {
    @JavascriptInterface
    fun consumePendingIntent(): String? {
      val json = pendingIntentJson
      pendingIntentJson = null
      return json
    }

    @JavascriptInterface
    fun testNotification(): Boolean {
      return ReminderScheduler.showTestNotification(applicationContext)
    }

    @JavascriptInterface
    fun refreshNativeState() {
      val appCtx = applicationContext
      NativeDbExecutor.submit(appCtx) {
        ReminderScheduler.scheduleNextAlarm(appCtx)
        TodayWidgetProvider.refreshAllSync(appCtx)
        FocusWidgetProvider.refreshAllSync(appCtx)
      }
    }

    @JavascriptInterface
    fun scanQrCode(): Boolean {
      handler.post {
        try {
          val opts = ScanOptions().apply {
            setDesiredBarcodeFormats(ScanOptions.QR_CODE)
            setPrompt("TickLite QR")
            setBeepEnabled(false)
            setBarcodeImageEnabled(false)
            setOrientationLocked(false)
          }
          scanQrLauncher.launch(opts)
        } catch (e: Throwable) {
          ReminderScheduler.logDiag(applicationContext, "warn", "qr_scan_launch_err", e.message ?: "error")
        }
      }
      return true
    }

    @JavascriptInterface
    fun setSystemBarColors(statusHex: String, navHex: String, isLight: Boolean) {
      val sCol = parseHexSafe(statusHex, Color.parseColor("#070708"))
      val nCol = parseHexSafe(navHex, sCol)
      getSharedPreferences(BAR_PREFS, Context.MODE_PRIVATE).edit()
        .putInt(KEY_STATUS_COLOR, sCol)
        .putInt(KEY_NAV_COLOR, nCol)
        .putBoolean(KEY_BAR_LIGHT, isLight)
        .apply()
      handler.post { applySystemBars(sCol, nCol, isLight) }
    }

    @JavascriptInterface
    fun updateShortcuts(actionsJson: String) {
      ShortcutManagerHelper.syncFromJson(applicationContext, actionsJson)
    }

    @JavascriptInterface
    fun setQuickBallEnabled(enabled: Boolean): String {
      if (!enabled) {
        stopService(Intent(applicationContext, QuickBallService::class.java))
        return "disabled"
      }
      if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.M && !Settings.canDrawOverlays(applicationContext)) {
        handler.post {
          try {
            val perm = Intent(
              Settings.ACTION_MANAGE_OVERLAY_PERMISSION,
              Uri.parse("package:$packageName")
            ).apply {
              addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
            }
            startActivity(perm)
          } catch (e: Throwable) {
            ReminderScheduler.logDiag(applicationContext, "warn", "overlay_settings_err", e.message ?: "error")
          }
        }
        return "permission_required"
      }
      return try {
        val svc = Intent(applicationContext, QuickBallService::class.java).apply {
          putExtra(QuickBallService.EXTRA_OPACITY, QuickBallService.getCachedOpacity(applicationContext))
        }
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O) {
          startForegroundService(svc)
        } else {
          startService(svc)
        }
        "enabled"
      } catch (e: Throwable) {
        ReminderScheduler.logDiag(applicationContext, "error", "quick_ball_start_err", e.message ?: "error")
        "error"
      }
    }

    @JavascriptInterface
    fun setQuickBallOpacity(percent: Int): Int {
      val clamped = percent.coerceIn(20, 100)
      QuickBallService.setCachedOpacity(applicationContext, clamped)
      if (QuickBallService.isRunning) {
        try {
          val svc = Intent(applicationContext, QuickBallService::class.java).apply {
            action = QuickBallService.ACTION_SET_OPACITY
            putExtra(QuickBallService.EXTRA_OPACITY, clamped)
          }
          startService(svc)
        } catch (e: Throwable) {
          ReminderScheduler.logDiag(applicationContext, "warn", "quick_ball_opacity_err", e.message ?: "error")
        }
      }
      return clamped
    }

    @JavascriptInterface
    fun getQuickBallOpacity(): Int = QuickBallService.getCachedOpacity(applicationContext)

    @JavascriptInterface
    fun isQuickBallRunning(): Boolean = QuickBallService.isRunning

    @JavascriptInterface
    fun openOverlayPermissionSettings() {
      handler.post {
        try {
          val perm = Intent(
            Settings.ACTION_MANAGE_OVERLAY_PERMISSION,
            Uri.parse("package:$packageName")
          ).apply {
            addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
          }
          startActivity(perm)
        } catch (e: Throwable) {
          ReminderScheduler.logDiag(applicationContext, "warn", "overlay_settings_err", e.message ?: "error")
        }
      }
    }

    @JavascriptInterface
    fun setProcessTextEnabled(enabled: Boolean): Boolean {
      return try {
        val comp = ComponentName(applicationContext, ProcessTextActivity::class.java)
        val state = if (enabled)
          PackageManager.COMPONENT_ENABLED_STATE_ENABLED
        else
          PackageManager.COMPONENT_ENABLED_STATE_DISABLED
        packageManager.setComponentEnabledSetting(comp, state, PackageManager.DONT_KILL_APP)
        true
      } catch (e: Throwable) {
        ReminderScheduler.logDiag(applicationContext, "warn", "process_text_toggle_err", e.message ?: "error")
        false
      }
    }

    @JavascriptInterface
    fun setOngoingQuickAddNotification(enabled: Boolean): Boolean {
      return QuickBallService.updateOngoingQuickAddNotification(applicationContext, enabled)
    }

    @JavascriptInterface
    fun openNotificationChannelSettings() {
      ReminderScheduler.ensureChannel(applicationContext)
      handler.post {
        try {
          val intent = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O) {
            Intent(Settings.ACTION_CHANNEL_NOTIFICATION_SETTINGS).apply {
              putExtra(Settings.EXTRA_APP_PACKAGE, packageName)
              putExtra(Settings.EXTRA_CHANNEL_ID, ReminderScheduler.CHANNEL_ID)
            }
          } else {
            Intent(Settings.ACTION_APP_NOTIFICATION_SETTINGS).apply {
              putExtra(Settings.EXTRA_APP_PACKAGE, packageName)
            }
          }.apply {
            addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
          }
          startActivity(intent)
        } catch (e: Throwable) {
          ReminderScheduler.logDiag(applicationContext, "warn", "open_notif_channel_failed", e.message ?: "error")
          try {
            val fallback = Intent(Settings.ACTION_APP_NOTIFICATION_SETTINGS).apply {
              putExtra(Settings.EXTRA_APP_PACKAGE, packageName)
              addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
            }
            startActivity(fallback)
          } catch (e2: Throwable) {
            ReminderScheduler.logDiag(applicationContext, "warn", "open_notif_app_failed", e2.message ?: "error")
          }
        }
      }
    }

    @JavascriptInterface
    fun getAndroidPermissionsStatus(): String {
      val am = getSystemService(Context.ALARM_SERVICE) as? AlarmManager
      val canExactAlarm = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) {
        am?.canScheduleExactAlarms() == true
      } else {
        true
      }
      val pm = getSystemService(Context.POWER_SERVICE) as? PowerManager
      val ignoringBattery = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.M) {
        pm?.isIgnoringBatteryOptimizations(packageName) == true
      } else {
        true
      }
      val canDrawOverlays = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.M) {
        Settings.canDrawOverlays(applicationContext)
      } else {
        true
      }
      val notificationsEnabled = try {
        val runtimeGranted = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
          ContextCompat.checkSelfPermission(
            applicationContext,
            Manifest.permission.POST_NOTIFICATIONS
          ) == PackageManager.PERMISSION_GRANTED
        } else {
          true
        }
        runtimeGranted && NotificationManagerCompat.from(applicationContext).areNotificationsEnabled()
      } catch (_: Throwable) {
        false
      }
      return JSONObject().apply {
        put("canExactAlarm", canExactAlarm)
        put("ignoringBattery", ignoringBattery)
        put("canDrawOverlays", canDrawOverlays)
        put("notificationsEnabled", notificationsEnabled)
      }.toString()
    }

    @JavascriptInterface
    fun shareTextContent(title: String, text: String) {
      handler.post {
        try {
          val sendIntent = Intent(Intent.ACTION_SEND).apply {
            type = "text/plain"
            if (title.isNotBlank()) putExtra(Intent.EXTRA_SUBJECT, title)
            putExtra(Intent.EXTRA_TEXT, text)
          }
          val chooserTitle = title.ifBlank {
            if (NativeDbExecutor.getCachedLanguage(applicationContext) == "en") "Share" else "Поделиться"
          }
          val chooser = Intent.createChooser(sendIntent, chooserTitle).apply {
            addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
          }
          startActivity(chooser)
        } catch (e: Throwable) {
          ReminderScheduler.logDiag(applicationContext, "warn", "share_text_failed", e.message ?: "error")
        }
      }
    }

    @JavascriptInterface
    fun haptic(kind: String, intensity: String) {
      val mode = intensity.trim().lowercase()
      if (mode == "off") return
      val amp = when (mode) {
        "light" -> 70
        "strong" -> 255
        else -> 150
      }
      val ms = when (kind.trim().lowercase()) {
        "complete" -> if (mode == "light") 16L else if (mode == "strong") 34L else 24L
        "drag" -> if (mode == "light") 18L else if (mode == "strong") 38L else 28L
        "swipe" -> if (mode == "light") 10L else if (mode == "strong") 22L else 14L
        "pomo" -> if (mode == "light") 20L else if (mode == "strong") 42L else 30L
        else -> if (mode == "light") 8L else if (mode == "strong") 18L else 12L
      }
      handler.post {
        try {
          if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O) {
            val vib: Vibrator? = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) {
              (getSystemService(Context.VIBRATOR_MANAGER_SERVICE) as? VibratorManager)?.defaultVibrator
            } else {
              @Suppress("DEPRECATION")
              getSystemService(Context.VIBRATOR_SERVICE) as? Vibrator
            }
            if (vib != null && vib.hasVibrator()) {
              val effect = if (vib.hasAmplitudeControl()) {
                VibrationEffect.createOneShot(ms, amp)
              } else {
                VibrationEffect.createOneShot(ms, VibrationEffect.DEFAULT_AMPLITUDE)
              }
              vib.vibrate(effect)
              return@post
            }
          }
          val fb = when (kind.trim().lowercase()) {
            "complete" -> if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) {
              HapticFeedbackConstants.CONFIRM
            } else {
              HapticFeedbackConstants.LONG_PRESS
            }
            "drag" -> HapticFeedbackConstants.LONG_PRESS
            else -> HapticFeedbackConstants.CLOCK_TICK
          }
          window.decorView.performHapticFeedback(fb)
        } catch (e: Throwable) {
          ReminderScheduler.logDiag(applicationContext, "warn", "haptic_err", e.message ?: "error")
        }
      }
    }

    @JavascriptInterface
    fun installUpdateApk(apkPath: String): String {
      return try {
        val file = File(apkPath)
        if (!file.exists() || file.length() < 1024) {
          return "missing_file"
        }
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O && !packageManager.canRequestPackageInstalls()) {
          handler.post {
            try {
              val perm = Intent(
                Settings.ACTION_MANAGE_UNKNOWN_APP_SOURCES,
                Uri.parse("package:$packageName")
              ).apply {
                addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
              }
              startActivity(perm)
            } catch (e: Throwable) {
              ReminderScheduler.logDiag(applicationContext, "warn", "unknown_sources_err", e.message ?: "error")
            }
          }
          return "permission_required"
        }
        val updatesCache = File(cacheDir, "updates")
        if (!updatesCache.exists()) updatesCache.mkdirs()
        val stagedFile = File(updatesCache, file.name)
        if (file.canonicalPath != stagedFile.canonicalPath) {
          file.copyTo(stagedFile, overwrite = true)
        }
        val uri = FileProvider.getUriForFile(applicationContext, "$packageName.fileprovider", stagedFile)
        val installIntent = Intent(Intent.ACTION_VIEW).apply {
          setDataAndType(uri, "application/vnd.android.package-archive")
          addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION or Intent.FLAG_ACTIVITY_NEW_TASK)
        }
        handler.post {
          try {
            startActivity(installIntent)
          } catch (e: Throwable) {
            ReminderScheduler.logDiag(applicationContext, "error", "apk_install_launch_err", e.message ?: "error")
          }
        }
        "started"
      } catch (e: Throwable) {
        ReminderScheduler.logDiag(applicationContext, "error", "apk_install_err", e.message ?: "error")
        "error:${e.message}"
      }
    }
  }

  private fun parseHexSafe(raw: String?, fallback: Int): Int {
    if (raw.isNullOrBlank()) return fallback
    return try {
      Color.parseColor(if (raw.startsWith("#")) raw.trim() else "#${raw.trim()}")
    } catch (_: Throwable) {
      fallback
    }
  }

  private fun applySystemBars(statusColor: Int, navColor: Int, isLight: Boolean) {
    try {
      enableEdgeToEdge(
        statusBarStyle = if (isLight) SystemBarStyle.light(statusColor, statusColor) else SystemBarStyle.dark(statusColor),
        navigationBarStyle = if (isLight) SystemBarStyle.light(navColor, navColor) else SystemBarStyle.dark(navColor)
      )
      window.statusBarColor = statusColor
      window.navigationBarColor = navColor
      window.decorView.setBackgroundColor(statusColor)
      findViewById<View>(android.R.id.content)?.setBackgroundColor(statusColor)
      val ctrl = WindowCompat.getInsetsController(window, window.decorView)
      ctrl.isAppearanceLightStatusBars = isLight
      ctrl.isAppearanceLightNavigationBars = isLight
    } catch (_: Throwable) {
    }
  }

  override fun onCreate(savedInstanceState: Bundle?) {
    val barPrefs = getSharedPreferences(BAR_PREFS, Context.MODE_PRIVATE)
    val initStatus = barPrefs.getInt(KEY_STATUS_COLOR, Color.parseColor("#070708"))
    val initNav = barPrefs.getInt(KEY_NAV_COLOR, Color.parseColor("#040405"))
    val initLight = barPrefs.getBoolean(KEY_BAR_LIGHT, false)

    enableEdgeToEdge(
      statusBarStyle = if (initLight) SystemBarStyle.light(initStatus, initStatus) else SystemBarStyle.dark(initStatus),
      navigationBarStyle = if (initLight) SystemBarStyle.light(initNav, initNav) else SystemBarStyle.dark(initNav)
    )
    super.onCreate(savedInstanceState)
    activeRef = WeakReference(this)

    applySystemBars(initStatus, initNav, initLight)
    val content = findViewById<View>(android.R.id.content)
    ViewCompat.setOnApplyWindowInsetsListener(content) { v, insets ->
      val bars = insets.getInsets(
        WindowInsetsCompat.Type.systemBars()
          or WindowInsetsCompat.Type.displayCutout()
          or WindowInsetsCompat.Type.ime()
      )
      v.setPadding(bars.left, bars.top, bars.right, bars.bottom)
      insets
    }

    ReminderScheduler.ensureChannel(this)
    if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
      val granted = ContextCompat.checkSelfPermission(
        this,
        Manifest.permission.POST_NOTIFICATIONS
      ) == PackageManager.PERMISSION_GRANTED
      if (!granted) {
        requestNotifPermission.launch(Manifest.permission.POST_NOTIFICATIONS)
      } else {
        scheduleReminderWorker()
      }
    } else {
      scheduleReminderWorker()
    }

    val appCtx = applicationContext
    NativeDbExecutor.submit(appCtx) {
      ShortcutManagerHelper.syncFromPrefsDb(appCtx)
      ReminderScheduler.scheduleNextAlarm(appCtx)
      TodayWidgetProvider.refreshAllSync(appCtx)
      FocusWidgetProvider.refreshAllSync(appCtx)
    }

    onBackPressedDispatcher.addCallback(this, object : OnBackPressedCallback(true) {
      override fun handleOnBackPressed() {
        val wv = findWebView(window.decorView)
        if (wv == null) {
          moveTaskToBack(true)
          return
        }
        wv.evaluateJavascript(
          "(function(){ try { return window.__tickliteHandleAndroidBack ? window.__tickliteHandleAndroidBack() : false; } catch(e) { return false; } })();"
        ) { result ->
          if (result != "true") {
            moveTaskToBack(true)
          }
        }
      }
    })

    attachJsBridgeWithRetry()
    handleIncomingIntent(intent, isWarm = false)
  }

  override fun onWebViewCreate(webView: WebView) {
    super.onWebViewCreate(webView)
    try {
      val enableCdp = BuildConfig.DEBUG || File(dataDir, "enable_cdp.flag").exists()
      if (enableCdp) {
        WebView.setWebContentsDebuggingEnabled(true)
        ReminderScheduler.logDiag(this, "info", "webview_cdp_enabled", "flag_or_debug=true")
      }
    } catch (_: Throwable) {
    }
    if (!bridgeAttached) {
      try {
        webView.addJavascriptInterface(TickLiteAndroidBridge(), "TickLiteAndroid")
        bridgeAttached = true
        ReminderScheduler.logDiag(this, "info", "bridge_attached", "onWebViewCreate")
      } catch (e: Throwable) {
        ReminderScheduler.logDiag(this, "warn", "bridge_attach_failed", e.message ?: "error")
      }
    }
  }

  override fun onNewIntent(intent: Intent) {
    super.onNewIntent(intent)
    setIntent(intent)
    handleIncomingIntent(intent, isWarm = true)
  }

  private fun scheduleReminderWorker() {
    val req = PeriodicWorkRequestBuilder<BackgroundReminderWorker>(15, TimeUnit.MINUTES)
      .build()
    WorkManager.getInstance(applicationContext).enqueueUniquePeriodicWork(
      BackgroundReminderWorker.WORK_NAME,
      ExistingPeriodicWorkPolicy.KEEP,
      req
    )
  }

  private fun attachJsBridgeWithRetry(attempt: Int = 0) {
    if (bridgeAttached || attempt > 8) return
    val wv = findWebView(window.decorView)
    if (wv != null) {
      try {
        wv.addJavascriptInterface(TickLiteAndroidBridge(), "TickLiteAndroid")
        bridgeAttached = true
        ReminderScheduler.logDiag(this, "info", "bridge_attached", "attempt=$attempt")
      } catch (e: Throwable) {
        ReminderScheduler.logDiag(this, "warn", "bridge_attach_failed", e.message ?: "error")
      }
      return
    }
    handler.postDelayed({ attachJsBridgeWithRetry(attempt + 1) }, 350L)
  }

  companion object {
    @Volatile
    private var activeRef: WeakReference<MainActivity>? = null

    fun notifyQuickBallDismissed() {
      val act = activeRef?.get() ?: return
      act.handler.post {
        try {
          act.findWebView(act.window.decorView)?.evaluateJavascript(
            "(function(){ try { if (typeof window.__tickliteOnQuickBallDismissed === 'function') { window.__tickliteOnQuickBallDismissed(); return 'ok'; } } catch(_e){} return 'none'; })();",
            null
          )
        } catch (_: Throwable) {
        }
      }
    }

    const val BAR_PREFS = "ticklite_ui_bars"
    const val KEY_STATUS_COLOR = "status_bar_color"
    const val KEY_NAV_COLOR = "nav_bar_color"
    const val KEY_BAR_LIGHT = "bar_is_light"

    const val EXTRA_OPEN_TAB = "extra_open_tab"
    const val EXTRA_OPEN_VIEW = "extra_open_view"
    const val EXTRA_OPEN_QUICK_ADD = "extra_open_quick_add"
    const val EXTRA_OPEN_ITEM_UID = "extra_open_item_uid"
    const val EXTRA_START_FOCUS_UID = "extra_start_focus_uid"
    const val EXTRA_OPEN_SEARCH = "extra_open_search"
    const val EXTRA_TOGGLE_FOCUS = "extra_toggle_focus"
    const val EXTRA_SHORTCUT_ACTION = "extra_shortcut_action"
  }

  override fun onResume() {
    super.onResume()
    attachJsBridgeWithRetry()
    val appCtx = applicationContext
    NativeDbExecutor.submit(appCtx) {
      ReminderScheduler.scheduleNextAlarm(appCtx)
      TodayWidgetProvider.refreshAllSync(appCtx)
      FocusWidgetProvider.refreshAllSync(appCtx)
    }
    findWebView(window.decorView)?.evaluateJavascript(
      "(function(){ if(typeof window.__tickliteOnResume==='function'){ window.__tickliteOnResume(); } })();",
      null
    )
  }

  override fun onPause() {
    findWebView(window.decorView)?.evaluateJavascript(
      "(function(){ if(typeof window.__tickliteOnPause==='function'){ window.__tickliteOnPause(); } })();",
      null
    )
    val appCtx = applicationContext
    NativeDbExecutor.submit(appCtx) {
      ReminderScheduler.scheduleNextAlarm(appCtx)
      TodayWidgetProvider.refreshAllSync(appCtx)
      FocusWidgetProvider.refreshAllSync(appCtx)
    }
    super.onPause()
  }

  override fun onDestroy() {
    if (activeRef?.get() === this) {
      activeRef = null
    }
    super.onDestroy()
  }

  private fun clearConsumedExtras(intent: Intent) {
    intent.removeExtra(EXTRA_START_FOCUS_UID)
    intent.removeExtra(EXTRA_SHORTCUT_ACTION)
    intent.removeExtra(EXTRA_OPEN_VIEW)
    intent.removeExtra(EXTRA_TOGGLE_FOCUS)
    intent.removeExtra(EXTRA_OPEN_SEARCH)
    intent.removeExtra(EXTRA_OPEN_ITEM_UID)
    intent.removeExtra("ticklite_item_uid")
    intent.removeExtra(EXTRA_OPEN_QUICK_ADD)
    intent.removeExtra(EXTRA_OPEN_TAB)
    intent.removeExtra(Intent.EXTRA_SUBJECT)
    intent.removeExtra(Intent.EXTRA_TEXT)
  }

  private fun handleIncomingIntent(intent: Intent?, isWarm: Boolean) {
    if (intent == null) return
    if ((intent.flags and Intent.FLAG_ACTIVITY_LAUNCHED_FROM_HISTORY) != 0) return

    val focusUid = intent.getStringExtra(EXTRA_START_FOCUS_UID)
    if (!focusUid.isNullOrBlank()) {
      clearConsumedExtras(intent)
      dispatchIntentPayload(JSONObject().apply {
        put("type", "start_focus")
        put("uid", focusUid)
      }, isWarm)
      return
    }

    val scAction = intent.getStringExtra(EXTRA_SHORTCUT_ACTION)
    if (!scAction.isNullOrBlank()) {
      clearConsumedExtras(intent)
      val payload = when (scAction) {
        "quick_add" -> JSONObject().put("type", "quick_add")
        "search" -> JSONObject().put("type", "search")
        "pomodoro" -> JSONObject().put("type", "open_tab").put("tab", "pomodoro")
        "tomorrow" -> JSONObject().put("type", "open_view").put("view", "tomorrow")
        "next7" -> JSONObject().put("type", "open_view").put("view", "next7_days")
        "inbox" -> JSONObject().put("type", "open_view").put("view", "inbox")
        "all" -> JSONObject().put("type", "open_view").put("view", "all_open")
        else -> JSONObject().put("type", "open_view").put("view", "today")
      }
      dispatchIntentPayload(payload, isWarm)
      return
    }

    val openView = intent.getStringExtra(EXTRA_OPEN_VIEW)
    if (!openView.isNullOrBlank()) {
      clearConsumedExtras(intent)
      dispatchIntentPayload(JSONObject().apply {
        put("type", "open_view")
        put("view", openView)
      }, isWarm)
      return
    }

    if (intent.getBooleanExtra(EXTRA_TOGGLE_FOCUS, false)) {
      clearConsumedExtras(intent)
      dispatchIntentPayload(JSONObject().put("type", "toggle_focus"), isWarm)
      return
    }

    if (intent.getBooleanExtra(EXTRA_OPEN_SEARCH, false)) {
      clearConsumedExtras(intent)
      dispatchIntentPayload(JSONObject().put("type", "search"), isWarm)
      return
    }

    val openItemUid = intent.getStringExtra(EXTRA_OPEN_ITEM_UID)
      ?: intent.getStringExtra("ticklite_item_uid")
    if (!openItemUid.isNullOrBlank()) {
      clearConsumedExtras(intent)
      dispatchIntentPayload(JSONObject().apply {
        put("type", "open_item")
        put("uid", openItemUid)
      }, isWarm)
      return
    }

    if (intent.getBooleanExtra(EXTRA_OPEN_QUICK_ADD, false)) {
      clearConsumedExtras(intent)
      dispatchIntentPayload(JSONObject().put("type", "quick_add"), isWarm)
      return
    }

    val openTab = intent.getStringExtra(EXTRA_OPEN_TAB)
    if (!openTab.isNullOrBlank()) {
      clearConsumedExtras(intent)
      dispatchIntentPayload(JSONObject().apply {
        put("type", "open_tab")
        put("tab", openTab)
      }, isWarm)
      return
    }

    when (intent.action) {
      Intent.ACTION_SEND -> {
        if (intent.type?.startsWith("text/") == true) {
          val subj = intent.getStringExtra(Intent.EXTRA_SUBJECT)?.trim().orEmpty()
          val text = intent.getStringExtra(Intent.EXTRA_TEXT)?.trim().orEmpty()
          intent.action = null
          clearConsumedExtras(intent)
          val combined = listOf(subj, text).filter { it.isNotEmpty() }.joinToString("\n")
          if (combined.isNotEmpty()) {
            dispatchIntentPayload(JSONObject().apply {
              put("type", "share")
              put("text", combined)
            }, isWarm)
          }
        }
      }
      Intent.ACTION_VIEW -> {
        val data = intent.data
        if (data != null && data.scheme == "ticklite" && data.host == "pair") {
          val uriStr = data.toString()
          intent.action = null
          intent.data = null
          dispatchIntentPayload(JSONObject().apply {
            put("type", "pair")
            put("uri", uriStr)
          }, isWarm)
        }
      }
    }
  }

  private fun dispatchIntentPayload(payload: JSONObject, isWarm: Boolean) {
    val payloadStr = payload.toString()
    if (!isWarm) {
      pendingIntentJson = payloadStr
      return
    }
    val wv = findWebView(window.decorView)
    if (wv == null) {
      pendingIntentJson = payloadStr
      return
    }
    val quotedPayload = JSONObject.quote(payloadStr)
    val script = """
      (function(){
        try {
          var p = JSON.parse($quotedPayload);
          if (typeof window.__tickliteHandlePendingIntent === 'function') {
            window.__tickliteHandlePendingIntent(p);
            return 'ok';
          }
          if (p.type === 'share' && typeof window.__tickliteReceiveShare === 'function') {
            window.__tickliteReceiveShare({ text: p.text || '' });
            return 'ok';
          }
          if (p.type === 'pair' && typeof window.__tickliteReceivePair === 'function') {
            window.__tickliteReceivePair(p.uri || '');
            return 'ok';
          }
          if (p.type === 'open_item' && typeof window.__tickliteOpenItem === 'function') {
            window.__tickliteOpenItem(p.uid || '');
            return 'ok';
          }
          if (p.type === 'start_focus' && typeof window.__tickliteStartFocusItem === 'function') {
            window.__tickliteStartFocusItem(p.uid || '');
            return 'ok';
          }
          if (p.type === 'open_tab' && typeof window.__tickliteOpenTab === 'function') {
            window.__tickliteOpenTab(p.tab || '');
            return 'ok';
          }
          if (p.type === 'open_view' && typeof window.__tickliteOpenView === 'function') {
            window.__tickliteOpenView(p.view || 'today');
            return 'ok';
          }
          if (p.type === 'quick_add' && typeof window.__tickliteOpenQuickAdd === 'function') {
            window.__tickliteOpenQuickAdd();
            return 'ok';
          }
          if (p.type === 'toggle_focus' && typeof window.__tickliteToggleFocus === 'function') {
            window.__tickliteToggleFocus();
            return 'ok';
          }
          if (p.type === 'search' && typeof window.__tickliteOpenSearch === 'function') {
            window.__tickliteOpenSearch();
            return 'ok';
          }
        } catch (e) {}
        return 'miss';
      })();
    """.trimIndent()
    wv.evaluateJavascript(script) { result ->
      if (result != "\"ok\"") {
        pendingIntentJson = payloadStr
      }
    }
  }

  private fun findWebView(view: View?): WebView? {
    if (view == null) return null
    if (view is WebView) return view
    if (view is ViewGroup) {
      for (i in 0 until view.childCount) {
        val found = findWebView(view.getChildAt(i))
        if (found != null) return found
      }
    }
    return null
  }
}
