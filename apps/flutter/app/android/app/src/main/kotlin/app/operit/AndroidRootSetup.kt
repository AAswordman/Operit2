package app.operit

import android.app.Activity
import android.content.res.Configuration
import android.view.LayoutInflater
import androidx.appcompat.app.AlertDialog
import androidx.appcompat.view.ContextThemeWrapper
import app.operit.embeddedshizuku.R as ShizukuR
import app.operit.core.tools.system.AndroidRootExecutionSettings
import com.google.android.material.dialog.MaterialAlertDialogBuilder
import com.google.android.material.textfield.TextInputEditText
import com.google.android.material.textfield.TextInputLayout

/** Edits the Android Host's Root configuration before requesting authorization. */
internal class AndroidRootSetup(private val activity: Activity) {
    private var dialog: AlertDialog? = null

    /** Displays persisted settings; cancellation leaves configuration and consent untouched. */
    fun request(initial: AndroidRootExecutionSettings, complete: (AndroidRootExecutionSettings?) -> Unit) {
        check(dialog == null) { "Root configuration is already open" }
        val night = activity.resources.configuration.uiMode and Configuration.UI_MODE_NIGHT_MASK == Configuration.UI_MODE_NIGHT_YES
        val context = ContextThemeWrapper(activity, if (night) ShizukuR.style.Theme else ShizukuR.style.Theme_Light)
        context.theme.applyStyle(if (night) ShizukuR.style.ThemeOverlay_DynamicColors_Dark
            else ShizukuR.style.ThemeOverlay_DynamicColors_Light, true)
        val builder = MaterialAlertDialogBuilder(context)
        val content = LayoutInflater.from(builder.context).inflate(R.layout.root_authorization_dialog, null)
        val pathField = content.findViewById<TextInputLayout>(R.id.root_su_path_field)
        val path = content.findViewById<TextInputEditText>(R.id.root_su_path)
        path.setText(initial.suArguments().first())
        var selected: AndroidRootExecutionSettings? = null
        val current = builder
            .setTitle(R.string.root_setup_title)
            .setView(content)
            .setNegativeButton(android.R.string.cancel, null)
            .setPositiveButton(R.string.root_save_authorize, null)
            .create()
        current.setOnDismissListener {
            dialog = null
            complete(selected)
        }
        current.setOnShowListener {
            current.getButton(AlertDialog.BUTTON_POSITIVE).setOnClickListener {
                try {
                    selected = AndroidRootExecutionSettings.forSuPath(path.text.toString())
                    current.dismiss()
                } catch (error: IllegalArgumentException) {
                    pathField.error = context.getString(R.string.root_su_path_error)
                }
            }
        }
        dialog = current
        current.show()
    }

    /** Closes the configuration UI and completes a pending request on channel teardown. */
    fun release() {
        dialog?.dismiss()
    }
}
