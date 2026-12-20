# Add project specific ProGuard rules here.
# Room & WorkManager (R8 full mode strips generated RoomDatabase_Impl and Worker constructors)
-keep class * extends androidx.room.RoomDatabase {
    public <init>();
}
-keep class androidx.work.impl.WorkDatabase_Impl {
    public <init>();
}
-keep class * extends androidx.work.ListenableWorker {
    public <init>(android.content.Context, androidx.work.WorkerParameters);
}
-keep class app.ticklite.client.BackgroundReminderWorker {
    public <init>(android.content.Context, androidx.work.WorkerParameters);
}
-keep class * implements androidx.startup.Initializer {
    public <init>();
}
-keepclassmembers class * extends androidx.work.InputMerger {
    public <init>();
}
-keep class app.ticklite.client.TodayWidgetProvider {
    public <init>();
}
-keep class app.ticklite.client.FocusWidgetProvider {
    public <init>();
}
-keep class app.ticklite.client.ReminderScheduler {
    *;
}
-keep class app.ticklite.client.ReminderAlarmReceiver {
    public <init>();
}
-keep class app.ticklite.client.ReminderActionReceiver {
    public <init>();
}
-keep class app.ticklite.client.BootReceiver {
    public <init>();
}
-keep class app.ticklite.client.QuickAddTileService {
    public <init>();
}
-keep class app.ticklite.client.ShortcutDispatchActivity {
    public <init>();
}
-keep class app.ticklite.client.ProcessTextActivity {
    public <init>();
}
-keep class app.ticklite.client.QuickBallService {
    public <init>();
    *;
}
-keep class app.ticklite.client.ShortcutManagerHelper {
    *;
}
-keepattributes JavascriptInterface
-keepclassmembers class * {
    @android.webkit.JavascriptInterface <methods>;
}
-keep class app.ticklite.client.MainActivity$TickLiteAndroidBridge {
    *;
}
