package app.ticklite.client

import android.content.Context
import android.database.sqlite.SQLiteDatabase
import android.graphics.Color
import android.util.Log
import java.io.File
import java.util.Locale
import java.util.concurrent.ExecutorService
import java.util.concurrent.Executors

object NativeDbExecutor {
  private const val TAG = "TickLiteNativeDb"
  private const val PREFS_NAME = "ticklite_native_prefs"
  private const val KEY_LANGUAGE = "language"
  private const val KEY_ACCENT_HEX = "accent_hex"
  const val DEFAULT_ACCENT_COLOR: Int = 0xFF8A04ED.toInt()

  private val executor: ExecutorService = Executors.newSingleThreadExecutor { runnable ->
    Thread(runnable, "ticklite-native-db").apply { isDaemon = true }
  }

  fun submit(block: () -> Unit) {
    submitInternal(null, block)
  }

  fun submit(context: Context, block: () -> Unit) {
    submitInternal(context.applicationContext ?: context, block)
  }

  private fun submitInternal(context: Context?, block: () -> Unit) {
    try {
      executor.execute {
        try {
          block()
        } catch (t: Throwable) {
          val msg = t.message ?: t.javaClass.simpleName
          Log.e(TAG, "Background task failed: $msg", t)
          if (context != null) {
            ReminderScheduler.logDiag(context, "error", "native_db_exec_failed", msg)
          }
        }
      }
    } catch (t: Throwable) {
      val msg = t.message ?: t.javaClass.simpleName
      Log.e(TAG, "Failed to submit background task: $msg", t)
      if (context != null) {
        ReminderScheduler.logDiag(context, "error", "native_db_submit_failed", msg)
      }
    }
  }

  fun resolveDbFile(context: Context): File {
    val primary = File(context.dataDir, "ticklite.db")
    if (primary.exists() && primary.canRead()) return primary
    return File(context.filesDir, "ticklite.db")
  }

  private fun execPragma(db: SQLiteDatabase, sql: String) {
    try {
      db.rawQuery(sql, null).use { if (it.moveToFirst()) Unit }
    } catch (t: Throwable) {
      Log.w(TAG, "PRAGMA failed ($sql): ${t.message ?: t.javaClass.simpleName}")
    }
  }

  fun <T> withReadOnlyDb(context: Context, block: (SQLiteDatabase) -> T): T? {
    val appCtx = context.applicationContext ?: context
    val dbFile = resolveDbFile(appCtx)
    if (!dbFile.exists() || !dbFile.canRead()) return null
    var db: SQLiteDatabase? = null
    return try {
      db = SQLiteDatabase.openDatabase(
        dbFile.absolutePath,
        null,
        SQLiteDatabase.OPEN_READONLY or SQLiteDatabase.NO_LOCALIZED_COLLATORS
      )
      execPragma(db, "PRAGMA busy_timeout = 3000")
      execPragma(db, "PRAGMA mmap_size = 0")
      execPragma(db, "PRAGMA query_only = ON")
      block(db)
    } catch (t: Throwable) {
      val msg = t.message ?: t.javaClass.simpleName
      Log.e(TAG, "Read-only DB operation failed: $msg", t)
      ReminderScheduler.logDiag(appCtx, "warn", "native_db_ro_failed", msg)
      null
    } finally {
      try { db?.close() } catch (_: Throwable) {}
    }
  }

  fun <T> withReadWriteTx(context: Context, block: (SQLiteDatabase) -> T): T? {
    val appCtx = context.applicationContext ?: context
    val dbFile = resolveDbFile(appCtx)
    if (!dbFile.exists() || !dbFile.canWrite()) return null
    var db: SQLiteDatabase? = null
    return try {
      db = SQLiteDatabase.openDatabase(
        dbFile.absolutePath,
        null,
        SQLiteDatabase.OPEN_READWRITE or SQLiteDatabase.NO_LOCALIZED_COLLATORS
      )
      execPragma(db, "PRAGMA busy_timeout = 5000")
      execPragma(db, "PRAGMA mmap_size = 0")
      db.beginTransaction()
      try {
        val result = block(db)
        db.setTransactionSuccessful()
        result
      } finally {
        try {
          if (db.inTransaction()) db.endTransaction()
        } catch (_: Throwable) {
        }
      }
    } catch (t: Throwable) {
      val msg = t.message ?: t.javaClass.simpleName
      Log.e(TAG, "Read-write DB transaction failed: $msg", t)
      ReminderScheduler.logDiag(appCtx, "error", "native_db_rw_failed", msg)
      null
    } finally {
      try { db?.close() } catch (_: Throwable) {}
    }
  }

  fun cachePrefs(context: Context, lang: String, accentHex: String?) {
    val appCtx = context.applicationContext ?: context
    val normLang = if (lang.trim().lowercase(Locale.ROOT).startsWith("en")) "en" else "ru"
    val editor = appCtx.getSharedPreferences(PREFS_NAME, Context.MODE_PRIVATE).edit()
      .putString(KEY_LANGUAGE, normLang)
    val cleanHex = accentHex?.trim().orEmpty()
    if (cleanHex.isNotEmpty()) {
      val normalized = if (cleanHex.startsWith("#")) cleanHex else "#$cleanHex"
      try {
        Color.parseColor(normalized)
        editor.putString(KEY_ACCENT_HEX, normalized)
      } catch (_: Throwable) {
      }
    } else {
      editor.remove(KEY_ACCENT_HEX)
    }
    editor.apply()
  }

  fun getCachedLanguage(context: Context): String {
    val appCtx = context.applicationContext ?: context
    val raw = appCtx.getSharedPreferences(PREFS_NAME, Context.MODE_PRIVATE)
      .getString(KEY_LANGUAGE, "ru")
      ?.trim()
      ?.lowercase(Locale.ROOT)
      .orEmpty()
    return if (raw.startsWith("en")) "en" else "ru"
  }

  fun getCachedAccentColor(context: Context): Int {
    val appCtx = context.applicationContext ?: context
    val raw = appCtx.getSharedPreferences(PREFS_NAME, Context.MODE_PRIVATE)
      .getString(KEY_ACCENT_HEX, null)
      ?.trim()
      .orEmpty()
    if (raw.isEmpty()) return DEFAULT_ACCENT_COLOR
    return try {
      Color.parseColor(if (raw.startsWith("#")) raw else "#$raw")
    } catch (_: Throwable) {
      DEFAULT_ACCENT_COLOR
    }
  }
}
