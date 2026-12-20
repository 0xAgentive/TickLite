package app.ticklite.client

import android.content.Context
import android.content.Intent
import androidx.core.content.pm.ShortcutInfoCompat
import androidx.core.content.pm.ShortcutManagerCompat
import androidx.core.graphics.drawable.IconCompat
import org.json.JSONArray

object ShortcutManagerHelper {
  private val DEFAULT_SHORTCUTS = listOf("quick_add", "today", "focus", "search")

  private data class ShortcutDef(
    val id: String,
    val labelRes: Int,
    val iconRes: Int,
    val action: String
  )

  private val CATALOG = mapOf(
    "quick_add" to ShortcutDef("quick_add", R.string.sc_quick_add, R.drawable.ic_sc_add, "quick_add"),
    "today" to ShortcutDef("today", R.string.sc_today, R.drawable.ic_sc_today, "today"),
    "tomorrow" to ShortcutDef("tomorrow", R.string.sc_tomorrow, R.drawable.ic_sc_tomorrow, "tomorrow"),
    "next7" to ShortcutDef("next7", R.string.sc_next7, R.drawable.ic_sc_next7, "next7"),
    "inbox" to ShortcutDef("inbox", R.string.sc_inbox, R.drawable.ic_sc_inbox, "inbox"),
    "all" to ShortcutDef("all", R.string.sc_all, R.drawable.ic_sc_all, "all"),
    "focus" to ShortcutDef("focus", R.string.sc_focus, R.drawable.ic_sc_focus, "pomodoro"),
    "search" to ShortcutDef("search", R.string.sc_search, R.drawable.ic_sc_search, "search")
  )

  fun syncShortcuts(context: Context, rawActions: List<String>) {
    try {
      val clean = rawActions
        .map { it.trim().lowercase() }
        .filter { CATALOG.containsKey(it) }
        .distinct()
        .take(4)
        .ifEmpty { DEFAULT_SHORTCUTS }

      val list = clean.mapIndexed { idx, key ->
        val def = CATALOG.getValue(key)
        val label = context.getString(def.labelRes)
        val launch = Intent(context, ShortcutDispatchActivity::class.java).apply {
          action = "app.ticklite.client.ACTION_SHORTCUT"
          putExtra(MainActivity.EXTRA_SHORTCUT_ACTION, def.action)
        }
        ShortcutInfoCompat.Builder(context, "dyn_${def.id}")
          .setShortLabel(label)
          .setLongLabel(label)
          .setRank(idx)
          .setIcon(IconCompat.createWithResource(context, def.iconRes))
          .setIntent(launch)
          .build()
      }
      ShortcutManagerCompat.setDynamicShortcuts(context, list)
      ReminderScheduler.logDiag(context, "info", "shortcuts_synced", clean.joinToString(","))
    } catch (e: Throwable) {
      ReminderScheduler.logDiag(context, "warn", "shortcuts_sync_failed", e.message ?: "error")
    }
  }

  fun syncFromJson(context: Context, actionsJson: String) {
    try {
      val arr = JSONArray(actionsJson)
      val list = mutableListOf<String>()
      for (i in 0 until arr.length()) {
        val v = arr.optString(i, "")
        if (v.isNotBlank()) list.add(v)
      }
      syncShortcuts(context, list)
    } catch (e: Throwable) {
      ReminderScheduler.logDiag(context, "warn", "shortcuts_json_err", e.message ?: "error")
    }
  }

  fun syncFromPrefsDb(context: Context) {
    val prefs = ReminderScheduler.loadAppPrefsJson(context)
    val arr = prefs?.optJSONArray("mobile_shortcuts")
    if (arr != null && arr.length() > 0) {
      val list = mutableListOf<String>()
      for (i in 0 until arr.length()) {
        val v = arr.optString(i, "")
        if (v.isNotBlank()) list.add(v)
      }
      syncShortcuts(context, list)
    } else {
      syncShortcuts(context, DEFAULT_SHORTCUTS)
    }
  }
}
