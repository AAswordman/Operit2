package app.operit

import android.app.Activity
import android.content.res.Configuration
import androidx.appcompat.view.ContextThemeWrapper
import app.operit.embeddedshizuku.R as ShizukuR
import com.google.android.material.dialog.MaterialAlertDialogBuilder

/** Creates a Material 3 dialog with the Android Host's light or dark dynamic theme. */
internal fun Activity.materialDialogBuilder(): MaterialAlertDialogBuilder {
    val night = resources.configuration.uiMode and Configuration.UI_MODE_NIGHT_MASK == Configuration.UI_MODE_NIGHT_YES
    val context = ContextThemeWrapper(this, if (night) ShizukuR.style.Theme else ShizukuR.style.Theme_Light)
    context.theme.applyStyle(if (night) ShizukuR.style.ThemeOverlay_DynamicColors_Dark
        else ShizukuR.style.ThemeOverlay_DynamicColors_Light, true)
    return MaterialAlertDialogBuilder(context)
}
