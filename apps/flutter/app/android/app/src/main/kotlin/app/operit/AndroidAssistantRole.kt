package app.operit

import android.app.Activity
import android.app.role.RoleManager
import android.content.ComponentName
import android.content.Intent
import android.os.Build
import android.provider.Settings
import io.flutter.plugin.common.MethodChannel

/** Owns the user-confirmed default assistant selection for this installation. */
internal class AndroidAssistantRole(private val activity: Activity) {
    private var pending: MethodChannel.Result? = null

    /** Reads the system selection each time the authorization page refreshes. */
    fun status(): String {
        val isAssistant = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) {
            val roles = activity.getSystemService(RoleManager::class.java)
            if (roles == null || !roles.isRoleAvailable(RoleManager.ROLE_ASSISTANT)) return "Unavailable"
            roles.isRoleHeld(RoleManager.ROLE_ASSISTANT)
        } else {
            val assistant = Settings.Secure.getString(activity.contentResolver, "assistant")
                ?.let(ComponentName::unflattenFromString)
            assistant?.packageName == activity.packageName
        }
        return when {
            isAssistant -> "Satisfied"
            assistantSettingsIntent().resolveActivity(activity.packageManager) == null -> "Unavailable"
            else -> "Missing"
        }
    }

    /** Android marks the assistant role as non-requestable in the role prompt. */
    private fun assistantSettingsIntent() = Intent(Settings.ACTION_VOICE_INPUT_SETTINGS)

    /** Opens the system assistant picker for the user to choose a default. */
    fun request(result: MethodChannel.Result) {
        if (pending != null) {
            result.error("PERMISSION_REQUEST_ACTIVE", "Assistant selection is already open", null)
            return
        }
        try {
            pending = result
            activity.startActivityForResult(assistantSettingsIntent(), REQUEST_CODE)
        } catch (error: Exception) {
            pending = null
            result.error("ASSISTANT_REQUEST_ERROR", error.message, null)
        }
    }

    /** Lets Flutter refresh the role holder when the user leaves Settings. */
    fun onActivityResult(requestCode: Int): Boolean {
        if (requestCode != REQUEST_CODE) return false
        val result = pending
        pending = null
        result?.success(null)
        return true
    }

    private companion object {
        const val REQUEST_CODE = 2410
    }
}
