package app.ticklite.client

import android.app.Activity
import android.content.Intent
import android.os.Bundle

/**
 * Translucent trampoline Activity in an isolated taskAffinity so Android Launcher
 * shortcuts (which force FLAG_ACTIVITY_NEW_TASK | FLAG_ACTIVITY_CLEAR_TASK) only clear
 * this ephemeral task and NEVER destroy the live Tauri/Wry MainActivity (fixing SIGABRT).
 */
class ShortcutDispatchActivity : Activity() {
  override fun onCreate(savedInstanceState: Bundle?) {
    super.onCreate(savedInstanceState)
    val src = intent
    val target = Intent(this, MainActivity::class.java).apply {
      addFlags(
        Intent.FLAG_ACTIVITY_NEW_TASK or
          Intent.FLAG_ACTIVITY_SINGLE_TOP or
          Intent.FLAG_ACTIVITY_CLEAR_TOP
      )
      if (src != null) {
        src.getStringExtra(MainActivity.EXTRA_SHORTCUT_ACTION)?.let {
          putExtra(MainActivity.EXTRA_SHORTCUT_ACTION, it)
        }
        src.getStringExtra(MainActivity.EXTRA_OPEN_VIEW)?.let {
          putExtra(MainActivity.EXTRA_OPEN_VIEW, it)
        }
        src.getStringExtra(MainActivity.EXTRA_OPEN_TAB)?.let {
          putExtra(MainActivity.EXTRA_OPEN_TAB, it)
        }
        src.getStringExtra(MainActivity.EXTRA_OPEN_ITEM_UID)?.let {
          putExtra(MainActivity.EXTRA_OPEN_ITEM_UID, it)
        }
        src.getStringExtra(MainActivity.EXTRA_START_FOCUS_UID)?.let {
          putExtra(MainActivity.EXTRA_START_FOCUS_UID, it)
        }
        if (src.getBooleanExtra(MainActivity.EXTRA_OPEN_QUICK_ADD, false)) {
          putExtra(MainActivity.EXTRA_OPEN_QUICK_ADD, true)
        }
        if (src.getBooleanExtra(MainActivity.EXTRA_OPEN_SEARCH, false)) {
          putExtra(MainActivity.EXTRA_OPEN_SEARCH, true)
        }
        if (src.getBooleanExtra(MainActivity.EXTRA_TOGGLE_FOCUS, false)) {
          putExtra(MainActivity.EXTRA_TOGGLE_FOCUS, true)
        }
      }
    }
    try {
      startActivity(target)
    } catch (e: Throwable) {
      ReminderScheduler.logDiag(applicationContext, "error", "shortcut_dispatch_failed", e.message ?: "error")
    } finally {
      finish()
      overridePendingTransition(0, 0)
    }
  }
}
