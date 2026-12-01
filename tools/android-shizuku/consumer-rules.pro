-keep class rikka.shizuku.server.** { *; }
-keep class moe.shizuku.starter.** { *; }
-keep class moe.shizuku.manager.adb.PairingContext { *; }
-keep class app.operit.embeddedshizuku.** { *; }

# Android provides this hidden framework class from the compile-only stub dependency.
-dontwarn com.android.internal.app.IAppOpsService
