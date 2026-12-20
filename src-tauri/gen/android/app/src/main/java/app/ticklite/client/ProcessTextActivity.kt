package app.ticklite.client

import android.app.Activity
import android.content.Intent
import android.os.Bundle

/**
 * Android text-selection menu action ("TickLite") via ACTION_PROCESS_TEXT.
 * Forwards selected text into MainActivity Quick-Add without mutating source text.
 */
class ProcessTextActivity : Activity() {
  override fun onCreate(savedInstanceState: Bundle?) {
    super.onCreate(savedInstanceState)
    val selected = intent?.getCharSequenceExtra(Intent.EXTRA_PROCESS_TEXT)?.toString()?.trim().orEmpty()
    if (selected.isNotEmpty()) {
      val forward = Intent(this, MainActivity::class.java).apply {
        action = Intent.ACTION_SEND
        type = "text/plain"
        putExtra(Intent.EXTRA_TEXT, selected)
        addFlags(
          Intent.FLAG_ACTIVITY_NEW_TASK or
            Intent.FLAG_ACTIVITY_SINGLE_TOP or
            Intent.FLAG_ACTIVITY_CLEAR_TOP
        )
      }
      try {
        startActivity(forward)
      } catch (e: Throwable) {
        ReminderScheduler.logDiag(applicationContext, "warn", "process_text_failed", e.message ?: "error")
      }
    }
    finish()
    overridePendingTransition(0, 0)
  }
}
