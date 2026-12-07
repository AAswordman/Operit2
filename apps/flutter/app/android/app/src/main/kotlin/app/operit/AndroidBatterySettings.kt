package app.operit

import android.content.Context
import android.content.Intent
import android.net.Uri

/** Resolves the system battery usage page for this application. */
internal fun appBatteryUsageIntent(context: Context): Intent? = Intent(
    "android.settings.VIEW_ADVANCED_POWER_USAGE_DETAIL",
    Uri.fromParts("package", context.packageName, null),
).setPackage("com.android.settings").takeIf { it.resolveActivity(context.packageManager) != null }
